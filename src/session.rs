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
            rt: Runtime::default(),
        }
    }

    pub fn busy(&self) -> bool {
        self.rt.task.is_some()
    }

    pub fn display_title(&self) -> String {
        if self.title.is_empty() { crate::lang::t("Nuevo chat", "New chat").into() } else { self.title.clone() }
    }

    /// It has messages, or a name or group chosen by the user.
    pub fn worth_keeping(&self) -> bool {
        !self.messages.is_empty() || self.renamed || !self.group.is_empty()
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
        data_dir().join("sessions")
    }

    pub fn save(&self) {
        if !self.worth_keeping() || cfg!(test) {
            return;
        }
        let dir = Self::dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(text) = serde_json::to_string(self) {
            let tmp = dir.join(format!("{}.json.tmp", self.id));
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(tmp, dir.join(format!("{}.json", self.id)));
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

    pub fn load_all() -> Vec<Session> {
        let mut out: Vec<Session> = std::fs::read_dir(Self::dir())
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| std::fs::read_to_string(e.path()).ok())
            .filter_map(|t| serde_json::from_str::<Session>(&t).ok())
            .collect();
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        out
    }
}
