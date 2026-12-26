//! OpenAI-compatible Chat Completions (OpenAI, OpenRouter, Groq, DeepSeek, Gemini,
//! LM Studio, llama.cpp, vLLM, Ollama's /v1 …).

use anyhow::{Result, bail};
use reqwest::RequestBuilder;
use serde_json::{Value, json};

use super::{
    ChatRequest, Client, Completion, Message, Model, OnEvent, Role, StreamEvent, ToolCall, Usage, check,
    error_text, new_call_id, prepare_history, sse,
};

fn auth(c: &Client, mut rb: RequestBuilder) -> RequestBuilder {
    if let Some(key) = c.cfg.resolved_key() {
        rb = rb.bearer_auth(key);
    }
    for (k, v) in &c.cfg.headers {
        rb = rb.header(k, v);
    }
    rb
}

pub(super) fn to_wire(m: &Message) -> Value {
    match m.role {
        Role::System => json!({"role": "system", "content": m.content}),
        Role::User if !m.images.is_empty() => {
            let mut parts = vec![json!({"type": "text", "text": m.content})];
            for (mime, data) in super::image_data(m) {
                parts.push(json!({"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{data}")}}));
            }
            json!({"role": "user", "content": parts})
        }
        Role::User | Role::Notice | Role::Shell => json!({"role": "user", "content": m.content}),
        Role::Assistant => {
            let mut v = json!({"role": "assistant", "content": m.content});
            if !m.tool_calls.is_empty() {
                v["tool_calls"] = m
                    .tool_calls
                    .iter()
                    .map(|c| {
                        json!({"id": c.id, "type": "function",
                               "function": {"name": c.name, "arguments": c.arguments}})
                    })
                    .collect();
                if m.content.is_empty() {
                    v["content"] = Value::Null;
                }
            }
            v
        }
        Role::Tool => json!({
            "role": "tool",
            "tool_call_id": m.tool_call_id.clone().unwrap_or_default(),
            "content": m.content,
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

    let mut body = json!({
        "model": req.model,
        "messages": msgs,
        "stream": true,
        "stream_options": {"include_usage": true},
    });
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
    if let Some(mt) = c.cfg.max_tokens {
        body["max_tokens"] = json!(mt);
    }

    let url = format!("{}/chat/completions", c.base_url());
    let resp = check(auth(c, http.post(url)).json(&body).send().await?).await?;

    let mut text = String::new();
    let mut reasoning = String::new();
    let mut calls: Vec<ToolCall> = Vec::new();
    let mut finish: Option<String> = None;
    let mut usage = Usage::default();

    sse::for_each_event(resp, |_, data| {
        if data.trim() == "[DONE]" {
            return Ok(false);
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            return Ok(true);
        };
        if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
            bail!("{}", error_text(&json!({"error": err}).to_string()));
        }
        if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
            usage.input = u["prompt_tokens"].as_u64().unwrap_or(usage.input);
            usage.output = u["completion_tokens"].as_u64().unwrap_or(usage.output);
        }
        let Some(choice) = v["choices"].get(0) else {
            return Ok(true);
        };
        let d = &choice["delta"];
        if let Some(t) = d["content"].as_str().filter(|t| !t.is_empty()) {
            text.push_str(t);
            on(StreamEvent::Text(t.to_string()));
        }
        for key in ["reasoning_content", "reasoning"] {
            if let Some(t) = d[key].as_str().filter(|t| !t.is_empty()) {
                reasoning.push_str(t);
                on(StreamEvent::Reasoning(t.to_string()));
            }
        }
        if let Some(tcs) = d["tool_calls"].as_array() {
            for tc in tcs {
                let has_id = tc["id"].as_str().is_some_and(|s| !s.is_empty());
                let idx = match tc["index"].as_u64() {
                    Some(i) => i as usize,
                    None if has_id || calls.is_empty() => calls.len(),
                    None => calls.len() - 1,
                };
                while calls.len() <= idx {
                    calls.push(ToolCall::default());
                }
                let call = &mut calls[idx];
                if let Some(id) = tc["id"].as_str().filter(|s| !s.is_empty()) {
                    call.id = id.to_string();
                }
                if let Some(n) = tc["function"]["name"].as_str().filter(|s| !s.is_empty())
                    && call.name.is_empty()
                {
                    call.name = n.to_string();
                }
                match &tc["function"]["arguments"] {
                    Value::String(a) => call.arguments.push_str(a),
                    Value::Object(_) => call.arguments = tc["function"]["arguments"].to_string(),
                    _ => {}
                }
                on(StreamEvent::ToolProgress(call.name.clone(), call.arguments.len()));
            }
        }
        if let Some(f) = choice["finish_reason"].as_str() {
            finish = Some(f.to_string());
        }
        Ok(true)
    })
    .await?;

    for call in &mut calls {
        if call.id.is_empty() {
            call.id = new_call_id();
        }
        if call.arguments.trim().is_empty() {
            call.arguments = "{}".into();
        }
    }
    calls.retain(|c| !c.name.is_empty());

    let mut message = Message::new(Role::Assistant, text);
    message.reasoning = reasoning;
    message.tool_calls = calls;
    message.model = Some(req.model.clone());
    let stop_reason = finish.map(|f| if f == "length" { "max_tokens".into() } else { f });
    Ok(Completion { message, stop_reason, usage })
}

pub async fn list_models(c: &Client, http: &reqwest::Client) -> Result<Vec<Model>> {
    let url = format!("{}/models", c.base_url());
    let resp = check(auth(c, http.get(url)).send().await?).await?;
    let v: Value = resp.json().await?;
    // OpenRouter says how much fits in each model; most servers don't.
    Ok(v["data"]
        .as_array()
        .map(|a| a.iter().filter_map(|m| Some((m["id"].as_str()?.to_string(), m["context_length"].as_u64()))).collect())
        .unwrap_or_default())
}
