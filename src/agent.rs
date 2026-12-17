//! Runs one user turn: a single model call in chat mode, or the tool loop in agent mode.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tokio::sync::{mpsc::UnboundedSender, oneshot};

use crate::config::{Config, Mode};
use crate::llm::{ChatRequest, Client, Message, StreamEvent, ToolCall, Usage};
use crate::tools;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Approval {
    Allow,
    AllowAlways,
    Deny,
}

pub enum RunEvent {
    Delta(String),
    Reasoning(String),
    ToolProgress(String, usize),
    AssistantDone { message: Message, usage: Usage },
    ToolRunning(ToolCall),
    ToolResult(Message),
    NeedApproval { call: ToolCall, args: Value, reply: oneshot::Sender<Approval> },
    Notice(String, bool),
    ShellDone(Message),
    Finished,
}

pub enum AppEvent {
    Run { session: String, run: u64, ev: RunEvent },
    Models { provider: String, result: Result<Vec<String>, String> },
    ConnectTest { attempt: u64, result: Result<Vec<String>, String> },
    SudoProbe { session: String, command: String, needs_password: bool },
    SudoChecked { session: String, command: String, password: String, ok: bool },
}

pub struct RunCtx {
    pub session: String,
    pub run: u64,
    pub client: Client,
    pub model: String,
    pub mode: Mode,
    pub system: Option<String>,
    pub messages: Vec<Message>,
    pub cwd: PathBuf,
    pub max_steps: usize,
    /// Tool names the user allowed for the rest of the session ("*" = all).
    pub allow: Arc<Mutex<HashSet<String>>>,
    /// Some when web tools are offered (a `/web` message, or used earlier in the chat).
    pub web: Option<crate::config::WebConfig>,
    pub tx: UnboundedSender<AppEvent>,
}

impl RunCtx {
    fn send(&self, ev: RunEvent) {
        let _ = self.tx.send(AppEvent::Run { session: self.session.clone(), run: self.run, ev });
    }
    fn allowed(&self, tool: &str) -> bool {
        let set = self.allow.lock().unwrap();
        set.contains("*") || set.contains(tool)
    }
}

pub fn system_prompt(mode: Mode, cfg: &Config, cwd: &std::path::Path) -> Option<String> {
    match mode {
        Mode::Chat => {
            let s = cfg.system_prompt.trim();
            (!s.is_empty()).then(|| s.to_string())
        }
        Mode::Agent => {
            let mut p = format!(
                "You are an AI coding agent running inside synapsis, a terminal client, on the user's machine.\n\
                 Working directory: {}\nPlatform: {} ({})\nToday's date: {}\n\n\
                 You can inspect and change the user's files and run commands with these tools: \
                 list_dir, glob, grep, read_file, edit_file, write_file, bash.\n\n\
                 Guidelines:\n\
                 - Explore before changing anything: read the relevant files first.\n\
                 - Prefer edit_file for targeted changes; use write_file for new files or full rewrites.\n\
                 - Paths are relative to the working directory unless absolute.\n\
                 - Use bash to build, test, run git and similar. Commands have no stdin: avoid interactive \
                 programs and servers that never exit.\n\
                 - Writing files and running commands needs the user's approval; if a call is denied, \
                 adapt or ask the user what they want.\n\
                 - Verify your work (build, tests) when it is reasonable to do so.\n\
                 - When done, give a short summary of what you changed.\n\
                 - Reply in the same language the user writes in.",
                cwd.display(),
                std::env::consts::OS,
                std::env::consts::ARCH,
                chrono::Local::now().format("%Y-%m-%d"),
            );
            for name in ["AGENTS.md", "CLAUDE.md"] {
                let path = cwd.join(name);
                if let Ok(text) = std::fs::read_to_string(&path)
                    && !text.trim().is_empty()
                    && text.len() < 40_000
                {
                    p.push_str(&format!("\n\nProject instructions from {name}:\n{text}"));
                    break;
                }
            }
            if !cfg.agent_prompt.trim().is_empty() {
                p.push_str("\n\n");
                p.push_str(cfg.agent_prompt.trim());
            }
            Some(p)
        }
    }
}

pub async fn run(mut ctx: RunCtx) {
    if let Err(e) = run_inner(&mut ctx).await {
        ctx.send(RunEvent::Notice(format!("Error: {e:#}"), true));
    }
    ctx.send(RunEvent::Finished);
}

async fn run_inner(ctx: &mut RunCtx) -> anyhow::Result<()> {
    let mut tool_specs = if ctx.mode == Mode::Agent { tools::specs() } else { Vec::new() };
    if ctx.web.is_some() {
        tool_specs.extend(crate::web::specs());
    }
    let steps = if tool_specs.is_empty() { 1 } else { ctx.max_steps.max(1) };

    for _ in 0..steps {
        let req = ChatRequest {
            model: ctx.model.clone(),
            system: ctx.system.clone(),
            messages: ctx.messages.clone(),
            tools: tool_specs.clone(),
        };
        let tx = ctx.tx.clone();
        let (session, run) = (ctx.session.clone(), ctx.run);
        let on = move |ev: StreamEvent| {
            let ev = match ev {
                StreamEvent::Text(t) => RunEvent::Delta(t),
                StreamEvent::Reasoning(t) => RunEvent::Reasoning(t),
                StreamEvent::ToolProgress(n, b) => RunEvent::ToolProgress(n, b),
            };
            let _ = tx.send(AppEvent::Run { session: session.clone(), run, ev });
        };
        let done = ctx.client.stream(&req, &on).await?;
        let calls = done.message.tool_calls.clone();
        let stop = done.stop_reason.clone();
        ctx.messages.push(done.message.clone());
        ctx.send(RunEvent::AssistantDone { message: done.message, usage: done.usage });

        match stop.as_deref() {
            Some("refusal") => {
                ctx.send(RunEvent::Notice("El modelo rechazó la solicitud.".into(), true));
            }
            Some("max_tokens") if calls.is_empty() => {
                ctx.send(RunEvent::Notice(
                    "La respuesta se cortó al llegar al límite de tokens.".into(),
                    false,
                ));
            }
            _ => {}
        }
        if tool_specs.is_empty() || calls.is_empty() {
            return Ok(());
        }

        for call in calls {
            let result = run_tool(ctx, &tool_specs, &call, stop.as_deref() == Some("max_tokens")).await;
            let msg = match result {
                Ok(out) => Message::tool_result(&call, out, false),
                Err(err) => Message::tool_result(&call, err, true),
            };
            ctx.messages.push(msg.clone());
            ctx.send(RunEvent::ToolResult(msg));
        }
    }
    ctx.send(RunEvent::Notice(
        format!("El agente alcanzó el máximo de {} pasos. Escribe «continúa» para seguir.", steps),
        false,
    ));
    Ok(())
}

async fn run_tool(
    ctx: &RunCtx,
    specs: &[crate::llm::ToolSpec],
    call: &ToolCall,
    truncated: bool,
) -> Result<String, String> {
    if truncated {
        return Err("Your output hit max_tokens before this tool call was complete; it was not run. \
                    Retry with smaller steps (e.g. write the file in parts)."
            .into());
    }
    let args: Value = match serde_json::from_str(&call.arguments) {
        Ok(v @ Value::Object(_)) => v,
        _ => {
            return Err(format!(
                "INVALID_JSON: the arguments for `{}` are not a valid JSON object. Call the tool again with valid arguments.",
                call.name
            ));
        }
    };
    if !specs.iter().any(|t| t.name == call.name) {
        return Err(format!("Unknown tool `{}`", call.name));
    }
    if tools::needs_approval(&call.name) && !ctx.allowed(&call.name) {
        let (reply, wait) = oneshot::channel();
        ctx.send(RunEvent::NeedApproval { call: call.clone(), args: args.clone(), reply });
        match wait.await {
            Ok(Approval::Allow) => {}
            Ok(Approval::AllowAlways) => {
                ctx.allow.lock().unwrap().insert(call.name.clone());
            }
            Ok(Approval::Deny) | Err(_) => {
                return Err("The user denied this tool call. Do not retry it as-is; ask the user or try another approach.".into());
            }
        }
    }
    ctx.send(RunEvent::ToolRunning(call.clone()));
    if crate::web::is_web_tool(&call.name)
        && let Some(cfg) = &ctx.web
    {
        return crate::web::execute(&call.name, &args, cfg).await;
    }
    tools::execute(&call.name, args, ctx.cwd.clone()).await
}
