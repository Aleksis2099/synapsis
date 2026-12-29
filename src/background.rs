//! Agents that go on after synapsis closes. On quit, the chats whose agent works in
//! Auto mode are saved as they are and handed to `syn --background <ids>`: the same
//! program without a screen, detached from the terminal. It continues them from the
//! saved messages, writes each chat as it goes and exits when the last one ends, so
//! nothing is left running. Chats that would ask for approval are not handed off:
//! nobody would answer them and they would never end.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use tokio::sync::mpsc::unbounded_channel;

use crate::agent::{self, AgentMode, AppEvent, Approval, Perms, RunEvent};
use crate::config::Config;
use crate::lang::t;
use crate::llm::{Client, Message, Role};
use crate::session::Session;

/// What the model is told about a tool that was running when synapsis closed.
const INTERRUPTED: &str = "This tool call was interrupted because the user closed synapsis; you keep working in the \
background. It may or may not have finished: check its effects before running it again.";
/// A command that was running is killed with the window: it did not finish.
const STOPPED: &str = "This command was stopped before it finished because the user closed synapsis; you keep \
working in the background. It did not complete: run it again if it is still needed.";

/// Leaves the chat ready to be continued from its messages: the partial answer is
/// dropped (it is asked again) and tool calls without a result say they were
/// interrupted. False if there is nothing left to continue.
pub fn prepare(s: &mut Session) -> bool {
    let queued = std::mem::take(&mut *s.rt.queue.lock().unwrap());
    let Some(last) = s.messages.iter().rposition(|m| m.role != Role::Notice) else { return false };
    let m = &s.messages[last];
    if m.role == Role::Assistant && m.tool_calls.is_empty() && queued.is_empty() {
        return false; // its last answer is already saved: it was just finishing
    }
    if let Some(a) = s.messages.iter().rposition(|m| m.role == Role::Assistant && !m.tool_calls.is_empty()) {
        let answered: HashSet<String> = s.messages[a + 1..].iter().filter_map(|m| m.tool_call_id.clone()).collect();
        let missing: Vec<_> = s.messages[a].tool_calls.iter().filter(|c| !answered.contains(&c.id)).cloned().collect();
        for c in missing {
            let text = if c.name == crate::tools::SHELL_TOOL { STOPPED } else { INTERRUPTED };
            s.push(Message::tool_result(&c, text, true));
        }
    }
    // Messages written meanwhile go with it, after the tool results.
    for m in queued {
        s.push(m);
    }
    s.rt.stream = None;
    s.push(Message::notice(
        t("synapsis se cerró: este agente sigue trabajando en segundo plano (modo Auto)", "synapsis closed: this agent keeps working in the background (Auto mode)"),
        false,
    ));
    true
}

/// Starts `syn --background` for these chats, detached from the terminal. Returns its process id.
pub fn spawn(ids: &[String]) -> Result<u32> {
    let mut cmd = std::process::Command::new(std::env::current_exe()?);
    // The same configuration file as this synapsis, if one was given.
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "-c" || a == "--config")
        && let Some(path) = args.get(i + 1)
    {
        cmd.arg("--config").arg(std::path::absolute(path)?);
    }
    cmd.arg("--background")
        .args(ids)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // Its own process group (Unix) or no console (Windows): closing the terminal or
    // pressing Ctrl+C there doesn't reach it.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    Ok(cmd.spawn()?.id())
}

/// `syn --background <ids>`: runs the agents of those chats until all of them end.
pub async fn run(cfg: Config, ids: Vec<String>) -> Result<()> {
    // Closing the terminal sends SIGHUP; listening for it keeps it from ending the process.
    #[cfg(unix)]
    let _hangup = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup()).ok();
    let mut chats: Vec<Session> = ids.iter().filter_map(|id| Session::load(id)).collect();
    run_chats(&cfg, &mut chats).await;
    Ok(())
}

async fn run_chats(cfg: &Config, chats: &mut [Session]) {
    let (tx, mut rx) = unbounded_channel();
    let mut running = std::collections::HashMap::new();
    for s in chats.iter_mut() {
        let Some(p) = cfg.provider(&s.provider) else { continue };
        let cwd = Some(PathBuf::from(&s.cwd)).filter(|d| d.is_dir()).unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        s.rt.perms = Arc::new(Mutex::new(Perms { mode: AgentMode::Auto, ..Default::default() }));
        let ctx = agent::ctx_for(s, cfg, Client::new(p.clone()), cwd.clone(), 1, agent::git_context(&cwd), tx.clone());
        Session::mark_background(&s.id, std::process::id());
        running.insert(s.id.clone(), tokio::spawn(agent::run(ctx)));
    }
    drop(tx);
    // Esc in a window on one of these chats leaves a stop request.
    let mut stops = tokio::time::interval(std::time::Duration::from_secs(1));
    while !running.is_empty() {
        let ev = tokio::select! {
            ev = rx.recv() => ev,
            _ = stops.tick() => {
                for s in chats.iter_mut() {
                    if running.contains_key(&s.id) && Session::take_stop(&s.id) {
                        if let Some(task) = running.remove(&s.id) {
                            task.abort();
                        }
                        s.push(Message::notice(t("Detenido por el usuario", "Stopped by the user"), false));
                        s.save();
                        Session::unmark_background(&s.id);
                    }
                }
                continue;
            }
        };
        let Some(AppEvent::Run { session, ev, .. }) = ev else { break };
        if !running.contains_key(&session) {
            continue; // stopped: what it sent last is not kept
        }
        let Some(s) = chats.iter_mut().find(|s| s.id == session) else { continue };
        match ev {
            RunEvent::AssistantDone { message, usage } => {
                s.usage.input += usage.input;
                s.usage.output += usage.output;
                if usage.input > 0 {
                    s.context = usage.input + usage.output;
                }
                s.push(message);
                s.save();
            }
            RunEvent::ToolResult(m) => {
                s.push(m);
                s.save();
            }
            RunEvent::Notice(text, err) => {
                s.push(Message::notice(text, err));
                s.save();
            }
            // In Auto mode only questions get here: nobody can answer, the agent decides.
            RunEvent::NeedApproval { reply, .. } => {
                let _ = reply.send(Approval::Deny);
                s.push(Message::notice(t("Pregunta sin respuesta: el agente trabaja en segundo plano", "Question left unanswered: the agent works in the background"), false));
                s.save();
            }
            RunEvent::Finished => {
                s.save();
                Session::unmark_background(&s.id);
                running.remove(&s.id);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Mode;
    use crate::llm::ToolCall;

    #[test]
    fn prepare_for_the_background() {
        let mut s = Session::new("ollama", "m", Mode::Agent);
        s.push(Message::user("haz algo"));
        assert!(prepare(&mut s), "waiting for the first answer: it is asked again");

        // Tools that were running get a result that says so: a command was killed with the
        // window and must run again; a file tool may have finished.
        let mut a = Message::new(Role::Assistant, "");
        a.tool_calls = vec![
            ToolCall { id: "1".into(), name: crate::tools::SHELL_TOOL.into(), arguments: "{}".into() },
            ToolCall { id: "2".into(), name: "write_file".into(), arguments: "{}".into() },
        ];
        s.push(a);
        assert!(prepare(&mut s));
        let results: Vec<&Message> = s.messages.iter().filter(|m| m.role == Role::Tool).collect();
        assert!(results[0].is_error && results[0].content.contains("did not complete: run it again"));
        assert!(results[1].is_error && results[1].content.contains("may or may not have finished"));
        assert_eq!(s.messages.last().unwrap().role, Role::Notice);

        // Already finished: nothing to continue, unless a message was queued.
        s.push(Message::new(Role::Assistant, "Listo."));
        assert!(!prepare(&mut s));
        s.rt.queue.lock().unwrap().push(Message::user("y esto también"));
        assert!(prepare(&mut s));
        assert!(s.messages.iter().any(|m| m.content == "y esto también"));
    }

    #[tokio::test]
    async fn goes_on_and_ends() {
        let (url, seen) = crate::app::tests::fake_model(&["Terminado en segundo plano."]).await;
        let mut cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let p = cfg.providers.iter_mut().find(|p| p.name == "ollama").unwrap();
        (p.kind, p.base_url) = (crate::config::ProviderKind::Openai, url);
        let mut s = Session::new("ollama", "m", Mode::Agent);
        s.cwd = std::env::temp_dir().to_string_lossy().into();
        s.push(Message::user("sigue"));
        let mut chats = vec![s];
        // It returns by itself when the agent ends: nothing is left running.
        tokio::time::timeout(std::time::Duration::from_secs(10), run_chats(&cfg, &mut chats)).await.unwrap();
        assert_eq!(chats[0].last_assistant_text(), Some("Terminado en segundo plano."));
        assert_eq!(seen.lock().unwrap().len(), 1);
    }
}
