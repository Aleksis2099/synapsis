//! Configuration (~/.config/synapsis/config.toml) and app state paths.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    #[default]
    Openai,
    Anthropic,
    Ollama,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Chat,
    Agent,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::Chat => "Chat",
            Mode::Agent => crate::lang::t("Agente", "Agent"),
        }
    }
    pub fn toggle(self) -> Self {
        match self {
            Mode::Chat => Mode::Agent,
            Mode::Agent => Mode::Chat,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub name: String,
    #[serde(default)]
    pub kind: ProviderKind,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default = "yes")]
    pub fetch_models: bool,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    /// anthropic: "adaptive" (default) | "off"; ollama: "on" | "off" | unset
    #[serde(default)]
    pub thinking: Option<String>,
    /// anthropic: low | medium | high | xhigh | max
    #[serde(default)]
    pub effort: Option<String>,
    /// ollama: context window in tokens
    #[serde(default)]
    pub num_ctx: Option<u32>,
    /// How many tokens fit in the context of this provider's models, for the
    /// indicator, when the server doesn't say it.
    #[serde(default)]
    pub context: Option<u64>,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    /// Key saved with /connect (auth.json), filled in at load time.
    #[serde(skip)]
    pub saved_key: Option<String>,
}

impl ProviderConfig {
    pub fn resolved_key(&self) -> Option<String> {
        self.api_key
            .clone()
            .filter(|k| !k.trim().is_empty())
            .or_else(|| {
                self.api_key_env
                    .as_ref()
                    .and_then(|e| std::env::var(e).ok())
                    .filter(|k| !k.trim().is_empty())
            })
            .or_else(|| self.saved_key.clone().filter(|k| !k.trim().is_empty()))
    }
    pub fn needs_key(&self) -> bool {
        self.api_key.is_some() || self.api_key_env.is_some() || self.saved_key.is_some()
    }
    pub fn is_ready(&self) -> bool {
        !self.needs_key() || self.resolved_key().is_some()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub default_provider: String,
    #[serde(default)]
    pub default_model: String,
    #[serde(default)]
    pub default_mode: Mode,
    #[serde(default)]
    pub system_prompt: String,
    #[serde(default)]
    pub agent_prompt: String,
    #[serde(default = "default_steps")]
    pub max_agent_steps: usize,
    /// `proveedor/modelo` for the `explore` subagent; empty: the chat's model.
    #[serde(default)]
    pub explore_model: String,
    /// After the first answer the model gives the chat a name.
    #[serde(default = "yes")]
    pub auto_title: bool,
    #[serde(default)]
    pub providers: Vec<ProviderConfig>,
    #[serde(default)]
    pub web: WebConfig,
    #[serde(skip)]
    pub path: PathBuf,
}

/// `/web`: search through a local SearXNG.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebConfig {
    #[serde(default = "default_searxng")]
    pub searxng: String,
    /// Run when SearXNG is not answering (empty = never start it).
    #[serde(default = "default_searxng_start")]
    pub start_command: String,
    /// Program that prints a page as text, for pages that need JavaScript
    /// (empty = none). Run without a shell; `{url}` is the address.
    #[serde(default)]
    pub fetch_command: String,
}

fn default_searxng() -> String {
    "http://127.0.0.1:8888".into()
}

fn default_searxng_start() -> String {
    "systemctl --user start searxng".into()
}

impl Default for WebConfig {
    fn default() -> Self {
        Self { searxng: default_searxng(), start_command: default_searxng_start(), fetch_command: String::new() }
    }
}

fn default_steps() -> usize {
    60
}

fn yes() -> bool {
    true
}

pub const DEFAULT_CONFIG: &str = r#"# Configuración de synapsis
# Se crea automáticamente la primera vez. Edítala y reinicia synapsis.

# Proveedor y modelo con los que empieza un chat nuevo (vacío = el último usado
# o el primer modelo disponible).
default_provider = ""
default_model = ""
# "chat" o "agent"
default_mode = "chat"

# Prompt de sistema para el modo chat (vacío = ninguno).
system_prompt = ""
# Instrucciones extra que se añaden al prompt del modo agente.
agent_prompt = ""
# Máximo de pasos (llamadas al modelo) por turno en modo agente.
max_agent_steps = 60
# Modelo del subagente explore (busca en el proyecto y resume), p. ej. "anthropic/claude-haiku-5-5".
# Vacío: el mismo del chat. Con Ollama conviene el mismo: otro modelo local se carga aparte y usa más RAM.
explore_model = ""
# Tras la primera respuesta, el modelo le pone nombre al chat (una petición corta más).
# Con false se queda la primera frase; /title sugiere un nombre cuando quieras.
auto_title = true

# Búsqueda web con /web (SearXNG local). Si no responde, se ejecuta start_command.
[web]
searxng = "http://127.0.0.1:8888"
start_command = "systemctl --user start searxng"
# Páginas que necesitan JavaScript: programa que las lee y escribe su texto (ver README).
# fetch_command = "obscura fetch --dump markdown --timeout 20 --quiet {url}"

# ── Proveedores ──────────────────────────────────────────────────────────────
# kind = "openai"    → cualquier API compatible con OpenAI (/chat/completions)
# kind = "anthropic" → API de Claude (/v1/messages)
# kind = "ollama"    → API nativa de Ollama (/api/chat)
#
# api_key_env = variable de entorno con la clave (recomendado);
# api_key     = clave escrita aquí (evítalo si compartes el archivo).
# models      = lista fija de modelos; además se piden a la API si fetch_models = true.
# context     = cuántos tokens caben en el contexto de sus modelos, para el indicador
#               de abajo, si la API no lo dice (Anthropic y OpenRouter sí lo dicen).

[[providers]]
name = "ollama"
kind = "ollama"
base_url = "http://localhost:11434"
num_ctx = 32768

[[providers]]
name = "lmstudio"
kind = "openai"
base_url = "http://localhost:1234/v1"

[[providers]]
name = "anthropic"
kind = "anthropic"
api_key_env = "ANTHROPIC_API_KEY"
models = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]
fetch_models = false
# thinking = "adaptive"   # "off" para modelos antiguos que no lo admiten
# effort = "medium"       # low | medium | high | xhigh | max

[[providers]]
name = "openai"
kind = "openai"
base_url = "https://api.openai.com/v1"
api_key_env = "OPENAI_API_KEY"

[[providers]]
name = "openrouter"
kind = "openai"
base_url = "https://openrouter.ai/api/v1"
api_key_env = "OPENROUTER_API_KEY"

[[providers]]
name = "gemini"
kind = "openai"
base_url = "https://generativelanguage.googleapis.com/v1beta/openai"
api_key_env = "GEMINI_API_KEY"

[[providers]]
name = "groq"
kind = "openai"
base_url = "https://api.groq.com/openai/v1"
api_key_env = "GROQ_API_KEY"

[[providers]]
name = "deepseek"
kind = "openai"
base_url = "https://api.deepseek.com/v1"
api_key_env = "DEEPSEEK_API_KEY"

[[providers]]
name = "mistral"
kind = "openai"
base_url = "https://api.mistral.ai/v1"
api_key_env = "MISTRAL_API_KEY"
"#;

/// The same configuration, with its comments in English.
pub const DEFAULT_CONFIG_EN: &str = r#"# synapsis configuration
# Created automatically the first time. Edit it and restart synapsis.

# Provider and model a new chat starts with (empty = the last one used
# or the first model available).
default_provider = ""
default_model = ""
# "chat" or "agent"
default_mode = "chat"

# System prompt for chat mode (empty = none).
system_prompt = ""
# Extra instructions added to the agent mode prompt.
agent_prompt = ""
# Most steps (calls to the model) per turn in agent mode.
max_agent_steps = 60
# Model for the explore subagent (searches the project and sums up), e.g. "anthropic/claude-haiku-5-5".
# Empty: the chat's model. With Ollama the same is best: another local model loads apart and uses more RAM.
explore_model = ""
# After the first answer, the model names the chat (one more short request).
# With false the first sentence stays; /title suggests a name whenever you want.
auto_title = true

# Web search with /web (local SearXNG). If it doesn't answer, start_command runs.
[web]
searxng = "http://127.0.0.1:8888"
start_command = "systemctl --user start searxng"
# Pages that need JavaScript: a program that reads them and prints their text (see README).
# fetch_command = "obscura fetch --dump markdown --timeout 20 --quiet {url}"

# ── Providers ────────────────────────────────────────────────────────────────
# kind = "openai"    → any OpenAI-compatible API (/chat/completions)
# kind = "anthropic" → Claude's API (/v1/messages)
# kind = "ollama"    → Ollama's own API (/api/chat)
#
# api_key_env = environment variable with the key (recommended);
# api_key     = the key written here (avoid it if you share the file).
# models      = fixed list of models; also asked of the API if fetch_models = true.
# context     = how many tokens fit in its models' context, for the indicator at the
#               bottom, when the API doesn't say it (Anthropic and OpenRouter do).

[[providers]]
name = "ollama"
kind = "ollama"
base_url = "http://localhost:11434"
num_ctx = 32768

[[providers]]
name = "lmstudio"
kind = "openai"
base_url = "http://localhost:1234/v1"

[[providers]]
name = "anthropic"
kind = "anthropic"
api_key_env = "ANTHROPIC_API_KEY"
models = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]
fetch_models = false
# thinking = "adaptive"   # "off" for older models that don't support it
# effort = "medium"       # low | medium | high | xhigh | max

[[providers]]
name = "openai"
kind = "openai"
base_url = "https://api.openai.com/v1"
api_key_env = "OPENAI_API_KEY"

[[providers]]
name = "openrouter"
kind = "openai"
base_url = "https://openrouter.ai/api/v1"
api_key_env = "OPENROUTER_API_KEY"

[[providers]]
name = "gemini"
kind = "openai"
base_url = "https://generativelanguage.googleapis.com/v1beta/openai"
api_key_env = "GEMINI_API_KEY"

[[providers]]
name = "groq"
kind = "openai"
base_url = "https://api.groq.com/openai/v1"
api_key_env = "GROQ_API_KEY"

[[providers]]
name = "deepseek"
kind = "openai"
base_url = "https://api.deepseek.com/v1"
api_key_env = "DEEPSEEK_API_KEY"

[[providers]]
name = "mistral"
kind = "openai"
base_url = "https://api.mistral.ai/v1"
api_key_env = "MISTRAL_API_KEY"
"#;

/// `~/.config` or `~/.local/share`. On macOS and Windows too, where `dirs` answers
/// with `~/Library/Application Support` or `%APPDATA%`: the same paths
/// everywhere, as in the docs.
fn base_dir(var: &str, linux: Option<PathBuf>, in_home: &str) -> Option<PathBuf> {
    if !cfg!(any(target_os = "macos", windows)) {
        return linux;
    }
    let set = std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute());
    set.or_else(|| Some(dirs::home_dir()?.join(in_home)))
}

fn config_base() -> Option<PathBuf> {
    base_dir("XDG_CONFIG_HOME", dirs::config_dir(), ".config")
}

fn data_base() -> Option<PathBuf> {
    base_dir("XDG_DATA_HOME", dirs::data_dir(), ".local/share")
}

pub fn config_dir() -> PathBuf {
    config_base().unwrap_or_else(|| PathBuf::from(".")).join("synapsis")
}

pub fn data_dir() -> PathBuf {
    data_base().unwrap_or_else(|| PathBuf::from(".")).join("synapsis")
}

/// The program used to be called aitui: move its folders over once.
pub fn migrate_from_aitui() {
    let pairs = [
        (config_base(), "aitui", "synapsis"),
        (data_base(), "aitui", "synapsis"),
    ];
    for (base, old, new) in pairs {
        let Some(base) = base else { continue };
        let (old, new) = (base.join(old), base.join(new));
        if old.is_dir() && !new.exists() {
            let _ = std::fs::rename(&old, &new);
        }
    }
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

impl Config {
    pub fn load(path: Option<PathBuf>) -> Result<Config> {
        let path = path.unwrap_or_else(config_path);
        if !path.exists() {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).ok();
            }
            std::fs::write(&path, crate::lang::t(DEFAULT_CONFIG, DEFAULT_CONFIG_EN))
                .with_context(|| crate::tr!("no se pudo crear {}", "could not create {}", path.display()))?;
        }
        let text = std::fs::read_to_string(&path)
            .with_context(|| crate::tr!("no se pudo leer {}", "could not read {}", path.display()))?;
        let mut cfg: Config =
            toml::from_str(&text).with_context(|| format!("error en {}", path.display()))?;
        cfg.path = path;
        let keys = Auth::load();
        for p in &mut cfg.providers {
            p.saved_key = keys.get(&p.name).cloned();
        }
        Ok(cfg)
    }

    pub fn provider(&self, name: &str) -> Option<&ProviderConfig> {
        self.providers.iter().find(|p| p.name == name)
    }

    /// Add a provider to config.toml, or update its kind/base_url, keeping the
    /// rest of the file (comments included) as it is. Keys never go here.
    pub fn save_provider(&self, p: &ProviderConfig) -> Result<()> {
        use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};
        let text = std::fs::read_to_string(&self.path).unwrap_or_default();
        let mut doc: DocumentMut = text.parse().context(crate::lang::t("config.toml no es TOML válido", "config.toml is not valid TOML"))?;
        let kind = format!("{:?}", p.kind).to_lowercase();
        if !doc.contains_key("providers") {
            doc.insert("providers", Item::ArrayOfTables(ArrayOfTables::new()));
        }
        let arr = doc["providers"]
            .as_array_of_tables_mut()
            .context(crate::lang::t("`providers` en config.toml no es una lista [[providers]]", "`providers` in config.toml is not a [[providers]] list"))?;
        if let Some(t) = arr.iter_mut().find(|t| t.get("name").and_then(|v| v.as_str()) == Some(&p.name)) {
            t["kind"] = value(kind);
            t["base_url"] = value(p.base_url.clone());
        } else {
            let mut t = Table::new();
            t["name"] = value(p.name.clone());
            t["kind"] = value(kind);
            t["base_url"] = value(p.base_url.clone());
            if let Some(env) = &p.api_key_env {
                t["api_key_env"] = value(env.clone());
            }
            if !p.models.is_empty() {
                let mut a = toml_edit::Array::new();
                for m in &p.models {
                    a.push(m.as_str());
                }
                t["models"] = value(a);
            }
            if !p.fetch_models {
                t["fetch_models"] = value(false);
            }
            if let Some(n) = p.num_ctx {
                t["num_ctx"] = value(n as i64);
            }
            arr.push(t);
        }
        std::fs::write(&self.path, doc.to_string())
            .with_context(|| crate::tr!("no se pudo escribir {}", "could not write {}", self.path.display()))?;
        Ok(())
    }
}

/// API keys saved with /connect: ~/.local/share/synapsis/auth.json, mode 0600.
pub struct Auth;

impl Auth {
    pub fn path() -> PathBuf {
        data_dir().join("auth.json")
    }

    pub fn load() -> HashMap<String, String> {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn set(name: &str, key: Option<&str>) -> Result<()> {
        use std::io::Write;
        let mut keys = Self::load();
        match key {
            Some(k) => keys.insert(name.to_string(), k.to_string()),
            None => keys.remove(name),
        };
        std::fs::create_dir_all(data_dir())?;
        let path = Self::path();
        let mut open = std::fs::OpenOptions::new();
        open.write(true).create(true).truncate(true);
        // Only you can read it. On Windows your user folder already is private.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
        let mut f = open.open(&path).with_context(|| crate::tr!("no se pudo escribir {}", "could not write {}", path.display()))?;
        #[cfg(unix)]
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        f.write_all(serde_json::to_string_pretty(&keys)?.as_bytes())?;
        Ok(())
    }
}

/// Small persisted UI state (last model used, sidebar width…).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub sidebar_width: Option<u16>,
    #[serde(default)]
    pub sidebar_hidden: bool,
    /// Chat group → index in `theme::GROUP_COLORS`.
    #[serde(default)]
    pub group_colors: BTreeMap<String, usize>,
    /// Chat groups that show only their title.
    #[serde(default)]
    pub folded: BTreeSet<String>,
    /// Name in `theme::THEMES`.
    #[serde(default)]
    pub theme: String,
    /// "es" or "en"; empty: the system's language.
    #[serde(default)]
    pub language: String,
}

impl State {
    fn path() -> PathBuf {
        data_dir().join("state.json")
    }
    pub fn load() -> State {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) {
        if cfg!(test) {
            return; // tests must never touch the user's files
        }
        let _ = std::fs::create_dir_all(data_dir());
        if let Ok(t) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), t);
        }
    }
}
