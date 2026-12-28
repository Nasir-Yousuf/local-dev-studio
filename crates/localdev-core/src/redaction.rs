use std::sync::{Arc, RwLock};

pub const REDACTED_MARKER: &str = "[REDACTED]";

/// Thread-safe secret redactor used across structured logs, task output,
/// IPC error details, and diagnostic export bundles.
#[derive(Debug, Clone, Default)]
pub struct SecretRedactor {
    registered: Arc<RwLock<Vec<String>>>,
}

impl SecretRedactor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a concrete secret value so any future occurrence is scrubbed.
    /// Empty strings and very short (< 3 char) strings are ignored to avoid
    /// corrupting normal log messages.
    pub fn register_secret(&self, secret: &str) {
        if secret.len() < 3 {
            return;
        }
        if let Ok(mut list) = self.registered.write()
            && !list.iter().any(|s| s == secret)
        {
            list.push(secret.to_string());
            // Keep longest first so partial overlaps don't leave fragments behind.
            list.sort_by_key(|s| std::cmp::Reverse(s.len()));
        }
    }

    /// Scrubs registered secrets and common credential key/flag patterns.
    pub fn redact(&self, input: &str) -> String {
        let mut out = input.to_string();

        if let Ok(list) = self.registered.read() {
            for secret in list.iter() {
                if out.contains(secret.as_str()) {
                    out = out.replace(secret.as_str(), REDACTED_MARKER);
                }
            }
        }

        out = redact_key_value_patterns(&out);
        out = redact_bearer_tokens(&out);
        out = redact_cli_password_flags(&out);
        out
    }
}

const SENSITIVE_KEYS: &[&str] = &[
    "DB_PASSWORD",
    "APP_KEY",
    "REDIS_PASSWORD",
    "MAIL_PASSWORD",
    "AWS_SECRET_ACCESS_KEY",
    "PASSWORD",
    "PASSWD",
    "SECRET",
    "API_KEY",
    "ACCESS_TOKEN",
    "AUTH_TOKEN",
    "password",
    "passwd",
    "secret",
];

fn redact_key_value_patterns(input: &str) -> String {
    let mut lines = Vec::new();
    for line in input.split('\n') {
        let mut result = line.to_string();
        for key in SENSITIVE_KEYS {
            result = redact_assignment(&result, key, '=');
            result = redact_assignment(&result, key, ':');
        }
        lines.push(result);
    }
    lines.join("\n")
}

fn redact_assignment(line: &str, key: &str, sep: char) -> String {
    let patterns = [format!("\"{key}\"{sep}"), format!("{key}{sep}")];
    let mut current = line.to_string();
    for pattern in patterns {
        let mut out = String::with_capacity(current.len());
        let mut rest = current.as_str();

        while let Some(pos) = rest.find(&pattern) {
            let is_quoted_key = pattern.starts_with('"');
            let valid_boundary = is_quoted_key
                || pos == 0
                || !rest[..pos]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');

            if !valid_boundary {
                out.push_str(&rest[..pos + pattern.len()]);
                rest = &rest[pos + pattern.len()..];
                continue;
            }

            out.push_str(&rest[..pos + pattern.len()]);
            let after = &rest[pos + pattern.len()..];
            let trimmed_ws = after.len() - after.trim_start_matches(' ').len();
            out.push_str(&after[..trimmed_ws]);
            let val = &after[trimmed_ws..];

            if let Some(after_quote) = val.strip_prefix('"') {
                if let Some(end) = after_quote.find('"') {
                    out.push('"');
                    out.push_str(REDACTED_MARKER);
                    out.push('"');
                    rest = &after_quote[end + 1..];
                } else {
                    out.push_str(REDACTED_MARKER);
                    rest = "";
                }
            } else if let Some(after_quote) = val.strip_prefix('\'') {
                if let Some(end) = after_quote.find('\'') {
                    out.push('\'');
                    out.push_str(REDACTED_MARKER);
                    out.push('\'');
                    rest = &after_quote[end + 1..];
                } else {
                    out.push_str(REDACTED_MARKER);
                    rest = "";
                }
            } else {
                let end = val
                    .find(|c: char| {
                        c.is_whitespace() || c == ',' || c == ';' || c == '&' || c == '}'
                    })
                    .unwrap_or(val.len());
                if end == 0 {
                    rest = val;
                } else {
                    out.push_str(REDACTED_MARKER);
                    rest = &val[end..];
                }
            }
        }

        out.push_str(rest);
        current = out;
    }

    current
}

fn redact_bearer_tokens(input: &str) -> String {
    let marker = "Bearer ";
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find(marker) {
        out.push_str(&rest[..pos + marker.len()]);
        let after = &rest[pos + marker.len()..];
        let end = after
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',')
            .unwrap_or(after.len());
        if end > 0 {
            out.push_str(REDACTED_MARKER);
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

fn redact_cli_password_flags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find("--password=") {
        out.push_str(&rest[..pos + "--password=".len()]);
        let after = &rest[pos + "--password=".len()..];
        let end = after
            .find(|c: char| c.is_whitespace())
            .unwrap_or(after.len());
        out.push_str(REDACTED_MARKER);
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_registered_secrets() {
        let r = SecretRedactor::new();
        r.register_secret("CANARY_SECRET_98765");
        let scrubbed = r.redact("Connected using CANARY_SECRET_98765 successfully");
        assert!(!scrubbed.contains("CANARY_SECRET_98765"));
        assert!(scrubbed.contains(REDACTED_MARKER));
    }

    #[test]
    fn redacts_env_json_and_cli_patterns() {
        let r = SecretRedactor::new();
        let sample = "DB_PASSWORD=supersecret\nAPP_KEY=base64:abcd==\n{\"password\": \"hunter2\"}\nAuthorization: Bearer eyJhbGciOi\nmysql --password=topsecret";
        let scrubbed = r.redact(sample);
        assert!(!scrubbed.contains("supersecret"));
        assert!(!scrubbed.contains("base64:abcd=="));
        assert!(!scrubbed.contains("hunter2"));
        assert!(!scrubbed.contains("eyJhbGciOi"));
        assert!(!scrubbed.contains("topsecret"));
    }

    #[test]
    fn leaves_unrelated_log_lines_intact() {
        let r = SecretRedactor::new();
        let line = "Apache started on 127.0.0.1:8080 (PID 1234)";
        assert_eq!(r.redact(line), line);
    }
}
