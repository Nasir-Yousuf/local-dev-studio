use std::time::Duration;

use localdev_core::{ApiError, ErrorCode, SecretRedactor};
use localdev_win::{delete_secret, read_secret, store_secret};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const AI_BYOK_CREDENTIAL_TARGET: &str = "LocalDevStudio/ai-byok-key";
const AI_REQUEST_TIMEOUT_SECS: u64 = 30;
const MAX_AI_CONTEXT_CHARS: usize = 4000;
const MAX_AI_QUESTION_CHARS: usize = 600;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiTroubleshooterConfig {
    pub enabled: bool,
    /// e.g. `http://127.0.0.1:11434/api/generate` (Ollama) or `https://api.openai.com/v1/chat/completions`.
    pub endpoint_url: String,
    pub model: String,
    pub has_api_key: bool,
}

impl Default for AiTroubleshooterConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            endpoint_url: "http://127.0.0.1:11434/api/generate".into(),
            model: "llama3.2".into(),
            has_api_key: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiRedactedPreview {
    pub endpoint_url: String,
    pub model: String,
    pub redacted_context: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiTroubleshootAnswer {
    pub endpoint_url: String,
    pub model: String,
    pub answer: String,
}

/// Validates AI endpoint strictly: ONLY loopback HTTP (`127.0.0.1`/`localhost`) OR HTTPS remote URLs.
/// Rejects embedded credentials and arbitrary remote plaintext HTTP.
pub fn validate_ai_endpoint(raw: &str) -> Result<url::Url, ApiError> {
    let trimmed = raw.trim();
    let parsed = url::Url::parse(trimmed).map_err(|e| {
        ApiError::new(
            ErrorCode::ValidationFailed,
            format!("Invalid AI endpoint URL: {e}"),
        )
    })?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "AI endpoint URL must not contain embedded credentials.",
        ));
    }
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    match parsed.scheme() {
        "https" => Ok(parsed),
        "http" if host == "127.0.0.1" || host == "localhost" => Ok(parsed),
        _ => Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "AI endpoint must use HTTPS, or loopback HTTP (127.0.0.1 / localhost) for local Ollama.",
        )),
    }
}

pub fn build_redacted_preview(
    cfg: &AiTroubleshooterConfig,
    raw_context: &str,
    redactor: &SecretRedactor,
) -> AiRedactedPreview {
    let truncated: String = raw_context.chars().take(MAX_AI_CONTEXT_CHARS).collect();
    AiRedactedPreview {
        endpoint_url: cfg.endpoint_url.clone(),
        model: cfg.model.clone(),
        redacted_context: redactor.redact(&truncated),
    }
}

/// Assembles the JSON request body **after** passing both log context and user question through
/// `SecretRedactor`. Supports Ollama `/api/generate` and OpenAI-compatible chat completions.
pub fn assemble_ai_request_payload(
    cfg: &AiTroubleshooterConfig,
    raw_context: &str,
    user_question: &str,
    redactor: &SecretRedactor,
) -> Value {
    let clean_context = build_redacted_preview(cfg, raw_context, redactor).redacted_context;
    let q_trunc: String = user_question
        .trim()
        .chars()
        .take(MAX_AI_QUESTION_CHARS)
        .collect();
    let clean_question = if q_trunc.is_empty() {
        "Explain this error and suggest safe fixes for a Windows PHP/Laravel local environment."
            .to_string()
    } else {
        redactor.redact(&q_trunc)
    };
    let prompt = format!("Question: {clean_question}\n\nRedacted log excerpt:\n{clean_context}");
    let endpoint_lower = cfg.endpoint_url.trim().to_ascii_lowercase();
    if endpoint_lower.ends_with("/api/generate") {
        json!({
            "model": cfg.model.trim(),
            "prompt": prompt,
            "stream": false
        })
    } else {
        json!({
            "model": cfg.model.trim(),
            "messages": [
                {
                    "role": "system",
                    "content": "You diagnose Windows PHP, Laravel, Apache, and MySQL local development errors concisely and safely."
                },
                {
                    "role": "user",
                    "content": prompt
                }
            ]
        })
    }
}

pub fn extract_ai_response_text(body: &Value) -> Option<String> {
    if let Some(resp) = body.get("response").and_then(Value::as_str) {
        return Some(resp.trim().to_string());
    }
    if let Some(content) = body
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(Value::as_str)
    {
        return Some(content.trim().to_string());
    }
    None
}

/// Sends a strictly opt-in, user-confirmed troubleshooting request after redacting all payloads.
/// Returns immediately with zero network traffic when `!cfg.enabled` or `!confirmed`.
pub async fn send_ai_troubleshoot_request(
    cfg: &AiTroubleshooterConfig,
    raw_context: &str,
    user_question: &str,
    confirmed: bool,
    redactor: &SecretRedactor,
) -> Result<AiTroubleshootAnswer, ApiError> {
    if !cfg.enabled {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "AI Troubleshooter is disabled. Enable it and save settings before sending.",
        ));
    }
    if !confirmed {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Preview and confirm the redacted log excerpt before sending.",
        ));
    }
    let endpoint = validate_ai_endpoint(&cfg.endpoint_url)?;
    let model = cfg.model.trim();
    if model.is_empty() {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Specify a model name before sending.",
        ));
    }

    let payload = assemble_ai_request_payload(cfg, raw_context, user_question, redactor);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(AI_REQUEST_TIMEOUT_SECS))
        .build()
        .map_err(|e| {
            ApiError::new(
                ErrorCode::InternalError,
                format!("Failed to initialize HTTP client: {e}"),
            )
        })?;

    let mut req = client.post(endpoint.clone()).json(&payload);
    if let Ok(Some(api_key)) = read_secret(AI_BYOK_CREDENTIAL_TARGET) {
        let trimmed = api_key.trim();
        if !trimmed.is_empty() {
            redactor.register_secret(trimmed);
            req = req.bearer_auth(trimmed);
        }
    }

    let resp = req.send().await.map_err(|e| {
        ApiError::new(
            ErrorCode::IoError,
            format!("AI request failed: {}", redactor.redact(&e.to_string())),
        )
    })?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| {
        ApiError::new(
            ErrorCode::IoError,
            format!(
                "Failed to read AI response body: {}",
                redactor.redact(&e.to_string())
            ),
        )
    })?;
    if !status.is_success() {
        let snippet: String = redactor.redact(&text).chars().take(400).collect();
        return Err(ApiError::new(
            ErrorCode::IoError,
            format!("AI endpoint returned HTTP {status}: {snippet}"),
        ));
    }

    let json_body: Value = serde_json::from_str(&text).map_err(|e| {
        ApiError::new(
            ErrorCode::IoError,
            format!("AI endpoint returned invalid JSON: {e}"),
        )
    })?;
    let answer = extract_ai_response_text(&json_body).ok_or_else(|| {
        ApiError::new(
            ErrorCode::IoError,
            "AI endpoint JSON did not contain a recognized response field ('response' or 'choices[0].message.content').",
        )
    })?;

    Ok(AiTroubleshootAnswer {
        endpoint_url: endpoint.to_string(),
        model: model.to_string(),
        answer: redactor.redact(&answer),
    })
}

pub fn save_byok_api_key(key: &str) -> Result<(), ApiError> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "API key cannot be empty.",
        ));
    }
    store_secret(AI_BYOK_CREDENTIAL_TARGET, "byok", trimmed).map_err(ApiError::from)
}

pub fn delete_byok_api_key() -> Result<(), ApiError> {
    delete_secret(AI_BYOK_CREDENTIAL_TARGET).map_err(ApiError::from)
}

pub fn has_byok_api_key() -> bool {
    read_secret(AI_BYOK_CREDENTIAL_TARGET)
        .ok()
        .flatten()
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_opt_in_default_and_safe_ai_endpoints() {
        let cfg = AiTroubleshooterConfig::default();
        assert!(!cfg.enabled);
        assert!(validate_ai_endpoint("http://127.0.0.1:11434/api/generate").is_ok());
        assert!(validate_ai_endpoint("http://localhost:11434/v1/chat/completions").is_ok());
        assert!(validate_ai_endpoint("https://api.example.com/v1/chat/completions").is_ok());
        assert!(validate_ai_endpoint("http://api.example.com/v1/chat").is_err());
        assert!(validate_ai_endpoint("http://user:pass@127.0.0.1:11434/").is_err());
        assert!(validate_ai_endpoint("file:///etc/passwd").is_err());

        let r = SecretRedactor::new();
        r.register_secret("sk-test-secret-12345");
        let prev = build_redacted_preview(&cfg, "Bearer sk-test-secret-12345 failed", &r);
        assert!(!prev.redacted_context.contains("sk-test-secret-12345"));
        assert!(prev.redacted_context.contains("[REDACTED]"));
    }

    #[test]
    fn scrubs_secrets_before_payload_assembly_for_ollama_and_openai_shapes() {
        let r = SecretRedactor::new();
        r.register_secret("super-db-password-999");
        r.register_secret("sk-byok-canary-42");

        let ollama_cfg = AiTroubleshooterConfig {
            enabled: true,
            endpoint_url: "http://127.0.0.1:11434/api/generate".into(),
            model: "llama3.2".into(),
            has_api_key: false,
        };
        let ollama_body = assemble_ai_request_payload(
            &ollama_cfg,
            "Access denied with password super-db-password-999",
            "Why did sk-byok-canary-42 fail?",
            &r,
        );
        let serialized_ollama = ollama_body.to_string();
        assert!(!serialized_ollama.contains("super-db-password-999"));
        assert!(!serialized_ollama.contains("sk-byok-canary-42"));
        assert!(serialized_ollama.contains("[REDACTED]"));
        assert_eq!(ollama_body["stream"], false);

        let openai_cfg = AiTroubleshooterConfig {
            enabled: true,
            endpoint_url: "https://api.example.com/v1/chat/completions".into(),
            model: "gpt-4o-mini".into(),
            has_api_key: true,
        };
        let openai_body = assemble_ai_request_payload(
            &openai_cfg,
            "DB_PASSWORD=super-db-password-999",
            "Fix this",
            &r,
        );
        let serialized_openai = openai_body.to_string();
        assert!(!serialized_openai.contains("super-db-password-999"));
        assert!(serialized_openai.contains("[REDACTED]"));
        assert!(openai_body["messages"].is_array());
    }

    #[tokio::test]
    async fn refuses_disabled_or_unconfirmed_requests_without_network() {
        let r = SecretRedactor::new();
        let disabled = AiTroubleshooterConfig::default();
        assert!(
            send_ai_troubleshoot_request(&disabled, "err", "why?", true, &r)
                .await
                .is_err()
        );
        let enabled = AiTroubleshooterConfig {
            enabled: true,
            ..Default::default()
        };
        assert!(
            send_ai_troubleshoot_request(&enabled, "err", "why?", false, &r)
                .await
                .is_err()
        );
    }
}
