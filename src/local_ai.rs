// --- Cliente HTTP local opt-in para Ollama y LM Studio ---

use std::time::Duration;

use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;

use crate::ipc::AppEvent;
use crate::security;

pub const DEFAULT_OLLAMA_ENDPOINT: &str = "http://127.0.0.1:11434";
pub const DEFAULT_LM_STUDIO_ENDPOINT: &str = "http://127.0.0.1:1234";
pub const MAX_CONTEXT_CHARS: usize = 8000;
const REQUEST_TIMEOUT_SECS: u64 = 45;
const MODELS_TIMEOUT_SECS: u64 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AiProvider {
    #[default]
    Ollama,
    LmStudio,
}

impl AiProvider {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "lm_studio" | "lmstudio" => Self::LmStudio,
            _ => Self::Ollama,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ollama => "ollama",
            Self::LmStudio => "lm_studio",
        }
    }

    pub fn default_endpoint(self) -> &'static str {
        match self {
            Self::Ollama => DEFAULT_OLLAMA_ENDPOINT,
            Self::LmStudio => DEFAULT_LM_STUDIO_ENDPOINT,
        }
    }
}

pub fn normalize_endpoint(provider: AiProvider, raw: &str) -> Result<String, String> {
    let candidate = if raw.trim().is_empty() {
        provider.default_endpoint()
    } else {
        raw.trim()
    };
    let clean = candidate.trim_end_matches('/');
    if !security::is_valid_local_ai_endpoint(clean) {
        return Err(
            "Only loopback HTTP endpoints (http://127.0.0.1:<port> or http://localhost:<port>) are allowed"
                .to_string(),
        );
    }
    Ok(clean.to_string())
}

pub fn sanitize_page_context(raw: &str, max_chars: usize) -> String {
    security::sanitize_extracted_context(raw, max_chars.clamp(1, MAX_CONTEXT_CHARS))
}

pub fn parse_ollama_models(body: &str) -> Result<Vec<String>, String> {
    let val: Value =
        serde_json::from_str(body).map_err(|err| format!("Invalid Ollama JSON response: {err}"))?;
    let Some(arr) = val.get("models").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut models = Vec::new();
    for item in arr {
        if let Some(name) = item.get("name").and_then(Value::as_str) {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                models.push(trimmed.to_string());
            }
        }
    }
    Ok(models)
}

pub fn parse_lm_studio_models(body: &str) -> Result<Vec<String>, String> {
    let val: Value = serde_json::from_str(body)
        .map_err(|err| format!("Invalid LM Studio JSON response: {err}"))?;
    let Some(arr) = val.get("data").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut models = Vec::new();
    for item in arr {
        if let Some(id) = item.get("id").and_then(Value::as_str) {
            let trimmed = id.trim();
            if !trimmed.is_empty() {
                models.push(trimmed.to_string());
            }
        }
    }
    Ok(models)
}

pub fn build_chat_request_body(
    provider: AiProvider,
    model: &str,
    context: &str,
    prompt: &str,
) -> Value {
    let mut messages = Vec::new();
    let trimmed_ctx = context.trim();
    if !trimmed_ctx.is_empty() {
        messages.push(json!({
            "role": "system",
            "content": format!(
                "You are a concise local assistant inside NavIto browser. Answer using only the provided page context when relevant.\n\nPage context:\n{trimmed_ctx}"
            )
        }));
    } else {
        messages.push(json!({
            "role": "system",
            "content": "You are a concise local assistant inside NavIto browser."
        }));
    }
    messages.push(json!({
        "role": "user",
        "content": prompt.trim()
    }));

    match provider {
        AiProvider::Ollama => json!({
            "model": model.trim(),
            "messages": messages,
            "stream": false
        }),
        AiProvider::LmStudio => json!({
            "model": model.trim(),
            "messages": messages,
            "temperature": 0.2,
            "stream": false
        }),
    }
}

pub fn parse_chat_reply(provider: AiProvider, body: &str) -> Result<String, String> {
    let val: Value =
        serde_json::from_str(body).map_err(|err| format!("Invalid local AI JSON reply: {err}"))?;
    let content = match provider {
        AiProvider::Ollama => val
            .get("message")
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str),
        AiProvider::LmStudio => val
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str),
    };
    content
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Empty reply received from local AI server".to_string())
}

pub fn spawn_list_models(
    provider_raw: String,
    endpoint_raw: String,
    proxy: EventLoopProxy<AppEvent>,
) {
    std::thread::spawn(move || {
        let provider = AiProvider::parse(&provider_raw);
        let endpoint = match normalize_endpoint(provider, &endpoint_raw) {
            Ok(ep) => ep,
            Err(err) => {
                let _ = proxy.send_event(AppEvent::LocalAiModels {
                    ok: false,
                    models: Vec::new(),
                    error: Some(err),
                });
                return;
            }
        };
        let url = match provider {
            AiProvider::Ollama => format!("{endpoint}/api/tags"),
            AiProvider::LmStudio => format!("{endpoint}/v1/models"),
        };
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(MODELS_TIMEOUT_SECS)))
            .build()
            .new_agent();

        let result = agent.get(&url).call().map_err(|err| format!("{err}")).and_then(|mut resp| {
            let text = resp
                .body_mut()
                .read_to_string()
                .map_err(|err| format!("Failed reading response: {err}"))?;
            match provider {
                AiProvider::Ollama => parse_ollama_models(&text),
                AiProvider::LmStudio => parse_lm_studio_models(&text),
            }
        });

        match result {
            Ok(models) => {
                let _ = proxy.send_event(AppEvent::LocalAiModels {
                    ok: true,
                    models,
                    error: None,
                });
            }
            Err(err) => {
                let _ = proxy.send_event(AppEvent::LocalAiModels {
                    ok: false,
                    models: Vec::new(),
                    error: Some(err),
                });
            }
        }
    });
}

pub fn spawn_chat(
    request_id: u64,
    provider_raw: String,
    endpoint_raw: String,
    model: String,
    context: String,
    prompt: String,
    proxy: EventLoopProxy<AppEvent>,
) {
    std::thread::spawn(move || {
        let provider = AiProvider::parse(&provider_raw);
        if model.trim().is_empty() {
            let _ = proxy.send_event(AppEvent::LocalAiReply {
                request_id,
                ok: false,
                reply: String::new(),
                error: Some("No local AI model selected in Settings -> Local AI".to_string()),
            });
            return;
        }
        let endpoint = match normalize_endpoint(provider, &endpoint_raw) {
            Ok(ep) => ep,
            Err(err) => {
                let _ = proxy.send_event(AppEvent::LocalAiReply {
                    request_id,
                    ok: false,
                    reply: String::new(),
                    error: Some(err),
                });
                return;
            }
        };
        let url = match provider {
            AiProvider::Ollama => format!("{endpoint}/api/chat"),
            AiProvider::LmStudio => format!("{endpoint}/v1/chat/completions"),
        };
        let safe_ctx = sanitize_page_context(&context, MAX_CONTEXT_CHARS);
        let payload = build_chat_request_body(provider, &model, &safe_ctx, &prompt).to_string();
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(REQUEST_TIMEOUT_SECS)))
            .build()
            .new_agent();

        let result = agent
            .post(&url)
            .header("Content-Type", "application/json")
            .send(payload.as_str())
            .map_err(|err| format!("{err}"))
            .and_then(|mut resp| {
                let text = resp
                    .body_mut()
                    .read_to_string()
                    .map_err(|err| format!("Failed reading reply: {err}"))?;
                parse_chat_reply(provider, &text)
            });

        match result {
            Ok(reply) => {
                let _ = proxy.send_event(AppEvent::LocalAiReply {
                    request_id,
                    ok: true,
                    reply,
                    error: None,
                });
            }
            Err(err) => {
                let _ = proxy.send_event(AppEvent::LocalAiReply {
                    request_id,
                    ok: false,
                    reply: String::new(),
                    error: Some(err),
                });
            }
        }
    });
}

pub fn extract_ai_context_script(include_page: bool, include_selection: bool, max_chars: usize) -> String {
    let limit = max_chars.clamp(100, MAX_CONTEXT_CHARS);
    let page_flag = if include_page { "true" } else { "false" };
    let sel_flag = if include_selection { "true" } else { "false" };
    format!(
        r#"(() => {{
  const parts = [];
  if ({sel_flag}) {{
    const sel = String(window.getSelection ? window.getSelection() : '').trim();
    if (sel) parts.push('Selection:\n' + sel.slice(0, {limit}));
  }}
  if ({page_flag}) {{
    const clone = document.body ? document.body.cloneNode(true) : null;
    if (clone) {{
      for (const el of clone.querySelectorAll('script,style,noscript,input[type="password"],input[type="hidden"],[hidden],[aria-hidden="true"]')) {{
        el.remove();
      }}
      const bodyText = (clone.innerText || clone.textContent || '').replace(/\s+/g, ' ').trim();
      if (bodyText) parts.push('Page:\n' + bodyText.slice(0, {limit}));
    }}
  }}
  return JSON.stringify({{ text: parts.join('\n\n').slice(0, {limit}) }});
}})()"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_only_loopback_endpoints() {
        assert_eq!(
            normalize_endpoint(AiProvider::Ollama, "").unwrap(),
            "http://127.0.0.1:11434"
        );
        assert_eq!(
            normalize_endpoint(AiProvider::LmStudio, "http://localhost:1234/").unwrap(),
            "http://localhost:1234"
        );
        assert!(normalize_endpoint(AiProvider::Ollama, "https://api.openai.com").is_err());
        assert!(normalize_endpoint(AiProvider::Ollama, "http://192.168.1.50:11434").is_err());
        assert!(normalize_endpoint(AiProvider::Ollama, "http://127.0.0.1:11434?x=1").is_err());
    }

    #[test]
    fn parses_ollama_and_lm_studio_models_and_replies() {
        let ollama_models = parse_ollama_models(r#"{"models":[{"name":"llama3.2:latest"},{"name":"qwen2.5:7b"}]}"#).unwrap();
        assert_eq!(ollama_models, vec!["llama3.2:latest", "qwen2.5:7b"]);

        let lms_models = parse_lm_studio_models(r#"{"data":[{"id":"mistral-7b-instruct"}]}"#).unwrap();
        assert_eq!(lms_models, vec!["mistral-7b-instruct"]);

        let ollama_reply = parse_chat_reply(
            AiProvider::Ollama,
            r#"{"message":{"role":"assistant","content":"Hello local"}}"#,
        )
        .unwrap();
        assert_eq!(ollama_reply, "Hello local");

        let lms_reply = parse_chat_reply(
            AiProvider::LmStudio,
            r#"{"choices":[{"message":{"content":"Hi from LM Studio"}}]}"#,
        )
        .unwrap();
        assert_eq!(lms_reply, "Hi from LM Studio");
    }

    #[test]
    fn builds_chat_request_and_excludes_sensitive_fields_in_script() {
        let req = build_chat_request_body(AiProvider::Ollama, "llama3.2", "Doc text", "Summarize");
        assert_eq!(req["model"], "llama3.2");
        assert_eq!(req["stream"], false);
        assert_eq!(req["messages"][1]["content"], "Summarize");

        let script = extract_ai_context_script(true, true, 4000);
        assert!(script.contains("input[type=\"password\"]"));
        assert!(script.contains("input[type=\"hidden\"]"));
        assert!(!script.contains("document.cookie"));
        assert!(!script.contains("localStorage"));
    }
}
