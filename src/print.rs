//! `syn -p "…"`: one request to the agent without the screen, for scripts. The answer goes
//! to stdout; the tools it uses, and notices, to stderr.

use std::io::{IsTerminal, Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::{Result, bail};
use tokio::sync::mpsc::unbounded_channel;

use crate::agent::{self, AgentMode, AppEvent, Approval, Perms, RunCtx, RunEvent};
use crate::config::{Config, Mode, State};
use crate::lang::t;
use crate::llm::{Client, Message};
use crate::tools;
use crate::tr;

/// Runs the request; false if it ended with an error.
pub async fn run(cfg: Config, cwd: PathBuf, model: Option<(String, String)>, prompt: String, auto: bool) -> Result<bool> {
    let mut piped = String::new();
    if !std::io::stdin().is_terminal() {
        std::io::stdin().read_to_string(&mut piped)?;
    }
    run_with(cfg, cwd, model, prompt, &piped, auto, &mut std::io::stdout()).await
}

/// `piped`: what came through stdin. The answer is written to `out`.
async fn run_with(
    cfg: Config,
    cwd: PathBuf,
    model: Option<(String, String)>,
    prompt: String,
    piped: &str,
    auto: bool,
    out: &mut impl Write,
) -> Result<bool> {
    let (provider, model) = crate::app::starting_model(&cfg, &State::load(), model);
    let Some(p) = cfg.provider(&provider) else {
        bail!(t("No hay ningún proveedor listo: usa -m proveedor/modelo", "No provider is ready: use -m provider/model"));
    };
    if model.is_empty() {
        bail!(t("No hay modelo elegido: usa -m proveedor/modelo", "No model chosen: use -m provider/model"));
    }
    let mut prompt = prompt;
    if !piped.trim().is_empty() {
        prompt = format!("{prompt}\n\n```\n{}\n```", piped.trim_end());
    }
    let (tx, mut rx) = unbounded_channel();
    let mode = if auto { AgentMode::Auto } else { AgentMode::Ask };
    let system = agent::system_prompt(Mode::Agent, &cfg, &cwd).map(|s| match agent::git_context(&cwd) {
        Some(g) => format!("{s}\n\n{g}"),
        None => s,
    });
    let ctx = RunCtx {
        session: "print".into(),
        run: 0,
        client: Client::new(p.clone()),
        model,
        mode: Mode::Agent,
        system,
        messages: vec![Message::user(prompt)],
        cwd,
        max_steps: cfg.max_agent_steps,
        perms: Arc::new(Mutex::new(Perms { mode, ..Default::default() })),
        web: None,
        explore: agent::explorer(&cfg),
        queue: Default::default(),
        tx,
    };
    tokio::spawn(agent::run(ctx));
    let (mut ok, mut at_line_start) = (true, true);
    while let Some(ev) = rx.recv().await {
        let AppEvent::Run { ev, .. } = ev else { continue };
        match ev {
            RunEvent::Delta(text) => {
                let _ = write!(out, "{text}");
                let _ = out.flush();
                at_line_start = text.ends_with('\n');
            }
            RunEvent::AssistantDone { .. } if !at_line_start => {
                let _ = writeln!(out);
                at_line_start = true;
            }
            RunEvent::SubStep(step) => eprintln!("  ↳ {step}"),
            RunEvent::ToolRunning(call) => {
                let args = serde_json::from_str(&call.arguments).unwrap_or_default();
                eprintln!("⚙ {} {}", call.name, tools::summarize(&call.name, &args));
            }
            // Nobody is there to answer: denied, unless --auto (then only questions come here).
            RunEvent::NeedApproval { call, reply, .. } => {
                if call.name == tools::ASK_USER {
                    eprintln!("{}", t("? pregunta sin respuesta (sin pantalla)", "? question left unanswered (no screen)"));
                } else {
                    eprintln!("{}", tr!("✖ {} denegado (usa --auto para permitirlo)", "✖ {} denied (use --auto to allow it)", call.name));
                }
                let _ = reply.send(Approval::Deny);
            }
            RunEvent::Notice(text, err) => {
                eprintln!("{text}");
                ok &= !err;
            }
            RunEvent::Finished => break,
            _ => {}
        }
    }
    if !at_line_start {
        let _ = writeln!(out);
    }
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn print_mode() {
        let (url, seen) = crate::app::tests::fake_model(&["Hay un error de sintaxis.", "!roto"]).await;
        let mut cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let p = cfg.providers.iter_mut().find(|p| p.name == "ollama").unwrap();
        (p.kind, p.base_url) = (crate::config::ProviderKind::Openai, url);
        let model = Some(("ollama".to_string(), "m".to_string()));
        let dir = std::env::temp_dir();

        // The answer goes to `out`; what came through stdin goes with the request.
        let mut out = Vec::new();
        let ok = run_with(cfg.clone(), dir.clone(), model.clone(), "¿qué pasa?".into(), "línea 3: error\n", false, &mut out).await.unwrap();
        assert!(ok);
        assert_eq!(String::from_utf8(out).unwrap(), "Hay un error de sintaxis.\n");
        let sent = seen.lock().unwrap()[0].clone();
        let user = sent["messages"].as_array().unwrap().last().unwrap()["content"].to_string();
        assert!(user.contains("¿qué pasa?") && user.contains("línea 3: error"), "{user}");
        assert!(sent["tools"].as_array().is_some_and(|t| !t.is_empty()), "agent tools are offered");

        // A failure is reported (exit code 1 in main).
        let mut out = Vec::new();
        assert!(!run_with(cfg, dir, model, "otra".into(), "", false, &mut out).await.unwrap());
        // Without a model it says how to choose one.
        let empty: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let err = run_with(empty, std::env::temp_dir(), Some(("ollama".into(), "".into())), "x".into(), "", false, &mut Vec::new()).await;
        assert!(err.unwrap_err().to_string().contains("-m"));
    }
}
