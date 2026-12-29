//! Chat sessions and their persistence (~/.local/share/synapsis/sessions/*.json).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::agent::{AgentMode, Approval, Perms};
use crate::config::{Mode, data_dir};
use crate::llm::{Message, Role, ToolCall, Usage};
use crate::markdown::Rendered;

pub const MAX_TITLE: usize = 100;

#[cfg(test)]
thread_local! {
    /// A test's own folder for chats, set with `use_test_dir`.
    static TEST_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Tests that need chats on disk use their own folder (per thread, like `lang::set`).
#[cfg(test)]
pub fn use_test_dir(dir: &std::path::Path) {
    std::fs::create_dir_all(dir).unwrap();
    TEST_DIR.with(|d| *d.borrow_mut() = Some(dir.to_path_buf()));
}
pub const MAX_GROUP: usize = 30;

#[derive(Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    #[serde(default)]
    pub title: String,
    /// The user chose the title, so it is never replaced by an automatic one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub renamed: bool,
    /// Name of its group in the sidebar; empty = none. A group exists while a chat uses it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    /// Folder where the chat works; empty in chats from before 0.7.0.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cwd: String,
    pub created_at: DateTime<Local>,
    pub updated_at: DateTime<Local>,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default)]
    pub messages: Vec<Message>,
    #[serde(default)]
    pub usage: Usage,
    /// Tokens the model had in its context at the last answer: what it read and
    /// what it wrote. 0 until there is an answer, or if the server doesn't say.
    #[serde(default)]
    pub context: u64,
    /// What was written in the input and not sent yet, kept per chat (and on disk,
    /// so an accidental close loses nothing).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub draft: String,
    /// Images pasted into that draft (stored copies), in `[Imagen #N]` order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub draft_images: Vec<String>,
    #[serde(skip)]
    pub rt: Runtime,
}

pub struct PendingApproval {
    pub call: ToolCall,
    pub args: Value,
    pub reply: oneshot::Sender<Approval>,
    /// When the dialog appeared: keys typed right before/after are ignored so a
    /// keystroke meant for the input box can't approve a command by accident.
    pub shown_at: std::time::Instant,
    /// For a question (`ask_user`): the chosen row (the last one is your own
    /// answer) and what you typed there.
    pub sel: usize,
    pub typed: String,
}

impl PendingApproval {
    pub fn new(call: ToolCall, args: Value, reply: oneshot::Sender<Approval>) -> Self {
        Self { call, args, reply, shown_at: std::time::Instant::now(), sel: 0, typed: String::new() }
    }

    pub fn is_question(&self) -> bool {
        self.call.name == crate::tools::ASK_USER
    }
}

#[derive(Default)]
pub struct Streaming {
    pub text: String,
    pub reasoning: String,
    pub tool_progress: Option<(String, usize)>,
    pub running: Option<ToolCall>,
    /// What the `explore` subagent is doing now.
    pub sub: Option<String>,
    /// Set while a `!command` runs; `text` then holds its raw output so far.
    pub shell: Option<String>,
}

/// How a message is drawn inside an agent turn with tools.
#[derive(Clone, PartialEq, Debug)]
pub enum Fold {
    /// Not in a turn, or in one that is open.
    None,
    /// First message of an open turn: a line to fold it again.
    OpenStart(usize),
    /// First message of a folded turn: one line that sums up the work, and
    /// the final answer, for the copy button.
    Start(usize, String, String),
    /// Work inside a folded turn: not drawn.
    Hidden,
    /// The answer that ends a folded turn: drawn without its thinking.
    Final,
}

/// For each message, the first message of the agent turn with tools it is part of:
/// from an answer that calls tools to the answer that calls none.
pub fn turns(msgs: &[Message]) -> Vec<Option<usize>> {
    let mut out = vec![None; msgs.len()];
    let mut cur: Option<usize> = None;
    for (i, m) in msgs.iter().enumerate() {
        match m.role {
            Role::Assistant if cur.is_some() => {
                out[i] = cur;
                if m.tool_calls.is_empty() {
                    cur = None;
                }
            }
            Role::Assistant if !m.tool_calls.is_empty() => {
                cur = Some(i);
                out[i] = cur;
            }
            Role::Tool | Role::Notice => out[i] = cur,
            Role::Assistant => {}
            _ => cur = None,
        }
    }
    out
}

/// State that only lives while the app runs.
pub struct Runtime {
    pub task: Option<JoinHandle<()>>,
    pub run: u64,
    pub stream: Option<Streaming>,
    pub approval: Option<PendingApproval>,
    pub perms: Arc<Mutex<Perms>>,
    pub scroll: usize,
    pub max_scroll: usize,
    pub follow: bool,
    pub expanded: HashSet<usize>,
    /// Agent turns (by their first message) opened by the user; the rest stay folded.
    pub open_turns: HashSet<usize>,
    /// Files the agent changed, by run, as they were before: what /undo brings back.
    pub undo: Vec<(u64, Vec<(PathBuf, Option<Vec<u8>>)>)>,
    /// Files brought back by /undo, told to the model with the next message.
    pub undone: Vec<String>,
    /// A message waiting for the automatic summary of a full chat.
    pub after_compact: Option<Message>,
    /// `git status` of the folder, taken at the chat's first agent message.
    pub git: Option<(PathBuf, Option<String>)>,
    pub cache: HashMap<usize, (u16, bool, Fold, Rendered)>,
    pub unread: bool,
    /// Another synapsis (another window, or `syn --background`) is running this
    /// chat's agent: read-only here, reloaded from disk until it ends.
    pub background: bool,
    /// When the chat file was last read or written here: if it changes, another
    /// synapsis wrote it, and it is read again before it is used.
    pub disk_mtime: std::cell::Cell<Option<std::time::SystemTime>>,
    /// When the chat file was last read while in the background.
    pub bg_mtime: Option<std::time::SystemTime>,
    /// Number of `todo` lists when the user closed the tasks panel; a newer list opens it again.
    pub todo_closed: Option<usize>,
    /// The running task is a summary (`/compact`), not an agent turn.
    pub compacting: bool,
    /// Messages written while the agent works, waiting for its next step.
    pub queue: crate::agent::Queue,
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            task: None,
            run: 0,
            stream: None,
            approval: None,
            perms: Default::default(),
            scroll: 0,
            max_scroll: 0,
            follow: true,
            expanded: HashSet::new(),
            open_turns: HashSet::new(),
            undo: Vec::new(),
            undone: Vec::new(),
            after_compact: None,
            git: None,
            cache: HashMap::new(),
            unread: false,
            background: false,
            disk_mtime: Default::default(),
            bg_mtime: None,
            todo_closed: None,
            compacting: false,
            queue: Default::default(),
        }
    }
}

impl Session {
    pub fn new(provider: &str, model: &str, mode: Mode) -> Self {
        let now = Local::now();
        Self {
            id: uuid::Uuid::new_v4().simple().to_string(),
            title: String::new(),
            renamed: false,
            group: String::new(),
            cwd: String::new(),
            created_at: now,
            updated_at: now,
            provider: provider.into(),
            model: model.into(),
            mode,
            messages: Vec::new(),
            usage: Usage::default(),
            context: 0,
            draft: String::new(),
            draft_images: Vec::new(),
            rt: Runtime::default(),
        }
    }

    pub fn busy(&self) -> bool {
        self.rt.task.is_some() || self.rt.background
    }

    /// Its agent can go on alone when synapsis closes: agent chat in Auto mode,
    /// not waiting for an answer and not running a `!command`.
    pub fn can_hand_off(&self) -> bool {
        self.rt.task.is_some()
            && self.mode == Mode::Agent
            && self.agent_mode() == AgentMode::Auto
            && self.rt.approval.is_none()
            && self.rt.stream.as_ref().is_none_or(|s| s.shell.is_none())
            && self.rt.after_compact.is_none()
            && !self.rt.compacting
    }

    /// The tasks of the last `todo` list the agent wrote, and how many lists there were.
    pub fn todo_list(&self) -> Option<(Vec<(String, bool)>, usize)> {
        let calls: Vec<&ToolCall> =
            crate::llm::live(&self.messages).iter().flat_map(|m| &m.tool_calls).filter(|c| c.name == crate::tools::TODO).collect();
        let last = calls.last()?;
        let items = crate::tools::todo_items(&serde_json::from_str(&last.arguments).unwrap_or_default());
        (!items.is_empty()).then_some((items, calls.len()))
    }

    pub fn display_title(&self) -> String {
        if self.title.is_empty() { crate::lang::t("Nuevo chat", "New chat").into() } else { self.title.clone() }
    }

    /// It has messages, or a name or group chosen by the user.
    pub fn worth_keeping(&self) -> bool {
        !self.messages.is_empty() || self.renamed || !self.group.is_empty() || !self.draft.trim().is_empty()
    }

    /// Nothing in it worth keeping: "new chat" can reuse it.
    pub fn is_blank(&self) -> bool {
        !self.worth_keeping() && !self.busy()
    }

    pub fn agent_mode(&self) -> AgentMode {
        self.rt.perms.lock().unwrap().mode
    }

    pub fn set_agent_mode(&self, mode: AgentMode) {
        self.rt.perms.lock().unwrap().mode = mode;
    }

    /// Set the title. An empty name goes back to the automatic one.
    pub fn rename(&mut self, name: &str) {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        self.renamed = !name.is_empty();
        self.title = if self.renamed { name.chars().take(MAX_TITLE).collect() } else { self.auto_title() };
    }

    /// Start of the first message.
    fn auto_title(&self) -> String {
        let Some(m) = self.messages.iter().find(|m| matches!(m.role, Role::User | Role::Shell)) else {
            return String::new();
        };
        let text = match &m.command {
            Some(c) => format!("$ {c}"),
            None => m.content.clone(),
        };
        let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
        let mut t: String = first.chars().take(48).collect();
        if first.chars().count() > 48 {
            t.push('…');
        }
        t
    }

    pub fn push(&mut self, m: Message) {
        self.messages.push(m);
        if self.title.is_empty() {
            self.title = self.auto_title();
        }
        self.updated_at = Local::now();
    }

    pub fn last_assistant_text(&self) -> Option<&str> {
        self.messages
            .iter()
            .rev()
            .find(|m| m.role == Role::Assistant && !m.content.trim().is_empty())
            .map(|m| m.content.as_str())
    }

    fn dir() -> PathBuf {
        #[cfg(test)]
        if let Some(dir) = TEST_DIR.with(|d| d.borrow().clone()) {
            return dir;
        }
        data_dir().join("sessions")
    }

    /// Chats are written to disk. In tests only to a test's own folder, never the real one.
    fn writes() -> bool {
        #[cfg(test)]
        return TEST_DIR.with(|d| d.borrow().is_some());
        #[cfg(not(test))]
        true
    }

    pub fn save(&self) {
        // A chat in the background is written by the other synapsis only.
        if !Self::writes() || self.rt.background {
            return;
        }
        if !self.worth_keeping() {
            // E.g. a chat kept only for its draft, once the draft is gone.
            let _ = std::fs::remove_file(Self::file(&self.id));
            return;
        }
        let dir = Self::dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(text) = serde_json::to_string(self) {
            let tmp = dir.join(format!("{}.json.tmp", self.id));
            if std::fs::write(&tmp, text).is_ok() && std::fs::rename(tmp, Self::file(&self.id)).is_ok() {
                self.rt.disk_mtime.set(Self::mtime(&self.id));
            }
        }
    }

    pub fn delete_file(&self) {
        let _ = std::fs::remove_file(Self::dir().join(format!("{}.json", self.id)));
        self.delete_images();
    }

    /// Remove the stored copies of the images pasted in this chat.
    pub fn delete_images(&self) {
        let store = crate::images::dir();
        for p in self.messages.iter().flat_map(|m| &m.images) {
            let p = std::path::Path::new(p);
            if p.starts_with(&store) {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    pub fn file(id: &str) -> PathBuf {
        Self::dir().join(format!("{id}.json"))
    }

    pub fn load(id: &str) -> Option<Session> {
        Self::load_file(&Self::file(id))
    }

    fn load_file(path: &std::path::Path) -> Option<Session> {
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let s: Session = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
        s.rt.disk_mtime.set(mtime);
        Some(s)
    }

    /// When the chat file was last written, by any synapsis.
    pub fn mtime(id: &str) -> Option<std::time::SystemTime> {
        std::fs::metadata(Self::file(id)).and_then(|m| m.modified()).ok()
    }

    /// Another synapsis wrote this chat since it was read here.
    pub fn changed_on_disk(&self) -> bool {
        self.rt.disk_mtime.get().is_some() && Self::mtime(&self.id) != self.rt.disk_mtime.get()
    }

    /// Reads the chat again from disk, keeping what only lives here (its draft and its
    /// state while the app runs). False if it could not be read.
    pub fn reload(&mut self) -> bool {
        let Some(mut new) = Self::load(&self.id) else { return false };
        let mtime = new.rt.disk_mtime.get();
        new.draft = std::mem::take(&mut self.draft);
        new.draft_images = std::mem::take(&mut self.draft_images);
        new.rt = std::mem::take(&mut self.rt);
        new.rt.disk_mtime.set(mtime);
        new.rt.cache.clear();
        *self = new;
        true
    }

    /// Asks the synapsis that runs this chat's agent (another window, or the background
    /// one) to stop it.
    pub fn request_stop(id: &str) {
        if Self::writes() {
            let _ = std::fs::write(Self::dir().join(format!("{id}.stop")), "");
        }
    }

    /// True once if a stop was asked for this chat.
    pub fn take_stop(id: &str) -> bool {
        std::fs::remove_file(Self::dir().join(format!("{id}.stop"))).is_ok()
    }

    /// Marks a chat as run by the synapsis with this process id (a window or the
    /// background one), so other windows don't write it meanwhile.
    pub fn mark_background(id: &str, pid: u32) {
        if Self::writes() {
            let _ = std::fs::write(Self::dir().join(format!("{id}.bg")), pid.to_string());
        }
    }

    pub fn unmark_background(id: &str) {
        if !Self::writes() {
            return;
        }
        let _ = std::fs::remove_file(Self::dir().join(format!("{id}.bg")));
    }

    /// The chat is run by another synapsis that is still alive. A mark left by one
    /// that died is removed.
    pub fn in_background(id: &str) -> bool {
        let Ok(text) = std::fs::read_to_string(Self::dir().join(format!("{id}.bg"))) else { return false };
        let Ok(pid) = text.trim().parse::<u32>() else { return false };
        if pid == std::process::id() {
            return false; // this one
        }
        let alive = is_synapsis(pid);
        if !alive {
            Self::unmark_background(id);
        }
        alive
    }

    pub fn has_background_mark(id: &str) -> bool {
        Self::dir().join(format!("{id}.bg")).exists()
    }

    /// The whole chat as Markdown, for `/export`.
    pub fn to_markdown(&self) -> String {
        use crate::lang::t;
        let mut out = format!("# {}\n\n", self.display_title());
        let mode = match self.mode {
            Mode::Chat => "Chat",
            Mode::Agent => t("Agente", "Agent"),
        };
        out.push_str(&format!(
            "- {}: {} › {}\n- {}: {mode}\n- {}: {}\n",
            t("Modelo", "Model"),
            self.provider,
            self.model,
            t("Modo", "Mode"),
            t("Fecha", "Date"),
            self.created_at.format("%Y-%m-%d %H:%M"),
        ));
        if !self.cwd.is_empty() {
            out.push_str(&format!("- {}: `{}`\n", t("Carpeta", "Folder"), self.cwd));
        }
        for m in &self.messages {
            out.push('\n');
            match m.role {
                Role::User if m.summary => {
                    out.push_str(&format!("## {}\n\n{}\n", t("Resumen del chat", "Chat summary"), m.content.trim()));
                }
                Role::User => {
                    let skill = m.skill.as_ref().map(|s| format!(" (/{s})")).unwrap_or_default();
                    out.push_str(&format!("## {}{skill}\n\n{}\n", t("Tú", "You"), m.content.trim()));
                    for img in &m.images {
                        out.push_str(&format!("\n![{}]({img})\n", t("imagen", "image")));
                    }
                }
                Role::Assistant => {
                    let who = m.model.as_deref().unwrap_or(&self.model);
                    out.push_str(&format!("## {} ({who})\n", t("Asistente", "Assistant")));
                    if !m.reasoning.trim().is_empty() {
                        out.push_str(&format!(
                            "\n<details><summary>{}</summary>\n\n{}\n\n</details>\n",
                            t("Razonamiento", "Reasoning"),
                            m.reasoning.trim()
                        ));
                    }
                    if !m.content.trim().is_empty() {
                        out.push_str(&format!("\n{}\n", m.content.trim()));
                    }
                    for c in &m.tool_calls {
                        let args = serde_json::from_str(&c.arguments).unwrap_or_default();
                        out.push_str(&format!("\n**⚙ {}** {}\n", c.name, crate::tools::summarize(&c.name, &args)));
                    }
                }
                Role::Tool => {
                    let name = m.tool_name.as_deref().unwrap_or("tool");
                    let err = if m.is_error { t(" (error)", " (error)") } else { "" };
                    out.push_str(&format!("**↳ {name}{err}**\n\n{}", fenced(&m.content)));
                }
                Role::Shell => {
                    let code = m.exit_code.map(|c| format!(" (exit {c})")).unwrap_or_default();
                    out.push_str(&format!("## $ {}{code}\n\n{}", m.command.as_deref().unwrap_or_default(), fenced(&m.content)));
                }
                Role::Notice => out.push_str(&format!("> *{}*\n", m.content.trim().replace('\n', "\n> "))),
                Role::System => {}
            }
        }
        out
    }

    pub fn load_all() -> Vec<Session> {
        let mut out: Vec<Session> = std::fs::read_dir(Self::dir())
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| Self::load_file(&e.path()))
            .collect();
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        out
    }
}

/// A code block that holds `text` as is: its fence is longer than any run of backticks inside.
fn fenced(text: &str) -> String {
    let mut run = 0;
    let mut longest = 0;
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}text\n{}\n{fence}\n", text.trim_end())
}

/// That process exists and is synapsis: after a reboot the number may belong to
/// another program, and the chat would stay locked. Only asked when a mark is found.
fn is_synapsis(pid: u32) -> bool {
    let me = std::env::current_exe().ok().and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase())).unwrap_or("syn".into());
    let name = if cfg!(target_os = "linux") {
        std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default()
    } else {
        let mut c = if cfg!(windows) {
            let mut c = std::process::Command::new("tasklist");
            c.args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"]);
            c
        } else {
            let mut c = std::process::Command::new("ps");
            c.args(["-p", &pid.to_string(), "-o", "comm="]);
            c
        };
        c.stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        c.output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default()
    };
    // Linux: "syn"; macOS: "/path/to/syn"; Windows: "\"syn.exe\",\"1234\",…".
    let first = name.split(',').next().unwrap_or_default().trim().trim_matches('"').to_lowercase();
    let base = first.rsplit(['/', '\\']).next().unwrap_or_default();
    !base.is_empty() && base.trim_end_matches(".exe") == me
}

#[cfg(test)]
mod tests {
    #[test]
    fn marks_belong_to_synapsis() {
        // Another program with that number, or none: the chat is not locked.
        assert!(!super::is_synapsis(u32::MAX - 7));
        #[cfg(unix)]
        assert!(!super::is_synapsis(1));
        assert!(!super::Session::in_background("no-existe"));
    }
}
