//! `/connect`: interactive wizard to add a provider or set its API key.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::agent::AppEvent;
use crate::app::{App, Modal, ModelList, Picker};
use crate::config::{Auth, ProviderConfig, ProviderKind};
use crate::lang::t;
use crate::llm::Client;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeyNeed {
    Required,
    Optional,
    No,
}

pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub kind: ProviderKind,
    pub url: &'static str,
    pub env: Option<&'static str>,
    pub key: KeyNeed,
    pub models: &'static [&'static str],
    pub fetch: bool,
    pub edit_name: bool,
    pub edit_url: bool,
}

const fn cloud(id: &'static str, label: &'static str, url: &'static str, env: &'static str) -> Preset {
    Preset {
        id,
        label,
        group: "nube",
        kind: ProviderKind::Openai,
        url,
        env: Some(env),
        key: KeyNeed::Required,
        models: &[],
        fetch: true,
        edit_name: false,
        edit_url: false,
    }
}

const fn local(id: &'static str, label: &'static str, kind: ProviderKind, url: &'static str) -> Preset {
    Preset {
        id,
        label,
        group: "local",
        kind,
        url,
        env: None,
        key: KeyNeed::No,
        models: &[],
        fetch: true,
        edit_name: false,
        edit_url: true,
    }
}

/// What the list shows for a preset, in the current language.
pub fn label(p: &Preset) -> &'static str {
    match p.label {
        "Ollama (este equipo)" => t(p.label, "Ollama (this computer)"),
        "Ollama en otra máquina" => t(p.label, "Ollama on another machine"),
        "Otro compatible con OpenAI" => t(p.label, "Other OpenAI-compatible"),
        "Otro compatible con Anthropic" => t(p.label, "Other Anthropic-compatible"),
        other => other,
    }
}

/// The group of a preset, in the current language.
pub fn group(p: &Preset) -> &'static str {
    match p.group {
        "nube" => t(p.group, "cloud"),
        "personalizado" => t(p.group, "custom"),
        other => other,
    }
}

pub const PRESETS: &[Preset] = &[
    Preset {
        models: &["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"],
        fetch: false,
        kind: ProviderKind::Anthropic,
        ..cloud("anthropic", "Anthropic (Claude)", "https://api.anthropic.com", "ANTHROPIC_API_KEY")
    },
    cloud("openai", "OpenAI", "https://api.openai.com/v1", "OPENAI_API_KEY"),
    cloud("openrouter", "OpenRouter", "https://openrouter.ai/api/v1", "OPENROUTER_API_KEY"),
    cloud(
        "gemini",
        "Google Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
        "GEMINI_API_KEY",
    ),
    cloud("groq", "Groq", "https://api.groq.com/openai/v1", "GROQ_API_KEY"),
    cloud("deepseek", "DeepSeek", "https://api.deepseek.com/v1", "DEEPSEEK_API_KEY"),
    cloud("mistral", "Mistral", "https://api.mistral.ai/v1", "MISTRAL_API_KEY"),
    cloud("xai", "xAI (Grok)", "https://api.x.ai/v1", "XAI_API_KEY"),
    cloud("together", "Together AI", "https://api.together.xyz/v1", "TOGETHER_API_KEY"),
    cloud("fireworks", "Fireworks", "https://api.fireworks.ai/inference/v1", "FIREWORKS_API_KEY"),
    cloud("cerebras", "Cerebras", "https://api.cerebras.ai/v1", "CEREBRAS_API_KEY"),
    cloud("moonshot", "Moonshot (Kimi)", "https://api.moonshot.ai/v1", "MOONSHOT_API_KEY"),
    cloud("huggingface", "Hugging Face", "https://router.huggingface.co/v1", "HF_TOKEN"),
    local("ollama", "Ollama (este equipo)", ProviderKind::Ollama, "http://localhost:11434"),
    Preset {
        edit_name: true,
        ..local("ollama-remoto", "Ollama en otra máquina", ProviderKind::Ollama, "http://192.168.1.10:11434")
    },
    local("lmstudio", "LM Studio", ProviderKind::Openai, "http://localhost:1234/v1"),
    local("llamacpp", "llama.cpp server", ProviderKind::Openai, "http://localhost:8080/v1"),
    local("vllm", "vLLM", ProviderKind::Openai, "http://localhost:8000/v1"),
    Preset {
        group: "personalizado",
        key: KeyNeed::Optional,
        edit_name: true,
        ..local("", "Otro compatible con OpenAI", ProviderKind::Openai, "https://")
    },
    Preset {
        group: "personalizado",
        key: KeyNeed::Optional,
        edit_name: true,
        ..local("", "Otro compatible con Anthropic", ProviderKind::Anthropic, "https://")
    },
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Name,
    Url,
    Key,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Step {
    Choose,
    Field(Field),
    Testing,
    Failed(String),
    Done(usize),
}

pub struct Connect {
    pub step: Step,
    pub filter: String,
    pub sel: usize,
    pub scroll: usize,
    pub preset: usize,
    pub name: String,
    pub url: String,
    pub key: String,
    /// Text being edited in the current field.
    pub field: String,
    pub error: Option<String>,
    pub attempt: u64,
}

impl Connect {
    pub fn preset(&self) -> &'static Preset {
        &PRESETS[self.preset]
    }

    pub fn fields(&self) -> Vec<Field> {
        let p = self.preset();
        let mut f = Vec::new();
        if p.edit_name {
            f.push(Field::Name);
        }
        if p.edit_url {
            f.push(Field::Url);
        }
        if p.key != KeyNeed::No {
            f.push(Field::Key);
        }
        f
    }

    pub fn env_key_set(&self) -> bool {
        self.preset().env.is_some_and(|e| std::env::var(e).is_ok_and(|v| !v.trim().is_empty()))
    }

    fn value_of(&self, f: Field) -> String {
        match f {
            Field::Name => self.name.clone(),
            Field::Url => self.url.clone(),
            Field::Key => self.key.clone(),
        }
    }
}

/// Indices into PRESETS that match the search text.
pub fn filtered(filter: &str) -> Vec<usize> {
    let f = filter.to_lowercase();
    PRESETS
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            f.is_empty()
                || p.label.to_lowercase().contains(&f)
                || label(p).to_lowercase().contains(&f)
                || p.id.contains(&f)
                || p.group.contains(&f)
                || group(p).contains(&f)
        })
        .map(|(i, _)| i)
        .collect()
}

impl App {
    pub fn open_connect(&mut self, target: Option<&str>) {
        let mut c = Connect {
            step: Step::Choose,
            filter: String::new(),
            sel: 0,
            scroll: 0,
            preset: 0,
            name: String::new(),
            url: String::new(),
            key: String::new(),
            field: String::new(),
            error: None,
            attempt: 0,
        };
        let target = target.map(str::trim).filter(|t| !t.is_empty());
        if let Some(t) = target {
            let t = t.to_lowercase();
            if let Some(i) = PRESETS.iter().position(|p| !p.id.is_empty() && p.id == t) {
                self.modal = Modal::Connect(c);
                self.connect_choose(i);
                return;
            }
            // A provider from config.toml that is not a preset: just ask for its key.
            if let Some(p) = self.cfg.provider(&t).cloned() {
                let custom = PRESETS
                    .iter()
                    .position(|x| x.group == "personalizado" && x.kind == p.kind)
                    .unwrap_or(PRESETS.len() - 2);
                c.preset = custom;
                c.name = p.name.clone();
                c.url = p.base_url.clone();
                c.step = Step::Field(Field::Key);
                self.modal = Modal::Connect(c);
                return;
            }
            c.filter = t;
        }
        self.modal = Modal::Connect(c);
    }

    /// The provider config this wizard would save.
    fn connect_candidate(&self, c: &Connect) -> ProviderConfig {
        let p = c.preset();
        let mut cfg = self.cfg.provider(&c.name).cloned().unwrap_or_else(|| ProviderConfig {
            name: c.name.clone(),
            kind: p.kind,
            base_url: String::new(),
            api_key: None,
            api_key_env: p.env.map(String::from),
            models: p.models.iter().map(|m| m.to_string()).collect(),
            fetch_models: p.fetch,
            max_tokens: None,
            thinking: None,
            effort: None,
            num_ctx: (p.kind == ProviderKind::Ollama).then_some(32768),
            context: None,
            headers: Default::default(),
            saved_key: None,
        });
        cfg.kind = p.kind;
        cfg.base_url = c.url.trim().trim_end_matches('/').to_string();
        if !c.key.trim().is_empty() {
            cfg.saved_key = Some(c.key.trim().to_string());
        }
        cfg
    }

    pub fn connect_choose(&mut self, idx: usize) {
        let Some(p) = PRESETS.get(idx) else { return };
        let existing = (!p.id.is_empty()).then(|| self.cfg.provider(p.id).cloned()).flatten();
        let Modal::Connect(c) = &mut self.modal else { return };
        c.preset = idx;
        c.name = p.id.to_string();
        c.url = existing
            .as_ref()
            .map(|e| e.base_url.clone())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| p.url.to_string());
        c.key.clear();
        c.error = None;
        match c.fields().first() {
            Some(&f) => {
                c.field = c.value_of(f);
                c.step = Step::Field(f);
            }
            None => self.connect_test(),
        }
    }

    fn connect_next(&mut self) {
        let Modal::Connect(c) = &mut self.modal else { return };
        let Step::Field(f) = c.step.clone() else { return };
        let v = c.field.trim().to_string();
        let err = match f {
            Field::Name if v.is_empty() => Some(t("Escribe un nombre", "Write a name").to_string()),
            Field::Name if v.contains(['/', ' ']) => Some(t("El nombre no puede tener espacios ni «/»", "The name can't have spaces or \"/\"").into()),
            Field::Name
                if self.cfg.provider(&v).is_some_and(|p| p.kind != c.preset().kind) =>
            {
                Some(crate::tr!("Ya existe un proveedor «{v}» de otro tipo; usa otro nombre", "There is already a provider “{v}” of another kind; use another name"))
            }
            Field::Url if !(v.starts_with("http://") || v.starts_with("https://")) || v.len() < 10 => {
                Some(t("La URL debe empezar por http:// o https://", "The URL must start with http:// or https://").into())
            }
            Field::Key if v.is_empty() && c.preset().key == KeyNeed::Required && !c.env_key_set() => {
                let has_saved = self.cfg.provider(&c.name).is_some_and(|p| p.saved_key.is_some());
                (!has_saved).then(|| t("Pega tu API key (Ctrl+Shift+V o clic central)", "Paste your API key (Ctrl+Shift+V or middle click)").into())
            }
            _ => None,
        };
        if let Some(e) = err {
            c.error = Some(e);
            return;
        }
        c.error = None;
        match f {
            Field::Name => c.name = v,
            Field::Url => c.url = v,
            Field::Key => c.key = v,
        }
        let fields = c.fields();
        let pos = fields.iter().position(|&x| x == f).unwrap_or(0);
        match fields.get(pos + 1) {
            Some(&next) => {
                c.field = c.value_of(next);
                c.step = Step::Field(next);
            }
            None => self.connect_test(),
        }
    }

    fn connect_back(&mut self) {
        let Modal::Connect(c) = &mut self.modal else { return };
        match c.step.clone() {
            Step::Choose => self.modal = Modal::None,
            Step::Field(f) => {
                let fields = c.fields();
                let pos = fields.iter().position(|&x| x == f).unwrap_or(0);
                c.error = None;
                if pos == 0 {
                    c.step = Step::Choose;
                } else {
                    let prev = fields[pos - 1];
                    c.field = c.value_of(prev);
                    c.step = Step::Field(prev);
                }
            }
            Step::Failed(_) | Step::Testing => {
                c.attempt += 1; // ignore a late result
                match c.fields().last() {
                    Some(&f) => {
                        c.field = c.value_of(f);
                        c.step = Step::Field(f);
                    }
                    None => c.step = Step::Choose,
                }
            }
            Step::Done(_) => self.modal = Modal::None,
        }
    }

    fn connect_test(&mut self) {
        let Modal::Connect(c) = &self.modal else { return };
        let cand = self.connect_candidate(c);
        let Modal::Connect(c) = &mut self.modal else { return };
        c.attempt += 1;
        c.step = Step::Testing;
        let attempt = c.attempt;
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let client = Client::new(cand);
            let result = tokio::time::timeout(Duration::from_secs(20), client.list_models())
                .await
                .map_err(|_| t("la conexión tardó demasiado (20 s)", "the connection took too long (20 s)").to_string())
                .and_then(|r| r.map_err(|e| format!("{e:#}")));
            let _ = tx.send(AppEvent::ConnectTest { attempt, result });
        });
    }

    pub fn connect_test_result(&mut self, attempt: u64, result: Result<Vec<crate::llm::Model>, String>) {
        let Modal::Connect(c) = &mut self.modal else { return };
        if c.attempt != attempt || c.step != Step::Testing {
            return;
        }
        match result {
            Ok(models) => self.connect_save(models),
            Err(e) => c.step = Step::Failed(e),
        }
    }

    /// Save the provider (config.toml + auth.json) and make it usable right away.
    fn connect_save(&mut self, models: Vec<crate::llm::Model>) {
        let Modal::Connect(c) = &self.modal else { return };
        let cand = self.connect_candidate(c);
        let key = c.key.trim().to_string();
        let models = self.remember_contexts(&cand.name, models);
        let n = models.len();

        let mut problems = Vec::new();
        if !key.is_empty()
            && let Err(e) = Auth::set(&cand.name, Some(&key))
        {
            problems.push(format!("{e:#}"));
        }
        let changed = self
            .cfg
            .provider(&cand.name)
            .is_none_or(|p| p.base_url != cand.base_url || p.kind != cand.kind);
        if changed && let Err(e) = self.cfg.save_provider(&cand) {
            problems.push(format!("{e:#}"));
        }

        match self.cfg.providers.iter_mut().find(|p| p.name == cand.name) {
            Some(p) => *p = cand.clone(),
            None => self.cfg.providers.push(cand.clone()),
        }
        self.clients.insert(cand.name.clone(), Client::new(cand.clone()));
        if !models.is_empty() {
            self.models.insert(cand.name.clone(), ModelList::Ready(models));
        }
        if let Modal::Connect(c) = &mut self.modal {
            c.step = Step::Done(n);
            c.error = (!problems.is_empty()).then(|| problems.join("; "));
        }
    }

    fn connect_finish(&mut self) {
        let Modal::Connect(c) = &self.modal else { return };
        let name = c.name.clone();
        self.modal = Modal::Picker(Picker { filter: format!("{name}/"), ..Default::default() });
        self.picker_select_first();
    }

    pub fn connect_paste(&mut self, text: &str) {
        let Modal::Connect(c) = &mut self.modal else { return };
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        match c.step {
            Step::Choose => {
                c.filter.push_str(clean.trim());
                c.sel = 0;
                c.scroll = 0;
            }
            Step::Field(_) => c.field.push_str(clean.trim()),
            _ => {}
        }
    }

    /// Mouse: a preset row, or one of the wizard's buttons.
    pub fn connect_click_preset(&mut self, idx: usize) {
        self.connect_choose(idx);
    }

    pub fn connect_click_next(&mut self) {
        let step = match &self.modal {
            Modal::Connect(c) => c.step.clone(),
            _ => return,
        };
        match step {
            Step::Choose => {
                if let Modal::Connect(c) = &self.modal {
                    let list = filtered(&c.filter);
                    if let Some(&i) = list.get(c.sel) {
                        self.connect_choose(i);
                    }
                }
            }
            Step::Field(_) => self.connect_next(),
            Step::Failed(_) => self.connect_back(),
            Step::Done(_) => self.connect_finish(),
            Step::Testing => {}
        }
    }

    pub fn connect_click_back(&mut self) {
        self.connect_back();
    }

    pub fn connect_click_save_anyway(&mut self) {
        if let Modal::Connect(c) = &self.modal
            && matches!(c.step, Step::Failed(_))
        {
            self.connect_save(Vec::new());
        }
    }

    pub fn connect_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let Modal::Connect(c) = &mut self.modal else { return };
        match c.step.clone() {
            Step::Choose => {
                let n = filtered(&c.filter).len();
                match k.code {
                    KeyCode::Esc => self.modal = Modal::None,
                    KeyCode::Enter => self.connect_click_next(),
                    KeyCode::Up => c.sel = c.sel.saturating_sub(1),
                    KeyCode::Down => c.sel = (c.sel + 1).min(n.saturating_sub(1)),
                    KeyCode::PageUp => c.sel = c.sel.saturating_sub(8),
                    KeyCode::PageDown => c.sel = (c.sel + 8).min(n.saturating_sub(1)),
                    KeyCode::Backspace => {
                        c.filter.pop();
                        c.sel = 0;
                    }
                    KeyCode::Char('u') if ctrl => {
                        c.filter.clear();
                        c.sel = 0;
                    }
                    KeyCode::Char(ch) if !ctrl => {
                        c.filter.push(ch);
                        c.sel = 0;
                    }
                    _ => {}
                }
            }
            Step::Field(_) => match k.code {
                KeyCode::Esc => self.connect_back(),
                KeyCode::Enter | KeyCode::Tab => self.connect_next(),
                KeyCode::BackTab => self.connect_back(),
                KeyCode::Backspace if ctrl => c.field.clear(),
                KeyCode::Backspace => {
                    c.field.pop();
                }
                KeyCode::Char('u') if ctrl => c.field.clear(),
                KeyCode::Char(ch) if !ctrl => {
                    c.field.push(ch);
                    c.error = None;
                }
                _ => {}
            },
            Step::Testing => {
                if k.code == KeyCode::Esc {
                    self.connect_back();
                }
            }
            Step::Failed(_) => match k.code {
                KeyCode::Enter | KeyCode::Char('e') => self.connect_back(),
                KeyCode::Char('g') => self.connect_click_save_anyway(),
                KeyCode::Esc => self.modal = Modal::None,
                _ => {}
            },
            Step::Done(_) => match k.code {
                KeyCode::Enter => self.connect_finish(),
                _ => self.modal = Modal::None,
            },
        }
    }
}
