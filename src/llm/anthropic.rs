//! Anthropic Messages API (raw HTTP + SSE).

use anyhow::{Result, bail};
use reqwest::RequestBuilder;
use serde_json::{Value, json};

use super::{
    ChatRequest, Client, Completion, Message, Model, OnEvent, Role, StreamEvent, ToolCall, Usage, check,
    prepare_history, sse,
};

const API_VERSION: &str = "2026-10-21";
const DEFAULT_MAX_TOKENS: u32 = 64000;

fn auth(c: &Client, mut rb: RequestBuilder) -> RequestBuilder {
    if let Some(key) = c.cfg.resolved_key() {
        rb = rb.header("x-api-key", key);
    }
    if !c.cfg.headers.keys().any(|k| k.eq_ignore_ascii_case("anthropic-version")) {
        rb = rb.header("anthropic-version", API_VERSION);
    }
    for (k, v) in &c.cfg.headers {
        rb = rb.header(k, v);
    }
    rb
}

fn text_block(t: &str) -> Value {
    json!({"type": "text", "text": t})
}

/// Convert the conversation into Anthropic `messages`, merging consecutive turns
/// of the same role (tool results become `tool_result` blocks in a user turn).
pub(super) fn to_wire(history: &[Message], has_tools: bool) -> Vec<Value> {
    let mut out: Vec<(String, Vec<Value>)> = Vec::new();
    for m in history {
        // Without tools in the request the API rejects tool blocks: replay them as text.
        if !has_tools && m.role == Role::Assistant && !m.tool_calls.is_empty() {
            let mut t = m.content.clone();
            for c in &m.tool_calls {
                t.push_str(&format!("\n[used tool {} with {}]", c.name, c.arguments));
            }
            push_blocks(&mut out, "assistant", vec![text_block(t.trim())]);
            continue;
        }
        if !has_tools && m.role == Role::Tool {
            let t = format!("[result of {}]\n{}", m.tool_name.as_deref().unwrap_or("tool"), m.content);
            push_blocks(&mut out, "user", vec![text_block(&t)]);
            continue;
        }
        let (role, blocks): (&str, Vec<Value>) = match m.role {
            Role::User if !m.images.is_empty() => {
                let mut b: Vec<Value> = super::image_data(m)
                    .into_iter()
                    .map(|(mime, data)| {
                        json!({"type": "image", "source": {"type": "base64", "media_type": mime, "data": data}})
                    })
                    .collect();
                b.push(text_block(&m.content));
                ("user", b)
            }
            Role::User | Role::System | Role::Notice | Role::Shell => ("user", vec![text_block(&m.content)]),
            Role::Assistant => {
                if !m.provider_blocks.is_empty() {
                    ("assistant", m.provider_blocks.clone())
                } else {
                    let mut b = Vec::new();
                    if !m.content.trim().is_empty() {
                        b.push(text_block(&m.content));
                    }
                    for c in &m.tool_calls {
                        let input: Value =
                            serde_json::from_str(&c.arguments).unwrap_or_else(|_| json!({}));
                        let input = if input.is_object() { input } else { json!({}) };
                        b.push(json!({"type": "tool_use", "id": c.id, "name": c.name, "input": input}));
                    }
                    if b.is_empty() {
                        b.push(text_block("(no content)"));
                    }
                    ("assistant", b)
                }
            }
            Role::Tool => (
                "user",
                vec![json!({
                    "type": "tool_result",
                    "tool_use_id": m.tool_call_id.clone().unwrap_or_default(),
                    "content": if m.content.is_empty() { "(no output)" } else { m.content.as_str() },
                    "is_error": m.is_error,
                })],
            ),
        };
        push_blocks(&mut out, role, blocks);
    }
    out.into_iter()
        .map(|(role, content)| json!({"role": role, "content": content}))
        .collect()
}

fn push_blocks(out: &mut Vec<(String, Vec<Value>)>, role: &str, blocks: Vec<Value>) {
    match out.last_mut() {
        Some((r, b)) if r == role => b.extend(blocks),
        _ => out.push((role.to_string(), blocks)),
    }
}

enum Block {
    Text(String),
    Thinking { thinking: String, signature: String },
    ToolUse { id: String, name: String, json: String },
    Other(Value),
}

/// Prompt caching: the system prompt (with the tools before it) and the conversation up to
/// the last message can be read back from the cache on the next request, at a tenth of the
/// price. Two of the four marks allowed.
fn mark_cache(body: &mut Value) {
    let mark = json!({"type": "ephemeral"});
    if let Some(block) = body["system"].as_array_mut().and_then(|s| s.last_mut()) {
        block["cache_control"] = mark.clone();
    }
    let last = body["messages"].as_array_mut().and_then(|m| m.last_mut()).and_then(|m| m["content"].as_array_mut()).and_then(|c| c.last_mut());
    if let Some(block) = last.filter(|b| !matches!(b["type"].as_str(), Some("thinking" | "redacted_thinking"))) {
        block["cache_control"] = mark;
    }
}

pub async fn stream(
    c: &Client,
    http: &reqwest::Client,
    req: &ChatRequest,
    on: OnEvent<'_>,
) -> Result<Completion> {
    let mut body = json!({
        "model": req.model,
        "max_tokens": c.cfg.max_tokens.unwrap_or(DEFAULT_MAX_TOKENS),
        "stream": true,
        "messages": to_wire(&prepare_history(&req.messages), !req.tools.is_empty()),
    });
    if let Some(s) = req.system.as_ref().filter(|s| !s.trim().is_empty()) {
        body["system"] = json!([{"type": "text", "text": s}]);
    }
    mark_cache(&mut body);
    if !req.tools.is_empty() {
        body["tools"] = req
            .tools
            .iter()
            .map(|t| {
                json!({"name": t.name, "description": t.description,
                       "input_schema": t.parameters, "eager_input_streaming": true})
            })
            .collect();
    }
    match c.cfg.thinking.as_deref().unwrap_or("adaptive") {
        "off" | "none" | "" => {}
        "adaptive" => body["thinking"] = json!({"type": "adaptive", "display": "summarized"}),
        other => body["thinking"] = json!({"type": other}),
    }
    if let Some(effort) = &c.cfg.effort {
        body["output_config"] = json!({"effort": effort});
    }

    let url = format!("{}/v1/messages", c.base_url());
    let resp = check(auth(c, http.post(url)).json(&body).send().await?).await?;

    let mut blocks: Vec<Block> = Vec::new();
    let mut usage = Usage::default();
    let mut stop_reason: Option<String> = None;

    sse::for_each_event(resp, |_, data| {
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            return Ok(true);
        };
        match v["type"].as_str().unwrap_or_default() {
            "message_start" => {
                let u = &v["message"]["usage"];
                usage.input = u["input_tokens"].as_u64().unwrap_or(0)
                    + u["cache_read_input_tokens"].as_u64().unwrap_or(0)
                    + u["cache_creation_input_tokens"].as_u64().unwrap_or(0);
                usage.output = u["output_tokens"].as_u64().unwrap_or(0);
            }
            "content_block_start" => {
                let idx = v["index"].as_u64().unwrap_or(blocks.len() as u64) as usize;
                let cb = &v["content_block"];
                let block = match cb["type"].as_str().unwrap_or_default() {
                    "text" => Block::Text(cb["text"].as_str().unwrap_or_default().to_string()),
                    "thinking" => Block::Thinking {
                        thinking: cb["thinking"].as_str().unwrap_or_default().to_string(),
                        signature: cb["signature"].as_str().unwrap_or_default().to_string(),
                    },
                    "tool_use" => Block::ToolUse {
                        id: cb["id"].as_str().unwrap_or_default().to_string(),
                        name: cb["name"].as_str().unwrap_or_default().to_string(),
                        json: String::new(),
                    },
                    _ => Block::Other(cb.clone()),
                };
                while blocks.len() < idx {
                    blocks.push(Block::Other(Value::Null));
                }
                if idx < blocks.len() {
                    blocks[idx] = block;
                } else {
                    blocks.push(block);
                }
            }
            "content_block_delta" => {
                let idx = v["index"].as_u64().unwrap_or(0) as usize;
                let d = &v["delta"];
                if let Some(b) = blocks.get_mut(idx) {
                    match (b, d["type"].as_str().unwrap_or_default()) {
                        (Block::Text(t), "text_delta") => {
                            let s = d["text"].as_str().unwrap_or_default();
                            t.push_str(s);
                            on(StreamEvent::Text(s.to_string()));
                        }
                        (Block::Thinking { thinking, .. }, "thinking_delta") => {
                            let s = d["thinking"].as_str().unwrap_or_default();
                            thinking.push_str(s);
                            on(StreamEvent::Reasoning(s.to_string()));
                        }
                        (Block::Thinking { signature, .. }, "signature_delta") => {
                            signature.push_str(d["signature"].as_str().unwrap_or_default());
                        }
                        (Block::ToolUse { name, json, .. }, "input_json_delta") => {
                            json.push_str(d["partial_json"].as_str().unwrap_or_default());
                            on(StreamEvent::ToolProgress(name.clone(), json.len()));
                        }
                        _ => {}
                    }
                }
            }
            "message_delta" => {
                if let Some(r) = v["delta"]["stop_reason"].as_str() {
                    stop_reason = Some(r.to_string());
                }
                if let Some(o) = v["usage"]["output_tokens"].as_u64() {
                    usage.output = o;
                }
            }
            "message_stop" => return Ok(false),
            "error" => {
                let e = &v["error"];
                bail!(
                    "{}: {}",
                    e["type"].as_str().unwrap_or("error"),
                    e["message"].as_str().unwrap_or(crate::lang::t("error de la API", "API error"))
                );
            }
            _ => {}
        }
        Ok(true)
    })
    .await?;

    let mut message = Message::new(Role::Assistant, "");
    for b in blocks {
        match b {
            Block::Text(t) => {
                message.content.push_str(&t);
                message.provider_blocks.push(json!({"type": "text", "text": t}));
            }
            Block::Thinking { thinking, signature } => {
                if !message.reasoning.is_empty() && !thinking.is_empty() {
                    message.reasoning.push_str("\n\n");
                }
                message.reasoning.push_str(&thinking);
                message.provider_blocks.push(
                    json!({"type": "thinking", "thinking": thinking, "signature": signature}),
                );
            }
            Block::ToolUse { id, name, json } => {
                let parsed: Option<Value> = if json.trim().is_empty() {
                    Some(json!({}))
                } else {
                    serde_json::from_str(&json).ok()
                };
                message.provider_blocks.push(json!({"type": "tool_use", "id": id, "name": name,
                    "input": parsed.clone().filter(|p| p.is_object()).unwrap_or_else(|| json!({}))}));
                // Keep the raw text: if it is not valid JSON the agent reports the error.
                let arguments = if json.trim().is_empty() { "{}".to_string() } else { json };
                message.tool_calls.push(ToolCall { id, name, arguments });
            }
            Block::Other(v) if !v.is_null() => message.provider_blocks.push(v),
            Block::Other(_) => {}
        }
    }
    // Drop empty text blocks the API would reject on replay.
    message
        .provider_blocks
        .retain(|b| !(b["type"] == "text" && b["text"].as_str().is_some_and(|t| t.is_empty())));
    message.model = Some(req.model.clone());
    Ok(Completion { message, stop_reason, usage })
}

pub async fn list_models(c: &Client, http: &reqwest::Client) -> Result<Vec<Model>> {
    let url = format!("{}/v1/models?limit=100", c.base_url());
    let resp = check(auth(c, http.get(url)).send().await?).await?;
    let v: Value = resp.json().await?;
    Ok(v["data"]
        .as_array()
        .map(|a| a.iter().filter_map(|m| Some((m["id"].as_str()?.to_string(), m["max_input_tokens"].as_u64()))).collect())
        .unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_cache_marks() {
        let mut body = json!({
            "system": [{"type": "text", "text": "Eres útil."}],
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "hola"}]},
                {"role": "assistant", "content": [{"type": "text", "text": "¿sí?"}]},
                {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "1", "content": "ok"}, {"type": "text", "text": "sigue"}]},
            ],
        });
        mark_cache(&mut body);
        let eph = json!({"type": "ephemeral"});
        assert_eq!(body["system"][0]["cache_control"], eph);
        assert_eq!(body["messages"][2]["content"][1]["cache_control"], eph);
        // Only two marks: the earlier messages stay as they were.
        assert!(body["messages"][0]["content"][0].get("cache_control").is_none());
        assert!(body["messages"][2]["content"][0].get("cache_control").is_none());
        // Without a system prompt, only the conversation.
        let mut body = json!({"messages": [{"role": "user", "content": [{"type": "text", "text": "x"}]}]});
        mark_cache(&mut body);
        assert!(body.get("system").is_none_or(Value::is_null));
        assert_eq!(body["messages"][0]["content"][0]["cache_control"], eph);
    }
}
