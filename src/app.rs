//! Application state and event handling.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::Result;
use crossterm::event::{
    Event, EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use futures::StreamExt;
use ratatui::DefaultTerminal;
use ratatui::layout::{Position, Rect};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::agent::{self, AgentMode, AppEvent, Approval, RunEvent};
use crate::clipboard;
use crate::lang::t;
use crate::tr;
use crate::images;
use crate::config::{Config, Mode, State};
use crate::connect::{self, Connect};
use crate::input::Input;
use crate::llm::{Client, Message, Role, live};
use crate::session::{MAX_GROUP, MAX_TITLE, PendingApproval, Session, Streaming};
use crate::shell;
use crate::mentions;
use crate::skills::{self, Skill};
use crate::theme::{self, GROUP_COLORS, THEMES};

#[derive(Clone, Debug)]
pub enum Hit {
    NewSession,
    SelectSession(usize),
    DeleteSession(usize),
    RenameSession(usize),
    RenameSubmit,
    RenameField,
    /// Group chosen in the group dialog.
    PickGroup(String),
    RenameGroup(String),
    FoldGroup(String),
    GroupColor(String),
    ResumeEntry(usize),
    PickTheme(usize),
    ToggleSidebar,
    SetMode(Mode),
    OpenPicker,
    PickEntry(usize),
    Approve(Approval),
    /// A question's option, or your own answer (sends it if you wrote one).
    AnswerOption(usize),
    AnswerOwn,
    Input,
    Send,
    Stop,
    Copy(String),
    ToggleExpand(usize),
    ToggleTurn(usize),
    CycleAgentMode,
    Help,
    Divider,
    Scrollbar,
    Messages,
    CloseModal,
    ModalBody,
    ConfirmDelete(bool),
    ConnectPreset(usize),
    ConnectNext,
    ConnectBack,
    ConnectSaveAnyway,
    SudoSubmit,
    SlashItem(usize),
    MentionItem(usize),
    OpenImage(String),
    /// The ✕ of the tasks panel.
    CloseTodo,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlashKind {
    Command,
    /// Needs text after it (`/cd <carpeta>`).
    CommandArg,
    Skill,
}

#[derive(Clone, Debug)]
pub struct SlashItem {
    pub name: String,
    pub args: &'static str,
    pub desc: String,
    pub kind: SlashKind,
}

/// Name, arguments, description in Spanish and in English.
const COMMANDS: &[(&str, &str, &str, &str, SlashKind)] = &[
    ("new", "", "Nuevo chat", "New chat", SlashKind::Command),
    ("resume", "", "Continuar un chat anterior", "Continue an earlier chat", SlashKind::Command),
    ("model", "", "Elegir proveedor y modelo", "Choose provider and model", SlashKind::Command),
    ("connect", "[proveedor]", "Añadir un proveedor o su API key", "Add a provider or its API key", SlashKind::Command),
    ("chat", "", "Cambiar a modo chat", "Switch to chat mode", SlashKind::Command),
    ("agent", "", "Cambiar a modo agente", "Switch to agent mode", SlashKind::Command),
    ("plan", "", "Agente en modo plan: solo lee y propone", "Agent in plan mode: only reads and proposes", SlashKind::Command),
    ("auto", "", "Agente en modo auto: no pide permiso (este chat)", "Agent in auto mode: asks for nothing (this chat)", SlashKind::Command),
    ("rename", "[nombre]", "Cambiar el nombre de este chat", "Rename this chat", SlashKind::Command),
    ("title", "", "Sugerir un nombre según lo que se habla en el chat", "Suggest a name from what the chat is about", SlashKind::Command),
    ("group", "[nombre]", "Poner este chat en un grupo", "Put this chat in a group", SlashKind::Command),
    ("web", "<pregunta>", "Buscar en internet en este mensaje (SearXNG)", "Search the internet for this message (SearXNG)", SlashKind::CommandArg),
    ("retry", "", "Repetir la última respuesta", "Repeat the last answer", SlashKind::Command),
    ("compact", "", "Resumir el chat para que el modelo no olvide", "Summarize the chat so the model doesn't forget", SlashKind::Command),
    ("theme", "", "Cambiar los colores", "Change the colors", SlashKind::Command),
    ("language", "[es|en]", "Cambiar el idioma (español o inglés)", "Change the language (Spanish or English)", SlashKind::Command),
    ("cd", "<carpeta>", "Cambiar la carpeta de trabajo", "Change the working folder", SlashKind::CommandArg),
    ("init", "[notas]", "Darle al agente el contexto del proyecto (lee o crea el AGENTS.md)", "Give the agent the project's context (reads or creates AGENTS.md)", SlashKind::Command),
    ("undo", "", "Deshacer los cambios del agente en su último turno", "Undo the agent's changes in its last turn", SlashKind::Command),
    ("btw", "<pregunta>", "Pregunta de paso: no queda en el chat ni interrumpe al agente", "Side question: it stays out of the chat and doesn't interrupt the agent", SlashKind::CommandArg),
    ("export", "[archivo.md]", "Guardar este chat completo como Markdown", "Save this whole chat as Markdown", SlashKind::Command),
    ("skills", "", "Ver las skills instaladas", "See the installed skills", SlashKind::Command),
    ("clear", "", "Vaciar este chat", "Empty this chat", SlashKind::Command),
    ("help", "", "Atajos y ayuda", "Shortcuts and help", SlashKind::Command),
    ("quit", "", "Salir", "Quit", SlashKind::Command),
];

pub enum ModelList {
    Loading,
    Ready(Vec<String>),
    Failed(String),
}

#[derive(Default)]
pub struct Picker {
    pub filter: String,
    pub sel: usize,
    pub scroll: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EntryKind {
    Header,
    Model,
    Info,
    /// Opens /connect (for `provider`, or the full list when empty).
    Action,
}

pub struct PickerEntry {
    pub kind: EntryKind,
    pub provider: String,
    pub model: String,
    pub label: String,
    pub detail: String,
}

pub enum Modal {
    None,
    Picker(Picker),
    Help,
    ConfirmDelete(usize),
    Connect(Connect),
    Sudo(SudoPrompt),
    Rename(Rename),
    /// Search a previous chat; `sel` is an index in `resume_entries()`.
    Resume(Picker),
    /// `App::theme` is the one being previewed; the saved one is in `State`.
    Theme,
    /// A `/btw` side question and its answer (None while it comes). Not part of the chat.
    Btw(Btw),
}

pub struct Btw {
    pub ask: u64,
    pub question: String,
    pub answer: Option<Result<String, String>>,
    pub scroll: u16,
}

/// What the name dialog changes. Chats go by id.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RenameTarget {
    Title(String),
    ChatGroup(String),
    Group(String),
}

/// Dialog to change the name of a chat or of a group.
pub struct Rename {
    pub target: RenameTarget,
    pub field: Input,
}

impl Rename {
    fn room(&self) -> usize {
        let max = if matches!(self.target, RenameTarget::Title(_)) { MAX_TITLE } else { MAX_GROUP };
        max.saturating_sub(self.field.lines[0].chars().count())
    }
}

/// Row of the sidebar. `Group("")` is the title of the chats without a group.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Row {
    Group(String),
    Chat(usize),
}

impl Row {
    pub fn height(&self) -> u16 {
        if matches!(self, Row::Group(_)) { 1 } else { 2 }
    }
}

/// Password dialog for a `!sudo …` command.
pub struct SudoPrompt {
    pub session: String,
    pub command: String,
    pub field: String,
    pub error: Option<String>,
    pub checking: bool,
}

const SUDO_CACHE: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Drag {
    Divider,
    Scrollbar,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SelArea {
    Messages,
    Input,
}

/// Text selected with the mouse. Points are (line, column) in the content, not
/// on screen, so the selection survives scrolling: message lines for
/// `Messages`, visual rows of the input for `Input`.
#[derive(Clone, Copy, Debug)]
pub struct Selection {
    pub area: SelArea,
    pub anchor: (usize, usize),
    pub head: (usize, usize),
    pub dragging: bool,
    pub moved: bool,
}

impl Selection {
    /// (start, end) in reading order; `end` is inclusive.
    pub fn range(&self) -> ((usize, usize), (usize, usize)) {
        if self.anchor <= self.head { (self.anchor, self.head) } else { (self.head, self.anchor) }
    }
    /// Columns of `line` that are selected, as [c0, c1); None if outside.
    pub fn cols(&self, line: usize) -> Option<(usize, usize)> {
        let (a, b) = self.range();
        if line < a.0 || line > b.0 {
            return None;
        }
        let c0 = if line == a.0 { a.1 } else { 0 };
        let c1 = if line == b.0 { b.1 + 1 } else { usize::MAX };
        Some((c0, c1))
    }
}

pub struct App {
    pub cfg: Config,
    pub state: State,
    pub cwd: PathBuf,
    pub sessions: Vec<Session>,
    pub current: usize,
    pub clients: HashMap<String, Client>,
    pub models: HashMap<String, ModelList>,
    /// Context size of each (provider, model), when its server says it.
    pub contexts: HashMap<(String, String), u64>,
    pub input: Input,
    pub modal: Modal,
    pub hits: Vec<(Rect, Hit)>,
    pub hover: Option<(u16, u16)>,
    pub drag: Option<Drag>,
    pub selection: Option<Selection>,
    /// A click on a message that waits for mouse-up (it may become a selection).
    pending_click: Option<Hit>,
    /// Last click on a chat of the sidebar, to detect a double click.
    last_chat_click: Option<(String, Instant)>,
    /// Images pasted into the input, numbered by position: `[Imagen #1]` is the first.
    pub pending_images: Vec<String>,
    /// Index in `THEMES`.
    pub theme: usize,
    pub sidebar_visible: bool,
    pub sidebar_width: u16,
    /// First visible row of `sidebar_rows()`.
    pub sidebar_scroll: usize,
    /// Scroll to the current chat in the next frame.
    pub sidebar_reveal: bool,
    pub status: Option<(String, Instant, bool)>,
    pub spinner: usize,
    pub quit: bool,
    /// Id of the chat whose draft the input holds now.
    input_owner: String,
    /// The draft changed and is not on disk yet (saved a moment later, not on every key).
    draft_dirty: Option<Instant>,
    /// Last look at the chats run by a background synapsis.
    bg_check: Instant,
    /// Last look for stop requests from other windows.
    stop_check: Instant,
    /// Number of the last `/btw` question; older answers are ignored.
    btw_asks: u64,
    next_run: u64,
    /// sudo password, in memory only, forgotten after 5 minutes without use.
    sudo_cache: Option<(String, Instant)>,
    pub skills: Vec<Skill>,
    pub skills_dir: PathBuf,
    pub slash_sel: usize,
    pub slash_scroll: usize,
    /// Esc hides the `/` menu until the input text changes.
    slash_dismissed: Option<String>,
    pub l_slash: Rect,
    /// Files under `cwd` for the `@` menu, scanned when `@` is typed.
    files_cache: Vec<String>,
    files_cache_dir: PathBuf,
    pub mention_sel: usize,
    pub mention_scroll: usize,
    mention_dismissed: Option<String>,
    pub l_mention: Rect,
    pub tx: UnboundedSender<AppEvent>,
    rx: UnboundedReceiver<AppEvent>,
    // Layout of the last frame, for mouse handling.
    pub l_messages: Rect,
    pub l_input: Rect,
    pub l_input_text: Rect,
    pub l_sidebar: Rect,
    pub l_picker: Rect,
    pub l_rename: Rect,
}

pub struct StartOptions {
    pub mode: Option<Mode>,
    pub model: Option<(String, String)>,
    /// Start in the list of previous chats.
    pub resume: bool,
}

/// Starting model: CLI flag > config default > last used.
pub fn starting_model(cfg: &Config, state: &State, flag: Option<(String, String)>) -> (String, String) {
    let (mut provider, mut model) = (cfg.default_provider.clone(), cfg.default_model.clone());
    if provider.is_empty() {
        provider = state.provider.clone();
        model = state.model.clone();
    }
    if let Some((p, m)) = flag {
        provider = p;
        model = m;
    }
    if cfg.provider(&provider).is_none() {
        provider = cfg.providers.iter().find(|p| p.is_ready()).map(|p| p.name.clone()).unwrap_or_default();
        model.clear();
    }
    (provider, model)
}

impl App {
    pub fn new(cfg: Config, cwd: PathBuf, opts: StartOptions) -> Self {
        let (tx, rx) = unbounded_channel();
        let state = State::load();
        let clients = cfg
            .providers
            .iter()
            .map(|p| (p.name.clone(), Client::new(p.clone())))
            .collect();

        let (provider, model) = starting_model(&cfg, &state, opts.model.clone());
        let mode = opts.mode.unwrap_or(cfg.default_mode);

        let mut sessions = Session::load_all();
        sessions.insert(0, Session::new(&provider, &model, mode));

        let mut app = App {
            theme: theme::index(&state.theme),
            sidebar_visible: !state.sidebar_hidden,
            sidebar_width: state.sidebar_width.unwrap_or(30),
            cfg,
            state,
            cwd,
            sessions,
            current: 0,
            clients,
            models: HashMap::new(),
            contexts: HashMap::new(),
            input: Input::new(),
            modal: Modal::None,
            hits: Vec::new(),
            hover: None,
            drag: None,
            selection: None,
            pending_click: None,
            last_chat_click: None,
            pending_images: Vec::new(),
            sidebar_scroll: 0,
            sidebar_reveal: true,
            status: None,
            spinner: 0,
            quit: false,
            input_owner: String::new(),
            draft_dirty: None,
            bg_check: Instant::now(),
            stop_check: Instant::now(),
            btw_asks: 0,
            next_run: 1,
            sudo_cache: None,
            skills: skills::discover_in(&skills::skills_dir()),
            skills_dir: skills::skills_dir(),
            slash_sel: 0,
            slash_scroll: 0,
            slash_dismissed: None,
            l_slash: Rect::default(),
            files_cache: Vec::new(),
            files_cache_dir: PathBuf::new(),
            mention_sel: 0,
            mention_scroll: 0,
            mention_dismissed: None,
            l_mention: Rect::default(),
            tx,
            rx,
            l_messages: Rect::default(),
            l_input: Rect::default(),
            l_input_text: Rect::default(),
            l_sidebar: Rect::default(),
            l_picker: Rect::default(),
            l_rename: Rect::default(),
        };
        for s in &app.sessions {
            if let Some(m) = s.messages.iter().rev().find(|m| m.role == Role::User && !m.summary) {
                app.input.push_history(m.content.clone());
            }
        }
        app.sessions[0].cwd = app.cwd.to_string_lossy().into();
        app.input_owner = app.sessions[0].id.clone();
        for s in &mut app.sessions {
            s.rt.background = Session::has_background_mark(&s.id) && Session::in_background(&s.id);
        }
        app.sync_group_colors();
        app.fetch_models();
        if opts.resume {
            app.open_resume();
        }
        app
    }

    pub fn cur(&self) -> &Session {
        &self.sessions[self.current]
    }

    pub fn cur_mut(&mut self) -> &mut Session {
        &mut self.sessions[self.current]
    }

    pub fn any_busy(&self) -> bool {
        self.sessions.iter().any(|s| s.busy())
    }

    /// Something changes on its own and needs the timer: an answer, a selection being
    /// dragged, a status message to hide, or a draft to save. Otherwise the app sleeps
    /// until a key, the mouse or the network wakes it.
    pub fn needs_tick(&self) -> bool {
        self.animating() || self.selection.is_some_and(|s| s.dragging) || self.status.is_some() || self.draft_dirty.is_some()
    }

    /// A spinner is on screen: something is being waited for.
    pub fn animating(&self) -> bool {
        let checking = match &self.modal {
            Modal::Connect(c) => c.step == connect::Step::Testing,
            Modal::Sudo(p) => p.checking,
            Modal::Btw(b) => b.answer.is_none(),
            _ => false,
        };
        self.any_busy() || checking
    }

    /// Each chat has its own input: when the current chat changed, the input goes back to
    /// its owner and the new chat's draft comes in. Otherwise the draft is kept up to date.
    fn sync_draft(&mut self) {
        let text = self.input.text();
        let text = if text.trim().is_empty() { String::new() } else { text };
        let id = self.cur().id.clone();
        if id != self.input_owner {
            let owner = std::mem::replace(&mut self.input_owner, id);
            if let Some(o) = self.sessions.iter_mut().find(|s| s.id == owner)
                && (o.draft != text || o.draft_images != self.pending_images)
            {
                o.draft = text;
                o.draft_images = std::mem::take(&mut self.pending_images);
                o.save();
            }
            let s = self.cur();
            let (draft, imgs) = (s.draft.clone(), s.draft_images.clone());
            self.input.clear();
            if !draft.is_empty() {
                self.input.set_text(&draft);
            }
            self.pending_images = imgs;
            self.slash_dismissed = None;
            self.mention_dismissed = None;
        } else {
            let imgs = self.pending_images.clone();
            let s = self.cur_mut();
            if s.draft != text || s.draft_images != imgs {
                s.draft = text;
                s.draft_images = imgs;
                self.draft_dirty.get_or_insert_with(Instant::now);
            }
        }
    }

    /// Writes the current chat's draft a second after the last change.
    fn save_draft_later(&mut self) {
        if self.draft_dirty.is_some_and(|t| t.elapsed() >= Duration::from_secs(1)) {
            self.draft_dirty = None;
            self.cur().save();
        }
    }

    /// Esc pressed in another window on a chat whose agent runs here: stop it.
    fn check_stop_requests(&mut self) {
        if self.stop_check.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.stop_check = Instant::now();
        for i in 0..self.sessions.len() {
            if self.sessions[i].rt.task.is_some() && Session::take_stop(&self.sessions[i].id) {
                self.stop(i);
            }
        }
    }

    /// Chats run by another synapsis: show what it saved, and notice when it ends.
    fn check_background(&mut self) -> bool {
        if self.bg_check.elapsed() < Duration::from_secs(2) || !self.sessions.iter().any(|s| s.rt.background) {
            return false;
        }
        self.bg_check = Instant::now();
        let mut changed = false;
        for i in 0..self.sessions.len() {
            let s = &self.sessions[i];
            if !s.rt.background {
                continue;
            }
            let id = s.id.clone();
            let mtime = std::fs::metadata(Session::file(&id)).and_then(|m| m.modified()).ok();
            let alive = Session::in_background(&id);
            if (mtime != s.rt.bg_mtime || !alive)
                && let Some(new) = Session::load(&id)
            {
                let s = &mut self.sessions[i];
                (s.messages, s.usage, s.context, s.updated_at) = (new.messages, new.usage, new.context, new.updated_at);
                if !s.renamed {
                    s.title = new.title;
                }
                s.rt.cache.clear();
                s.rt.bg_mtime = mtime;
                changed = true;
            }
            if !alive {
                let s = &mut self.sessions[i];
                s.rt.background = false;
                s.rt.unread = i != self.current;
                let t = s.display_title();
                self.set_status(tr!("«{t}» terminó", "“{t}” finished"), false);
                changed = true;
            }
        }
        changed
    }

    /// On quit. Returns (agents left in the background, agents stopped).
    fn shutdown(&mut self) -> (usize, usize) {
        // What the agents already sent is kept before handing them off.
        while let Ok(ev) = self.rx.try_recv() {
            self.on_app_event(ev);
        }
        self.sync_draft();
        let counts = self.hand_off();
        // Only the chats still working here are written: saving every chat would put this
        // window's copies over what other windows wrote meanwhile.
        for i in 0..self.sessions.len() {
            if self.sessions[i].rt.task.is_some() {
                self.stop(i);
            }
        }
        counts
    }

    /// On quit: agents in Auto mode go on in a background synapsis; the rest stop.
    /// Returns (agents handed off, agents stopped).
    fn hand_off(&mut self) -> (usize, usize) {
        let mut ids = Vec::new();
        let mut stopped = 0;
        for s in &mut self.sessions {
            if s.rt.task.is_none() {
                continue;
            }
            if !s.can_hand_off() || !crate::background::prepare(s) {
                stopped += 1;
                continue;
            }
            if let Some(t) = s.rt.task.take() {
                t.abort();
            }
            s.save();
            ids.push(s.id.clone());
        }
        if ids.is_empty() {
            return (0, stopped);
        }
        match crate::background::spawn(&ids) {
            Ok(pid) => {
                for s in self.sessions.iter_mut().filter(|s| ids.contains(&s.id)) {
                    Session::mark_background(&s.id, pid);
                    s.rt.background = true;
                }
                (ids.len(), stopped)
            }
            Err(_) => (0, stopped + ids.len()),
        }
    }

    pub fn set_status(&mut self, msg: impl Into<String>, error: bool) {
        self.status = Some((msg.into(), Instant::now(), error));
    }

    pub fn status_text(&self) -> Option<(&str, bool)> {
        self.status
            .as_ref()
            .filter(|(_, t, e)| t.elapsed() < Duration::from_secs(if *e { 8 } else { 4 }))
            .map(|(m, _, e)| (m.as_str(), *e))
    }

    // ── models ──────────────────────────────────────────────────────────────

    pub fn fetch_models(&mut self) {
        for p in &self.cfg.providers {
            if !p.fetch_models || !p.is_ready() {
                continue;
            }
            let Some(client) = self.clients.get(&p.name).cloned() else { continue };
            self.models.insert(p.name.clone(), ModelList::Loading);
            let tx = self.tx.clone();
            let name = p.name.clone();
            tokio::spawn(async move {
                let result = tokio::time::timeout(Duration::from_secs(20), client.list_models())
                    .await
                    .map_err(|_| t("tiempo de espera agotado", "timed out").to_string())
                    .and_then(|r| r.map_err(|e| format!("{e:#}")));
                let _ = tx.send(AppEvent::Models { provider: name, result });
            });
        }
    }

    /// Keeps the context size of the models that have one; returns their names.
    pub fn remember_contexts(&mut self, provider: &str, list: Vec<crate::llm::Model>) -> Vec<String> {
        list.into_iter()
            .map(|(name, context)| {
                if let Some(n) = context.filter(|&n| n > 0) {
                    self.contexts.insert((provider.to_string(), name.clone()), n);
                }
                name
            })
            .collect()
    }

    /// How many tokens fit in the model's context: `context` in its provider's
    /// config, the `num_ctx` sent to Ollama, or what the server said.
    pub fn context_window(&self, provider: &str, model: &str) -> Option<u64> {
        let p = self.cfg.provider(provider)?;
        p.context
            .or(p.num_ctx.filter(|_| p.kind == crate::config::ProviderKind::Ollama).map(u64::from))
            .or_else(|| self.contexts.get(&(provider.to_string(), model.to_string())).copied())
    }

    pub fn models_for(&self, provider: &str) -> Vec<String> {
        let mut out: Vec<String> =
            self.cfg.provider(provider).map(|p| p.models.clone()).unwrap_or_default();
        if let Some(ModelList::Ready(list)) = self.models.get(provider) {
            for m in list {
                if !out.contains(m) {
                    out.push(m.clone());
                }
            }
        }
        out
    }

    pub fn picker_entries(&self) -> Vec<PickerEntry> {
        let filter = match &self.modal {
            Modal::Picker(p) => p.filter.to_lowercase(),
            _ => String::new(),
        };
        let mut out = Vec::new();
        let entry = |kind, provider: &str, model: &str, label: String, detail: String| PickerEntry {
            kind,
            provider: provider.into(),
            model: model.into(),
            label,
            detail,
        };
        if filter.is_empty() {
            out.push(entry(
                EntryKind::Action,
                "",
                "",
                t("＋ Conectar un proveedor…  (/connect)", "＋ Connect a provider…  (/connect)").into(),
                String::new(),
            ));
        }
        for p in &self.cfg.providers {
            let models: Vec<String> = self
                .models_for(&p.name)
                .into_iter()
                .filter(|m| {
                    filter.is_empty() || format!("{}/{}", p.name, m).to_lowercase().contains(&filter)
                })
                .collect();
            if !filter.is_empty() && models.is_empty() && !p.name.to_lowercase().contains(&filter) {
                continue;
            }
            let kind = format!("{:?}", p.kind).to_lowercase();
            out.push(entry(EntryKind::Header, &p.name, "", p.name.clone(), kind));
            if !p.is_ready() {
                out.push(entry(
                    EntryKind::Action,
                    &p.name,
                    "",
                    t("⚠ falta la API key — Enter o clic para conectar", "⚠ API key missing — Enter or click to connect").into(),
                    String::new(),
                ));
                continue;
            }
            for m in &models {
                out.push(entry(EntryKind::Model, &p.name, m, m.clone(), String::new()));
            }
            match self.models.get(&p.name) {
                Some(ModelList::Loading) => {
                    out.push(entry(EntryKind::Info, &p.name, "", t("cargando modelos…", "loading models…").into(), String::new()))
                }
                Some(ModelList::Failed(e)) => {
                    let e: String = e.chars().take(120).collect();
                    out.push(entry(EntryKind::Info, &p.name, "", tr!("error: {e}", "error: {e}"), String::new()))
                }
                _ if models.is_empty() && filter.is_empty() => out.push(entry(
                    EntryKind::Info,
                    &p.name,
                    "",
                    t("sin modelos (escribe proveedor/modelo para usar uno)", "no models (type provider/model to use one)").into(),
                    String::new(),
                )),
                _ => {}
            }
        }
        // "provider/model" typed by hand.
        if let Some((prov, model)) = filter.split_once('/')
            && !model.is_empty()
            && let Some(p) = self.cfg.providers.iter().find(|p| p.name.to_lowercase() == prov)
        {
            let typed = match &self.modal {
                Modal::Picker(pk) => pk.filter.split_once('/').map(|x| x.1.to_string()).unwrap_or_default(),
                _ => model.to_string(),
            };
            if !self.models_for(&p.name).contains(&typed) {
                out.push(entry(EntryKind::Header, &p.name, "", t("personalizado", "custom").into(), String::new()));
                out.push(entry(
                    EntryKind::Model,
                    &p.name,
                    &typed,
                    tr!("usar «{typed}» con {}", "use “{typed}” with {}", p.name),
                    String::new(),
                ));
            }
        }
        out
    }

    fn open_picker(&mut self) {
        let mut picker = Picker::default();
        self.modal = Modal::Picker(Picker::default());
        let entries = self.picker_entries();
        let (prov, model) = (self.cur().provider.clone(), self.cur().model.clone());
        picker.sel = entries
            .iter()
            .position(|e| e.kind == EntryKind::Model && e.provider == prov && e.model == model)
            .or_else(|| entries.iter().position(|e| e.kind == EntryKind::Model))
            .unwrap_or(0);
        self.modal = Modal::Picker(picker);
    }

    fn picker_move(&mut self, delta: i32) {
        let entries = self.picker_entries();
        let Modal::Picker(p) = &mut self.modal else { return };
        let models: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e.kind, EntryKind::Model | EntryKind::Action))
            .map(|(i, _)| i)
            .collect();
        if models.is_empty() {
            return;
        }
        let pos = models.iter().position(|&i| i == p.sel).unwrap_or(0) as i32;
        let new = (pos + delta).clamp(0, models.len() as i32 - 1) as usize;
        p.sel = models[new];
    }

    pub fn picker_select_first(&mut self) {
        self.picker_reset_sel();
    }

    fn picker_reset_sel(&mut self) {
        let entries = self.picker_entries();
        if let Modal::Picker(p) = &mut self.modal {
            p.sel = entries.iter().position(|e| e.kind == EntryKind::Model).unwrap_or(0);
            p.scroll = 0;
        }
    }

    fn pick(&mut self, idx: usize) {
        let entries = self.picker_entries();
        if let Some(e) = entries.get(idx).filter(|e| e.kind == EntryKind::Action) {
            let target = e.provider.clone();
            self.open_connect(Some(&target));
            return;
        }
        let Some(e) = entries.get(idx).filter(|e| e.kind == EntryKind::Model) else { return };
        let (provider, model) = (e.provider.clone(), e.model.clone());
        self.modal = Modal::None;
        let s = self.cur_mut();
        s.provider = provider.clone();
        s.model = model.clone();
        s.save();
        self.state.provider = provider.clone();
        self.state.model = model.clone();
        self.state.save();
        self.set_status(tr!("Modelo: {provider} › {model}", "Model: {provider} › {model}"), false);
    }

    // ── sessions ────────────────────────────────────────────────────────────

    pub fn new_session(&mut self) {
        self.sidebar_reveal = true;
        if self.cur().is_blank() {
            return;
        }
        let (p, m, mode) = (self.cur().provider.clone(), self.cur().model.clone(), self.cur().mode);
        if let Some(i) = self.sessions.iter().position(|s| s.is_blank()) {
            let s = self.sessions.remove(i);
            self.sessions.insert(0, s);
            self.sessions[0].provider = p;
            self.sessions[0].model = m;
            self.sessions[0].mode = mode;
        } else {
            self.sessions.insert(0, Session::new(&p, &m, mode));
        }
        self.current = 0;
        self.sessions[0].cwd = self.cwd.to_string_lossy().into();
    }

    /// Work in the folder of the current chat.
    fn enter_chat_dir(&mut self) {
        let dir = PathBuf::from(&self.cur().cwd);
        if dir.as_os_str().is_empty() || dir == self.cwd {
            return;
        }
        if dir.is_dir() {
            let _ = std::env::set_current_dir(&dir);
            self.cwd = dir;
            self.set_status(tr!("Carpeta de este chat: {}", "This chat's folder: {}", self.cwd.display()), false);
        } else {
            let msg = tr!("Ya no existe la carpeta de este chat ({}). Se usa {}", "This chat's folder no longer exists ({}). Using {}", dir.display(), self.cwd.display());
            self.set_status(msg, true);
        }
    }

    fn open_image(&mut self, path: &str) {
        const OPEN: &str = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(windows) {
            "explorer"
        } else {
            "xdg-open"
        };
        if !std::path::Path::new(path).exists() {
            self.set_status(t("La imagen ya no existe", "The image no longer exists"), true);
            return;
        }
        let ok = std::process::Command::new(OPEN)
            .arg(path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .is_ok();
        if !ok {
            self.set_status(tr!("No se pudo abrir ({OPEN}): {path}", "Could not open ({OPEN}): {path}"), true);
        }
    }

    pub fn select(&mut self, idx: usize) {
        self.selection = None;
        if idx < self.sessions.len() {
            self.current = idx;
            self.refresh_chat(idx);
            let s = self.cur_mut();
            s.rt.unread = false;
            s.rt.follow = true;
            self.sidebar_reveal = true;
            self.enter_chat_dir();
        }
    }

    /// Chat above or below the current one, as the sidebar shows them.
    fn select_step(&mut self, delta: i32) {
        // The current chat counts even if its group is folded, to move from there.
        let chats: Vec<usize> = self
            .rows(false)
            .into_iter()
            .filter_map(|r| if let Row::Chat(i) = r { Some(i) } else { None })
            .filter(|&i| i == self.current || !self.state.folded.contains(&self.sessions[i].group))
            .collect();
        let pos = chats.iter().position(|&i| i == self.current).unwrap_or(0) as i32;
        self.select(chats[(pos + delta).clamp(0, chats.len() as i32 - 1) as usize]);
    }

    // ── groups ──────────────────────────────────────────────────────────────

    /// Names of the groups in use, in alphabetical order.
    pub fn groups(&self) -> Vec<String> {
        let mut out: Vec<String> = self.sessions.iter().map(|s| s.group.clone()).filter(|g| !g.is_empty()).collect();
        out.sort_by_key(|g| (g.to_lowercase(), g.clone()));
        out.dedup();
        out
    }

    pub fn sidebar_rows(&self) -> Vec<Row> {
        self.rows(true)
    }

    /// Groups with their chats, then the chats without a group. `fold`: skip
    /// the chats of folded groups.
    fn rows(&self, fold: bool) -> Vec<Row> {
        let groups = self.groups();
        let mut rows = Vec::new();
        for g in groups.iter().cloned().chain([String::new()]) {
            let chats: Vec<Row> = (0..self.sessions.len()).filter(|&i| self.sessions[i].group == g).map(Row::Chat).collect();
            if !groups.is_empty() && !chats.is_empty() {
                rows.push(Row::Group(g.clone()));
            }
            if !(fold && self.state.folded.contains(&g)) {
                rows.extend(chats);
            }
        }
        rows
    }

    pub fn group_color(&self, group: &str) -> ratatui::style::Color {
        GROUP_COLORS[self.state.group_colors.get(group).copied().unwrap_or(0) % GROUP_COLORS.len()]
    }

    /// Give a color to new groups and forget the ones that no chat uses.
    fn sync_group_colors(&mut self) {
        let groups = self.groups();
        self.state.folded.retain(|g| groups.contains(g));
        let before = self.state.group_colors.clone();
        let colors = &mut self.state.group_colors;
        colors.retain(|g, _| groups.contains(g));
        for g in groups {
            let free = (0..GROUP_COLORS.len()).find(|c| !colors.values().any(|v| v == c));
            let next = free.unwrap_or(colors.len() % GROUP_COLORS.len());
            colors.entry(g).or_insert(next);
        }
        if *colors != before {
            self.state.save();
        }
    }

    fn fold_group(&mut self, group: &str) {
        if !self.state.folded.remove(group) {
            self.state.folded.insert(group.into());
        }
        self.state.save();
    }

    fn cycle_group_color(&mut self, group: &str) {
        if let Some(c) = self.state.group_colors.get_mut(group) {
            *c = (*c + 1) % GROUP_COLORS.len();
            self.state.save();
        }
    }

    /// Tidy a typed name; "trabajo" becomes "Trabajo" if that group exists (and is not `except`).
    fn group_name(&self, name: &str, except: &str) -> String {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let name: String = name.chars().take(MAX_GROUP).collect::<String>().trim_end().into();
        let known = self.groups().into_iter().find(|g| g != except && g.to_lowercase() == name.to_lowercase());
        known.unwrap_or(name)
    }

    /// Move a chat to a group (empty: to none).
    fn set_group(&mut self, id: &str, name: &str) {
        let name = self.group_name(name, "");
        let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) else { return };
        s.group = name.clone();
        if !s.worth_keeping() {
            s.delete_file();
        }
        s.save();
        self.sync_group_colors();
        self.sidebar_reveal = true;
        let msg = if name.is_empty() { t("Chat sin grupo", "Chat without a group").into() } else { tr!("Chat en el grupo «{name}»", "Chat in the group “{name}”") };
        self.set_status(msg, false);
    }

    /// Rename a group, joining it to another if the name is taken. An empty
    /// name undoes the group; its chats stay.
    fn rename_group(&mut self, old: &str, name: &str) {
        let name = self.group_name(name, old);
        if name == old {
            return;
        }
        if let Some(c) = self.state.group_colors.remove(old) {
            self.state.group_colors.entry(name.clone()).or_insert(c);
        }
        if self.state.folded.remove(old) && !self.groups().contains(&name) {
            self.state.folded.insert(name.clone());
        }
        for s in self.sessions.iter_mut().filter(|s| s.group == old) {
            s.group = name.clone();
            if !s.worth_keeping() {
                s.delete_file();
            }
            s.save();
        }
        self.sync_group_colors();
        self.state.save();
        self.sidebar_reveal = true;
        let msg = if name.is_empty() {
            tr!("Grupo «{old}» deshecho; sus chats siguen aquí", "Group “{old}” undone; its chats are still here")
        } else {
            tr!("Grupo «{old}» → «{name}»", "Group “{old}” → “{name}”")
        };
        self.set_status(msg, false);
    }

    // ── resume ──────────────────────────────────────────────────────────────

    /// Previous chats that match the filter, the most recent first.
    pub fn resume_entries(&self) -> Vec<usize> {
        let filter = match &self.modal {
            Modal::Resume(p) => p.filter.to_lowercase(),
            _ => String::new(),
        };
        let mut out: Vec<usize> = (0..self.sessions.len())
            .filter(|&i| {
                let s = &self.sessions[i];
                i != self.current
                    && !s.is_blank()
                    && format!("{} {}", s.group, s.display_title()).to_lowercase().contains(&filter)
            })
            .collect();
        out.sort_by_key(|&i| std::cmp::Reverse(self.sessions[i].updated_at));
        out
    }

    fn open_resume(&mut self) {
        if self.resume_entries().is_empty() {
            self.set_status(t("No hay otros chats que continuar", "There are no other chats to continue"), false);
        } else {
            self.modal = Modal::Resume(Picker::default());
        }
    }

    fn resume_move(&mut self, delta: i32) {
        let last = self.resume_entries().len().saturating_sub(1) as i32;
        if let Modal::Resume(p) = &mut self.modal {
            p.sel = (p.sel as i32 + delta).clamp(0, last) as usize;
        }
    }

    fn resume_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let entries = self.resume_entries();
        let Modal::Resume(p) = &mut self.modal else { return };
        match k.code {
            KeyCode::Esc => self.modal = Modal::None,
            KeyCode::Enter => {
                if let Some(&i) = entries.get(p.sel) {
                    self.modal = Modal::None;
                    self.select(i);
                }
            }
            KeyCode::Up => self.resume_move(-1),
            // Ctrl+R again goes down the list, like in a shell.
            KeyCode::Down => self.resume_move(1),
            KeyCode::Char('r') if ctrl => self.resume_move(1),
            KeyCode::PageUp => self.resume_move(-10),
            KeyCode::PageDown => self.resume_move(10),
            KeyCode::Char('u') if ctrl => *p = Picker::default(),
            KeyCode::Backspace => {
                p.filter.pop();
                p.sel = 0;
            }
            KeyCode::Char(c) if !ctrl => {
                p.filter.push(c);
                p.sel = 0;
            }
            _ => {}
        }
    }

    fn delete_session(&mut self, idx: usize) {
        if idx >= self.sessions.len() {
            return;
        }
        if self.sessions[idx].rt.background {
            return self.set_status(t("Ese chat está trabajando en otra ventana o en segundo plano: bórralo cuando termine", "That chat is working in another window or in the background: delete it when it finishes"), true);
        }
        let mut s = self.sessions.remove(idx);
        if let Some(t) = s.rt.task.take() {
            t.abort();
        }
        s.delete_file();
        if self.sessions.is_empty() {
            self.sessions.push(Session::new(&s.provider, &s.model, s.mode));
        }
        if self.current > idx || self.current >= self.sessions.len() {
            self.current = self.current.saturating_sub(1);
        }
        self.sync_group_colors();
        self.set_status(tr!("Chat «{}» borrado", "Chat “{}” deleted", s.display_title()), false);
        self.enter_chat_dir();
    }

    fn open_rename(&mut self, idx: usize) {
        let Some(s) = self.sessions.get(idx) else { return };
        self.open_name_dialog(RenameTarget::Title(s.id.clone()), &s.title.clone());
    }

    /// `/title`: the model proposes a name, shown in the rename dialog to accept or change.
    fn suggest_title(&mut self) {
        if !live(&self.cur().messages).iter().any(|m| m.role == Role::Assistant) {
            self.set_status(t("Todavía no hay de qué ponerle nombre", "There is nothing to name yet"), false);
        } else if self.model_ready() {
            self.request_title(self.current, true);
            self.set_status(t("Pensando un nombre…", "Thinking of a name…"), false);
        }
    }

    fn request_title(&mut self, idx: usize, suggest: bool) {
        let s = &self.sessions[idx];
        let Some(client) = self.clients.get(&s.provider).cloned() else { return };
        let (session, model, messages, tx) = (s.id.clone(), s.model.clone(), s.messages.clone(), self.tx.clone());
        tokio::spawn(async move {
            let result = agent::title(client, model, messages).await.map_err(|e| format!("{e:#}"));
            let _ = tx.send(AppEvent::Title { session, suggest, result });
        });
    }

    fn title_result(&mut self, session: &str, suggest: bool, result: Result<(String, crate::llm::Usage), String>) {
        let Some(idx) = self.sessions.iter().position(|s| s.id == session) else { return };
        let (title, usage) = match result {
            Ok(r) => r,
            Err(e) if suggest => return self.set_status(tr!("No se pudo sugerir un nombre: {e}", "Could not suggest a name: {e}"), true),
            Err(_) => return,
        };
        let s = &mut self.sessions[idx];
        s.usage.input += usage.input;
        s.usage.output += usage.output;
        if !suggest {
            // The first answer's name, unless the user chose one meanwhile.
            if !s.renamed {
                s.title = title;
            }
            s.save();
        } else if idx == self.current && matches!(self.modal, Modal::None) {
            s.save();
            self.open_name_dialog(RenameTarget::Title(session.to_string()), &title);
            self.set_status(t("Nombre sugerido: Enter para usarlo, Esc para dejarlo como estaba", "Suggested name: Enter to use it, Esc to keep the old one"), false);
        } else {
            s.save();
            let t = s.display_title();
            self.set_status(tr!("Nombre sugerido para «{t}»: «{title}» (usa /rename)", "Suggested name for “{t}”: “{title}” (use /rename)"), false);
        }
    }

    fn open_name_dialog(&mut self, target: RenameTarget, text: &str) {
        let mut field = Input::new();
        field.set_text(text);
        self.modal = Modal::Rename(Rename { target, field });
    }

    fn open_group(&mut self) {
        let (id, group) = (self.cur().id.clone(), self.cur().group.clone());
        self.open_name_dialog(RenameTarget::ChatGroup(id), &group);
    }

    fn rename(&mut self, id: &str, name: &str) {
        let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) else { return };
        s.rename(name);
        if !s.worth_keeping() {
            s.delete_file();
        }
        s.save();
        let msg = if s.renamed {
            tr!("Chat renombrado: «{}»", "Chat renamed: “{}”", s.title)
        } else {
            tr!("Nombre automático: «{}»", "Automatic name: “{}”", s.display_title())
        };
        self.set_status(msg, false);
    }

    fn rename_submit(&mut self) {
        if let Modal::Rename(r) = std::mem::replace(&mut self.modal, Modal::None) {
            let text = r.field.text();
            match r.target {
                RenameTarget::Title(id) => self.rename(&id, &text),
                RenameTarget::ChatGroup(id) => self.set_group(&id, &text),
                RenameTarget::Group(old) => self.rename_group(&old, &text),
            }
        }
    }

    fn rename_key(&mut self, k: KeyEvent) {
        let word = k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let groups = self.groups();
        let Modal::Rename(r) = &mut self.modal else { return };
        let room = r.room();
        let f = &mut r.field;
        match k.code {
            KeyCode::Esc => self.modal = Modal::None,
            KeyCode::Enter => self.rename_submit(),
            KeyCode::Char('u') if ctrl => f.clear(),
            KeyCode::Char('a') if ctrl => f.home(),
            KeyCode::Char('e') if ctrl => f.end(),
            KeyCode::Char('w' | 'h') if ctrl => f.delete_word_back(),
            KeyCode::Backspace if word => f.delete_word_back(),
            KeyCode::Backspace => f.backspace(),
            KeyCode::Delete => f.delete(),
            KeyCode::Left if word => f.word_left(),
            KeyCode::Right if word => f.word_right(),
            KeyCode::Left => f.left(),
            KeyCode::Right => f.right(),
            KeyCode::Home => f.home(),
            KeyCode::End => f.end(),
            KeyCode::Tab if matches!(r.target, RenameTarget::ChatGroup(_)) && !groups.is_empty() => {
                let next = groups.iter().position(|g| *g == f.text()).map_or(0, |i| (i + 1) % groups.len());
                f.set_text(&groups[next]);
            }
            KeyCode::Char(c) if !ctrl && room > 0 => f.insert_char(c),
            _ => {}
        }
    }

    fn set_mode(&mut self, mode: Mode) {
        let s = self.cur_mut();
        s.mode = mode;
        s.save();
        let msg = match mode {
            Mode::Chat => t("Modo chat: el modelo solo conversa", "Chat mode: the model only talks").to_string(),
            Mode::Agent => {
                let m = self.cur().agent_mode();
                tr!("Modo agente · {}: {}", "Agent mode · {}: {}", m.label(), m.describe())
            }
        };
        self.set_status(msg, false);
    }

    fn set_agent_mode(&mut self, mode: AgentMode) {
        self.cur().set_agent_mode(mode);
        self.set_status(tr!("Agente · {}: {}", "Agent · {}: {}", mode.label(), mode.describe()), mode == AgentMode::Auto);
    }

    /// `Tab`. While the agent works `Auto` is skipped: passing through it on the
    /// way to another mode could let a command run unasked.
    fn cycle_agent_mode(&mut self) {
        if self.cur().mode != Mode::Agent {
            self.set_status(t("Tab cambia el modo del agente · Shift+Tab pasa de Chat a Agente", "Tab changes the agent's mode · Shift+Tab goes from Chat to Agent"), false);
            return;
        }
        let mut next = self.cur().agent_mode().next();
        if next == AgentMode::Auto && self.cur().busy() {
            next = next.next();
        }
        self.set_agent_mode(next);
    }

    fn toggle_auto(&mut self) {
        if self.cur().mode != Mode::Agent {
            self.set_status(t("Ctrl+O es del modo agente · Shift+Tab pasa de Chat a Agente", "Ctrl+O is for agent mode · Shift+Tab goes from Chat to Agent"), false);
            return;
        }
        let auto = self.cur().agent_mode() == AgentMode::Auto;
        self.set_agent_mode(if auto { AgentMode::Ask } else { AgentMode::Auto });
    }

    // ── running ─────────────────────────────────────────────────────────────

    fn send(&mut self) {
        let text = self.input.text();
        let text = text.trim_end().to_string();
        if text.trim().is_empty() {
            return;
        }
        if text.starts_with('/') && self.slash_command(&text) {
            self.input.clear();
            return;
        }
        // `/web pregunta`: web tools for this message only.
        let mut web = false;
        let mut content = text.clone();
        if let Some(rest) = text.strip_prefix("/web") {
            if rest.trim().is_empty() {
                self.input.set_text("/web ");
                self.set_status(t("Escribe lo que quieres buscar después de /web", "Write what you want to search for after /web"), false);
                return;
            }
            if rest.starts_with(char::is_whitespace) {
                web = true;
                content = rest.trim().to_string();
            }
        }
        // `/skill petición`: the skill's instructions go with this message only.
        let mut skill: Option<(String, String)> = None;
        // `/init [notas]`: a built-in skill that writes the project's AGENTS.md.
        let init = text == "/init" || text.starts_with("/init ");
        if init {
            let notes = text["/init".len()..].trim();
            // With project instructions it only reads; without them it writes AGENTS.md.
            let has = ["AGENTS.md", "CLAUDE.md"].iter().any(|f| self.cwd.join(f).is_file());
            let (body, ask) = if has {
                (crate::agent::INIT_READ, t("Lee el contexto de este proyecto", "Read this project's context"))
            } else {
                (crate::agent::INIT, t("Crea el AGENTS.md de este proyecto", "Create this project's AGENTS.md"))
            };
            skill = Some(("init".into(), body.into()));
            content = if notes.is_empty() { ask.into() } else { notes.to_string() };
        } else if !web && let Some(rest) = text.strip_prefix('/') {
            let (name, msg) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            if !self.skills.iter().any(|s| s.name == name) {
                self.skills = skills::discover_in(&self.skills_dir);
            }
            if let Some(sk) = self.skills.iter().find(|s| s.name == name).cloned() {
                if msg.trim().is_empty() {
                    self.input.set_text(&format!("/{name} "));
                    self.set_status(tr!("Escribe tu petición después de /{name}", "Write your request after /{name}"), false);
                    return;
                }
                match sk.load() {
                    Ok(body) => skill = Some((sk.name.clone(), body)),
                    Err(e) => {
                        self.set_status(tr!("No se pudo leer la skill {name}: {e}", "Could not read the skill {name}: {e}"), true);
                        return;
                    }
                }
                content = msg.trim().to_string();
            }
        }
        if self.cur().busy() {
            return self.queue_message(text, content, web, skill);
        }
        if let Some(cmd) = text.strip_prefix('!') {
            let cmd = cmd.trim().to_string();
            if cmd.is_empty() {
                return;
            }
            self.input.push_history(text.clone());
            self.input.clear();
            if !self.is_cd(&cmd) {
                self.bring_to_front();
            }
            self.run_shell(cmd);
            return;
        }
        if !self.model_ready() {
            return;
        }
        // Only the agent has tools to read the project and write the file.
        if init && self.cur().mode != Mode::Agent {
            self.set_mode(Mode::Agent);
        }
        self.input.push_history(text.clone());
        self.input.clear();
        let tags = mentions::find(&content, &self.cwd);
        // Pasted images whose `[Imagen #N]` is still in the text.
        let mut imgs: Vec<String> = std::mem::take(&mut self.pending_images)
            .into_iter()
            .enumerate()
            .filter(|(i, _)| content.contains(&images::placeholder(i + 1)))
            .map(|(_, p)| p)
            .collect();
        let mut warnings = Vec::new();
        // `@foto.png` attaches the image instead of its bytes as text.
        let (img_tags, file_tags): (Vec<String>, Vec<String>) = tags
            .iter()
            .cloned()
            .partition(|t| images::is_image_path(&mentions::resolve(&self.cwd, t)));
        for t in &img_tags {
            match images::store_file(&mentions::resolve(&self.cwd, t)) {
                Ok(p) => imgs.push(p.to_string_lossy().to_string()),
                Err(e) => warnings.push(format!("@{t}: {e}")),
            }
        }
        let mut msg = Message::user(content);
        msg.web = web;
        msg.images = imgs;
        if !file_tags.is_empty() {
            let (body, w) = mentions::build_context(&file_tags, &self.cwd);
            warnings.extend(w);
            msg.files_body = Some(body);
        }
        msg.files = tags;
        msg.plan = self.plan_notice(self.cur().messages.len());
        if !warnings.is_empty() {
            self.set_status(warnings.join(" · "), true);
        }
        if let Some((name, body)) = skill {
            msg.skill = Some(name);
            msg.skill_body = Some(body);
        }
        let full = self.nearly_full();
        let s = self.cur_mut();
        msg.undone = std::mem::take(&mut s.rt.undone);
        // Sent: it is no longer a draft.
        s.draft.clear();
        s.draft_images.clear();
        if full {
            // Summarize first, then send: the message would not fit.
            s.push(Message::notice(t("El chat está casi lleno: resumiendo antes de seguir…", "The chat is nearly full: summarizing before going on…"), false));
            s.rt.after_compact = Some(msg);
        } else {
            s.push(msg);
            s.save();
        }
        self.bring_to_front();
        self.start_run(self.current, full);
    }

    /// A message written while the agent works: it waits in the chat and the agent reads
    /// it before its next step, without stopping what it does.
    fn queue_message(&mut self, text: String, content: String, web: bool, skill: Option<(String, String)>) {
        let s = self.cur();
        let reason = if s.rt.background {
            Some(t("Este chat está trabajando en otra ventana o en segundo plano: escríbele cuando termine (Esc lo detiene)", "This chat is working in another window or in the background: write to it when it finishes (Esc stops it)"))
        } else if s.mode != Mode::Agent || s.rt.compacting || s.rt.stream.as_ref().is_some_and(|st| st.shell.is_some()) {
            Some(t("Espera a que termine la respuesta (Esc para detener)", "Wait for the answer to finish (Esc to stop)"))
        } else if text.starts_with('!') || web || skill.is_some() {
            Some(t("Mientras el agente trabaja solo se pueden poner en cola mensajes normales", "While the agent works only plain messages can be queued"))
        } else {
            None
        };
        if let Some(r) = reason {
            return self.set_status(r, true);
        }
        let mut msg = Message::user(content.clone());
        msg.images = std::mem::take(&mut self.pending_images)
            .into_iter()
            .enumerate()
            .filter(|(i, _)| content.contains(&images::placeholder(i + 1)))
            .map(|(_, p)| p)
            .collect();
        let tags = mentions::find(&content, &self.cwd);
        if !tags.is_empty() {
            let (body, w) = mentions::build_context(&tags, &self.cwd);
            if !w.is_empty() {
                self.set_status(w.join(" · "), true);
            }
            msg.files_body = Some(body);
            msg.files = tags;
        }
        self.input.push_history(text);
        self.input.clear();
        let s = self.cur_mut();
        s.draft.clear();
        s.draft_images.clear();
        s.rt.queue.lock().unwrap().push(msg);
        s.rt.follow = true;
        self.set_status(t("En cola: el agente lo leerá en su siguiente paso", "Queued: the agent will read it at its next step"), false);
    }

    /// The chat uses 90% or more of what the model can read.
    fn nearly_full(&self) -> bool {
        let s = self.cur();
        let window = self.context_window(&s.provider, &s.model).unwrap_or(0);
        window > 0 && s.context * 10 >= window * 9 && live(&s.messages).iter().any(|m| m.role == Role::Assistant)
    }

    fn bring_to_front(&mut self) {
        if self.current != 0 {
            let s = self.sessions.remove(self.current);
            self.sessions.insert(0, s);
            self.current = 0;
            self.sidebar_reveal = true;
        }
    }

    /// The current chat has a model that can be asked; says why if not.
    fn model_ready(&mut self) -> bool {
        if self.cur().model.is_empty() {
            self.set_status(t("Elige un modelo primero", "Choose a model first"), true);
            self.open_picker();
            return false;
        }
        let provider = self.cur().provider.clone();
        let Some(pcfg) = self.cfg.provider(&provider) else {
            self.set_status(tr!("Proveedor desconocido: {provider}", "Unknown provider: {provider}"), true);
            return false;
        };
        if !pcfg.is_ready() {
            let env = pcfg.api_key_env.clone().unwrap_or_default();
            self.set_status(tr!("Falta la API key de {provider}: exporta {env}", "{provider}'s API key is missing: export {env}"), true);
            return false;
        }
        true
    }

    /// What message number `at` has to tell the model about plan mode.
    fn plan_notice(&self, at: usize) -> Option<bool> {
        let s = self.cur();
        if s.mode != Mode::Agent {
            return None;
        }
        let was = live(&s.messages[..at]).iter().rev().find_map(|m| m.plan);
        match s.agent_mode() {
            AgentMode::Plan => Some(true),
            _ => (was == Some(true)).then_some(false),
        }
    }

    /// `/retry`: answer the last message again, maybe with another model.
    fn retry(&mut self) {
        if self.cur().busy() {
            self.set_status(t("Espera a que termine la respuesta (Esc para detener)", "Wait for the answer to finish (Esc to stop)"), true);
            return;
        }
        let msgs = &self.cur().messages;
        let last = msgs.iter().rposition(|m| m.role == Role::User);
        let Some(at) = last.filter(|&i| !msgs[i].summary) else {
            self.set_status(t("No hay ninguna respuesta que repetir", "There is no answer to repeat"), false);
            return;
        };
        if !self.model_ready() {
            return;
        }
        let plan = self.plan_notice(at);
        let s = self.cur_mut();
        s.messages[at].plan = plan;
        // The old answer goes; what the user ran with `!` since then stays.
        let tail = s.messages.split_off(at + 1);
        let tools = tail.iter().any(|m| m.role == Role::Tool);
        s.messages.extend(tail.into_iter().filter(|m| m.role == Role::Shell));
        s.rt.cache.clear();
        s.rt.expanded.clear();
        s.rt.open_turns.clear();
        s.save();
        self.selection = None;
        self.bring_to_front();
        self.start_run(self.current, false);
        let note = if tools { t(" (lo que ya cambió en tus archivos no se deshace)", " (what already changed in your files is not undone)") } else { "" };
        self.set_status(tr!("Repitiendo la respuesta{note}", "Repeating the answer{note}"), false);
    }

    /// `/compact`: from here on the model gets a summary instead of the whole chat.
    fn compact(&mut self) {
        if self.cur().busy() {
            self.set_status(t("Espera a que termine la respuesta (Esc para detener)", "Wait for the answer to finish (Esc to stop)"), true);
        } else if !live(&self.cur().messages).iter().any(|m| m.role == Role::Assistant) {
            self.set_status(t("Todavía no hay nada que resumir", "There is nothing to summarize yet"), false);
        } else if self.model_ready() {
            self.start_run(self.current, true);
            self.set_status(t("Resumiendo el chat…", "Summarizing the chat…"), false);
        }
    }

    // ── theme ───────────────────────────────────────────────────────────────

    fn theme_key(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Esc => self.close_theme(),
            KeyCode::Enter => self.save_theme(self.theme),
            KeyCode::Up => self.theme = self.theme.checked_sub(1).unwrap_or(THEMES.len() - 1),
            KeyCode::Down => self.theme = (self.theme + 1) % THEMES.len(),
            _ => {}
        }
    }

    fn save_theme(&mut self, theme: usize) {
        self.theme = theme;
        self.state.theme = THEMES[theme].name.into();
        self.state.save();
        self.modal = Modal::None;
    }

    /// Leave the list without choosing: back to the saved theme.
    fn close_theme(&mut self) {
        self.theme = theme::index(&self.state.theme);
        self.modal = Modal::None;
    }

    /// `/language`: the other language, or the one named; it stays for next time.
    fn set_language(&mut self, arg: &str) {
        let other = if crate::lang::en() { crate::lang::Lang::Es } else { crate::lang::Lang::En };
        let Some(l) = (if arg.trim().is_empty() { Some(other) } else { crate::lang::Lang::parse(arg) }) else {
            return self.set_status(crate::tr!("Idioma desconocido: {arg} (es o en)", "Unknown language: {arg} (es or en)"), true);
        };
        crate::lang::set(l);
        // Chats are drawn again, with their labels in the new language.
        for s in &mut self.sessions {
            s.rt.cache.clear();
        }
        self.state.language = l.code().into();
        self.state.save();
        self.set_status(t("Idioma: español", "Language: English"), false);
    }

    fn slash_command(&mut self, text: &str) -> bool {
        let (cmd, arg) = text.split_once(' ').unwrap_or((text, ""));
        match cmd {
            "/new" => self.new_session(),
            "/resume" | "/continue" | "/continuar" => self.open_resume(),
            "/group" | "/grupo" if arg.trim().is_empty() => self.open_group(),
            "/group" | "/grupo" => {
                let id = self.cur().id.clone();
                self.set_group(&id, arg);
            }
            "/retry" | "/reintentar" => self.retry(),
            "/compact" => self.compact(),
            "/theme" | "/tema" => self.modal = Modal::Theme,
            "/language" | "/idioma" | "/lang" => self.set_language(arg),
            "/skills" => self.list_skills(),
            "/undo" | "/deshacer" => self.undo(),
            "/export" | "/exportar" => self.export(arg),
            "/btw" => self.btw(arg),
            "/model" | "/models" => self.open_picker(),
            "/connect" | "/conectar" => self.open_connect(Some(arg)),
            "/chat" => self.set_mode(Mode::Chat),
            "/agent" | "/agente" => self.set_mode(Mode::Agent),
            "/plan" | "/auto" => {
                let mode = if cmd == "/plan" { AgentMode::Plan } else { AgentMode::Auto };
                let was_agent = self.cur().mode == Mode::Agent;
                self.set_mode(Mode::Agent);
                // Repeating the command turns it off.
                let off = was_agent && self.cur().agent_mode() == mode;
                self.set_agent_mode(if off { AgentMode::Ask } else { mode });
            }
            "/rename" | "/renombrar" if arg.trim().is_empty() => self.open_rename(self.current),
            "/rename" | "/renombrar" => {
                let id = self.cur().id.clone();
                self.rename(&id, arg);
            }
            "/title" | "/titulo" | "/título" => self.suggest_title(),
            "/help" | "/ayuda" => self.modal = Modal::Help,
            "/quit" | "/exit" | "/salir" => self.quit = true,
            "/clear" => {
                if self.cur().busy() {
                    self.set_status(t("No se puede limpiar mientras responde", "Can't empty it while it answers"), true);
                } else {
                    let s = self.cur_mut();
                    s.delete_images();
                    s.messages.clear();
                    s.rt.cache.clear();
                    s.rt.expanded.clear();
                    s.rt.open_turns.clear();
        s.rt.open_turns.clear();
                    s.usage = Default::default();
                    if !s.renamed {
                        s.title.clear();
                    }
                    s.delete_file();
                    s.save();
                }
            }
            "/cd" => self.change_dir(arg),
            _ => return false,
        }
        true
    }

    /// `/btw <pregunta>`: asks the model apart, with the chat as context. The question and
    /// its answer are shown in a box and never added to the chat, so the agent goes on.
    fn btw(&mut self, question: &str) {
        let question = question.trim().to_string();
        if question.is_empty() {
            self.input.set_text("/btw ");
            return self.set_status(t("Escribe tu pregunta después de /btw", "Write your question after /btw"), false);
        }
        if !self.model_ready() {
            return;
        }
        self.btw_asks += 1;
        let ask = self.btw_asks;
        let s = self.cur();
        let Some(client) = self.clients.get(&s.provider).cloned() else { return };
        // What the agent has said so far, the part being written too.
        let mut messages = s.messages.clone();
        if let Some(st) = s.rt.stream.as_ref().filter(|st| !st.text.trim().is_empty()) {
            messages.push(Message::new(Role::Assistant, st.text.clone()));
        }
        let (model, tx, q) = (s.model.clone(), self.tx.clone(), question.clone());
        tokio::spawn(async move {
            let result = agent::btw(client, model, messages, q).await.map_err(|e| format!("{e:#}"));
            let _ = tx.send(AppEvent::Btw { ask, result });
        });
        self.input.push_history(format!("/btw {question}"));
        self.modal = Modal::Btw(Btw { ask, question, answer: None, scroll: 0 });
    }

    /// `/export [archivo]`: the whole chat as Markdown, in the working folder by default.
    fn export(&mut self, arg: &str) {
        let s = self.cur();
        if s.messages.is_empty() {
            return self.set_status(t("Este chat está vacío: no hay nada que exportar", "This chat is empty: there is nothing to export"), false);
        }
        let path = if arg.trim().is_empty() {
            let slug: String = s
                .display_title()
                .chars()
                .map(|c| if c.is_alphanumeric() { c.to_lowercase().next().unwrap_or(c) } else { '-' })
                .collect::<String>()
                .split('-')
                .filter(|w| !w.is_empty())
                .take(8)
                .collect::<Vec<_>>()
                .join("-");
            let base = if slug.is_empty() { "chat".to_string() } else { format!("chat-{slug}") };
            // Never overwrite an earlier export without being asked to.
            (1..)
                .map(|n| self.cwd.join(if n == 1 { format!("{base}.md") } else { format!("{base}-{n}.md") }))
                .find(|p| !p.exists())
                .unwrap_or_default()
        } else {
            let mut p = crate::tools::resolve(&self.cwd, arg.trim());
            if p.extension().is_none() {
                p.set_extension("md");
            }
            p
        };
        let text = s.to_markdown();
        match std::fs::write(&path, text) {
            Ok(()) => self.set_status(tr!("Chat exportado a {}", "Chat exported to {}", path.display()), false),
            Err(e) => self.set_status(tr!("No se pudo exportar a {}: {e}", "Could not export to {}: {e}", path.display()), true),
        }
    }

    /// Bring back the files the agent changed in its last turn with changes.
    fn undo(&mut self) {
        if self.cur().busy() {
            return self.set_status(t("Espera a que termine la respuesta (Esc para detener)", "Wait for the answer to finish (Esc to stop)"), true);
        }
        let Some((_, files)) = self.cur_mut().rt.undo.pop() else {
            return self.set_status(t("No hay cambios del agente que deshacer", "There are no changes by the agent to undo"), false);
        };
        let (mut done, mut failed) = (Vec::new(), Vec::new());
        for (path, before) in files.into_iter().rev() {
            let res = match before {
                Some(bytes) => std::fs::write(&path, bytes),
                None => std::fs::remove_file(&path).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }),
            };
            let name = path.strip_prefix(&self.cwd).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            match res {
                Ok(()) => done.push(name),
                Err(e) => failed.push(format!("{name}: {e}")),
            }
        }
        done.reverse();
        let s = self.cur_mut();
        if !done.is_empty() {
            let list = done.join(", ");
            s.push(Message::notice(
                tr!(
                    "↶ Deshecho: {list}. Lo que el agente hizo con comandos (bash) no se deshace.",
                    "↶ Undone: {list}. What the agent did with commands (bash) is not undone."
                ),
                false,
            ));
            s.rt.undone.extend(done);
        }
        if !failed.is_empty() {
            s.push(Message::notice(tr!("No se pudo deshacer: {}", "Could not undo: {}", failed.join(" · ")), true));
        }
        s.save();
    }

    fn list_skills(&mut self) {
        self.skills = skills::discover_in(&self.skills_dir);
        let dir = self.skills_dir.clone();
        let text = if self.skills.is_empty() {
            tr!(
                "No hay skills. Crea carpetas con un SKILL.md en {} (o enlaza las que ya tengas: \
                 ln -s ~/otra/carpeta/mi-skill {}/). Se usan escribiendo /nombre seguido de tu petición.",
                "No skills. Make folders with a SKILL.md in {} (or link the ones you have: \
                 ln -s ~/other/folder/my-skill {}/). Use one by typing /name and your request.",
                dir.display(),
                dir.display()
            )
        } else {
            let list: Vec<String> = self.skills.iter().map(|s| format!("/{}", s.name)).collect();
            tr!(
                "Skills en {}: {}. Escribe /nombre y tu petición para usar una (solo se carga en ese mensaje).",
                "Skills in {}: {}. Type /name and your request to use one (it is loaded only for that message).",
                dir.display(),
                list.join(", ")
            )
        };
        let s = self.cur_mut();
        s.push(Message::notice(text, false));
    }

    /// Items of the `/` menu for the current input (empty when it is not shown).
    pub fn slash_items(&self) -> Vec<SlashItem> {
        let text = self.input.text();
        if self.input.lines.len() != 1
            || !text.starts_with('/')
            || text.contains(char::is_whitespace)
            || self.slash_dismissed.as_deref() == Some(text.as_str())
            || !matches!(self.modal, Modal::None)
        {
            return Vec::new();
        }
        let q = text[1..].to_lowercase();
        let all = COMMANDS
            .iter()
            .map(|&(name, args, es, en, kind)| {
                let args = match args {
                    "[proveedor]" => t(args, "[provider]"),
                    "[nombre]" => t(args, "[name]"),
                    "<pregunta>" => t(args, "<question>"),
                    "<carpeta>" => t(args, "<folder>"),
                    "[notas]" => t(args, "[notes]"),
                    _ => args,
                };
                SlashItem { name: name.into(), args, desc: t(es, en).into(), kind }
            })
            .chain(self.skills.iter().map(|s| SlashItem {
                name: s.name.clone(),
                args: t("<petición>", "<request>"),
                desc: s.description.clone(),
                kind: SlashKind::Skill,
            }));
        let (mut first, mut second) = (Vec::new(), Vec::new());
        for it in all {
            let n = it.name.to_lowercase();
            if n.starts_with(&q) {
                first.push(it);
            } else if n.contains(&q) || it.desc.to_lowercase().contains(&q) {
                second.push(it);
            }
        }
        first.extend(second);
        first
    }

    /// The `@query` being typed, if the `@` menu should show.
    fn mention_query(&self) -> Option<String> {
        if !matches!(self.modal, Modal::None) || self.input.lines.first().is_some_and(|l| l.starts_with('!')) {
            return None;
        }
        let (_, word) = self.input.current_word();
        let q = word.strip_prefix('@')?;
        (self.mention_dismissed.as_deref() != Some(word.as_str())).then(|| q.to_string())
    }

    pub fn mention_items(&self) -> Vec<String> {
        match self.mention_query() {
            Some(q) => mentions::rank(&self.files_cache, &q, 50),
            None => Vec::new(),
        }
    }

    fn mention_accept(&mut self, path: &str) {
        // Folders stay open so you can keep going down into them.
        let text = if path.ends_with('/') { format!("@{path}") } else { format!("@{path} ") };
        self.input.replace_current_word(&text);
        self.mention_sel = 0;
        self.mention_scroll = 0;
    }

    fn mention_key(&mut self, k: &KeyEvent) -> bool {
        let items = self.mention_items();
        if items.is_empty() {
            return false;
        }
        let plain = !k.modifiers.intersects(KeyModifiers::SHIFT | KeyModifiers::ALT | KeyModifiers::CONTROL);
        self.mention_sel = self.mention_sel.min(items.len() - 1);
        match k.code {
            KeyCode::Up => self.mention_sel = self.mention_sel.checked_sub(1).unwrap_or(items.len() - 1),
            KeyCode::Down => self.mention_sel = (self.mention_sel + 1) % items.len(),
            KeyCode::Tab => {
                let p = items[self.mention_sel].clone();
                self.mention_accept(&p);
            }
            KeyCode::Enter if plain => {
                let p = items[self.mention_sel].clone();
                self.mention_accept(&p);
            }
            KeyCode::Esc => self.mention_dismissed = Some(self.input.current_word().1),
            _ => return false,
        }
        true
    }

    fn slash_accept(&mut self, item: &SlashItem) {
        match item.kind {
            SlashKind::Command => {
                self.input.clear();
                let cmd = format!("/{}", item.name);
                // Commands that send a message (`/init`) go through send().
                if !self.slash_command(&cmd) {
                    self.input.set_text(&cmd);
                    self.send();
                }
            }
            SlashKind::CommandArg | SlashKind::Skill => self.input.set_text(&format!("/{} ", item.name)),
        }
    }

    /// Keys for the `/` menu. Returns true if the key was used.
    fn slash_key(&mut self, k: &KeyEvent) -> bool {
        let items = self.slash_items();
        if items.is_empty() {
            return false;
        }
        let plain = !k.modifiers.intersects(KeyModifiers::SHIFT | KeyModifiers::ALT | KeyModifiers::CONTROL);
        self.slash_sel = self.slash_sel.min(items.len() - 1);
        match k.code {
            KeyCode::Up => self.slash_sel = self.slash_sel.checked_sub(1).unwrap_or(items.len() - 1),
            KeyCode::Down => self.slash_sel = (self.slash_sel + 1) % items.len(),
            KeyCode::Tab => {
                let it = &items[self.slash_sel];
                let space = if it.kind == SlashKind::Command { "" } else { " " };
                self.input.set_text(&format!("/{}{space}", it.name));
            }
            KeyCode::Enter if plain => {
                let it = items[self.slash_sel].clone();
                self.slash_accept(&it);
            }
            KeyCode::Esc => self.slash_dismissed = Some(self.input.text()),
            _ => return false,
        }
        true
    }

    fn change_dir(&mut self, target: &str) {
        let target = target.trim();
        // `cd "C:\Mis cosas"`, as Windows Terminal writes a dropped folder.
        let target = target.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(target);
        let home = dirs::home_dir().unwrap_or_default();
        let path = if target.is_empty() || target == "~" {
            home
        } else if let Some(rest) = target.strip_prefix("~/").or(target.strip_prefix("~\\").filter(|_| cfg!(windows))) {
            home.join(rest)
        } else {
            self.cwd.join(target)
        };
        match real_path(&path) {
            Ok(p) if p.is_dir() => {
                self.cwd = p;
                let _ = std::env::set_current_dir(&self.cwd);
                let dir = self.cwd.to_string_lossy().into();
                let s = self.cur_mut();
                s.cwd = dir;
                s.save();
                self.set_status(tr!("Carpeta: {}", "Folder: {}", self.cwd.display()), false);
            }
            _ => self.set_status(tr!("No existe la carpeta {target}", "The folder {target} doesn't exist"), true),
        }
    }

    fn is_cd(&self, cmd: &str) -> bool {
        cmd == "cd" || (cmd.starts_with("cd ") && !cmd.contains(['&', ';', '|']))
    }

    /// `!command`: `cd` changes the working folder; anything with sudo may ask
    /// for the password first.
    fn run_shell(&mut self, cmd: String) {
        if self.is_cd(&cmd) {
            self.change_dir(&cmd[2..]);
            return;
        }
        let session = self.cur().id.clone();
        if shell::uses_sudo(&cmd) {
            if let Some(pw) = self.cached_sudo() {
                self.start_shell(&session, cmd, Some(pw));
                return;
            }
            self.set_status(t("Comprobando sudo…", "Checking sudo…"), false);
            let tx = self.tx.clone();
            tokio::spawn(async move {
                let needs_password = shell::sudo_needs_password().await;
                let _ = tx.send(AppEvent::SudoProbe { session, command: cmd, needs_password });
            });
            return;
        }
        self.start_shell(&session, cmd, None);
    }

    fn cached_sudo(&mut self) -> Option<String> {
        match &mut self.sudo_cache {
            Some((pw, at)) if at.elapsed() < SUDO_CACHE => {
                *at = Instant::now();
                Some(pw.clone())
            }
            _ => {
                self.sudo_cache = None;
                None
            }
        }
    }

    fn start_shell(&mut self, session: &str, command: String, password: Option<String>) {
        let Some(idx) = self.sessions.iter().position(|s| s.id == session) else { return };
        if self.sessions[idx].busy() {
            self.set_status(t("Ese chat está ocupado (Esc para detener)", "That chat is busy (Esc to stop)"), true);
            return;
        }
        let run = self.next_run;
        self.next_run += 1;
        let tx = self.tx.clone();
        let cwd = self.cwd.clone();
        let s = &mut self.sessions[idx];
        s.cwd = cwd.to_string_lossy().into();
        s.rt.run = run;
        s.rt.stream = Some(Streaming { shell: Some(command.clone()), ..Default::default() });
        s.rt.follow = true;
        let sid = s.id.clone();
        s.rt.task = Some(tokio::spawn(async move {
            let send = |ev: RunEvent| {
                let _ = tx.send(AppEvent::Run { session: sid.clone(), run, ev });
            };
            let o = shell::run(&command, &cwd, password.as_deref(), |c| send(RunEvent::Delta(c))).await;
            let mut out = o.output;
            if o.timed_out {
                out.push_str(t("\n[detenido: superó el límite de 30 minutos]", "\n[stopped: it went over the 30-minute limit]"));
            }
            send(RunEvent::ShellDone(Message::shell(&command, out, o.code)));
            send(RunEvent::Finished);
        }));
    }

    fn sudo_submit(&mut self) {
        let Modal::Sudo(p) = &mut self.modal else { return };
        if p.checking || p.field.is_empty() {
            return;
        }
        p.checking = true;
        p.error = None;
        let (session, command, password) = (p.session.clone(), p.command.clone(), p.field.clone());
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let ok = shell::sudo_check_password(&password).await;
            let _ = tx.send(AppEvent::SudoChecked { session, command, password, ok });
        });
    }

    fn sudo_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let Modal::Sudo(p) = &mut self.modal else { return };
        match k.code {
            KeyCode::Esc => {
                self.modal = Modal::None;
                self.set_status(t("Comando cancelado", "Command cancelled"), false);
            }
            KeyCode::Enter => self.sudo_submit(),
            _ if p.checking => {}
            KeyCode::Backspace if ctrl => p.field.clear(),
            KeyCode::Backspace => {
                p.field.pop();
            }
            KeyCode::Char('u') if ctrl => p.field.clear(),
            KeyCode::Char(c) if !ctrl => p.field.push(c),
            _ => {}
        }
    }

    /// Ask the model to answer, or to summarize the chat.
    fn start_run(&mut self, idx: usize, compact: bool) {
        let run = self.next_run;
        self.next_run += 1;
        let cwd = self.cwd.clone();
        let s = &mut self.sessions[idx];
        if s.mode == Mode::Agent && s.rt.git.as_ref().is_none_or(|(dir, _)| *dir != cwd) {
            s.rt.git = Some((cwd.clone(), agent::git_context(&cwd)));
        }
        let git = s.rt.git.as_ref().and_then(|(_, g)| g.clone());
        let s = &self.sessions[idx];
        let Some(client) = self.clients.get(&s.provider).cloned() else { return };
        let ctx = agent::ctx_for(s, &self.cfg, client, self.cwd.clone(), run, git, self.tx.clone());
        let s = &mut self.sessions[idx];
        s.cwd = ctx.cwd.to_string_lossy().into();
        s.rt.run = run;
        s.rt.stream = Some(Streaming::default());
        s.rt.follow = true;
        s.rt.compacting = compact;
        s.rt.task = Some(if compact { tokio::spawn(agent::compact(ctx)) } else { tokio::spawn(agent::run(ctx)) });
        // Other windows leave this chat alone (read-only) while its agent runs here.
        Session::mark_background(&s.id, std::process::id());
    }

    fn stop(&mut self, idx: usize) {
        if self.sessions[idx].rt.background {
            // The synapsis that runs it (another window, or the background one) stops it.
            Session::request_stop(&self.sessions[idx].id);
            return self.set_status(t("Deteniendo el agente…", "Stopping the agent…"), false);
        }
        let s = &mut self.sessions[idx];
        let Some(task) = s.rt.task.take() else { return };
        task.abort();
        Session::unmark_background(&s.id);
        // Queued messages the agent never read stay in the chat, for /retry or to answer.
        let left = std::mem::take(&mut *s.rt.queue.lock().unwrap());
        for m in left {
            s.push(m);
        }
        // Stopped while summarizing: the waiting message stays in the chat (/retry sends it).
        if let Some(m) = s.rt.after_compact.take() {
            s.push(m);
        }
        s.rt.approval = None;
        if let Some(st) = s.rt.stream.as_ref()
            && let Some(cmd) = st.shell.clone()
        {
            let mut out = shell::clean(&st.text);
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(t("[detenido por el usuario]", "[stopped by the user]"));
            s.rt.stream = None;
            s.push(Message::shell(&cmd, out, None));
            s.save();
            return;
        }
        if let Some(st) = s.rt.stream.take()
            && (!st.text.trim().is_empty() || !st.reasoning.is_empty())
        {
            let mut m = Message::new(Role::Assistant, st.text);
            m.reasoning = st.reasoning;
            m.model = Some(s.model.clone());
            s.push(m);
        }
        s.push(Message::notice(t("Detenido por el usuario", "Stopped by the user"), false));
        s.save();
    }

    fn answer_approval(&mut self, a: Approval) {
        if let Some(p) = self.cur_mut().rt.approval.take() {
            let _ = p.reply.send(a);
        }
    }

    /// A question from the agent: a number picks that option, ↑↓ and Enter too;
    /// typing writes your own answer; Esc closes it without answering.
    fn question_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(p) = self.cur_mut().rt.approval.as_mut() else { return };
        let options = crate::tools::question(&p.args).1;
        let own = options.len();
        match k.code {
            KeyCode::Char('c') if ctrl => self.stop(self.current),
            KeyCode::Esc => self.answer_approval(Approval::Deny),
            KeyCode::Up => p.sel = p.sel.checked_sub(1).unwrap_or(own),
            KeyCode::Down => p.sel = (p.sel + 1) % (own + 1),
            KeyCode::Char(c) if p.typed.is_empty() && c.to_digit(10).is_some_and(|d| (1..=own as u32).contains(&d)) => {
                let i = c.to_digit(10).unwrap() as usize - 1;
                self.answer_approval(Approval::Answer(options[i].clone()));
            }
            KeyCode::Char(c) if !ctrl => {
                p.typed.push(c);
                p.sel = own;
            }
            KeyCode::Backspace => {
                p.typed.pop();
            }
            KeyCode::Enter if p.sel < own => {
                let chosen = options[p.sel].clone();
                self.answer_approval(Approval::Answer(chosen));
            }
            KeyCode::Enter if !p.typed.trim().is_empty() => {
                let text = p.typed.trim().to_string();
                self.answer_approval(Approval::Answer(text));
            }
            _ => {}
        }
    }

    fn on_app_event(&mut self, ev: AppEvent) {
        match ev {
            AppEvent::Models { provider, result } => {
                match result {
                    Ok(list) => {
                        let list = self.remember_contexts(&provider, list);
                        for s in self.sessions.iter_mut() {
                            if s.messages.is_empty() && s.model.is_empty() && s.provider == provider {
                                if let Some(m) = list.first() {
                                    s.model = m.clone();
                                }
                            }
                        }
                        self.models.insert(provider, ModelList::Ready(list));
                    }
                    Err(e) => {
                        self.models.insert(provider, ModelList::Failed(e));
                    }
                }
                if let Modal::Picker(p) = &self.modal
                    && p.filter.is_empty()
                {
                    // Keep the selection on a model entry as lists arrive.
                    let entries = self.picker_entries();
                    if entries.get(p.sel).is_none_or(|e| e.kind != EntryKind::Model) {
                        self.picker_reset_sel();
                    }
                }
            }
            AppEvent::Run { session, run, ev } => self.on_run_event(&session, run, ev),
            AppEvent::Title { session, suggest, result } => self.title_result(&session, suggest, result),
            AppEvent::Btw { ask, result } => {
                if let Modal::Btw(b) = &mut self.modal
                    && b.ask == ask
                {
                    b.answer = Some(result);
                }
            }
            AppEvent::ConnectTest { attempt, result } => self.connect_test_result(attempt, result),
            AppEvent::SudoProbe { session, command, needs_password } => {
                self.status = None;
                if needs_password {
                    self.modal = Modal::Sudo(SudoPrompt {
                        session,
                        command,
                        field: String::new(),
                        error: None,
                        checking: false,
                    });
                } else {
                    self.start_shell(&session, command, None);
                }
            }
            AppEvent::SudoChecked { session, command, password, ok } => {
                if let Modal::Sudo(p) = &mut self.modal {
                    if ok {
                        self.modal = Modal::None;
                        self.sudo_cache = Some((password.clone(), Instant::now()));
                        self.start_shell(&session, command, Some(password));
                    } else {
                        p.checking = false;
                        p.field.clear();
                        p.error = Some(t("Contraseña incorrecta", "Wrong password").into());
                    }
                }
            }
        }
    }

    fn on_run_event(&mut self, session: &str, run: u64, ev: RunEvent) {
        let Some(idx) = self.sessions.iter().position(|s| s.id == session) else { return };
        let is_current = idx == self.current;
        let s = &mut self.sessions[idx];
        if s.rt.run != run || s.rt.task.is_none() {
            return;
        }
        let stream = s.rt.stream.get_or_insert_with(Streaming::default);
        match ev {
            RunEvent::Delta(t) => {
                stream.text.push_str(&t);
                stream.tool_progress = None;
            }
            RunEvent::Reasoning(t) => stream.reasoning.push_str(&t),
            RunEvent::ToolProgress(name, bytes) => stream.tool_progress = Some((name, bytes)),
            RunEvent::AssistantDone { message, usage } => {
                *stream = Streaming::default();
                s.usage.input += usage.input;
                s.usage.output += usage.output;
                if usage.input > 0 {
                    s.context = usage.input + usage.output;
                }
                s.push(message);
                s.save();
            }
            RunEvent::ToolRunning(call) => stream.running = Some(call),
            RunEvent::Summary(m, usage) => {
                s.usage.input += usage.input;
                s.usage.output += usage.output;
                // From now on the model reads the summary instead of the chat.
                s.context = usage.output;
                s.push(m);
                s.save();
            }
            RunEvent::ShellDone(m) => {
                *stream = Streaming::default();
                s.push(m);
                s.save();
            }
            RunEvent::ToolResult(m) => {
                stream.running = None;
                stream.sub = None;
                s.push(m);
                s.save();
            }
            RunEvent::NeedApproval { call, args, reply } => {
                let p = PendingApproval::new(call, args, reply);
                let question = p.is_question();
                s.rt.approval = Some(p);
                if !is_current {
                    let t = s.display_title();
                    if question {
                        self.set_status(tr!("El chat «{t}» tiene una pregunta para ti", "The chat “{t}” has a question for you"), true);
                    } else {
                        self.set_status(tr!("El chat «{t}» necesita tu aprobación", "The chat “{t}” needs your approval"), true);
                    }
                }
            }
            RunEvent::SubStep(step) => stream.sub = Some(step),
            RunEvent::Backup(path, before) => match s.rt.undo.last_mut() {
                Some((r, files)) if *r == run => {
                    if !files.iter().any(|(p, _)| *p == path) {
                        files.push((path, before));
                    }
                }
                _ => {
                    s.rt.undo.push((run, vec![(path, before)]));
                    if s.rt.undo.len() > 20 {
                        s.rt.undo.remove(0);
                    }
                }
            },
            RunEvent::Notice(text, err) => {
                s.push(Message::notice(text, err));
                s.save();
            }
            RunEvent::Queued(msgs) => {
                for m in msgs {
                    s.push(m);
                }
                s.save();
            }
            RunEvent::Finished => {
                s.rt.task = None;
                Session::unmark_background(&s.id);
                // Queued after its last step: it answers them now, as a new turn.
                let left = std::mem::take(&mut *s.rt.queue.lock().unwrap());
                if !left.is_empty() && s.mode == Mode::Agent && s.rt.after_compact.is_none() {
                    s.rt.stream = None;
                    s.rt.approval = None;
                    for m in left {
                        s.push(m);
                    }
                    s.save();
                    self.start_run(idx, false);
                    return;
                }
                s.rt.stream = None;
                s.rt.approval = None;
                // The summary is done (or failed): now the message that was waiting.
                if let Some(m) = s.rt.after_compact.take() {
                    s.push(m);
                    s.save();
                    self.start_run(idx, false);
                    return;
                }
                s.save();
                // After the first answer the model names the chat.
                let first = s.messages.iter().filter(|m| m.role == Role::User && !m.summary).count() == 1;
                let name = self.cfg.auto_title && first && !s.renamed && s.messages.iter().any(|m| m.role == Role::Assistant);
                if !is_current {
                    s.rt.unread = true;
                    let t = s.display_title();
                    self.set_status(tr!("«{t}» terminó", "“{t}” finished"), false);
                }
                if name {
                    self.request_title(idx, false);
                }
            }
        }
    }

    fn copy(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        let via = clipboard::copy(text);
        let n = text.chars().count();
        self.set_status(tr!("Copiado: {n} caracteres ({via})", "Copied: {n} characters ({via})"), false);
    }

    // ── input events ────────────────────────────────────────────────────────

    fn on_event(&mut self, ev: Event) {
        // Another window may have written this chat: use what is on disk, not an old copy.
        if matches!(ev, Event::FocusGained) {
            self.refresh_all();
        } else {
            self.refresh_chat(self.current);
        }
        self.on_event_inner(ev);
        self.sync_draft();
    }

    /// Reads a chat again if another synapsis wrote it, and notices when another one
    /// starts running its agent (then it is read-only here, see `check_background`).
    fn refresh_chat(&mut self, i: usize) {
        let Some(s) = self.sessions.get_mut(i) else { return };
        if s.rt.task.is_some() || s.rt.background {
            return; // this window writes it, or it is already followed
        }
        if Session::has_background_mark(&s.id) && Session::in_background(&s.id) {
            s.rt.background = true;
            s.rt.bg_mtime = None;
            self.bg_check = Instant::now() - Duration::from_secs(5);
            self.check_background();
        } else if s.changed_on_disk() {
            s.reload();
        }
    }

    /// When the terminal comes back into focus: every chat as it is on disk, with the ones
    /// other windows created or deleted meanwhile.
    fn refresh_all(&mut self) {
        for i in 0..self.sessions.len() {
            self.refresh_chat(i);
        }
        // Deleted in another window (not the open one, nor one working here).
        let current = self.cur().id.clone();
        self.sessions.retain(|s| {
            s.id == current || s.rt.task.is_some() || s.rt.disk_mtime.get().is_none() || Session::mtime(&s.id).is_some()
        });
        // Created in another window.
        let known: HashSet<String> = self.sessions.iter().map(|s| s.id.clone()).collect();
        for new in Session::load_all().into_iter().filter(|s| !known.contains(&s.id)) {
            let at = self.sessions.iter().position(|s| !s.is_blank() && s.updated_at < new.updated_at).unwrap_or(self.sessions.len());
            self.sessions.insert(at, new);
        }
        self.current = self.sessions.iter().position(|s| s.id == current).unwrap_or(0);
    }

    fn on_event_inner(&mut self, ev: Event) {
        match ev {
            Event::Key(k) => self.on_key(k),
            Event::Mouse(m) => self.on_mouse(m),
            Event::Paste(text) => match &mut self.modal {
                Modal::Connect(_) => self.connect_paste(&text),
                Modal::Sudo(p) => {
                    if !p.checking {
                        p.field.push_str(text.trim_end_matches(['\n', '\r']));
                    }
                }
                Modal::Picker(p) => {
                    p.filter.push_str(text.trim());
                    self.picker_reset_sel();
                }
                Modal::Resume(p) => {
                    p.filter.push_str(text.trim());
                    p.sel = 0;
                }
                Modal::Rename(r) => {
                    let room = r.room();
                    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    r.field.insert_str(&line.chars().take(room).collect::<String>());
                }
                _ => self.paste(&text),
            },
            _ => {}
        }
    }

    /// Text pasted into the input. File paths (drag and drop from a file manager)
    /// become attachments: images are attached, other files tagged with `@`.
    /// An empty paste usually means the clipboard holds only an image.
    fn paste(&mut self, text: &str) {
        if text.is_empty() {
            self.paste_clipboard();
            return;
        }
        let Some(paths) = images::pasted_paths(text, &self.cwd) else {
            self.input.insert_str(text);
            return;
        };
        for p in paths {
            if images::is_image_path(&p) {
                match images::store_file(&p) {
                    Ok(stored) => self.attach_image(stored),
                    Err(e) => self.set_status(tr!("No se pudo adjuntar {}: {e}", "Could not attach {}: {e}", p.display()), true),
                }
            } else {
                let shown = p.strip_prefix(&self.cwd).map(|r| r.to_path_buf()).unwrap_or(p.clone());
                let shown = shown.to_string_lossy().to_string();
                if shown.contains(char::is_whitespace) {
                    self.input.insert_str(&shown);
                } else {
                    self.insert_spaced(&format!("@{shown}"));
                }
            }
        }
    }

    /// Ctrl+V or Alt+V: paste an image from the clipboard, or its text.
    fn paste_clipboard(&mut self) {
        match images::read_clipboard() {
            images::Clip::Image(bytes) => match images::store(&bytes) {
                Ok(p) => self.attach_image(p),
                Err(e) => self.set_status(tr!("No se pudo pegar la imagen: {e}", "Could not paste the image: {e}"), true),
            },
            images::Clip::Text(t) if !t.is_empty() => self.paste(&t),
            _ => self.set_status(t("El portapapeles está vacío (o no se puede leer)", "The clipboard is empty (or can't be read)"), false),
        }
    }

    fn attach_image(&mut self, path: PathBuf) {
        if self.input.is_empty() {
            self.pending_images.clear();
        }
        let path = path.to_string_lossy().to_string();
        let size = images::size_label(&path);
        self.pending_images.push(path);
        let n = self.pending_images.len();
        self.insert_spaced(&images::placeholder(n));
        self.set_status(tr!("Imagen #{n} adjuntada ({size}) · el modelo debe aceptar imágenes", "Image #{n} attached ({size}) · the model must accept images"), false);
    }

    /// Insert a token with a space before it (if needed) and after it.
    fn insert_spaced(&mut self, token: &str) {
        let line = &self.input.lines[self.input.row];
        let before = line.chars().take(self.input.col).last();
        if before.is_some_and(|c| !c.is_whitespace()) {
            self.input.insert_char(' ');
        }
        self.input.insert_str(token);
        self.input.insert_char(' ');
    }

    fn on_key(&mut self, k: KeyEvent) {
        if k.kind == KeyEventKind::Release {
            return;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        let shift = k.modifiers.contains(KeyModifiers::SHIFT);
        self.selection = None;

        if ctrl && k.code == KeyCode::Char('q') {
            self.quit = true;
            return;
        }

        if let Some(p) = &self.cur().rt.approval {
            if p.shown_at.elapsed() < Duration::from_millis(600) {
                return;
            }
            if p.is_question() {
                return self.question_key(k, ctrl);
            }
            match k.code {
                KeyCode::Char('y') | KeyCode::Char('s') | KeyCode::Enter => {
                    self.answer_approval(Approval::Allow)
                }
                KeyCode::Char('a') => self.answer_approval(Approval::AllowAlways),
                KeyCode::Char('n') | KeyCode::Esc => self.answer_approval(Approval::Deny),
                KeyCode::Char('c') if ctrl => self.stop(self.current),
                _ => {}
            }
            return;
        }

        match &mut self.modal {
            Modal::None => {}
            Modal::Connect(_) => {
                self.connect_key(k);
                return;
            }
            Modal::Sudo(_) => {
                self.sudo_key(k);
                return;
            }
            Modal::Rename(_) => {
                self.rename_key(k);
                return;
            }
            Modal::Resume(_) => {
                self.resume_key(k);
                return;
            }
            Modal::Theme => {
                self.theme_key(k);
                return;
            }
            Modal::Help => {
                self.modal = Modal::None;
                return;
            }
            Modal::Btw(b) => {
                match k.code {
                    KeyCode::Up => b.scroll = b.scroll.saturating_sub(1),
                    KeyCode::Down => b.scroll = b.scroll.saturating_add(1),
                    KeyCode::PageUp => b.scroll = b.scroll.saturating_sub(10),
                    KeyCode::PageDown => b.scroll = b.scroll.saturating_add(10),
                    KeyCode::Char('y') if ctrl => {
                        if let Some(Ok(a)) = &b.answer {
                            let a = a.clone();
                            self.copy(&a);
                        }
                    }
                    _ => self.modal = Modal::None,
                }
                return;
            }
            Modal::ConfirmDelete(i) => {
                let i = *i;
                match k.code {
                    KeyCode::Char('y') | KeyCode::Char('s') | KeyCode::Enter => {
                        self.modal = Modal::None;
                        self.delete_session(i);
                    }
                    KeyCode::Char('n') | KeyCode::Esc => self.modal = Modal::None,
                    _ => {}
                }
                return;
            }
            Modal::Picker(p) => {
                match k.code {
                    KeyCode::Esc => self.modal = Modal::None,
                    KeyCode::Enter => {
                        let sel = p.sel;
                        self.pick(sel);
                    }
                    KeyCode::Up => self.picker_move(-1),
                    KeyCode::Down => self.picker_move(1),
                    KeyCode::PageUp => self.picker_move(-10),
                    KeyCode::PageDown => self.picker_move(10),
                    KeyCode::Char('r') if ctrl => self.fetch_models(),
                    KeyCode::Char('u') if ctrl => {
                        p.filter.clear();
                        self.picker_reset_sel();
                    }
                    KeyCode::Backspace => {
                        p.filter.pop();
                        self.picker_reset_sel();
                    }
                    KeyCode::Char(c) if !ctrl => {
                        p.filter.push(c);
                        self.picker_reset_sel();
                    }
                    _ => {}
                }
                return;
            }
        }

        if self.slash_key(&k) || self.mention_key(&k) {
            return;
        }
        let before = self.input.text();
        self.on_input_key(k, ctrl, alt, shift);
        let after = self.input.text();
        if after != before {
            self.slash_sel = 0;
            self.slash_scroll = 0;
            if after == "/" {
                self.skills = skills::discover_in(&self.skills_dir);
            }
            self.mention_sel = 0;
            self.mention_scroll = 0;
            if self.input.current_word().1 == "@" || (self.mention_query().is_some() && self.files_cache_dir != self.cwd) {
                self.files_cache = mentions::scan(&self.cwd);
                self.files_cache_dir = self.cwd.clone();
            }
        }
    }

    fn on_input_key(&mut self, k: KeyEvent, ctrl: bool, alt: bool, shift: bool) {
        let width = self.l_input_text.width.max(10) as usize;
        match k.code {
            KeyCode::Esc => {
                if self.cur().busy() {
                    self.stop(self.current);
                }
            }
            KeyCode::Char('c') if ctrl => {
                if self.cur().busy() {
                    self.stop(self.current);
                } else if !self.input.is_empty() {
                    self.input.clear();
                } else {
                    self.set_status(t("Pulsa Ctrl+Q para salir", "Press Ctrl+Q to quit"), false);
                }
            }
            // Alt+V too: Windows Terminal keeps Ctrl+V, and pastes nothing for an image.
            KeyCode::Char('v') if ctrl || alt => self.paste_clipboard(),
            KeyCode::Char('n') if ctrl => self.new_session(),
            KeyCode::Char('p') if ctrl => self.open_picker(),
            KeyCode::Char('b') if ctrl => self.toggle_sidebar(),
            KeyCode::Char('o') if ctrl => self.toggle_auto(),
            KeyCode::Char('t') if ctrl => self.set_mode(self.cur().mode.toggle()),
            KeyCode::Char('y') if ctrl => {
                if let Some(t) = self.cur().last_assistant_text().map(String::from) {
                    self.copy(&t);
                }
            }
            KeyCode::BackTab => self.set_mode(self.cur().mode.toggle()),
            KeyCode::Tab => self.cycle_agent_mode(),
            KeyCode::F(1) => self.modal = Modal::Help,
            KeyCode::F(2) => self.open_rename(self.current),
            KeyCode::F(3) => self.open_group(),
            KeyCode::Char('r') if ctrl => self.open_resume(),
            KeyCode::Enter if shift || alt => self.input.newline(),
            KeyCode::Char('j') if ctrl => self.input.newline(),
            KeyCode::Enter => self.send(),
            KeyCode::Up if alt || ctrl => self.select_step(-1),
            KeyCode::Down if alt || ctrl => self.select_step(1),
            KeyCode::PageUp => self.scroll_messages(-(self.l_messages.height as i32 - 2).max(1)),
            KeyCode::PageDown => self.scroll_messages((self.l_messages.height as i32 - 2).max(1)),
            KeyCode::Home if ctrl => {
                let s = self.cur_mut();
                s.rt.follow = false;
                s.rt.scroll = 0;
            }
            KeyCode::End if ctrl => self.cur_mut().rt.follow = true,
            KeyCode::Backspace if ctrl || alt => self.input.delete_word_back(),
            KeyCode::Char('w') if ctrl => self.input.delete_word_back(),
            KeyCode::Char('h') if ctrl => self.input.delete_word_back(),
            KeyCode::Char('u') if ctrl => self.input.kill_to_start(),
            KeyCode::Char('a') if ctrl => self.input.home(),
            KeyCode::Char('e') if ctrl => self.input.end(),
            KeyCode::Backspace => self.input.backspace(),
            KeyCode::Delete => self.input.delete(),
            KeyCode::Left if ctrl || alt => self.input.word_left(),
            KeyCode::Right if ctrl || alt => self.input.word_right(),
            KeyCode::Left => self.input.left(),
            KeyCode::Right => self.input.right(),
            KeyCode::Up => {
                if !self.input.up(width) {
                    self.scroll_messages(-3);
                }
            }
            KeyCode::Down => {
                if !self.input.down(width) {
                    self.scroll_messages(3);
                }
            }
            KeyCode::Home => self.input.home(),
            KeyCode::End => self.input.end(),
            KeyCode::Char(c) if !ctrl => self.input.insert_char(c),
            _ => {}
        }
    }

    fn toggle_sidebar(&mut self) {
        self.sidebar_visible = !self.sidebar_visible;
        self.state.sidebar_hidden = !self.sidebar_visible;
        self.state.save();
    }

    pub fn scroll_messages(&mut self, delta: i32) {
        let rt = &mut self.cur_mut().rt;
        if delta < 0 {
            rt.follow = false;
            rt.scroll = rt.scroll.min(rt.max_scroll).saturating_sub(delta.unsigned_abs() as usize);
        } else {
            rt.scroll = (rt.scroll + delta as usize).min(rt.max_scroll);
            if rt.scroll >= rt.max_scroll {
                rt.follow = true;
            }
        }
    }

    fn hit_at(&self, x: u16, y: u16) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(Position { x, y }))
            .map(|(_, h)| h.clone())
    }

    fn on_mouse(&mut self, m: MouseEvent) {
        let (x, y) = (m.column, m.row);
        self.hover = Some((x, y));
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.selection = None;
                self.pending_click = None;
                let Some(hit) = self.hit_at(x, y) else { return };
                // The chat stays readable while the agent waits for an answer below it.
                let free = matches!(self.modal, Modal::None);
                if free && matches!(hit, Hit::Messages | Hit::Copy(_) | Hit::ToggleExpand(_) | Hit::ToggleTurn(_)) {
                    // Wait for mouse-up: a drag selects text instead of clicking.
                    let p = self.sel_point(SelArea::Messages, x, y);
                    self.selection = Some(Selection { area: SelArea::Messages, anchor: p, head: p, dragging: true, moved: false });
                    self.pending_click = Some(hit);
                    return;
                }
                let in_text = self.l_input_text.contains(Position { x, y });
                self.click(hit.clone(), x, y);
                if free && matches!(hit, Hit::Input) && in_text && !self.input.is_empty() {
                    let p = self.sel_point(SelArea::Input, x, y);
                    self.selection = Some(Selection { area: SelArea::Input, anchor: p, head: p, dragging: true, moved: false });
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => match self.drag {
                Some(Drag::Divider) => {
                    let w = x.saturating_sub(self.l_sidebar.x) + 1;
                    self.sidebar_width = w.clamp(18, 70);
                }
                Some(Drag::Scrollbar) => self.scrollbar_jump(y),
                None => self.drag_selection(x, y),
            },
            MouseEventKind::Up(_) => {
                if self.drag == Some(Drag::Divider) {
                    self.state.sidebar_width = Some(self.sidebar_width);
                    self.state.save();
                }
                if self.drag.is_none() {
                    self.drag_selection(x, y);
                }
                self.drag = None;
                self.end_selection();
            }
            MouseEventKind::ScrollUp => self.scroll_at(x, y, -3),
            MouseEventKind::ScrollDown => self.scroll_at(x, y, 3),
            _ => {}
        }
    }

    /// Content position under the screen cell (x, y), clamped to the area.
    fn sel_point(&self, area: SelArea, x: u16, y: u16) -> (usize, usize) {
        match area {
            SelArea::Messages => {
                let r = self.l_messages;
                let row = y.clamp(r.y, (r.y + r.height).saturating_sub(1)).saturating_sub(r.y) as usize;
                let col = x.saturating_sub(r.x + 1) as usize;
                (self.cur().rt.scroll + row, col)
            }
            SelArea::Input => {
                let r = self.l_input_text;
                let row = y.clamp(r.y, (r.y + r.height).saturating_sub(1)).saturating_sub(r.y) as usize;
                let col = x.saturating_sub(r.x).min(r.width) as usize;
                (self.input.scroll + row, col)
            }
        }
    }

    fn drag_selection(&mut self, x: u16, y: u16) {
        let Some(sel) = self.selection else { return };
        if !sel.dragging {
            return;
        }
        // Past the top or bottom edge: scroll so longer text can be selected.
        if sel.area == SelArea::Messages {
            let r = self.l_messages;
            if y < r.y {
                self.scroll_messages(-1);
            } else if y >= r.y + r.height {
                self.scroll_messages(1);
            }
        }
        let head = self.sel_point(sel.area, x, y);
        if let Some(s) = &mut self.selection {
            s.head = head;
            if head != s.anchor && !s.moved {
                s.moved = true;
                self.pending_click = None;
                if s.area == SelArea::Messages {
                    self.sessions[self.current].rt.follow = false;
                }
            }
        }
    }

    /// Keep scrolling while the mouse is held past the edge of the messages.
    pub fn tick_selection(&mut self) -> bool {
        match (self.selection, self.hover) {
            (Some(s), Some((x, y))) if s.dragging && s.moved && s.area == SelArea::Messages => {
                let r = self.l_messages;
                if y < r.y || y >= r.y + r.height {
                    self.drag_selection(x, y);
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn end_selection(&mut self) {
        let Some(mut sel) = self.selection else { return };
        if !sel.dragging {
            return;
        }
        sel.dragging = false;
        if !sel.moved {
            self.selection = None;
            if let Some(hit) = self.pending_click.take() {
                let (x, y) = self.hover.unwrap_or_default();
                self.click(hit, x, y);
            }
            return;
        }
        self.selection = Some(sel);
        let text = match sel.area {
            SelArea::Messages => crate::ui::selection_text(self, &sel),
            SelArea::Input => self.input_selection_text(&sel),
        };
        if text.trim().is_empty() {
            self.selection = None;
        } else {
            self.copy(&text);
            clipboard::copy_primary(&text);
        }
    }

    fn input_selection_text(&self, sel: &Selection) -> String {
        let rows = self.input.visual_rows(self.l_input_text.width.max(2) as usize);
        let (a, b) = sel.range();
        let mut out = String::new();
        let mut prev_line = None;
        for (vr, &(li, s, e)) in rows.iter().enumerate().take(b.0 + 1).skip(a.0) {
            let Some((c0, c1)) = sel.cols(vr) else { continue };
            if prev_line.is_some() && prev_line != Some(li) {
                out.push('\n');
            }
            let row: String = self.input.lines[li].chars().skip(s).take(e - s).collect();
            out.extend(row.chars().skip(c0).take(c1.saturating_sub(c0)));
            prev_line = Some(li);
        }
        out
    }

    fn scroll_at(&mut self, x: u16, y: u16, delta: i32) {
        let pos = Position { x, y };
        if let Modal::Picker(_) = self.modal {
            self.picker_move(delta.signum());
            return;
        }
        if let Modal::Resume(_) = self.modal {
            self.resume_move(delta.signum());
            return;
        }
        if let Modal::Btw(b) = &mut self.modal {
            b.scroll = (b.scroll as i32 + delta).max(0) as u16;
            return;
        }
        if let Modal::Theme = self.modal {
            self.theme = (self.theme as i32 + delta.signum()).clamp(0, THEMES.len() as i32 - 1) as usize;
            return;
        }
        if let Modal::Connect(c) = &mut self.modal {
            if c.step == connect::Step::Choose {
                let n = connect::filtered(&c.filter).len();
                c.sel = (c.sel as i32 + delta.signum()).clamp(0, n.saturating_sub(1) as i32) as usize;
            }
            return;
        }
        if !matches!(self.modal, Modal::None) {
            return;
        }
        if self.l_mention.contains(pos) && !self.mention_items().is_empty() {
            let n = self.mention_items().len();
            self.mention_sel = (self.mention_sel as i32 + delta.signum()).clamp(0, n as i32 - 1) as usize;
        } else if self.l_slash.contains(pos) && !self.slash_items().is_empty() {
            let n = self.slash_items().len();
            self.slash_sel = (self.slash_sel as i32 + delta.signum()).clamp(0, n as i32 - 1) as usize;
        } else if self.l_sidebar.contains(pos) {
            let max = self.sidebar_rows().len().saturating_sub(1);
            self.sidebar_scroll =
                (self.sidebar_scroll as i32 + delta.signum()).clamp(0, max as i32) as usize;
        } else if self.l_input.contains(pos) {
            self.input.scroll = (self.input.scroll as i32 + delta.signum()).max(0) as usize;
        } else {
            self.scroll_messages(delta);
        }
    }

    fn scrollbar_jump(&mut self, y: u16) {
        let area = self.l_messages;
        let rt = &mut self.sessions[self.current].rt;
        if area.height < 2 {
            return;
        }
        let rel = y.saturating_sub(area.y).min(area.height - 1) as usize;
        rt.scroll = rel * rt.max_scroll / (area.height as usize - 1);
        rt.follow = rt.scroll >= rt.max_scroll;
    }

    fn click(&mut self, hit: Hit, x: u16, y: u16) {
        // While a question or approval waits, only it and the chat above it respond.
        let waiting = self.cur().rt.approval.is_some();
        if waiting
            && !matches!(
                hit,
                Hit::Approve(_)
                    | Hit::AnswerOption(_)
                    | Hit::AnswerOwn
                    | Hit::ModalBody
                    | Hit::Messages
                    | Hit::Copy(_)
                    | Hit::ToggleExpand(_)
                    | Hit::ToggleTurn(_)
                    | Hit::Scrollbar
            )
        {
            return;
        }
        match hit {
            Hit::NewSession => self.new_session(),
            Hit::SelectSession(i) => {
                self.select(i);
                let id = self.cur().id.clone();
                let double = self
                    .last_chat_click
                    .take()
                    .is_some_and(|(last, t)| last == id && t.elapsed() < Duration::from_millis(400));
                if double {
                    self.open_rename(i);
                } else {
                    self.last_chat_click = Some((id, Instant::now()));
                }
            }
            Hit::RenameSession(i) => self.open_rename(i),
            Hit::RenameSubmit => self.rename_submit(),
            Hit::RenameGroup(g) => self.open_name_dialog(RenameTarget::Group(g.clone()), &g),
            Hit::FoldGroup(g) => self.fold_group(&g),
            Hit::GroupColor(g) => self.cycle_group_color(&g),
            Hit::PickGroup(g) => {
                if let Modal::Rename(Rename { target: RenameTarget::ChatGroup(id), .. }) =
                    std::mem::replace(&mut self.modal, Modal::None)
                {
                    self.set_group(&id, &g);
                }
            }
            Hit::ResumeEntry(i) => {
                self.modal = Modal::None;
                self.select(i);
            }
            Hit::RenameField => {
                let r = self.l_rename;
                if let Modal::Rename(m) = &mut self.modal {
                    let row = y.saturating_sub(r.y) as usize + m.field.scroll;
                    m.field.set_cursor_visual(r.width as usize, row, x.saturating_sub(r.x) as usize);
                }
            }
            Hit::DeleteSession(i) => self.modal = Modal::ConfirmDelete(i),
            Hit::ToggleSidebar => self.toggle_sidebar(),
            Hit::CloseTodo => {
                let lists = self.cur().todo_list().map(|(_, n)| n);
                self.cur_mut().rt.todo_closed = lists;
            }
            Hit::SetMode(m) => self.set_mode(m),
            Hit::OpenPicker => self.open_picker(),
            Hit::PickEntry(i) => self.pick(i),
            Hit::Approve(a) => self.answer_approval(a),
            Hit::AnswerOption(i) => {
                let options = self.cur().rt.approval.as_ref().map(|p| crate::tools::question(&p.args).1).unwrap_or_default();
                if let Some(o) = options.get(i) {
                    self.answer_approval(Approval::Answer(o.clone()));
                }
            }
            Hit::AnswerOwn => {
                let typed = self.cur().rt.approval.as_ref().map(|p| p.typed.trim().to_string()).unwrap_or_default();
                if typed.is_empty() {
                    let own = self.cur().rt.approval.as_ref().map(|p| crate::tools::question(&p.args).1.len()).unwrap_or(0);
                    if let Some(p) = self.cur_mut().rt.approval.as_mut() {
                        p.sel = own;
                    }
                } else {
                    self.answer_approval(Approval::Answer(typed));
                }
            }
            Hit::Input => {
                let r = self.l_input_text;
                if r.contains(Position { x, y }) {
                    let vrow = (y - r.y) as usize + self.input.scroll;
                    self.input.set_cursor_visual(r.width as usize, vrow, (x - r.x) as usize);
                } else {
                    self.input.end();
                }
            }
            Hit::Send => self.send(),
            Hit::Stop => self.stop(self.current),
            Hit::Copy(text) => self.copy(&text),
            Hit::ToggleExpand(i) => {
                let rt = &mut self.cur_mut().rt;
                if !rt.expanded.remove(&i) {
                    rt.expanded.insert(i);
                }
                rt.cache.remove(&i);
            }
            Hit::ToggleTurn(t) => {
                let rt = &mut self.cur_mut().rt;
                if !rt.open_turns.remove(&t) {
                    rt.open_turns.insert(t);
                }
            }
            Hit::CycleAgentMode => self.cycle_agent_mode(),
            Hit::Help => self.modal = Modal::Help,
            Hit::Divider => self.drag = Some(Drag::Divider),
            Hit::Scrollbar => {
                self.drag = Some(Drag::Scrollbar);
                self.scrollbar_jump(y);
            }
            Hit::PickTheme(i) => self.save_theme(i),
            Hit::CloseModal if matches!(self.modal, Modal::Theme) => self.close_theme(),
            Hit::CloseModal => self.modal = Modal::None,
            Hit::ConfirmDelete(yes) => {
                if let Modal::ConfirmDelete(i) = self.modal {
                    self.modal = Modal::None;
                    if yes {
                        self.delete_session(i);
                    }
                }
            }
            Hit::ConnectPreset(i) => self.connect_click_preset(i),
            Hit::ConnectNext => self.connect_click_next(),
            Hit::ConnectBack => self.connect_click_back(),
            Hit::ConnectSaveAnyway => self.connect_click_save_anyway(),
            Hit::SudoSubmit => self.sudo_submit(),
            Hit::MentionItem(i) => {
                if let Some(p) = self.mention_items().get(i).cloned() {
                    self.mention_accept(&p);
                }
            }
            Hit::SlashItem(i) => {
                if let Some(it) = self.slash_items().get(i).cloned() {
                    self.slash_accept(&it);
                }
            }
            Hit::OpenImage(path) => self.open_image(&path),
            Hit::Messages | Hit::ModalBody => {}
        }
    }
}

/// Runs the app. Returns (agents left working in the background, agents stopped).
pub async fn run(terminal: &mut DefaultTerminal, mut app: App) -> Result<(usize, usize)> {
    let mut events = EventStream::new();
    let mut tick = tokio::time::interval(Duration::from_millis(90));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut status_shown = false;
    let mut dirty = true;
    let mut cursor_theme = 0;
    loop {
        if dirty {
            if cursor_theme != app.theme {
                cursor_theme = app.theme;
                crossterm::execute!(std::io::stdout(), crossterm::style::Print(theme::cursor_color(cursor_theme)))?;
            }
            terminal.draw(|f| crate::ui::draw(f, &mut app))?;
            dirty = false;
        }
        tokio::select! {
            ev = events.next() => match ev {
                Some(Ok(ev)) => { app.on_event(ev); dirty = true; }
                Some(Err(e)) => return Err(e.into()),
                None => break,
            },
            Some(ev) = app.rx.recv() => {
                app.on_app_event(ev);
                while let Ok(ev) = app.rx.try_recv() {
                    app.on_app_event(ev);
                }
                dirty = true;
            }
            _ = tick.tick(), if app.needs_tick() => {
                app.save_draft_later();
                if app.any_busy() {
                    app.check_stop_requests();
                }
                if app.check_background() {
                    dirty = true;
                }
                if app.animating() {
                    app.spinner = app.spinner.wrapping_add(1);
                    dirty = true;
                }
                if app.tick_selection() {
                    dirty = true;
                }
                // Redraw once more when a status message expires.
                let shown = app.status_text().is_some();
                if shown != status_shown {
                    status_shown = shown;
                    dirty = true;
                }
                if !shown {
                    app.status = None;
                }
            }
        }
        if app.quit {
            break;
        }
    }
    Ok(app.shutdown())
}

/// The full path of a folder, without `..` or links. On Windows without the
/// `\\?\` that canonicalize adds: cmd can't work in such a folder.
fn real_path(path: &std::path::Path) -> std::io::Result<PathBuf> {
    let p = path.canonicalize()?;
    Ok(match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(s) if cfg!(windows) && !s.starts_with("UNC") => PathBuf::from(s),
        _ => p,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::llm::ToolCall;
    use crossterm::event::{MouseEvent, MouseEventKind};
    use ratatui::{Terminal, backend::TestBackend};

    fn draw(term: &mut Terminal<TestBackend>, app: &mut App) -> String {
        term.draw(|f| crate::ui::draw(f, app)).unwrap();
        let buf = term.backend().buffer().clone();
        (0..buf.area.height)
            .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn click(app: &mut App, pred: impl Fn(&Hit) -> bool) {
        let (r, _) = app.hits.iter().rev().find(|(_, h)| pred(h)).cloned().expect("hit not found");
        mouse(app, MouseEventKind::Down(MouseButton::Left), r.x, r.y);
        mouse(app, MouseEventKind::Up(MouseButton::Left), r.x, r.y);
    }

    fn mouse(app: &mut App, kind: MouseEventKind, column: u16, row: u16) {
        app.on_event(Event::Mouse(MouseEvent { kind, column, row, modifiers: KeyModifiers::NONE }));
    }

    fn copied() -> String {
        crate::clipboard::LAST.with(|l| l.borrow().clone())
    }

    /// Screen position of the first occurrence of `needle`.
    fn find_on_screen(screen: &str, needle: &str) -> (u16, u16) {
        for (y, line) in screen.lines().enumerate() {
            if let Some(i) = line.find(needle) {
                return (line[..i].chars().count() as u16, y as u16);
            }
        }
        panic!("{needle:?} not on screen:\n{screen}");
    }

    #[tokio::test]
    async fn each_chat_has_its_own_draft() {
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let opts = StartOptions { mode: Some(Mode::Chat), model: Some(("ollama".into(), "m".into())), resume: false };
        let mut app = App::new(cfg, std::env::temp_dir(), opts);
        app.sessions.truncate(1);
        app.cur_mut().push(Message::user("chat A"));
        app.sessions.push(Session::new("ollama", "m", Mode::Chat));
        app.sessions[1].push(Message::user("chat B"));
        let (a, b) = (app.sessions[0].id.clone(), app.sessions[1].id.clone());

        typ(&mut app, "para A");
        app.select(1);
        app.sync_draft();
        assert!(app.input.is_empty(), "B starts with an empty input");
        typ(&mut app, "para B");
        app.select(0);
        app.sync_draft();
        assert_eq!(app.input.text(), "para A");
        let chat = |app: &App, id: &str| app.sessions.iter().find(|s| s.id == id).unwrap().draft.clone();
        assert_eq!(chat(&app, &b), "para B", "kept in its chat");
        assert_eq!(chat(&app, &a), "para A");
        // It is saved with the chat, so a close loses nothing.
        let json = serde_json::to_string(&app.sessions[0]).unwrap();
        assert!(json.contains("\"draft\":\"para A\""), "{json}");
        // The other chat shows that it has a draft.
        let mut term = Terminal::new(TestBackend::new(110, 30)).unwrap();
        assert!(draw(&mut term, &mut app).contains("borrador"));
    }

    #[tokio::test]
    async fn export_a_chat_as_markdown() {
        let dir = std::env::temp_dir().join(format!("syn-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let opts = StartOptions { mode: Some(Mode::Agent), model: Some(("ollama".into(), "m".into())), resume: false };
        let mut app = App::new(cfg, dir.clone(), opts);
        app.sessions.truncate(1);
        assert!(app.slash_command("/export"));
        assert!(app.status_text().unwrap().0.contains("vacío"), "an empty chat is not exported");

        let s = app.cur_mut();
        s.rename("Pan casero");
        s.push(Message::user("¿Cómo hago pan?"));
        let mut a = Message::new(Role::Assistant, "Con harina, agua y sal.");
        a.tool_calls = vec![ToolCall { id: "1".into(), name: "read_file".into(), arguments: r#"{"path":"receta.md"}"#.into() }];
        s.push(a.clone());
        s.push(Message::tool_result(&a.tool_calls[0], "uso ``` en el texto", false));
        assert!(app.slash_command("/export"));
        let text = std::fs::read_to_string(dir.join("chat-pan-casero.md")).unwrap();
        assert!(text.starts_with("# Pan casero\n"), "{text}");
        assert!(text.contains("## Tú\n\n¿Cómo hago pan?") && text.contains("Con harina, agua y sal."), "{text}");
        assert!(text.contains("**⚙ read_file** receta.md") && text.contains("````text\nuso ``` en el texto\n````"), "{text}");
        // A second export doesn't overwrite the first; a name can be given.
        assert!(app.slash_command("/export"));
        assert!(dir.join("chat-pan-casero-2.md").is_file());
        assert!(app.slash_command("/export notas/pan"));
        assert!(app.status_text().unwrap().1, "the folder does not exist: an error is shown");
        assert!(app.slash_command("/export pan"));
        assert!(dir.join("pan.md").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn tasks_panel() {
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let opts = StartOptions { mode: Some(Mode::Agent), model: Some(("ollama".into(), "m".into())), resume: false };
        let mut app = App::new(cfg, std::env::temp_dir(), opts);
        app.sessions.truncate(1);
        let todo = |items: &str| {
            let mut a = Message::new(Role::Assistant, "");
            a.tool_calls = vec![ToolCall { id: "t".into(), name: crate::tools::TODO.into(), arguments: items.into() }];
            a
        };
        app.cur_mut().push(Message::user("haz algo"));
        app.cur_mut().push(todo(r#"{"items":[{"task":"Leer el código","done":true},{"task":"Cambiar main.rs","done":false},{"task":"Probar","done":false}]}"#));
        let mut term = Terminal::new(TestBackend::new(140, 30)).unwrap();
        let screen = draw(&mut term, &mut app);
        assert!(screen.contains("Tareas 1/3") && screen.contains("▸ Cambiar main.rs") && screen.contains("☐ Probar"), "{screen}");
        // Done tasks are crossed out.
        let (x, y) = find_on_screen(&screen, "Leer el código");
        assert!(term.backend().buffer()[(x, y)].modifier.contains(ratatui::style::Modifier::CROSSED_OUT));
        // Too narrow: no panel (the list stays in the chat).
        let mut small = Terminal::new(TestBackend::new(80, 30)).unwrap();
        assert!(!draw(&mut small, &mut app).contains("Tareas 1/3"));
        // ✕ closes it until the agent writes a new list.
        draw(&mut term, &mut app);
        click(&mut app, |h| matches!(h, Hit::CloseTodo));
        assert!(!draw(&mut term, &mut app).contains("Tareas"));
        app.cur_mut().push(todo(r#"{"items":[{"task":"Leer el código","done":true},{"task":"Cambiar main.rs","done":true},{"task":"Probar","done":false}]}"#));
        assert!(draw(&mut term, &mut app).contains("Tareas 2/3"));
    }

    #[tokio::test]
    async fn only_auto_agents_go_to_the_background() {
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let opts = StartOptions { mode: Some(Mode::Agent), model: Some(("ollama".into(), "m".into())), resume: false };
        let mut app = App::new(cfg, std::env::temp_dir(), opts);
        app.sessions.truncate(1);
        app.cur_mut().push(Message::user("haz algo"));
        app.cur_mut().rt.task = Some(tokio::spawn(std::future::pending::<()>()));
        assert!(!app.cur().can_hand_off(), "Ask mode would wait for approvals forever");
        app.cur().set_agent_mode(AgentMode::Auto);
        assert!(app.cur().can_hand_off());
        app.cur_mut().rt.stream = Some(Streaming { shell: Some("ls".into()), ..Default::default() });
        assert!(!app.cur().can_hand_off(), "a !command is not an agent");
        // Idle: the app has nothing to wake up for.
        app.cur_mut().rt.task = None;
        app.status = None;
        assert!(!app.needs_tick());
    }

    #[tokio::test]
    async fn select_to_copy_and_paste_images() {
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let opts = StartOptions { mode: Some(Mode::Chat), model: Some(("ollama".into(), "m".into())), resume: false };
        let mut app = App::new(cfg, std::env::temp_dir(), opts);
        app.sessions.insert(0, Session::new("ollama", "m", Mode::Chat));
        app.current = 0;
        app.cur_mut().push(Message::user("primera línea del usuario"));
        let mut a = Message::new(Role::Assistant, "Hola, soy la respuesta.\n\nSegunda frase aquí.");
        a.model = Some("m".into());
        app.cur_mut().push(a);
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
        let screen = draw(&mut term, &mut app);

        // Drag from "soy" to the end of "Segunda": copied without the left bar.
        let (x0, y0) = find_on_screen(&screen, "soy la");
        let (x1, y1) = find_on_screen(&screen, "Segunda");
        mouse(&mut app, MouseEventKind::Down(MouseButton::Left), x0, y0);
        mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), x1 + 3, y1);
        let screen2 = draw(&mut term, &mut app);
        mouse(&mut app, MouseEventKind::Up(MouseButton::Left), x1 + 6, y1);
        assert_eq!(copied(), "soy la respuesta.\n\nSegunda");
        let buf = term.backend().buffer();
        assert_eq!(buf[(x0, y0)].bg, crate::theme::SELECT, "selection is highlighted");
        assert!(screen2.contains("soy la"));
        assert!(app.status_text().is_some_and(|(t, _)| t.contains("Copiado")));
        // A key press clears it.
        app.on_event(Event::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)));
        assert!(app.selection.is_none());

        // A plain click on "⧉ copiar" still copies the message.
        draw(&mut term, &mut app);
        click(&mut app, |h| matches!(h, Hit::Copy(t) if t.starts_with("Hola")));
        assert!(copied().starts_with("Hola, soy"));

        // Select inside the input.
        app.input.set_text("texto para copiar");
        draw(&mut term, &mut app);
        let r = app.l_input_text;
        mouse(&mut app, MouseEventKind::Down(MouseButton::Left), r.x + 6, r.y);
        mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), r.x + 9, r.y);
        mouse(&mut app, MouseEventKind::Up(MouseButton::Left), r.x + 9, r.y);
        assert_eq!(copied(), "para");
        app.input.clear();

        // Dropping an image file attaches it; dropping another file tags it.
        let dir = std::env::temp_dir().join(format!("synapsis-paste-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let img = dir.join("captura de pantalla.png");
        std::fs::write(&img, b"\x89PNG\r\n\x1a\n0000IHDR").unwrap();
        std::fs::write(dir.join("notas.txt"), "hola").unwrap();
        app.cwd = dir.clone();
        app.input.set_text("mira");
        app.on_event(Event::Paste(format!("'{}'", img.display())));
        app.on_event(Event::Paste(dir.join("notas.txt").display().to_string()));
        assert_eq!(app.input.text(), "mira [Imagen #1] @notas.txt ");
        assert_eq!(app.pending_images.len(), 1);
        let stored = app.pending_images[0].clone();
        assert!(stored.ends_with(".png") && std::path::Path::new(&stored).parent().unwrap().ends_with("synapsis/images"));
        assert_eq!(std::fs::read(&stored).unwrap(), std::fs::read(&img).unwrap());
        let _ = std::fs::remove_file(&stored);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn agent_modes_and_rename() {
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let opts = StartOptions { mode: Some(Mode::Chat), model: Some(("ollama".into(), "m".into())), resume: false };
        let mut app = App::new(cfg, std::env::temp_dir(), opts);
        app.sessions = vec![Session::new("ollama", "m", Mode::Chat), Session::new("ollama", "m", Mode::Chat)];
        app.sessions[1].push(Message::user("otro chat"));
        let mut term = Terminal::new(TestBackend::new(120, 40)).unwrap();

        // In chat mode Tab changes nothing; Shift+Tab goes to the agent and back.
        key(&mut app, KeyCode::Tab);
        assert_eq!((app.cur().mode, app.cur().agent_mode()), (Mode::Chat, AgentMode::Ask));
        key(&mut app, KeyCode::BackTab);
        assert_eq!(app.cur().mode, Mode::Agent);
        for want in [AgentMode::Edits, AgentMode::Plan, AgentMode::Auto, AgentMode::Ask, AgentMode::Edits, AgentMode::Plan] {
            key(&mut app, KeyCode::Tab);
            assert_eq!((app.cur().mode, app.cur().agent_mode()), (Mode::Agent, want));
            assert!(draw(&mut term, &mut app).contains(&format!("Agente · {}", want.label())));
        }
        // While the agent works, Tab goes from Plan to Ask without touching Auto.
        app.cur_mut().rt.task = Some(tokio::spawn(std::future::pending()));
        key(&mut app, KeyCode::Tab);
        assert_eq!(app.cur().agent_mode(), AgentMode::Ask);
        app.cur_mut().rt.task.take().unwrap().abort();
        // Modes belong to their chat, and commands work from chat mode too.
        assert_eq!(app.sessions[1].agent_mode(), AgentMode::Ask);
        key(&mut app, KeyCode::BackTab);
        app.slash_command("/plan");
        assert_eq!((app.cur().mode, app.cur().agent_mode()), (Mode::Agent, AgentMode::Plan));
        app.slash_command("/plan");
        assert_eq!(app.cur().agent_mode(), AgentMode::Ask);

        // Messages tell the model when plan mode starts and ends, once.
        let sent = |app: &mut App, mode: AgentMode| {
            app.cur().set_agent_mode(mode);
            app.input.set_text("haz algo");
            app.send();
            app.stop(app.current);
            app.cur().messages.iter().rev().find(|m| m.role == Role::User).unwrap().plan
        };
        assert_eq!(sent(&mut app, AgentMode::Ask), None);
        assert_eq!(sent(&mut app, AgentMode::Plan), Some(true));
        assert_eq!(sent(&mut app, AgentMode::Ask), Some(false));
        assert_eq!(sent(&mut app, AgentMode::Ask), None);
        let wire = crate::llm::prepare_history(&app.cur().messages);
        assert!(wire.iter().any(|m| m.content.starts_with(agent::PLAN_ON) && m.content.ends_with("haz algo")));

        // F2: edit the name, Enter saves, Esc cancels. Approval-like keys are just text.
        assert_eq!(app.cur().title, "haz algo");
        key(&mut app, KeyCode::F(2));
        app.on_event(Event::Key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)));
        typ(&mut app, "  Mi proyecto ñ ");
        let screen = draw(&mut term, &mut app);
        assert!(screen.contains("Renombrar chat") && screen.contains("Mi proyecto ñ"));
        key(&mut app, KeyCode::Enter);
        assert_eq!((app.cur().title.as_str(), app.cur().renamed), ("Mi proyecto ñ", true));
        assert!(app.input.is_empty());
        key(&mut app, KeyCode::F(2));
        typ(&mut app, "zzz");
        key(&mut app, KeyCode::Esc);
        assert_eq!(app.cur().title, "Mi proyecto ñ");
        // Pasted text stays on one line and within the limit.
        key(&mut app, KeyCode::F(2));
        app.on_event(Event::Paste(format!("\n{}", "x y\n".repeat(100))));
        key(&mut app, KeyCode::Enter);
        assert!(app.cur().title.chars().count() <= MAX_TITLE && !app.cur().title.contains('\n'));
        // An empty name goes back to the automatic one; /rename takes it inline.
        app.cur_mut().rename("");
        assert_eq!((app.cur().title.as_str(), app.cur().renamed), ("haz algo", false));
        app.slash_command("/rename Con comando");
        assert_eq!(app.cur().title, "Con comando");

        // ✎ in the sidebar, and a double click on another chat.
        draw(&mut term, &mut app);
        click(&mut app, |h| matches!(h, Hit::RenameSession(0)));
        assert!(matches!(app.modal, Modal::Rename(_)));
        draw(&mut term, &mut app);
        click(&mut app, |h| matches!(h, Hit::RenameSubmit));
        assert!(matches!(app.modal, Modal::None));
        draw(&mut term, &mut app);
        click(&mut app, |h| matches!(h, Hit::SelectSession(1)));
        assert!(app.current == 1 && matches!(app.modal, Modal::None));
        draw(&mut term, &mut app);
        click(&mut app, |h| matches!(h, Hit::SelectSession(1)));
        assert!(matches!(&app.modal, Modal::Rename(r) if r.target == RenameTarget::Title(app.sessions[1].id.clone())));
        key(&mut app, KeyCode::Esc);

        // A named empty chat is kept: "new chat" does not reuse it.
        app.new_session();
        app.cur_mut().rename("Vacío con nombre");
        app.new_session();
        assert_eq!(app.sessions.len(), 4);
        assert!(app.cur().title.is_empty());
    }

    /// App with a blank current chat and one chat per title, the first the most recent.
    fn app_with_chats(titles: &[&str]) -> App {
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let opts = StartOptions { mode: Some(Mode::Chat), model: Some(("ollama".into(), "m".into())), resume: false };
        let mut app = App::new(cfg, std::env::temp_dir(), opts);
        app.state = State::default();
        app.sessions = vec![Session::new("ollama", "m", Mode::Chat)];
        for (i, t) in titles.iter().enumerate() {
            let mut s = Session::new("ollama", "m", Mode::Chat);
            s.push(Message::user(*t));
            s.updated_at -= chrono::Duration::minutes(i as i64);
            app.sessions.push(s);
        }
        app.sidebar_visible = true;
        app
    }

    fn ctrl(app: &mut App, c: char) {
        app.on_event(Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)));
    }

    #[tokio::test]
    async fn resume_a_chat() {
        let mut term = Terminal::new(TestBackend::new(120, 40)).unwrap();
        let mut app = app_with_chats(&["Receta de pan", "Informe mensual", "Viaje a Oaxaca"]);
        app.set_group(&app.sessions[2].id.clone(), "Trabajo");

        // Ctrl+R and Enter: back to the last chat. The blank one is never listed.
        ctrl(&mut app, 'r');
        assert_eq!(app.resume_entries(), [1, 2, 3]);
        key(&mut app, KeyCode::Enter);
        assert!(app.current == 1 && matches!(app.modal, Modal::None));
        // The order is by date, not by position; the current chat is left out.
        app.sessions[3].updated_at = chrono::Local::now() + chrono::Duration::minutes(1);
        app.slash_command("/continue");
        assert_eq!(app.resume_entries(), [3, 2]);
        ctrl(&mut app, 'r');
        key(&mut app, KeyCode::Down);
        assert!(matches!(&app.modal, Modal::Resume(p) if p.sel == 1));
        key(&mut app, KeyCode::Esc);
        assert_eq!(app.current, 1);
        // Search by title or group, and click.
        app.slash_command("/resume");
        typ(&mut app, "TRABA");
        assert_eq!(app.resume_entries(), [2]);
        let screen = draw(&mut term, &mut app);
        assert!(screen.contains("Continuar un chat") && screen.contains("● Trabajo"));
        click(&mut app, |h| matches!(h, Hit::ResumeEntry(2)));
        assert!(app.current == 2 && matches!(app.modal, Modal::None));
        // No match: Enter does nothing.
        ctrl(&mut app, 'r');
        typ(&mut app, "zzz");
        assert!(draw(&mut term, &mut app).contains("Ningún chat coincide"));
        key(&mut app, KeyCode::Enter);
        assert!(app.current == 2 && matches!(app.modal, Modal::Resume(_)));
        key(&mut app, KeyCode::Esc);
        assert!(app.input.is_empty());

        let mut empty = app_with_chats(&[]);
        ctrl(&mut empty, 'r');
        assert!(matches!(empty.modal, Modal::None) && empty.status_text().is_some());
    }

    #[tokio::test]
    async fn chat_groups() {
        let mut term = Terminal::new(TestBackend::new(120, 40)).unwrap();
        let mut app = app_with_chats(&["uno", "dos", "tres"]);
        let chats = |rows: Vec<Row>| rows.into_iter().filter(|r| matches!(r, Row::Chat(_))).collect::<Vec<_>>();
        assert_eq!(app.sidebar_rows(), [Row::Chat(0), Row::Chat(1), Row::Chat(2), Row::Chat(3)]);

        // F3 types a new group; its name is tidied.
        app.select(2);
        key(&mut app, KeyCode::F(3));
        typ(&mut app, "  Trabajo   fijo ");
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.sessions[2].group, "Trabajo fijo");
        // Same group with other capitals; another group with another color.
        app.select(3);
        app.slash_command("/group trabajo FIJO");
        assert_eq!(app.sessions[3].group, "Trabajo fijo");
        app.select(1);
        app.slash_command("/grupo Casa");
        assert_ne!(app.group_color("Casa"), app.group_color("Trabajo fijo"));
        let rows = [
            Row::Group("Casa".into()),
            Row::Chat(1),
            Row::Group("Trabajo fijo".into()),
            Row::Chat(2),
            Row::Chat(3),
            Row::Group("".into()),
            Row::Chat(0),
        ];
        assert_eq!(app.sidebar_rows(), rows);
        let screen = draw(&mut term, &mut app);
        assert!(screen.contains("● Casa") && screen.contains("● Trabajo fijo") && !screen.contains("Sin grupo"));

        // Alt+arrows follow what is on screen.
        let mut seen = vec![app.current];
        for _ in 0..4 {
            app.on_event(Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::ALT)));
            seen.push(app.current);
        }
        assert_eq!(seen, [1, 2, 3, 0, 0]);
        app.on_event(Event::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::ALT)));
        assert_eq!(app.current, 3);

        // A click on the dot changes the color only.
        let color = app.group_color("Casa");
        click(&mut app, |h| matches!(h, Hit::GroupColor(g) if g == "Casa"));
        assert!(app.group_color("Casa") != color && matches!(app.modal, Modal::None));
        for _ in 1..GROUP_COLORS.len() {
            app.cycle_group_color("Casa");
        }
        assert_eq!(app.group_color("Casa"), color);

        // In the dialog, Tab goes through the groups and a click chooses one.
        app.select(0);
        key(&mut app, KeyCode::F(3));
        key(&mut app, KeyCode::Tab);
        key(&mut app, KeyCode::Tab);
        assert!(matches!(&app.modal, Modal::Rename(r) if r.field.text() == "Trabajo fijo"));
        assert!(draw(&mut term, &mut app).contains("Grupo del chat"));
        click(&mut app, |h| matches!(h, Hit::PickGroup(g) if g == "Casa"));
        assert_eq!(app.sessions[0].group, "Casa");
        // A grouped empty chat is kept: "new chat" does not reuse it.
        app.new_session();
        assert_eq!(app.sessions.len(), 5);

        // Rename from the title keeps the color; also when only the capitals change.
        hover_group(&mut term, &mut app, "Casa");
        click(&mut app, |h| matches!(h, Hit::RenameGroup(g) if g == "Casa"));
        assert!(matches!(&app.modal, Modal::Rename(r) if r.target == RenameTarget::Group("Casa".into())));
        ctrl(&mut app, 'u');
        typ(&mut app, "CASA");
        key(&mut app, KeyCode::Enter);
        assert_eq!((app.groups(), app.group_color("CASA")), (vec!["CASA".into(), "Trabajo fijo".into()], color));
        // A name already taken joins both groups; an empty one undoes it. No chat is lost.
        app.rename_group("CASA", "trabajo fijo");
        assert_eq!(app.groups(), ["Trabajo fijo"]);
        assert_eq!(app.state.group_colors.len(), 1);
        app.rename_group("Trabajo fijo", "");
        assert!(app.groups().is_empty() && app.state.group_colors.is_empty());
        assert_eq!(chats(app.sidebar_rows()).len(), 5);

        // Deleting the last chat of a group forgets its color.
        app.slash_command(&format!("/group {}", "x".repeat(80)));
        assert_eq!(app.cur().group.chars().count(), MAX_GROUP);
        app.delete_session(app.current);
        assert!(app.state.group_colors.is_empty());
    }

    /// Put the pointer on the title of a group, which shows its ✎.
    fn hover_group(term: &mut Terminal<TestBackend>, app: &mut App, group: &str) {
        draw(term, app);
        let r = app.hits.iter().find(|(_, h)| matches!(h, Hit::FoldGroup(g) if g == group)).unwrap().0;
        mouse(app, MouseEventKind::Moved, r.x + 8, r.y);
        assert!(draw(term, app).contains('✎'));
    }

    #[tokio::test]
    async fn fold_groups() {
        let mut term = Terminal::new(TestBackend::new(120, 40)).unwrap();
        let mut app = app_with_chats(&["uno", "dos", "tres", "cuatro"]);
        for (i, g) in [(1, "Casa"), (2, "Casa"), (3, "Trabajo")] {
            let id = app.sessions[i].id.clone();
            app.set_group(&id, g);
        }
        let shown = |app: &App| {
            let chat = |r| if let Row::Chat(i) = r { Some(i) } else { None };
            app.sidebar_rows().into_iter().filter_map(chat).collect::<Vec<_>>()
        };
        app.select(3);
        assert!(draw(&mut term, &mut app).contains("▾ ● Casa"));
        click(&mut app, |h| matches!(h, Hit::FoldGroup(g) if g == "Casa"));
        assert_eq!(shown(&app), [3, 0, 4]);
        assert!(draw(&mut term, &mut app).contains("▸ ● Casa (2)"));
        // A hidden chat that has news shows it on the title.
        app.sessions[1].rt.unread = true;
        assert!(draw(&mut term, &mut app).contains("▸ ● Casa (2) ●"));

        // Alt+arrows skip hidden chats, and leave from the current one even if it is hidden.
        let step = |app: &mut App, k| {
            app.on_event(Event::Key(KeyEvent::new(k, KeyModifiers::ALT)));
            app.current
        };
        assert_eq!(step(&mut app, KeyCode::Up), 3);
        app.select(2);
        assert_eq!(shown(&app), [3, 0, 4]);
        assert_eq!(step(&mut app, KeyCode::Down), 3);

        // A renamed group stays folded; a group that is gone is forgotten.
        hover_group(&mut term, &mut app, "Casa");
        app.rename_group("Casa", "Hogar");
        assert!(app.state.folded.iter().eq(["Hogar"]));
        app.fold_group("Hogar");
        assert_eq!(shown(&app), [1, 2, 3, 0, 4]);
        app.fold_group("Hogar");
        app.rename_group("Hogar", "");
        assert!(app.state.folded.is_empty());
        assert_eq!(shown(&app).len(), 5);

        // With every group folded and narrow panels it still draws.
        app.fold_group("Trabajo");
        app.select(3);
        for w in [40, 60, 100] {
            let mut term = Terminal::new(TestBackend::new(w, 9)).unwrap();
            draw(&mut term, &mut app);
        }
    }

    #[tokio::test]
    async fn sidebar_keeps_the_current_chat_visible() {
        let titles: Vec<String> = (0..20).map(|i| format!("chat{i:02}")).collect();
        let mut app = app_with_chats(&titles.iter().map(|t| t.as_str()).collect::<Vec<_>>());
        for i in 1..=20 {
            let id = app.sessions[i].id.clone();
            app.set_group(&id, ["A", "B", ""][i % 3]);
        }
        for height in [9, 10, 15] {
            let mut term = Terminal::new(TestBackend::new(100, height)).unwrap();
            let order = app.sidebar_rows();
            for row in order.iter().chain(order.iter().rev()) {
                let Row::Chat(i) = *row else { continue };
                app.select(i);
                draw(&mut term, &mut app);
                assert!(app.hits.iter().any(|(_, h)| matches!(h, Hit::SelectSession(n) if *n == i)), "{i} at {height}");
            }
            // The wheel can leave it behind, and reaches the last row.
            app.select(order.iter().find_map(|r| if let Row::Chat(i) = r { Some(*i) } else { None }).unwrap());
            for _ in 0..40 {
                draw(&mut term, &mut app);
                let r = app.l_sidebar;
                mouse(&mut app, MouseEventKind::ScrollDown, r.x + 2, r.y + 3);
            }
            draw(&mut term, &mut app);
            let Some(Row::Chat(last)) = order.last() else { panic!() };
            assert!(app.hits.iter().any(|(_, h)| matches!(h, Hit::SelectSession(n) if n == last)));
        }
        // A new chat goes below the groups, in view.
        let mut term = Terminal::new(TestBackend::new(100, 12)).unwrap();
        app.sessions[0].push(Message::user("ya no está vacío"));
        app.select(1);
        app.new_session();
        assert!(draw(&mut term, &mut app).contains("Nuevo chat  "));
        assert!(app.hits.iter().any(|(_, h)| matches!(h, Hit::SelectSession(0))));
    }

    /// OpenAI-compatible server that answers each request with the next reply
    /// (`!` first: HTTP 500), and the bodies it received.
    pub(crate) async fn fake_model(replies: &[&str]) -> (String, std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", server.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (log, replies) = (seen.clone(), replies.iter().map(|r| r.to_string()).collect::<Vec<_>>());
        tokio::spawn(async move {
            for reply in replies {
                let (mut s, _) = server.accept().await.unwrap();
                let (mut got, mut buf) = (Vec::new(), [0; 4096]);
                let body = loop {
                    let n = s.read(&mut buf).await.unwrap();
                    got.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&got).to_string();
                    if let Some((_, body)) = text.split_once("\r\n\r\n")
                        && let Ok(v) = serde_json::from_str(body)
                    {
                        break v;
                    }
                };
                log.lock().unwrap().push(body);
                let (status, out) = match reply.strip_prefix('!') {
                    Some(e) => ("500 Error", e.to_string()),
                    None => {
                        let v = serde_json::json!({
                            "choices": [{"delta": {"content": reply}, "finish_reason": "stop"}],
                            "usage": {"prompt_tokens": 26300, "completion_tokens": 214},
                        });
                        ("200 OK", format!("data: {v}\n\ndata: [DONE]\n\n"))
                    }
                };
                let head = format!("HTTP/1.1 {status}\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", out.len());
                s.write_all((head + &out).as_bytes()).await.unwrap();
            }
        });
        (url, seen)
    }

    async fn wait_answer(app: &mut App) {
        while app.cur().busy() {
            let ev = tokio::time::timeout(Duration::from_secs(10), app.rx.recv()).await.unwrap().unwrap();
            app.on_app_event(ev);
        }
    }

    /// Handle events until the name asked of the model arrives (others, like the model
    /// list, may come first).
    async fn wait_title(app: &mut App) {
        loop {
            let ev = tokio::time::timeout(Duration::from_secs(10), app.rx.recv()).await.unwrap().unwrap();
            let title = matches!(ev, AppEvent::Title { .. });
            app.on_app_event(ev);
            if title {
                return;
            }
        }
    }

    #[tokio::test]
    async fn english() {
        use crate::lang::{self, Lang};
        let mut app = app_with_chats(&["uno"]);
        let mut term = Terminal::new(TestBackend::new(140, 45)).unwrap();
        // /language without a name goes to the other one, and is kept for next time.
        app.slash_command("/language");
        assert!(lang::en() && app.state.language == "en");
        let screen = draw(&mut term, &mut app);
        assert!(screen.contains("Write a message") && screen.contains("? help") && screen.contains("context –/32k"), "{screen}");
        assert!(!screen.contains("Escribe") && !screen.contains("ayuda"), "{screen}");
        assert_eq!(app.status_text().map(|s| s.0), Some("Language: English".into()));
        // A message with data, and the help.
        app.set_agent_mode(AgentMode::Auto);
        assert!(app.status_text().is_some_and(|(t, _)| t == "Agent · Auto: edits and runs commands without asking"));
        key(&mut app, KeyCode::F(1));
        let screen = draw(&mut term, &mut app);
        println!("{screen}");
        assert!(screen.contains("Help · synapsis") && screen.contains("Rename the chat") && screen.contains("/language"));
        key(&mut app, KeyCode::Esc);
        // The commands menu, with their arguments in English.
        typ(&mut app, "/con");
        let screen = draw(&mut term, &mut app);
        assert!(screen.contains("/connect [provider]") && screen.contains("Add a provider"), "{screen}");
        app.input.clear();
        // And back: by name too.
        app.slash_command("/idioma es");
        assert!(!lang::en() && app.state.language == "es");
        assert!(draw(&mut term, &mut app).contains("Escribe un mensaje"));
        app.slash_command("/language fr");
        assert!(app.status_text().is_some_and(|(t, err)| err && t.contains("fr")));
        lang::set(Lang::Es);
    }

    #[tokio::test]
    async fn context_indicator() {
        let (url, _) = fake_model(&["Hola.", "Resumen del chat."]).await;
        let mut app = app_with_chats(&[]);
        app.cfg.auto_title = false;
        let mut p = app.cfg.provider("ollama").unwrap().clone();
        (p.kind, p.base_url) = (crate::config::ProviderKind::Openai, url);
        app.clients.insert("ollama".into(), Client::new(p));
        let mut term = Terminal::new(TestBackend::new(160, 30)).unwrap();

        // Ollama's window is the num_ctx it is sent; nothing used before an answer.
        assert_eq!(app.context_window("ollama", "m"), Some(32768));
        assert!(draw(&mut term, &mut app).contains("contexto –/32k"));
        // What the model read and wrote at the last answer.
        app.input.set_text("hola");
        app.send();
        wait_answer(&mut app).await;
        assert_eq!(app.cur().context, 26514);
        let screen = draw(&mut term, &mut app);
        println!("{screen}");
        assert!(screen.contains("contexto 26k/32k · 80% · /compact"), "{screen}");
        // After a summary the model reads only the summary.
        app.slash_command("/compact");
        wait_answer(&mut app).await;
        assert_eq!(app.cur().context, 214);
        assert!(draw(&mut term, &mut app).contains("contexto 214/32k · 0%"));

        // The size a server gives, or `context` in the provider's config.
        app.remember_contexts("lmstudio", vec![("grande".into(), Some(200_000)), ("otro".into(), None)]);
        assert_eq!(app.context_window("lmstudio", "grande"), Some(200_000));
        assert_eq!(app.context_window("lmstudio", "otro"), None);
        let lm = app.cfg.providers.iter_mut().find(|p| p.name == "lmstudio").unwrap();
        lm.context = Some(8192);
        assert_eq!(app.context_window("lmstudio", "grande"), Some(8192));

        use crate::ui::context_label;
        assert_eq!(context_label(0, None).0, "");
        assert_eq!(context_label(1234, None).0, "contexto 1.2k");
        assert_eq!(context_label(31_500, Some(32_768)), ("contexto 31k/32k · 96% · /compact".into(), crate::theme::RED));
        assert_eq!(context_label(150_000, Some(1_000_000)).0, "contexto 150k/1M · 15%");
    }

    #[tokio::test]
    async fn chat_titles() {
        let replies = ["Mezcla harina y agua.", "«Recetas de pan».", "Unos días.", "Pan de masa madre", "!roto"];
        let (url, seen) = fake_model(&replies).await;
        let mut app = app_with_chats(&[]);
        let mut p = app.cfg.provider("ollama").unwrap().clone();
        (p.kind, p.base_url) = (crate::config::ProviderKind::Openai, url);
        app.clients.insert("ollama".into(), Client::new(p));
        let status = |app: &App| app.status.as_ref().map(|s| s.0.clone()).unwrap_or_default();

        // Nothing to name yet.
        app.slash_command("/title");
        assert!(status(&app).contains("Todavía"));

        // Meanwhile the first sentence; after the first answer, the model's name.
        app.input.set_text("hola, quiero hacer pan en casa");
        app.send();
        assert_eq!(app.cur().title, "hola, quiero hacer pan en casa");
        wait_answer(&mut app).await;
        wait_title(&mut app).await;
        assert_eq!((app.cur().title.as_str(), app.cur().renamed), ("Recetas de pan", false));
        let asked = seen.lock().unwrap()[1].clone();
        assert!(asked.to_string().contains("short title") && asked.to_string().contains("pan en casa"));
        assert!(asked["tools"].is_null() || asked["tools"].as_array().unwrap().is_empty());

        // Only after the first answer.
        app.input.set_text("¿cuánto tarda la masa madre?");
        app.send();
        wait_answer(&mut app).await;
        app.slash_command("/titulo");
        wait_title(&mut app).await;
        assert_eq!(seen.lock().unwrap().len(), 4, "no name after the second answer");

        // `/title` proposes; it changes only when accepted.
        assert_eq!(app.cur().title, "Recetas de pan");
        let Modal::Rename(r) = &app.modal else { panic!("rename dialog") };
        assert_eq!(r.field.text(), "Pan de masa madre");
        app.on_event(Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)));
        assert_eq!((app.cur().title.as_str(), app.cur().renamed), ("Pan de masa madre", true));

        // If it fails, it says so and nothing changes.
        app.slash_command("/title");
        wait_title(&mut app).await;
        assert!(status(&app).contains("No se pudo sugerir") && matches!(app.modal, Modal::None));
        assert_eq!(app.cur().title, "Pan de masa madre");
    }

    #[tokio::test]
    async fn retry_and_compact() {
        let mut term = Terminal::new(TestBackend::new(120, 40)).unwrap();
        let (url, seen) = fake_model(&["mala", "buena", "!roto", "Le gusta el té.", "tres"]).await;
        let mut app = app_with_chats(&["otro"]);
        app.cfg.auto_title = false;
        let mut p = app.cfg.provider("ollama").unwrap().clone();
        (p.kind, p.base_url) = (crate::config::ProviderKind::Openai, url);
        app.clients.insert("ollama".into(), Client::new(p));
        let texts = |app: &App| app.cur().messages.iter().map(|m| m.content.clone()).collect::<Vec<_>>();
        let sent = |n: usize| seen.lock().unwrap()[n]["messages"].clone();

        // Nothing to repeat or summarize yet.
        app.slash_command("/retry");
        app.slash_command("/compact");
        assert!(!app.cur().busy() && app.cur().messages.is_empty());

        app.input.set_text("hola");
        app.send();
        app.slash_command("/retry");
        assert_eq!(app.cur().messages.len(), 1, "not while it answers");
        wait_answer(&mut app).await;
        assert_eq!(texts(&app), ["hola", "mala"]);
        // The answer is replaced, with the model chosen now; a later `!command` stays.
        app.cur_mut().push(Message::shell("ls", "a.txt".into(), Some(0)));
        app.cur_mut().model = "otro-modelo".into();
        app.slash_command("/retry");
        wait_answer(&mut app).await;
        assert_eq!(texts(&app), ["hola", "a.txt", "buena"]);
        assert_eq!(seen.lock().unwrap()[1]["model"], "otro-modelo");
        assert!(!sent(1).to_string().contains("mala"));

        // If the summary fails, the chat stays as it was.
        app.slash_command("/compact");
        wait_answer(&mut app).await;
        assert!(app.cur().messages.iter().all(|m| !m.summary) && app.cur().messages.last().unwrap().is_error);
        app.slash_command("/compact");
        wait_answer(&mut app).await;
        assert!(sent(3).to_string().contains("buena"));
        assert!(app.cur().messages.last().unwrap().summary && texts(&app)[0] == "hola");
        let screen = draw(&mut term, &mut app);
        assert!(screen.contains("Resumen del chat") && !screen.contains("gusta el té") && screen.contains("buena"));
        let at = app.cur().messages.len() - 1;
        click(&mut app, |h| matches!(h, Hit::ToggleExpand(i) if *i == at));
        assert!(draw(&mut term, &mut app).contains("Le gusta el té."));
        // Right after a summary there is no answer to repeat, nor anything new to summarize.
        let n = app.cur().messages.len();
        app.slash_command("/retry");
        app.slash_command("/compact");
        assert!(!app.cur().busy() && app.cur().messages.len() == n);

        // From now on only the summary and what follows are sent.
        app.input.set_text("sigue");
        app.send();
        wait_answer(&mut app).await;
        let last = sent(4).to_string();
        assert!(last.contains("Le gusta el té.") && last.contains("sigue") && !last.contains("buena"), "{last}");
        // It survives being saved, and older versions ignore the mark.
        let json = serde_json::to_string(app.cur()).unwrap();
        assert!(serde_json::from_str::<Session>(&json).unwrap().messages[at].summary);
        assert!(!serde_json::to_string(&Message::user("x")).unwrap().contains("summary"));
    }

    #[tokio::test]
    async fn retries_and_auto_compact() {
        use crate::llm::prepare_history;
        let (url, seen) = fake_model(&["!ocupado", "Hola.", "Resumen: saludos.", "Sigo."]).await;
        let mut app = app_with_chats(&[]);
        app.cfg.auto_title = false;
        let mut p = app.cfg.provider("ollama").unwrap().clone();
        (p.kind, p.base_url) = (crate::config::ProviderKind::Openai, url);
        app.clients.insert("ollama".into(), Client::new(p));
        let texts = |app: &App| app.cur().messages.iter().map(|m| m.content.clone()).collect::<Vec<_>>();

        // A server error before anything arrives: it waits and tries again.
        app.input.set_text("hola");
        app.send();
        wait_answer(&mut app).await;
        let t = texts(&app);
        assert!(t[1].starts_with("Reintentando en 2 s (HTTP 500)") && t[2] == "Hola.", "{t:?}");

        // Nearly full: it summarizes first, then sends the message.
        app.cur_mut().context = 30_000;
        app.input.set_text("más");
        app.send();
        wait_answer(&mut app).await;
        let t = texts(&app);
        assert!(t[3].contains("casi lleno") && app.cur().messages[4].summary, "{t:?}");
        assert_eq!(&t[5..], ["más", "Sigo."]);
        let last = seen.lock().unwrap()[3]["messages"].to_string();
        assert!(last.contains("Resumen: saludos.") && last.contains("más") && !last.contains("Hola."), "{last}");
        assert!(prepare_history(&app.cur().messages).iter().all(|m| !m.content.contains("casi lleno")));
    }

    #[tokio::test]
    async fn queue_a_message_while_the_agent_works() {
        let (url, seen) = fake_model(&["Primero esto.", "Vale, también lo otro."]).await;
        let mut app = app_with_chats(&[]);
        app.cfg.auto_title = false;
        let mut p = app.cfg.provider("ollama").unwrap().clone();
        (p.kind, p.base_url) = (crate::config::ProviderKind::Openai, url);
        app.clients.insert("ollama".into(), Client::new(p));
        app.set_mode(Mode::Agent);
        app.input.set_text("haz algo");
        app.send();
        assert!(app.cur().busy());
        // Its answer arrives; the turn is not over yet.
        while app.cur().messages.len() < 2 {
            let ev = tokio::time::timeout(Duration::from_secs(10), app.rx.recv()).await.unwrap().unwrap();
            app.on_app_event(ev);
        }
        // While it works, a message waits in the queue instead of being refused.
        app.input.set_text("y luego lo otro");
        app.send();
        assert!(app.input.is_empty() && app.status_text().unwrap().0.contains("En cola"));
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
        assert!(draw(&mut term, &mut app).contains("en cola: y luego lo otro"));
        // Its answer had no tools, so the queued message starts a new turn right after.
        wait_answer(&mut app).await;
        let t: Vec<String> = app.cur().messages.iter().map(|m| m.content.clone()).collect();
        assert_eq!(t, ["haz algo", "Primero esto.", "y luego lo otro", "Vale, también lo otro."]);
        let last = seen.lock().unwrap()[1]["messages"].to_string();
        assert!(last.contains("y luego lo otro"), "{last}");
        // In chat mode it still waits.
        app.set_mode(Mode::Chat);
        app.cur_mut().rt.task = Some(tokio::spawn(std::future::pending::<()>()));
        app.input.set_text("otra");
        app.send();
        assert!(app.status_text().unwrap().1 && app.input.text() == "otra");
    }

    #[tokio::test]
    async fn btw_side_question() {
        let (url, seen) = fake_model(&["Es **Rust**."]).await;
        let mut app = app_with_chats(&[]);
        let mut p = app.cfg.provider("ollama").unwrap().clone();
        (p.kind, p.base_url) = (crate::config::ProviderKind::Openai, url);
        app.clients.insert("ollama".into(), Client::new(p));
        app.cur_mut().push(Message::user("hablemos del proyecto synapsis"));
        app.cur_mut().push(Message::new(Role::Assistant, "Claro."));
        app.input.set_text("/btw ¿en qué lenguaje está?");
        app.send();
        // Other events (the list of models) may come first.
        while let Modal::Btw(Btw { answer: None, .. }) = app.modal {
            let ev = tokio::time::timeout(Duration::from_secs(10), app.rx.recv()).await.unwrap().unwrap();
            app.on_app_event(ev);
        }
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
        let screen = draw(&mut term, &mut app);
        assert!(screen.contains("Pregunta de paso") && screen.contains("¿en qué lenguaje está?") && screen.contains("Es Rust."), "{screen}");
        // The chat goes with it as context, but nothing of it stays in the chat.
        let sent = seen.lock().unwrap()[0]["messages"].to_string();
        assert!(sent.contains("hablemos del proyecto synapsis") && sent.contains("Side question"), "{sent}");
        assert_eq!(app.cur().messages.len(), 2);
        key(&mut app, KeyCode::Esc);
        assert!(matches!(app.modal, Modal::None));
    }

    #[tokio::test]
    async fn undo_agent_changes() {
        use crate::llm::prepare_history;
        let dir = std::env::temp_dir().join(format!("synapsis-undo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = app_with_chats(&[]);
        app.cwd = dir.clone();
        let (a, new) = (dir.join("a.txt"), dir.join("nuevo.txt"));
        std::fs::write(&a, "viejo").unwrap();
        // What the agent sends before it edits a file, and what it writes.
        let id = app.cur().id.clone();
        app.cur_mut().rt.run = 7;
        app.cur_mut().rt.task = Some(tokio::spawn(std::future::pending::<()>()));
        for (path, before) in [(&a, Some(b"viejo".to_vec())), (&new, None), (&a, Some(b"intermedio".to_vec()))] {
            app.on_app_event(AppEvent::Run { session: id.clone(), run: 7, ev: RunEvent::Backup(path.clone(), before) });
        }
        std::fs::write(&a, "nuevo").unwrap();
        std::fs::write(&new, "x").unwrap();
        app.slash_command("/undo");
        assert!(a.exists() && app.status_text().is_some_and(|(t, _)| t.contains("Espera")), "not while it works");
        app.cur_mut().rt.task.take().unwrap().abort();

        app.slash_command("/undo");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "viejo");
        assert!(!new.exists());
        let notice = app.cur().messages.last().unwrap().content.clone();
        assert!(notice.starts_with("↶ Deshecho: a.txt, nuevo.txt."), "{notice}");
        app.slash_command("/deshacer");
        assert!(app.status_text().is_some_and(|(t, _)| t.contains("No hay cambios")));

        // The model hears about it with the next message.
        app.input.set_text("sigue");
        app.send();
        let m = app.cur().messages.iter().rev().find(|m| m.role == Role::User).unwrap().clone();
        app.stop(app.current);
        assert_eq!(m.undone, ["a.txt", "nuevo.txt"]);
        let sent = prepare_history(&app.cur().messages);
        assert!(sent.iter().any(|m| m.content.starts_with("[The user undid your file changes in: a.txt, nuevo.txt.")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn retry_updates_the_plan_notice() {
        let mut app = app_with_chats(&[]);
        app.cur_mut().mode = Mode::Agent;
        app.cur().set_agent_mode(AgentMode::Plan);
        app.input.set_text("haz algo");
        app.send();
        app.stop(app.current);
        assert_eq!(app.cur().messages[0].plan, Some(true));
        app.cur().set_agent_mode(AgentMode::Ask);
        app.slash_command("/retry");
        app.stop(app.current);
        assert_eq!(app.cur().messages[0].plan, None);
        // After a summary the model no longer knows about plan mode: nothing to undo.
        let mut plan = Message::user("a");
        plan.plan = Some(true);
        let mut summary = Message::user("b");
        summary.summary = true;
        app.cur_mut().messages = vec![plan, summary];
        assert_eq!(app.plan_notice(1), Some(false));
        assert_eq!(app.plan_notice(2), None);
    }

    #[tokio::test]
    async fn each_chat_has_its_folder() {
        let base = std::env::temp_dir().join(format!("synapsis-dirs-{}", std::process::id()));
        std::fs::create_dir_all(base.join("bin")).unwrap();
        let usr = real_path(&base).unwrap();
        let bin = usr.join("bin");
        let (usr_s, bin_s) = (usr.to_str().unwrap(), bin.to_str().unwrap());
        let mut app = app_with_chats(&["viejo", "borrado"]);
        app.change_dir(usr_s);
        assert_eq!(app.cur().cwd, usr_s);
        app.cur_mut().push(Message::user("en usr"));
        // A new chat starts where you are, and keeps its own folder after that.
        app.new_session();
        assert_eq!(app.cur().cwd, usr_s);
        app.change_dir("bin");
        assert_eq!(app.cwd, bin);
        app.select(1);
        assert_eq!((app.cwd.to_str().unwrap(), app.cur().title.as_str()), (usr_s, "en usr"));
        app.select(0);
        assert_eq!(app.cwd, bin);
        // Chats from older versions have none: stay, and take this one when used.
        app.select(2);
        assert_eq!((app.cwd.to_str().unwrap(), app.cur().cwd.as_str()), (bin_s, ""));
        app.input.set_text("hola");
        app.send();
        app.stop(app.current);
        assert_eq!(app.cur().cwd, bin_s);
        // A folder that is gone is reported, and the current one is used.
        app.sessions[3].cwd = "/no/existe".into();
        app.select(3);
        assert_eq!(app.cwd, bin);
        assert!(app.status_text().is_some_and(|(t, err)| err && t.contains("/no/existe")));
        // Deleting a chat lands in the folder of the next one.
        let at = app.sessions.iter().position(|s| s.cwd == usr_s).unwrap();
        app.sessions.truncate(4);
        app.sessions.swap(at, 2);
        app.delete_session(3);
        assert_eq!((app.cur().cwd.as_str(), app.cwd.to_str().unwrap()), (usr_s, usr_s));
        let _ = std::env::set_current_dir(std::env::temp_dir());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn themes() {
        let mut term = Terminal::new(TestBackend::new(120, 40)).unwrap();
        let mut app = app_with_chats(&["uno"]);
        app.set_group(&app.sessions[1].id.clone(), "Casa");
        app.theme = 0;
        draw(&mut term, &mut app);
        let base = term.backend().buffer().clone();

        // The arrows preview it, Esc goes back, Enter keeps it.
        app.slash_command("/theme");
        key(&mut app, KeyCode::Down);
        assert!(draw(&mut term, &mut app).contains("Catppuccin"));
        key(&mut app, KeyCode::Esc);
        assert!(app.theme == 0 && app.state.theme.is_empty() && matches!(app.modal, Modal::None));
        app.slash_command("/theme");
        key(&mut app, KeyCode::Up);
        key(&mut app, KeyCode::Enter);
        assert_eq!((app.theme, app.state.theme.as_str()), (4, "Claro"));
        // Every color changes, groups included, and none of the old ones is left.
        draw(&mut term, &mut app);
        let light = term.backend().buffer().clone();
        let mut wide = false;
        for (a, b) in base.content.iter().zip(&light.content) {
            // The second half of a wide symbol is not drawn.
            if !wide {
                assert!(a.bg != b.bg && a.fg != b.fg, "{a:?} {b:?}");
            }
            wide = crate::markdown::str_w(a.symbol()) == 2;
        }
        // A click saves; a click outside cancels.
        app.slash_command("/theme");
        draw(&mut term, &mut app);
        click(&mut app, |h| matches!(h, Hit::PickTheme(2)));
        assert_eq!((app.theme, app.state.theme.as_str()), (2, "Gruvbox"));
        app.slash_command("/theme");
        key(&mut app, KeyCode::Down);
        draw(&mut term, &mut app);
        mouse(&mut app, MouseEventKind::Down(MouseButton::Left), 1, 38);
        assert!(app.theme == 2 && matches!(app.modal, Modal::None));
        app.slash_command("/theme");
        key(&mut app, KeyCode::Up);
        key(&mut app, KeyCode::Up);
        key(&mut app, KeyCode::Enter);
        draw(&mut term, &mut app);
        app.status = None;
        draw(&mut term, &mut app);
        assert_eq!(term.backend().buffer().content[0].bg, base.content[0].bg);
    }

    #[test]
    fn chats_from_older_versions_load() {
        let s = Session::new("ollama", "m", Mode::Chat);
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("group"));
        assert_eq!(serde_json::from_str::<Session>(&json).unwrap().group, "");
        let old: State = serde_json::from_str(r#"{"provider":"ollama","model":"m"}"#).unwrap();
        assert!(old.group_colors.is_empty());
    }

    #[tokio::test]
    async fn mouse_interactions() {
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let opts = StartOptions { mode: Some(Mode::Chat), model: Some(("ollama".into(), "m".into())), resume: false };
        let mut app = App::new(cfg, std::env::temp_dir(), opts);
        let mut term = Terminal::new(TestBackend::new(120, 36)).unwrap();

        draw(&mut term, &mut app);
        click(&mut app, |h| matches!(h, Hit::SetMode(Mode::Agent)));
        assert_eq!(app.cur().mode, Mode::Agent);

        draw(&mut term, &mut app);
        click(&mut app, |h| matches!(h, Hit::CycleAgentMode));
        assert!(app.cur().agent_mode() == AgentMode::Edits);

        draw(&mut term, &mut app);
        click(&mut app, |h| matches!(h, Hit::OpenPicker));
        assert!(matches!(app.modal, Modal::Picker(_)));
        let screen = draw(&mut term, &mut app);
        assert!(screen.contains("Elegir modelo"));
        // Click outside the dialog closes it.
        app.on_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 0,
            row: 35,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(matches!(app.modal, Modal::None));

        // Typing goes to the input; clicking inside it moves the cursor.
        for c in "hola mundo".chars() {
            app.on_event(Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)));
        }
        draw(&mut term, &mut app);
        let r = app.l_input_text;
        app.on_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: r.x + 4,
            row: r.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(app.input.col, 4);

        // Approval dialog: buttons answer the running agent.
        let (reply, mut wait) = tokio::sync::oneshot::channel();
        let call = ToolCall { id: "1".into(), name: crate::tools::SHELL_TOOL.into(), arguments: r#"{"command":"ls -la"}"#.into() };
        let mut p = PendingApproval::new(call, serde_json::json!({"command": "ls -la"}), reply);
        p.shown_at = Instant::now() - Duration::from_secs(1);
        app.cur_mut().rt.approval = Some(p);
        let screen = draw(&mut term, &mut app);
        println!("{screen}");
        assert!(screen.contains("Aprobación requerida") && screen.contains("$ ls -la"));
        click(&mut app, |h| matches!(h, Hit::Approve(Approval::Deny)));
        assert_eq!(wait.try_recv().unwrap(), Approval::Deny);
        assert!(app.cur().rt.approval.is_none());

        // Freshly shown approvals ignore keys for a moment.
        let (reply, mut wait) = tokio::sync::oneshot::channel();
        app.cur_mut().rt.approval = Some(PendingApproval::new(ToolCall::default(), serde_json::json!({}), reply));
        app.on_event(Event::Key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE)));
        assert!(wait.try_recv().is_err());
        assert!(app.cur().rt.approval.is_some());
    }

    #[tokio::test]
    async fn agent_questions() {
        let mut app = app_with_chats(&["uno"]);
        let mut term = Terminal::new(TestBackend::new(120, 40)).unwrap();
        let args = serde_json::json!({"question": "¿Qué base de datos uso?", "options": ["SQLite", "PostgreSQL", " ", "Ninguna"]});
        let ask = |app: &mut App| {
            let (reply, wait) = tokio::sync::oneshot::channel();
            let call = ToolCall { id: "1".into(), name: crate::tools::ASK_USER.into(), arguments: args.to_string() };
            let mut p = PendingApproval::new(call, args.clone(), reply);
            p.shown_at = Instant::now() - Duration::from_secs(1);
            app.cur_mut().rt.approval = Some(p);
            wait
        };
        // The options (the empty one left out) and a line for your own answer.
        let mut wait = ask(&mut app);
        let screen = draw(&mut term, &mut app);
        println!("{screen}");
        assert!(screen.contains("El agente pregunta") && screen.contains("¿Qué base de datos uso?"));
        assert!(screen.contains("1  SQLite") && screen.contains("3  Ninguna") && screen.contains("Otra respuesta"));
        // It takes the place of the input, at the bottom, above the status line.
        assert_eq!(find_on_screen(&screen, "Esc cerrar ╯").1, 38, "{screen}");
        assert!(find_on_screen(&screen, "El agente pregunta").1 > 25);
        assert!(app.l_input.width == 0 && !screen.contains("Enviar"));
        // A number answers at once.
        key(&mut app, KeyCode::Char('2'));
        assert_eq!(wait.try_recv().unwrap(), Approval::Answer("PostgreSQL".into()));
        assert!(app.cur().rt.approval.is_none());

        // ↑↓ and Enter.
        let mut wait = ask(&mut app);
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Enter);
        assert_eq!(wait.try_recv().unwrap(), Approval::Answer("Ninguna".into()));

        // Typing writes your own answer, digits included once it has begun.
        let mut wait = ask(&mut app);
        typ(&mut app, "MySQL 8");
        assert!(draw(&mut term, &mut app).contains("MySQL 8"));
        key(&mut app, KeyCode::Enter);
        assert_eq!(wait.try_recv().unwrap(), Approval::Answer("MySQL 8".into()));

        // A click on an option; Esc closes it without an answer.
        let mut wait = ask(&mut app);
        draw(&mut term, &mut app);
        click(&mut app, |h| matches!(h, Hit::AnswerOption(0)));
        assert_eq!(wait.try_recv().unwrap(), Approval::Answer("SQLite".into()));
        let mut wait = ask(&mut app);
        key(&mut app, KeyCode::Esc);
        assert_eq!(wait.try_recv().unwrap(), Approval::Deny);
    }

    #[tokio::test]
    async fn windows_stay_in_sync() {
        use crate::session::use_test_dir;
        let dir = std::env::temp_dir().join(format!("synapsis-sync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        use_test_dir(&dir);
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let open = || App::new(cfg.clone(), dir.clone(), StartOptions { mode: Some(Mode::Chat), model: Some(("ollama".into(), "m".into())), resume: false });
        // Window A writes a chat; window B opens with it.
        let mut a = open();
        a.cur_mut().push(Message::user("hola"));
        a.cur().save();
        let id = a.cur().id.clone();
        let mut b = open();
        let at = b.sessions.iter().position(|s| s.id == id).unwrap();
        b.select(at);
        // A goes on; B, with its old copy, reads the new one before it does anything.
        a.cur_mut().push(Message::new(Role::Assistant, "¿qué tal?"));
        a.cur().save();
        key(&mut b, KeyCode::End);
        assert_eq!(b.cur().messages.len(), 2);
        // Closing B doesn't put its copies over what A wrote meanwhile.
        a.cur_mut().push(Message::user("tercero"));
        a.cur().save();
        b.shutdown();
        assert_eq!(Session::load(&id).unwrap().messages.len(), 3, "the last message is kept");

        // Coming back to a window: chats made or deleted in another one.
        let mut b = open();
        let mut other = Session::new("ollama", "m", Mode::Chat);
        other.push(Message::user("nuevo"));
        other.save();
        b.on_event(Event::FocusGained);
        assert!(b.sessions.iter().any(|s| s.id == other.id));
        std::fs::remove_file(dir.join(format!("{}.json", other.id))).unwrap();
        b.on_event(Event::FocusGained);
        assert!(!b.sessions.iter().any(|s| s.id == other.id));

        // Esc on a chat whose agent runs in another synapsis asks that one to stop it.
        a.cur_mut().rt.task = Some(tokio::spawn(std::future::pending::<()>()));
        let at = b.sessions.iter().position(|s| s.id == id).unwrap();
        b.sessions[at].rt.background = true;
        b.stop(at);
        assert!(dir.join(format!("{id}.stop")).exists());
        a.stop_check = Instant::now() - Duration::from_secs(2);
        a.check_stop_requests();
        assert!(a.cur().rt.task.is_none() && !dir.join(format!("{id}.stop")).exists());
        assert!(a.cur().messages.last().unwrap().content.contains("Detenido"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn agent_turns_fold() {
        let mut app = app_with_chats(&[]);
        let mut term = Terminal::new(TestBackend::new(110, 40)).unwrap();
        let call = |id: &str, name: &str, args: &str| ToolCall { id: id.into(), name: name.into(), arguments: args.into() };
        let mut a1 = Message::new(Role::Assistant, "Miro la carpeta");
        a1.reasoning = "pienso en ello".into();
        a1.tool_calls = vec![call("1", "bash", r#"{"command":"ls"}"#)];
        let t1 = Message::tool_result(&a1.tool_calls[0], "salida-uno\nb\nc", false);
        let mut a2 = Message::new(Role::Assistant, "");
        a2.tool_calls = vec![call("2", "bash", r#"{"command":"pwd"}"#), call("3", "read_file", r#"{"path":"x.txt"}"#)];
        let t2 = Message::tool_result(&a2.tool_calls[0], "/home", false);
        let t3 = Message::tool_result(&a2.tool_calls[1], "contenido-x", false);
        let mut done = Message::new(Role::Assistant, "Respuesta final");
        done.reasoning = "ya sé".into();
        let s = app.cur_mut();
        s.mode = Mode::Agent;
        for m in [Message::user("revisa"), a1, t1, a2, t2, t3, done] {
            s.push(m);
        }
        assert_eq!(crate::session::turns(&s.messages), vec![None, Some(1), Some(1), Some(1), Some(1), Some(1), Some(1)]);

        // Done: one line sums up the work; the answer is shown whole.
        let screen = draw(&mut term, &mut app);
        println!("{screen}");
        assert!(screen.contains("▸ Pensamiento y 3 herramientas (bash ×2, read_file) · clic para ver"), "{screen}");
        assert!(screen.contains("Respuesta final"));
        for hidden in ["Miro la carpeta", "salida-uno", "contenido-x", "Pensamiento · 1"] {
            assert!(!screen.contains(hidden), "{hidden}");
        }
        click(&mut app, |h| matches!(h, Hit::Copy(_)));
        assert_eq!(copied(), "Respuesta final", "copy takes the answer you see");
        // A click opens it, as it was; another one folds it.
        click(&mut app, |h| matches!(h, Hit::ToggleTurn(1)));
        let screen = draw(&mut term, &mut app);
        assert!(screen.contains("Trabajo del agente") && screen.contains("salida-uno") && screen.contains("Miro la carpeta"));
        assert!(screen.contains("Respuesta final") && screen.contains("Pensamiento · 1"));
        click(&mut app, |h| matches!(h, Hit::ToggleTurn(1)));
        assert!(!draw(&mut term, &mut app).contains("salida-uno"));

        // While the agent works, its turn stays open.
        app.cur_mut().rt.task = Some(tokio::spawn(std::future::pending::<()>()));
        let screen = draw(&mut term, &mut app);
        assert!(screen.contains("salida-uno") && !screen.contains("Trabajo del agente"), "{screen}");
        app.cur_mut().rt.task.take().unwrap().abort();
        assert!(draw(&mut term, &mut app).contains("▸ Pensamiento y 3"));

        // English.
        crate::lang::set(crate::lang::Lang::En);
        let screen = draw(&mut term, &mut app);
        crate::lang::set(crate::lang::Lang::Es);
        assert!(screen.contains("▸ Thinking and 3 tools (bash ×2, read_file) · click to show"), "{screen}");
    }

    fn key(app: &mut App, code: KeyCode) {
        app.on_event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
    }
    fn typ(app: &mut App, text: &str) {
        for c in text.chars() {
            key(app, KeyCode::Char(c));
        }
    }
    /// Process app events until the connect wizard has finished testing.
    async fn pump(app: &mut App) {
        loop {
            if let Modal::Connect(c) = &app.modal
                && c.step != crate::connect::Step::Testing
            {
                return;
            }
            let ev = tokio::time::timeout(Duration::from_secs(30), app.rx.recv()).await.unwrap().unwrap();
            app.on_app_event(ev);
        }
    }

    /// Ollama with one model, for any number of requests.
    async fn fake_ollama() -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut s, _)) = server.accept().await {
                let _ = s.read(&mut [0; 4096]).await;
                let body = r#"{"models":[{"name":"m:1b"}]}"#;
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all((head + body).as_bytes()).await;
            }
        });
        url
    }

    #[tokio::test]
    async fn connect_wizard() {
        use crate::connect::Step;
        let dir = std::env::temp_dir().join(format!("synapsis-connect-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, crate::config::DEFAULT_CONFIG).unwrap();
        let cfg = Config::load(Some(path.clone())).unwrap();
        let opts = StartOptions { mode: None, model: Some(("ollama".into(), "m".into())), resume: false };
        let mut app = App::new(cfg, std::env::temp_dir(), opts);
        let mut term = Terminal::new(TestBackend::new(110, 34)).unwrap();

        // The model picker offers "connect" as its first entry.
        typ(&mut app, "/model");
        key(&mut app, KeyCode::Enter);
        draw(&mut term, &mut app);
        let entries = app.picker_entries();
        assert_eq!(entries[0].kind, EntryKind::Action);
        key(&mut app, KeyCode::Esc);

        // /connect → search → pick "Ollama en otra máquina" with the mouse.
        typ(&mut app, "/connect");
        key(&mut app, KeyCode::Enter);
        assert!(matches!(app.modal, Modal::Connect(_)));
        typ(&mut app, "remota");
        let screen = draw(&mut term, &mut app);
        assert!(!screen.contains("Ollama en otra"), "filter should hide it: {screen}");
        for _ in 0..6 {
            key(&mut app, KeyCode::Backspace);
        }
        typ(&mut app, "otra m");
        let screen = draw(&mut term, &mut app);
        println!("{screen}");
        click(&mut app, |h| matches!(h, Hit::ConnectPreset(_)));

        // Name field, then URL field.
        let Modal::Connect(c) = &app.modal else { panic!() };
        assert_eq!(c.step, Step::Field(crate::connect::Field::Name));
        app.on_event(Event::Key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)));
        typ(&mut app, "mi ollama");
        key(&mut app, KeyCode::Enter);
        let Modal::Connect(c) = &app.modal else { panic!() };
        assert!(c.error.is_some(), "spaces must be rejected");
        app.on_event(Event::Key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)));
        typ(&mut app, "casa");
        key(&mut app, KeyCode::Enter);
        app.on_event(Event::Key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)));
        let ollama = fake_ollama().await;
        app.on_event(Event::Paste(format!("{ollama}\n")));
        let screen = draw(&mut term, &mut app);
        println!("{screen}");
        click(&mut app, |h| matches!(h, Hit::ConnectNext));
        pump(&mut app).await;
        let Modal::Connect(c) = &app.modal else { panic!() };
        assert!(matches!(c.step, Step::Done(n) if n > 0), "connect failed");
        println!("{}", draw(&mut term, &mut app));

        // Saved to config.toml, comments kept, usable right away.
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# Configuración de synapsis"));
        assert!(text.contains("name = \"casa\"") && text.contains(&ollama));
        assert!(Config::load(Some(path.clone())).unwrap().provider("casa").is_some());
        assert!(!app.models_for("casa").is_empty());
        key(&mut app, KeyCode::Enter);
        let Modal::Picker(p) = &app.modal else { panic!("picker should open") };
        assert_eq!(p.filter, "casa/");
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.cur().provider, "casa");

        // A server that is down: error, then "save anyway".
        typ(&mut app, "/connect");
        key(&mut app, KeyCode::Enter);
        typ(&mut app, "otro compatible con openai");
        key(&mut app, KeyCode::Enter);
        typ(&mut app, "caido");
        key(&mut app, KeyCode::Enter);
        app.on_event(Event::Key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)));
        typ(&mut app, "http://127.0.0.1:9/v1");
        key(&mut app, KeyCode::Enter);
        typ(&mut app, "sk-secreta-1234");
        let screen = draw(&mut term, &mut app);
        assert!(!screen.contains("sk-secreta") && screen.contains("1234"), "key must be masked");
        // Leave the key empty instead (optional for custom servers).
        app.on_event(Event::Key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)));
        key(&mut app, KeyCode::Enter);
        pump(&mut app).await;
        let Modal::Connect(c) = &app.modal else { panic!() };
        assert!(matches!(c.step, Step::Failed(_)));
        println!("{}", draw(&mut term, &mut app));
        key(&mut app, KeyCode::Char('g'));
        let Modal::Connect(c) = &app.modal else { panic!() };
        assert_eq!(c.step, Step::Done(0));
        assert!(std::fs::read_to_string(&path).unwrap().contains("name = \"caido\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Process app events until the current session is idle.
    #[cfg(unix)]
    async fn until_idle(app: &mut App) {
        while app.cur().busy() {
            let ev = tokio::time::timeout(Duration::from_secs(30), app.rx.recv()).await.unwrap().unwrap();
            app.on_app_event(ev);
        }
    }

    /// bash commands; shell.rs tries PowerShell on Windows.
    #[cfg(unix)]
    #[tokio::test]
    async fn shell_mode() {
        use crate::llm::{Role, prepare_history};
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let opts = StartOptions { mode: None, model: Some(("ollama".into(), "m".into())), resume: false };
        let mut app = App::new(cfg, std::env::temp_dir(), opts);
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();

        typ(&mut app, "!printf 'uno\\ndos\\n'; echo fallo >&2; exit 2");
        let screen = draw(&mut term, &mut app);
        assert!(screen.contains("Shell") && screen.contains("Ejecutar"), "{screen}");
        key(&mut app, KeyCode::Enter);
        assert!(app.cur().busy());
        until_idle(&mut app).await;
        let m = app.cur().messages.last().unwrap();
        assert_eq!(m.role, Role::Shell);
        assert_eq!(m.exit_code, Some(2));
        assert!(m.content.contains("uno\ndos") && m.content.contains("fallo"));
        let screen = draw(&mut term, &mut app);
        println!("{screen}");
        assert!(screen.contains("código de salida 2"));
        // The model receives it as context.
        let h = prepare_history(&app.cur().messages);
        assert_eq!(h[0].role, Role::User);
        assert!(h[0].content.contains("$ printf") && h[0].content.contains("exit code: 2"));

        // Esc stops a long command.
        typ(&mut app, "!echo empiezo; sleep 30");
        key(&mut app, KeyCode::Enter);
        let t0 = Instant::now();
        while !app.cur().rt.stream.as_ref().is_some_and(|s| s.text.contains("empiezo")) {
            let ev = tokio::time::timeout(Duration::from_secs(5), app.rx.recv()).await.unwrap().unwrap();
            app.on_app_event(ev);
        }
        let screen = draw(&mut term, &mut app);
        assert!(screen.contains("ejecutando"), "{screen}");
        key(&mut app, KeyCode::Esc);
        assert!(!app.cur().busy() && t0.elapsed() < Duration::from_secs(5));
        let m = app.cur().messages.last().unwrap();
        assert_eq!(m.exit_code, None);
        assert!(m.content.contains("empiezo") && m.content.contains("detenido"));

        // !cd changes the working folder instead of running a subshell.
        typ(&mut app, "!cd /usr");
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.cwd, std::path::PathBuf::from("/usr"));
        typ(&mut app, "!pwd");
        key(&mut app, KeyCode::Enter);
        until_idle(&mut app).await;
        assert_eq!(app.cur().messages.last().unwrap().content.trim(), "/usr");

        // sudo: password dialog (without calling the real sudo).
        let sid = app.cur().id.clone();
        app.on_app_event(AppEvent::SudoProbe { session: sid.clone(), command: "sudo true".into(), needs_password: true });
        assert!(matches!(app.modal, Modal::Sudo(_)));
        typ(&mut app, "clave");
        let screen = draw(&mut term, &mut app);
        println!("{screen}");
        assert!(screen.contains("Contraseña de sudo") && screen.contains("•••••") && !screen.contains("clave"));
        app.on_app_event(AppEvent::SudoChecked { session: sid, command: "sudo true".into(), password: "clave".into(), ok: false });
        let Modal::Sudo(p) = &app.modal else { panic!() };
        assert!(p.error.is_some() && p.field.is_empty());
        key(&mut app, KeyCode::Esc);
        assert!(matches!(app.modal, Modal::None));
        assert!(app.sudo_cache.is_none());
    }

    #[tokio::test]
    async fn slash_menu_and_skills() {
        use crate::llm::prepare_history;
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let opts = StartOptions { mode: None, model: Some(("ollama".into(), "m".into())), resume: false };
        let mut app = App::new(cfg, std::env::temp_dir(), opts);
        let root = std::env::temp_dir().join(format!("synapsis-sk-{}", std::process::id()));
        std::fs::create_dir_all(root.join("resumir")).unwrap();
        std::fs::write(
            root.join("resumir/SKILL.md"),
            "---\nname: resumir\ndescription: Resumir textos largos\n---\nResume en 3 puntos.",
        )
        .unwrap();
        app.skills_dir = root.clone();
        app.skills = crate::skills::discover_in(&root);
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();

        // "/" opens the menu with commands and skills.
        typ(&mut app, "/");
        let screen = draw(&mut term, &mut app);
        println!("{screen}");
        assert!(screen.contains("Comandos y skills") && screen.contains("/model"));
        // The list scrolls: the skill is reachable with ↑ (wraps to the end).
        key(&mut app, KeyCode::Up);
        let screen = draw(&mut term, &mut app);
        assert!(screen.contains("/resumir") && screen.contains("Resumir textos"), "{screen}");
        typ(&mut app, "mo");
        assert_eq!(app.slash_items()[0].name, "model");
        key(&mut app, KeyCode::Enter);
        assert!(matches!(app.modal, Modal::Picker(_)), "Enter runs the command");
        assert!(app.input.is_empty());
        key(&mut app, KeyCode::Esc);

        // Esc hides it; typing again shows it.
        typ(&mut app, "/c");
        key(&mut app, KeyCode::Esc);
        assert!(app.slash_items().is_empty());
        typ(&mut app, "d");
        assert_eq!(app.slash_items()[0].name, "cd");
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.input.text(), "/cd ", "commands with arguments are completed");
        assert!(app.slash_items().is_empty());
        app.input.clear();

        // Mouse: click the skill.
        typ(&mut app, "/resumi");
        draw(&mut term, &mut app);
        click(&mut app, |h| matches!(h, Hit::SlashItem(0)));
        assert_eq!(app.input.text(), "/resumir ");
        typ(&mut app, "este artículo largo");
        key(&mut app, KeyCode::Enter);
        let m = app.cur().messages.last().unwrap().clone();
        app.stop(app.current); // don't wait for a model
        assert_eq!(m.content, "este artículo largo");
        assert_eq!(m.skill.as_deref(), Some("resumir"));
        let sent = &prepare_history(&app.cur().messages)[0].content;
        assert!(sent.contains("Resume en 3 puntos.") && sent.ends_with("este artículo largo"));
        let screen = draw(&mut term, &mut app);
        assert!(screen.contains("⚡") && screen.contains("resumir  ⧉"), "{screen}");

        // /init: a built-in skill, in agent mode, with your notes; from the menu too.
        // Without AGENTS.md or CLAUDE.md it writes one.
        app.cwd = root.clone();
        typ(&mut app, "/ini");
        key(&mut app, KeyCode::Enter);
        let m = app.cur().messages.last().unwrap().clone();
        app.stop(app.current);
        assert_eq!((m.skill.as_deref(), m.content.as_str()), (Some("init"), "Crea el AGENTS.md de este proyecto"));
        app.set_mode(Mode::Chat);
        typ(&mut app, "/init usa pnpm");
        key(&mut app, KeyCode::Enter);
        let m = app.cur().messages.last().unwrap().clone();
        app.stop(app.current);
        assert_eq!((m.skill.as_deref(), m.content.as_str()), (Some("init"), "usa pnpm"));
        assert_eq!(app.cur().mode, Mode::Agent);
        let sent = prepare_history(&app.cur().messages);
        assert!(sent.last().unwrap().content.starts_with("[/init] Write an AGENTS.md"));
        // With one, it only reads the project and changes nothing.
        std::fs::write(root.join("CLAUDE.md"), "Usa pnpm.").unwrap();
        typ(&mut app, "/init");
        key(&mut app, KeyCode::Enter);
        let m = app.cur().messages.last().unwrap().clone();
        app.stop(app.current);
        assert_eq!(m.content, "Lee el contexto de este proyecto");
        let sent = prepare_history(&app.cur().messages);
        assert!(sent.last().unwrap().content.contains("Change nothing"));

        // Without skills nothing extra is sent: plain messages stay plain.
        let plain = Message::user("hola");
        assert_eq!(prepare_history(&[plain])[0].content, "hola");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn mention_files() {
        use crate::llm::prepare_history;
        let root = std::env::temp_dir().join(format!("synapsis-at-{}", std::process::id()));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() { println!(\"hola\"); }").unwrap();
        std::fs::write(root.join("notas.txt"), "comprar pan").unwrap();
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let opts = StartOptions { mode: None, model: Some(("ollama".into(), "m".into())), resume: false };
        let mut app = App::new(cfg, root.clone(), opts);
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();

        typ(&mut app, "explica @");
        let screen = draw(&mut term, &mut app);
        println!("{screen}");
        assert!(screen.contains("Etiquetar archivo") && screen.contains("notas.txt"));
        // Drill into a folder: it stays open and does not list itself.
        typ(&mut app, "sr");
        assert_eq!(app.mention_items()[0], "src/");
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.input.text(), "explica @src/");
        assert_eq!(app.mention_items(), vec!["src/main.rs"]);
        draw(&mut term, &mut app);
        click(&mut app, |h| matches!(h, Hit::MentionItem(0)));
        assert_eq!(app.input.text(), "explica @src/main.rs ");
        assert!(app.mention_items().is_empty());
        typ(&mut app, "y @notas.txt, gracias");
        key(&mut app, KeyCode::Enter);
        let m = app.cur().messages.last().unwrap().clone();
        app.stop(app.current);
        assert_eq!(m.files, vec!["src/main.rs", "notas.txt"]);
        let sent = &prepare_history(&app.cur().messages)[0].content;
        assert!(sent.contains("println!(\"hola\")") && sent.contains("comprar pan"));
        assert!(sent.ends_with("explica @src/main.rs y @notas.txt, gracias"));
        let screen = draw(&mut term, &mut app);
        println!("{screen}");
        assert!(screen.contains("2 archivos"));

        // Esc closes the menu; shell lines (`!`) never open it.
        typ(&mut app, "@no");
        key(&mut app, KeyCode::Esc);
        assert!(app.mention_items().is_empty());
        app.input.clear();
        typ(&mut app, "!git clone git@");
        assert!(app.mention_items().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
