//! Provider-neutral chat types and the client that dispatches to each protocol.

pub mod anthropic;
pub mod ollama;
pub mod openai;
pub mod sse;

use std::collections::HashSet;
use std::time::Duration;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::{ProviderConfig, ProviderKind};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
    /// Shown in the UI only (errors, "stopped by user"…); never sent to a model.
    Notice,
    /// A `!command` the user ran; sent to the model as context.
    Shell,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// Raw JSON text of the arguments, as the model produced it.
    pub arguments: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    #[serde(default)]
    pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_error: bool,
    /// Reasoning / thinking text, displayed collapsed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reasoning: String,
    /// Exact Anthropic content blocks of an assistant turn (thinking blocks carry
    /// signatures that must be sent back unchanged).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provider_blocks: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Shell messages: the command line and its exit code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// User messages sent with `/skill`: its name (shown) and instructions (sent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_body: Option<String>,
    /// Files the user brought back with /undo before this message.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undone: Vec<String>,
    /// Sent with `/web`: web tools were offered for this request.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub web: bool,
    /// Set when plan mode was on for this message (true) or had just been left (false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<bool>,
    /// `@ruta` tags in a user message, and the file contents sent with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files_body: Option<String>,
    /// Images sent with a user message: paths of the stored copies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    /// Made by `/compact`: stands for everything before it, which is no longer sent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub summary: bool,
}

impl Message {
    pub fn new(role: Role, content: impl Into<String>) -> Self {
        Self {
            role,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
            is_error: false,
            reasoning: String::new(),
            provider_blocks: Vec::new(),
            model: None,
            command: None,
            exit_code: None,
            skill: None,
            skill_body: None,
            undone: Vec::new(),
            web: false,
            plan: None,
            files: Vec::new(),
            files_body: None,
            images: Vec::new(),
            summary: false,
        }
    }
    pub fn shell(command: &str, output: String, exit_code: Option<i32>) -> Self {
        let mut m = Self::new(Role::Shell, output);
        m.command = Some(command.to_string());
        m.exit_code = exit_code;
        m.is_error = exit_code != Some(0);
        m
    }
    /// How a shell message is shown to the model.
    pub fn shell_as_context(&self) -> String {
        let mut out = self.content.clone();
        const MAX: usize = 20_000;
        if out.len() > MAX {
            let mut cut = out.len() - MAX;
            while !out.is_char_boundary(cut) {
                cut += 1;
            }
            out = format!("[… {cut} bytes omitted …]\n{}", &out[cut..]);
        }
        let code = match self.exit_code {
            Some(c) => c.to_string(),
            None => "none (stopped or timed out)".into(),
        };
        format!(
            "[The user ran a command in their shell; output shared for context]\n$ {}\n```\n{}\n```\nexit code: {code}",
            self.command.as_deref().unwrap_or_default(),
            if out.trim().is_empty() { "(no output)" } else { out.trim_end() },
        )
    }
    pub fn user(content: impl Into<String>) -> Self {
        Self::new(Role::User, content)
    }
    pub fn notice(content: impl Into<String>, is_error: bool) -> Self {
        let mut m = Self::new(Role::Notice, content);
        m.is_error = is_error;
        m
    }
    pub fn tool_result(call: &ToolCall, content: impl Into<String>, is_error: bool) -> Self {
        let mut m = Self::new(Role::Tool, content);
        m.tool_call_id = Some(call.id.clone());
        m.tool_name = Some(call.name.clone());
        m.is_error = is_error;
        m
    }
}

#[derive(Clone, Debug)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

pub struct ChatRequest {
    pub model: String,
    pub system: Option<String>,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
}

#[derive(Debug, Clone)]
pub enum StreamEvent {
    Text(String),
    Reasoning(String),
    /// A tool call's arguments are being generated (name, bytes so far).
    ToolProgress(String, usize),
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
}

/// A model's name and, when the server says it, how many tokens fit in its context.
pub type Model = (String, Option<u64>);

pub struct Completion {
    pub message: Message,
    pub stop_reason: Option<String>,
    pub usage: Usage,
}

pub type OnEvent<'a> = &'a (dyn Fn(StreamEvent) + Send + Sync);

#[derive(Clone)]
pub struct Client {
    pub cfg: ProviderConfig,
    http: reqwest::Client,
}

impl Client {
    pub fn new(cfg: ProviderConfig) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            // Local models can take a long time to load before the first token.
            .read_timeout(Duration::from_secs(600))
            .build()
            .expect("http client");
        Self { cfg, http }
    }

    pub fn base_url(&self) -> String {
        let default = match self.cfg.kind {
            ProviderKind::Openai => "https://api.openai.com/v1",
            ProviderKind::Anthropic => "https://api.anthropic.com",
            ProviderKind::Ollama => "http://localhost:11434",
        };
        let b = if self.cfg.base_url.trim().is_empty() {
            default
        } else {
            self.cfg.base_url.trim()
        };
        b.trim_end_matches('/').to_string()
    }

    pub async fn stream(&self, req: &ChatRequest, on: OnEvent<'_>) -> Result<Completion> {
        match self.cfg.kind {
            ProviderKind::Openai => openai::stream(self, &self.http, req, on).await,
            ProviderKind::Anthropic => anthropic::stream(self, &self.http, req, on).await,
            ProviderKind::Ollama => ollama::stream(self, &self.http, req, on).await,
        }
    }

    pub async fn list_models(&self) -> Result<Vec<Model>> {
        let mut models = match self.cfg.kind {
            ProviderKind::Openai => openai::list_models(self, &self.http).await?,
            ProviderKind::Anthropic => anthropic::list_models(self, &self.http).await?,
            ProviderKind::Ollama => ollama::list_models(self, &self.http).await?,
        };
        if self.cfg.kind != ProviderKind::Anthropic {
            models.sort();
        }
        Ok(models)
    }
}

/// The part of a chat the model still sees: from the last summary on.
pub fn live(msgs: &[Message]) -> &[Message] {
    &msgs[msgs.iter().rposition(|m| m.summary).unwrap_or(0)..]
}

/// Middle of a long text left out; what matters tends to be at both ends.
fn clip(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max / 2).collect();
    let tail: String = s.chars().skip(n - max / 2).collect();
    format!("{head}\n[… {} characters omitted …]\n{tail}", n - max / 2 * 2)
}

/// The conversation as plain text, to ask for a summary of it. Text works for
/// every API, with or without tools, and lets long outputs be cut.
pub fn transcript(msgs: &[Message], max: usize) -> String {
    let mut out = String::new();
    for m in prepare_history(msgs) {
        let (who, limit) = match m.role {
            Role::Assistant => ("ASSISTANT", 8_000),
            Role::Tool => ("TOOL RESULT", 1_500),
            _ => ("USER", 8_000),
        };
        out.push_str(&format!("## {who}\n{}\n", clip(m.content.trim(), limit)));
        for c in &m.tool_calls {
            out.push_str(&format!("[called {} {}]\n", c.name, clip(&c.arguments, 1_000)));
        }
        out.push('\n');
    }
    clip(&out, max)
}

/// Turn a stored conversation into something every API accepts: drop UI notices
/// and empty turns, drop orphan tool results, and answer tool calls that never got
/// a result (e.g. the user stopped the agent mid-step).
pub fn prepare_history(msgs: &[Message]) -> Vec<Message> {
    let items: Vec<&Message> = live(msgs).iter().filter(|m| m.role != Role::Notice).collect();
    let mut out = Vec::with_capacity(items.len());
    let mut i = 0;
    while i < items.len() {
        let m = items[i];
        match m.role {
            Role::Assistant if !m.tool_calls.is_empty() => {
                out.push(m.clone());
                let mut seen = HashSet::new();
                let mut j = i + 1;
                while j < items.len() && items[j].role == Role::Tool {
                    let t = items[j];
                    if let Some(id) = &t.tool_call_id
                        && m.tool_calls.iter().any(|c| &c.id == id)
                        && seen.insert(id.clone())
                    {
                        out.push(t.clone());
                    }
                    j += 1;
                }
                for c in &m.tool_calls {
                    if !seen.contains(&c.id) {
                        out.push(Message::tool_result(c, "Tool call cancelled by the user.", true));
                    }
                }
                i = j;
                continue;
            }
            Role::Assistant if m.content.trim().is_empty() => {}
            Role::Tool => {}
            Role::Shell => out.push(Message::user(m.shell_as_context())),
            Role::User if m.summary => out.push(Message::user(format!(
                "[Summary of the conversation so far; the earlier messages are no longer visible to you]\n{}",
                m.content
            ))),
            Role::User if m.skill_body.is_some() || m.web || m.files_body.is_some() || m.plan.is_some() || !m.undone.is_empty() => {
                let mut text = String::new();
                if !m.undone.is_empty() {
                    text.push_str(&format!(
                        "[The user undid your file changes in: {}. Those files are back as they were before.]\n\n",
                        m.undone.join(", ")
                    ));
                }
                if let Some(on) = m.plan {
                    text.push_str(if on { crate::agent::PLAN_ON } else { crate::agent::PLAN_OFF });
                    text.push_str("\n\n");
                }
                if let Some(files) = &m.files_body {
                    text.push_str(files);
                    text.push('\n');
                }
                if let Some(body) = &m.skill_body {
                    text.push_str(body);
                    text.push_str("\n\n");
                }
                if m.web {
                    text.push_str(crate::web::WEB_HINT);
                    text.push_str("\n\n");
                }
                text.push_str(&m.content);
                let mut u = Message::user(text);
                u.images = m.images.clone();
                out.push(u);
            }
            _ => out.push(m.clone()),
        }
        i += 1;
    }
    out
}

/// Fail with a readable message when the server answered with an error status.
pub async fn check(resp: reqwest::Response) -> Result<reqwest::Response> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let text = resp.text().await.unwrap_or_default();
    bail!("HTTP {}: {}", status.as_u16(), error_text(&text))
}

pub fn error_text(text: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(text) {
        let candidates = [
            v.pointer("/error/message"),
            v.get("error"),
            v.get("message"),
            v.get("detail"),
        ];
        for c in candidates.into_iter().flatten() {
            if let Some(s) = c.as_str() {
                return s.to_string();
            }
        }
    }
    let t = text.trim();
    if t.is_empty() {
        crate::lang::t("(respuesta vacía)", "(empty answer)").into()
    } else {
        t.chars().take(500).collect()
    }
}

/// The images of a message as (media type, base64), skipping missing files.
pub fn image_data(m: &Message) -> Vec<(&'static str, String)> {
    m.images.iter().filter_map(|p| crate::images::load_b64(p)).collect()
}

pub fn new_call_id() -> String {
    format!("call_{}", &uuid::Uuid::new_v4().simple().to_string()[..12])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_for_the_summary() {
        let call = ToolCall { id: "1".into(), name: "bash".into(), arguments: r#"{"command":"ls"}"#.into() };
        let mut a = Message::new(Role::Assistant, "Miro");
        a.tool_calls = vec![call.clone()];
        let long = format!("INICIO{}FINAL", "ñ".repeat(50_000));
        let msgs = [Message::user("hola"), a, Message::tool_result(&call, long, false), Message::notice("aviso", false)];
        let t = transcript(&msgs, usize::MAX);
        for want in ["## USER\nhola", "Miro", r#"[called bash {"command":"ls"}]"#, "INICIO", "FINAL", "omitted"] {
            assert!(t.contains(want), "{want}");
        }
        assert!(!t.contains("aviso") && t.chars().count() < 2_000);
        assert!(transcript(&msgs, 100).chars().count() < 160);
    }

    #[test]
    fn images_in_each_protocol() {
        let dir = std::env::temp_dir().join(format!("synapsis-wire-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let img = dir.join("a.png");
        std::fs::write(&img, b"\x89PNG\r\n\x1a\nxx").unwrap();
        let mut m = Message::user("¿qué ves en [Imagen #1]?");
        m.images = vec![img.to_string_lossy().to_string(), "/no/existe.png".into()];
        m.web = true; // goes through the prepare_history rewrite
        let h = prepare_history(&[m]);
        assert_eq!(h[0].images.len(), 2, "images survive prepare_history");
        let b64 = crate::clipboard::base64(b"\x89PNG\r\n\x1a\nxx");

        let o = openai::to_wire(&h[0]);
        assert_eq!(o["content"][0]["type"], "text");
        assert_eq!(o["content"][1]["image_url"]["url"], format!("data:image/png;base64,{b64}"));
        assert_eq!(o["content"].as_array().unwrap().len(), 2, "missing files are skipped");

        let l = ollama::to_wire(&h[0]);
        assert_eq!(l["images"], serde_json::json!([b64]));

        let a = anthropic::to_wire(&h, false);
        let c = &a[0]["content"];
        assert_eq!(c[0]["type"], "image");
        assert_eq!(c[0]["source"]["media_type"], "image/png");
        assert_eq!(c[0]["source"]["data"], b64);
        assert_eq!(c[1]["type"], "text");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
