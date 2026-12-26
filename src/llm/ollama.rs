//! Ollama native API (/api/chat). Unlike /v1 it lets us raise the context
//! window (`num_ctx`), which agent mode needs.

use anyhow::{Result, bail};
use serde_json::{Value, json};

use super::{
    ChatRequest, Client, Completion, Message, Model, OnEvent, Role, StreamEvent, ToolCall, Usage, check,
    new_call_id, prepare_history, sse,
};

pub(super) fn to_wire(m: &Message) -> Value {
    match m.role {
        Role::System => json!({"role": "system", "content": m.content}),
        Role::User if !m.images.is_empty() => {
            let images: Vec<String> = super::image_data(m).into_iter().map(|(_, d)| d).collect();
            json!({"role": "user", "content": m.content, "images": images})
        }
        Role::User | Role::Notice | Role::Shell => json!({"role": "user", "content": m.content}),
        Role::Assistant => {
            let mut v = json!({"role": "assistant", "content": m.content});
            if !m.tool_calls.is_empty() {
                v["tool_calls"] = m
                    .tool_calls
                    .iter()
                    .map(|c| {
                        let args: Value =
                            serde_json::from_str(&c.arguments).unwrap_or_else(|_| json!({}));
                        json!({"function": {"name": c.name, "arguments": args}})
                    })
                    .collect();
            }
            v
        }
        Role::Tool => json!({
            "role": "tool",
            "content": m.content,
            "tool_name": m.tool_name.clone().unwrap_or_default(),
        }),
    }
}

pub async fn stream(
    c: &Client,
    http: &reqwest::Client,
    req: &ChatRequest,
    on: OnEvent<'_>,
) -> Result<Completion> {
    let mut msgs = Vec::new();
    if let Some(s) = &req.system {
        msgs.push(json!({"role": "system", "content": s}));
    }
    msgs.extend(prepare_history(&req.messages).iter().map(to_wire));

    let mut body = json!({"model": req.model, "messages": msgs, "stream": true});
    if !req.tools.is_empty() {
        body["tools"] = req
            .tools
            .iter()
            .map(|t| {
                json!({"type": "function", "function": {
                    "name": t.name, "description": t.description, "parameters": t.parameters}})
            })
            .collect();
    }
    let mut options = serde_json::Map::new();
    if let Some(n) = c.cfg.num_ctx {
        options.insert("num_ctx".into(), json!(n));
    }
    if let Some(n) = c.cfg.max_tokens {
        options.insert("num_predict".into(), json!(n));
    }
    if !options.is_empty() {
        body["options"] = Value::Object(options);
    }
    match c.cfg.thinking.as_deref() {
        Some("off") | Some("none") => body["think"] = json!(false),
        Some("on") => body["think"] = json!(true),
        _ => {}
    }

    let url = format!("{}/api/chat", c.base_url());
    let mut rb = http.post(url).json(&body);
    for (k, v) in &c.cfg.headers {
        rb = rb.header(k, v);
    }
    if let Some(key) = c.cfg.resolved_key() {
        rb = rb.bearer_auth(key);
    }
    let resp = check(rb.send().await?).await?;

    let mut text = String::new();
    let mut reasoning = String::new();
    let mut calls: Vec<ToolCall> = Vec::new();
    let mut usage = Usage::default();
    let mut stop_reason = None;

    sse::for_each_line(resp, |line| {
        if line.trim().is_empty() {
            return Ok(true);
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return Ok(true);
        };
        if let Some(e) = v["error"].as_str() {
            bail!("{e}");
        }
        let m = &v["message"];
        if let Some(t) = m["content"].as_str().filter(|t| !t.is_empty()) {
            text.push_str(t);
            on(StreamEvent::Text(t.to_string()));
        }
        if let Some(t) = m["thinking"].as_str().filter(|t| !t.is_empty()) {
            reasoning.push_str(t);
            on(StreamEvent::Reasoning(t.to_string()));
        }
        if let Some(tcs) = m["tool_calls"].as_array() {
            for tc in tcs {
                let f = &tc["function"];
                let args = match &f["arguments"] {
                    Value::String(s) => s.clone(),
                    Value::Null => "{}".into(),
                    other => other.to_string(),
                };
                calls.push(ToolCall {
                    id: tc["id"].as_str().map(String::from).unwrap_or_else(new_call_id),
                    name: f["name"].as_str().unwrap_or_default().to_string(),
                    arguments: args,
                });
            }
        }
        if v["done"].as_bool() == Some(true) {
            usage.input = v["prompt_eval_count"].as_u64().unwrap_or(0);
            usage.output = v["eval_count"].as_u64().unwrap_or(0);
            stop_reason = v["done_reason"].as_str().map(|r| {
                if r == "length" { "max_tokens".to_string() } else { r.to_string() }
            });
            return Ok(false);
        }
        Ok(true)
    })
    .await?;

    let mut message = Message::new(Role::Assistant, text);
    message.reasoning = reasoning;
    message.tool_calls = calls;
    message.model = Some(req.model.clone());
    Ok(Completion { message, stop_reason, usage })
}

/// Without a context size: Ollama uses the `num_ctx` we send.
pub async fn list_models(c: &Client, http: &reqwest::Client) -> Result<Vec<Model>> {
    let url = format!("{}/api/tags", c.base_url());
    let resp = check(http.get(url).send().await?).await?;
    let v: Value = resp.json().await?;
    Ok(v["models"]
        .as_array()
        .map(|a| a.iter().filter_map(|m| Some((m["name"].as_str()?.to_string(), None))).collect())
        .unwrap_or_default())
}
