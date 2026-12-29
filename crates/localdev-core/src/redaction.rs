use std::sync::{Arc, RwLock};

pub const REDACTED_MARKER: &str = "[REDACTED]";
pub const POISONED_LOCK_REDACTED_MARKER: &str = "[REDACTED: redactor lock poisoned]";

/// Thread-safe secret redactor used across structured logs, task output,
/// IPC error details, and diagnostic export bundles.
///
/// Fails closed if the internal `RwLock` is ever poisoned so an unexpected panic
/// in another thread can never cause unredacted credentials to be emitted.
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
        // Do NOT clear lock poisoning on write error so subsequent `redact()` calls fail closed.
        if let Ok(mut list) = self.registered.write()
            && !list.iter().any(|s| s == secret)
        {
            list.push(secret.to_string());
            // Keep longest first so partial overlaps don't leave fragments behind.
            list.sort_by_key(|s| std::cmp::Reverse(s.len()));
        }
    }

    /// Returns the byte length of the longest registered secret (0 if none or poisoned).
    pub(crate) fn max_registered_secret_len(&self) -> usize {
        match self.registered.read() {
            Ok(list) => list.first().map_or(0, String::len),
            Err(_) => 0,
        }
    }

    /// Scrubs registered secrets and supported credential formats (URLs, JSON/escaped JSON,
    /// `.env`/key-value pairs, `Authorization` headers, and CLI password/token flags).
    ///
    /// If the registered-secret lock is poisoned, fails closed by returning
    /// `POISONED_LOCK_REDACTED_MARKER` rather than risking unredacted output.
    pub fn redact(&self, input: &str) -> String {
        let mut out = input.to_string();

        let list = match self.registered.read() {
            Ok(guard) => guard,
            Err(_) => return POISONED_LOCK_REDACTED_MARKER.to_string(),
        };
        for secret in list.iter() {
            if out.contains(secret.as_str()) {
                out = out.replace(secret.as_str(), REDACTED_MARKER);
            }
        }
        drop(list);

        out = redact_url_userinfo(&out);
        out = redact_key_value_and_json(&out);
        out = redact_bearer_and_basic_tokens(&out);
        out = redact_cli_sensitive_flags(&out);
        out
    }
}

const EXACT_SENSITIVE_KEYS: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "pass",
    "secret",
    "token",
    "api_key",
    "api-key",
    "apikey",
    "app_key",
    "app-key",
    "app_previous_keys",
    "access_key",
    "access-key",
    "access_token",
    "access-token",
    "refresh_token",
    "refresh-token",
    "auth_token",
    "auth-token",
    "client_secret",
    "client-secret",
    "secret_key",
    "secret-key",
    "private_key",
    "private-key",
    "mysql_pwd",
    "mysql-pwd",
    "db_password",
    "db-password",
    "authorization",
    "proxy_authorization",
    "proxy-authorization",
    "db_url",
    "database_url",
    "redis_url",
    "mail_url",
];

const SENSITIVE_KEY_SUFFIXES: &[&str] = &[
    "_password",
    "-password",
    "_passwd",
    "-passwd",
    "_pwd",
    "-pwd",
    "_pass",
    "-pass",
    "_secret",
    "-secret",
    "_secret_key",
    "-secret-key",
    "_token",
    "-token",
    "_api_key",
    "-api-key",
    "_apikey",
    "_private_key",
    "-private-key",
    "_access_key",
    "-access-key",
    "_dsn",
    "-dsn",
];

const AUTH_SCHEMES: &[&str] = &["bearer", "basic", "digest", "token"];

const CLI_SENSITIVE_LONG_FLAGS: &[&str] = &[
    "--password",
    "--passwd",
    "--pwd",
    "--token",
    "--access-token",
    "--refresh-token",
    "--api-key",
    "--secret",
    "--client-secret",
    "--mysql-pwd",
    "--auth-token",
    "--private-key",
];

fn is_sensitive_key(raw_key: &str) -> bool {
    let lower = raw_key.to_ascii_lowercase();
    EXACT_SENSITIVE_KEYS.contains(&lower.as_str())
        || SENSITIVE_KEY_SUFFIXES.iter().any(|s| lower.ends_with(s))
}

fn is_auth_key(raw_key: &str) -> bool {
    let lower = raw_key.to_ascii_lowercase();
    lower == "authorization" || lower == "proxy_authorization" || lower == "proxy-authorization"
}

fn is_key_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

fn is_horiz_ws(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

fn is_unquoted_value_stop(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(
            b,
            b',' | b';' | b'&' | b'}' | b']' | b')' | b'>' | b'"' | b'\''
        )
}

/// Scans for `scheme://userinfo@host` and redacts credentials inside `userinfo`
/// (supports URL-encoded passwords and preserves scheme, host, port, and path).
fn redact_url_userinfo(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;

    while let Some(rel) = input[cursor..].find("://") {
        let sep_pos = cursor + rel;
        // Confirm valid URL scheme immediately before `://`.
        let mut scheme_start = sep_pos;
        while scheme_start > cursor
            && (bytes[scheme_start - 1].is_ascii_alphanumeric()
                || matches!(bytes[scheme_start - 1], b'+' | b'.' | b'-'))
        {
            scheme_start -= 1;
        }
        let valid_scheme = scheme_start < sep_pos && bytes[scheme_start].is_ascii_alphabetic();
        let after_scheme = sep_pos + 3;

        if !valid_scheme {
            out.push_str(&input[cursor..after_scheme]);
            cursor = after_scheme;
            continue;
        }

        // Authority stops at path/query/fragment or surrounding delimiter.
        let mut auth_end = after_scheme;
        while auth_end < bytes.len() {
            let b = bytes[auth_end];
            if b.is_ascii_whitespace()
                || matches!(
                    b,
                    b'/' | b'?' | b'#' | b'"' | b'\'' | b'>' | b')' | b']' | b'}' | b',' | b';'
                )
            {
                break;
            }
            auth_end += 1;
        }

        let authority = &input[after_scheme..auth_end];
        // Note: split on the LAST '@' in case password contains raw '@'.
        if let Some((userinfo, host)) = authority.rsplit_once('@')
            && !userinfo.is_empty()
        {
            out.push_str(&input[cursor..after_scheme]);
            if let Some((user, _pw)) = userinfo.split_once(':') {
                out.push_str(user);
                out.push(':');
                out.push_str(REDACTED_MARKER);
            } else {
                out.push_str(REDACTED_MARKER);
            }
            out.push('@');
            out.push_str(host);
            cursor = auth_end;
        } else {
            out.push_str(&input[cursor..auth_end]);
            cursor = auth_end;
        }
    }

    out.push_str(&input[cursor..]);
    out
}

/// Consumes a double-quoted value starting immediately after the opening quote.
/// When `json_escaped` is `true`, the delimiter is `\"` (as emitted by `tracing_subscriber::fmt().json()`).
/// Returns `(byte_offset_after_closing_quote_or_end, closed)`.
fn scan_quoted_value(input: &str, start: usize, quote: u8, json_escaped: bool) -> (usize, bool) {
    let bytes = input.as_bytes();
    let mut i = start;
    while i < bytes.len() {
        if json_escaped {
            // Inside a double-encoded JSON string (e.g. `tracing_subscriber::fmt().json()`):
            // Count consecutive backslashes before `"`:
            // - `run % 4 == 1` (`\"`, `\\\\\"`): closing quote of the inner JSON string.
            // - `run % 4 == 3` (`\\\"`): escaped quote inside the inner JSON value -> keep scanning.
            // - `run % 2 == 0` (`"`, `\\"`): unescaped outer JSON quote -> stop without crossing boundary.
            if bytes[i] == b'\\' {
                let mut run = 0;
                while i + run < bytes.len() && bytes[i + run] == b'\\' {
                    run += 1;
                }
                if i + run < bytes.len() && bytes[i + run] == b'"' {
                    if run % 4 == 1 {
                        return (i + run + 1, true);
                    }
                    if run % 4 == 3 {
                        i += run + 1;
                        continue;
                    }
                    return (i + run, false);
                }
                i += run;
                continue;
            }
            if bytes[i] == b'"' {
                return (i, false);
            }
            i += 1;
        } else {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if bytes[i] == quote {
                return (i + 1, true);
            }
            i += 1;
        }
    }
    (bytes.len(), false)
}

/// Scrubs the interior of a value slice for `Authorization`/`Bearer`/`Basic` patterns or raw secret text.
fn redact_auth_value(val: &str, out: &mut String) {
    let trimmed = val.trim_start_matches([' ', '\t']);
    let leading_len = val.len() - trimmed.len();
    out.push_str(&val[..leading_len]);

    let lower = trimmed.to_ascii_lowercase();
    for scheme in AUTH_SCHEMES {
        if lower.starts_with(scheme)
            && trimmed.len() > scheme.len()
            && is_horiz_ws(trimmed.as_bytes()[scheme.len()])
        {
            let rest = &trimmed[scheme.len()..];
            let ws_len = rest.len() - rest.trim_start_matches([' ', '\t']).len();
            let cred_part = &rest[ws_len..];
            if !cred_part.is_empty() {
                out.push_str(&trimmed[..scheme.len()]);
                out.push_str(&rest[..ws_len]);
                out.push_str(REDACTED_MARKER);
                return;
            }
        }
    }
    if !trimmed.is_empty() {
        out.push_str(REDACTED_MARKER);
    }
}

/// Handles single-pass case-insensitive key/value, `.env`, query-string, JSON, and
/// JSON-escaped (`\"key\":\"val\"`) credential redaction, including nested objects and arrays.
fn redact_key_value_and_json(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        // Detect optional opening quote: JSON-escaped `\"`, plain `"`, or `'`.
        let (key_start, quote_kind): (usize, u8) = if i + 1 < bytes.len()
            && bytes[i] == b'\\'
            && bytes[i + 1] == b'"'
            && i + 2 < bytes.len()
            && is_key_char(bytes[i + 2])
        {
            (i + 2, b'E') // JSON-escaped \"key\"
        } else if (bytes[i] == b'"' || bytes[i] == b'\'')
            && i + 1 < bytes.len()
            && is_key_char(bytes[i + 1])
        {
            (i + 1, bytes[i])
        } else if is_key_char(bytes[i]) {
            // Require valid word boundary before unquoted key.
            let boundary_ok = i == 0 || !is_key_char(bytes[i - 1]);
            if !boundary_ok {
                out.push(input[i..].chars().next().unwrap());
                i += input[i..].chars().next().unwrap().len_utf8();
                continue;
            }
            (i, 0)
        } else {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        };

        let mut key_end = key_start;
        while key_end < bytes.len() && is_key_char(bytes[key_end]) {
            key_end += 1;
        }
        let key_str = &input[key_start..key_end];

        // Match optional closing quote of the key.
        let after_key = match quote_kind {
            b'E' => {
                if key_end + 1 < bytes.len()
                    && bytes[key_end] == b'\\'
                    && bytes[key_end + 1] == b'"'
                {
                    key_end + 2
                } else {
                    out.push_str(&input[i..key_end]);
                    i = key_end;
                    continue;
                }
            }
            b'"' | b'\'' => {
                if key_end < bytes.len() && bytes[key_end] == quote_kind {
                    key_end + 1
                } else {
                    out.push_str(&input[i..key_end]);
                    i = key_end;
                    continue;
                }
            }
            _ => key_end,
        };

        // Allow optional horizontal whitespace between key and `=`/`:` for quoted keys or `:` headers.
        let mut sep_pos = after_key;
        while sep_pos < bytes.len() && is_horiz_ws(bytes[sep_pos]) {
            sep_pos += 1;
        }

        let is_valid_sep = sep_pos < bytes.len()
            && (bytes[sep_pos] == b':' || bytes[sep_pos] == b'=')
            // For unquoted keys, do not allow arbitrary space before `=`/`:` except single-word header style.
            && (quote_kind != 0 || sep_pos == after_key);

        if !is_valid_sep || !is_sensitive_key(key_str) {
            out.push_str(&input[i..key_end]);
            i = key_end;
            continue;
        }

        // Skip horizontal whitespace (and optional `\r`/`\n` inside quoted JSON pretty-print) after separator.
        let mut val_start = sep_pos + 1;
        while val_start < bytes.len() && is_horiz_ws(bytes[val_start]) {
            val_start += 1;
        }
        // Handle literal escaped `\t` (`\\t`) right after JSON separator.
        while val_start + 1 < bytes.len()
            && bytes[val_start] == b'\\'
            && bytes[val_start + 1] == b't'
        {
            val_start += 2;
        }

        // Do not consume unrelated following lines if nothing follows on the same line for unquoted keys.
        if val_start >= bytes.len() {
            out.push_str(&input[i..val_start]);
            i = val_start;
            continue;
        }

        let auth_mode = is_auth_key(key_str);

        // Emit prefix up to start of value.
        out.push_str(&input[i..val_start]);

        // Value case 1: JSON array `["val1", "val2"]` (or escaped `[\"val1\"]`).
        if bytes[val_start] == b'[' {
            out.push('[');
            let mut j = val_start + 1;
            while j < bytes.len() && bytes[j] != b']' {
                while j < bytes.len() && (bytes[j].is_ascii_whitespace() || bytes[j] == b',') {
                    out.push(bytes[j] as char);
                    j += 1;
                }
                if j >= bytes.len() || bytes[j] == b']' {
                    break;
                }
                if j + 1 < bytes.len() && bytes[j] == b'\\' && bytes[j + 1] == b'"' {
                    let (end, closed) = scan_quoted_value(input, j + 2, b'"', true);
                    out.push_str("\\\"");
                    if closed {
                        let inner = &input[j + 2..end - 2];
                        if auth_mode {
                            redact_auth_value(inner, &mut out);
                        } else if !inner.is_empty() {
                            out.push_str(REDACTED_MARKER);
                        }
                        out.push_str("\\\"");
                    } else {
                        out.push_str(REDACTED_MARKER);
                    }
                    j = end;
                } else if bytes[j] == b'"' || bytes[j] == b'\'' {
                    let q = bytes[j];
                    let (end, closed) = scan_quoted_value(input, j + 1, q, false);
                    out.push(q as char);
                    if closed {
                        let inner = &input[j + 1..end - 1];
                        if auth_mode {
                            redact_auth_value(inner, &mut out);
                        } else if !inner.is_empty() {
                            out.push_str(REDACTED_MARKER);
                        }
                        out.push(q as char);
                    } else {
                        out.push_str(REDACTED_MARKER);
                    }
                    j = end;
                } else if bytes[j] == b'{' {
                    // Nested object element — leave brace and let outer loop recurse naturally.
                    break;
                } else {
                    let mut end = j;
                    while end < bytes.len()
                        && bytes[end] != b','
                        && bytes[end] != b']'
                        && !bytes[end].is_ascii_whitespace()
                    {
                        end += 1;
                    }
                    out.push_str(REDACTED_MARKER);
                    j = end;
                }
            }
            if j < bytes.len() && bytes[j] == b']' {
                out.push(']');
                j += 1;
            }
            i = j;
            continue;
        }

        // Value case 2: JSON-escaped quoted string `\"...\"`.
        if val_start + 1 < bytes.len() && bytes[val_start] == b'\\' && bytes[val_start + 1] == b'"'
        {
            let (end, closed) = scan_quoted_value(input, val_start + 2, b'"', true);
            out.push_str("\\\"");
            if closed {
                let inner = &input[val_start + 2..end - 2];
                if auth_mode {
                    redact_auth_value(inner, &mut out);
                } else if !inner.is_empty() {
                    out.push_str(REDACTED_MARKER);
                }
                out.push_str("\\\"");
            } else {
                let inner = &input[val_start + 2..end];
                if auth_mode {
                    redact_auth_value(inner, &mut out);
                } else if !inner.is_empty() {
                    out.push_str(REDACTED_MARKER);
                }
            }
            i = end;
            continue;
        }

        // Value case 3: Plain double- or single-quoted string.
        if bytes[val_start] == b'"' || bytes[val_start] == b'\'' {
            let q = bytes[val_start];
            let (end, closed) = scan_quoted_value(input, val_start + 1, q, false);
            out.push(q as char);
            if closed {
                let inner = &input[val_start + 1..end - 1];
                if auth_mode {
                    redact_auth_value(inner, &mut out);
                } else if !inner.is_empty() {
                    out.push_str(REDACTED_MARKER);
                }
                out.push(q as char);
            } else {
                let inner = &input[val_start + 1..end];
                if auth_mode {
                    redact_auth_value(inner, &mut out);
                } else if !inner.is_empty() {
                    out.push_str(REDACTED_MARKER);
                }
            }
            i = end;
            continue;
        }

        // Value case 4: Nested JSON object `{ ... }` — leave intact so inner sensitive keys are scanned.
        if bytes[val_start] == b'{' {
            i = val_start;
            continue;
        }

        // Value case 5: Unquoted value (including `Authorization: Bearer <tok>` / `Basic <tok>`).
        if auth_mode {
            let mut end = val_start;
            // Allow scheme word + horizontal whitespace + credential token.
            let rem_lower = input[val_start..].to_ascii_lowercase();
            let mut matched_scheme = false;
            for scheme in AUTH_SCHEMES {
                if rem_lower.starts_with(scheme)
                    && input.len() > val_start + scheme.len()
                    && is_horiz_ws(bytes[val_start + scheme.len()])
                {
                    let mut p = val_start + scheme.len();
                    while p < bytes.len() && is_horiz_ws(bytes[p]) {
                        p += 1;
                    }
                    let tok_start = p;
                    while p < bytes.len() && !is_unquoted_value_stop(bytes[p]) {
                        p += 1;
                    }
                    if p > tok_start {
                        out.push_str(&input[val_start..tok_start]);
                        out.push_str(REDACTED_MARKER);
                        end = p;
                        matched_scheme = true;
                        break;
                    }
                }
            }
            if !matched_scheme {
                while end < bytes.len() && !is_unquoted_value_stop(bytes[end]) {
                    end += 1;
                }
                if end > val_start {
                    out.push_str(REDACTED_MARKER);
                }
            }
            i = end;
            continue;
        }

        // Normal unquoted value up to delimiter / whitespace.
        let mut end = val_start;
        while end < bytes.len() && !is_unquoted_value_stop(bytes[end]) {
            end += 1;
        }
        if end > val_start {
            out.push_str(REDACTED_MARKER);
        }
        i = end;
    }

    out
}

/// Catches standalone `Bearer <token>` / `Basic <token>` occurrences outside `Authorization:`.
fn redact_bearer_and_basic_tokens(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let boundary_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if boundary_ok {
            let mut matched = false;
            for scheme in ["bearer", "basic"] {
                if i + scheme.len() < bytes.len()
                    && bytes[i..i + scheme.len()].eq_ignore_ascii_case(scheme.as_bytes())
                    && is_horiz_ws(bytes[i + scheme.len()])
                {
                    let mut p = i + scheme.len();
                    while p < bytes.len() && is_horiz_ws(bytes[p]) {
                        p += 1;
                    }
                    let tok_start = p;
                    while p < bytes.len()
                        && !bytes[p].is_ascii_whitespace()
                        && !matches!(bytes[p], b'"' | b'\'' | b',' | b';' | b'}' | b']')
                    {
                        p += 1;
                    }
                    if p > tok_start {
                        let tok = &input[tok_start..p];
                        // Skip already-redacted marker or trailing escaped quote.
                        out.push_str(&input[i..tok_start]);
                        if tok == REDACTED_MARKER {
                            out.push_str(tok);
                        } else {
                            out.push_str(REDACTED_MARKER);
                        }
                        i = p;
                        matched = true;
                        break;
                    }
                }
            }
            if matched {
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

/// Redacts CLI password/secret arguments (`--password=val`, `--password val`, `-pval`, `-p val`, etc.).
fn redact_cli_sensitive_flags(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let boundary_ok = i == 0
            || bytes[i - 1].is_ascii_whitespace()
            || matches!(bytes[i - 1], b'"' | b'\'' | b'(' | b'[');

        if boundary_ok && bytes[i] == b'-' {
            // 1. Check long flags (`--password`, `--api-key`, etc.).
            let mut matched = false;
            for flag in CLI_SENSITIVE_LONG_FLAGS {
                if i + flag.len() <= bytes.len()
                    && bytes[i..i + flag.len()].eq_ignore_ascii_case(flag.as_bytes())
                {
                    let after = i + flag.len();
                    if after < bytes.len() && bytes[after] == b'=' {
                        out.push_str(&input[i..after + 1]);
                        let (end, _) = consume_cli_arg_value(input, after + 1);
                        if end > after + 1 {
                            write_redacted_cli_arg(&input[after + 1..end], &mut out);
                        }
                        i = end;
                        matched = true;
                        break;
                    } else if after < bytes.len() && is_horiz_ws(bytes[after]) {
                        let mut p = after;
                        while p < bytes.len() && is_horiz_ws(bytes[p]) {
                            p += 1;
                        }
                        if p < bytes.len() && !bytes[p].is_ascii_whitespace() {
                            out.push_str(&input[i..p]);
                            let (end, _) = consume_cli_arg_value(input, p);
                            if end > p {
                                write_redacted_cli_arg(&input[p..end], &mut out);
                            }
                            i = end;
                            matched = true;
                            break;
                        }
                    }
                }
            }
            if matched {
                continue;
            }

            // 2. Check MySQL-style short `-p` flag (exact lowercase `-p`; never `-P` port!).
            if i + 2 <= bytes.len() && &bytes[i..i + 2] == b"-p" {
                let after = i + 2;
                if after < bytes.len() && is_horiz_ws(bytes[after]) {
                    // `-p <secret>` (skip when followed by another flag like `-p --help`).
                    let mut p = after;
                    while p < bytes.len() && is_horiz_ws(bytes[p]) {
                        p += 1;
                    }
                    if p < bytes.len() && bytes[p] != b'-' && !bytes[p].is_ascii_whitespace() {
                        out.push_str(&input[i..p]);
                        let (end, _) = consume_cli_arg_value(input, p);
                        if end > p {
                            write_redacted_cli_arg(&input[p..end], &mut out);
                        }
                        i = end;
                        continue;
                    }
                } else if after < bytes.len()
                    && !bytes[after].is_ascii_whitespace()
                    && !matches!(bytes[after], b',' | b';' | b')' | b']' | b'}')
                {
                    // `-p<secret>` attached directly (e.g. `mysql -pSYNTHETIC_SECRET`).
                    out.push_str("-p");
                    let (end, _) = consume_cli_arg_value(input, after);
                    if end > after {
                        write_redacted_cli_arg(&input[after..end], &mut out);
                    }
                    i = end;
                    continue;
                }
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn consume_cli_arg_value(input: &str, start: usize) -> (usize, bool) {
    let bytes = input.as_bytes();
    if start >= bytes.len() {
        return (start, false);
    }
    if bytes[start] == b'"' || bytes[start] == b'\'' {
        return scan_quoted_value(input, start + 1, bytes[start], false);
    }
    let mut end = start;
    while end < bytes.len()
        && !bytes[end].is_ascii_whitespace()
        && !matches!(bytes[end], b',' | b';' | b')' | b']' | b'}')
    {
        end += 1;
    }
    (end, false)
}

fn write_redacted_cli_arg(raw_arg: &str, out: &mut String) {
    let bytes = raw_arg.as_bytes();
    if bytes.len() >= 2
        && ((bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[bytes.len() - 1] == b'\''))
    {
        out.push(bytes[0] as char);
        out.push_str(REDACTED_MARKER);
        out.push(bytes[bytes.len() - 1] as char);
    } else if !bytes.is_empty() && (bytes[0] == b'"' || bytes[0] == b'\'') {
        out.push(bytes[0] as char);
        out.push_str(REDACTED_MARKER);
    } else {
        out.push_str(REDACTED_MARKER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "SYNTHETIC_TEST_SECRET_123";

    #[test]
    fn redacts_registered_secrets() {
        let r = SecretRedactor::new();
        r.register_secret(S);
        let scrubbed = r.redact(&format!("Connected using {S} successfully"));
        assert!(!scrubbed.contains(S));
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
        let line = r"Apache started on 127.0.0.1:8080 (PID 1234) path=C:\Users\dev\app password_count=3 token_ttl=60";
        assert_eq!(r.redact(line), line);
    }

    #[test]
    fn high10_redacts_mixed_case_keys_and_auth_headers() {
        let r = SecretRedactor::new();
        let samples = [
            format!("Password={S}"),
            format!("app_key={S}"),
            format!("db_password={S}"),
            format!("MYSQL_PWD={S}"),
            format!("CLIENT_SECRET={S}"),
            format!("Refresh_Token={S}"),
            format!("API_KEY={S}"),
            format!("api-key: {S}"),
            format!("Private_Key={S}"),
            format!("pwd={S}"),
            format!("Authorization: Bearer {S}"),
            format!("authorization: bearer {S}"),
            format!("AUTHORIZATION:\tBearer\t{S}"),
            format!("Authorization: Basic {S}"),
            format!("authorization: basic {S}"),
        ];
        for s in samples {
            let out = r.redact(&s);
            assert!(!out.contains(S), "leaked secret in: {s} -> {out}");
        }
    }

    #[test]
    fn high10_redacts_json_escaped_nested_objects_and_arrays() {
        let r = SecretRedactor::new();
        let escaped = format!(
            r#"{{"level":"INFO","fields":{{"message":"{{\"password\":\"{S}\",\"nested\":[{{\"api_key\":\"{S}_2\"}}],\"client_secret\":\"has \\\"quote\\\" {S}_3\"}}"}}}}"#
        );
        let out = r.redact(&escaped);
        assert!(!out.contains(S), "leaked secret in escaped JSON: {out}");
        assert!(out.contains("INFO"));

        let nested_plain = format!(
            r#"{{"users":[{{"token":"{S}_A"}},{{"nested":{{"client_secret":"{S}_B"}}}}],"headers":{{"Authorization":["Bearer {S}_C","Basic {S}_D"]}}}}"#
        );
        let out2 = r.redact(&nested_plain);
        assert!(!out2.contains(S), "leaked secret in nested JSON: {out2}");
        assert!(out2.contains("users"));
        assert!(out2.contains("headers"));
    }

    #[test]
    fn high10_redacts_url_userinfo_encoded_and_query_params() {
        let r = SecretRedactor::new();
        let samples = [
            format!("https://devuser:{S}@example.test/api/v1"),
            format!("mysql://root:{S}%40encoded@127.0.0.1:3306/app"),
            format!("https://example.test/callback?token={S}&ok=1"),
            format!("https://example.test/api?api_key={S}&password={S}_p"),
        ];
        for s in samples {
            let out = r.redact(&s);
            assert!(!out.contains(S), "leaked URL secret: {s} -> {out}");
            assert!(out.contains("example.test") || out.contains("127.0.0.1:3306"));
        }
    }

    #[test]
    fn high10_redacts_cli_flags_and_preserves_port_and_unrelated_args() {
        let r = SecretRedactor::new();
        let samples = [
            format!("mysql.exe --password {S} -P 3306"),
            format!("mysql.exe --password={S} -P 3306"),
            format!("mysql.exe -p {S} -u root"),
            format!("mysql.exe -p{S} -u root"),
            format!("tool.exe --token {S} --verbose"),
            format!("tool.exe --api-key=\"{S} spaced\" --dry-run"),
        ];
        for s in samples {
            let out = r.redact(&s);
            assert!(!out.contains(S), "leaked CLI secret: {s} -> {out}");
        }
        assert_eq!(
            r.redact("mysql.exe -P 3306 -u root --host=127.0.0.1"),
            "mysql.exe -P 3306 -u root --host=127.0.0.1"
        );
    }

    #[test]
    fn high10_redacts_whitespace_variants_and_multiple_secrets() {
        let r = SecretRedactor::new();
        let line =
            format!("DB_PASSWORD=\t{S}_1\tAPI_KEY: \t{S}_2\r\nAuthorization:\tBearer\t{S}_3");
        let out = r.redact(&line);
        assert!(!out.contains(S), "leaked whitespace variant: {out}");
    }

    #[test]
    fn high10_handles_multibyte_utf8_and_replacement_chars_without_panic() {
        let r = SecretRedactor::new();
        let line = format!(
            "err b\u{FFFD}xyz \u{1F512} Bearer {S} --\u{FFFD}test password={S}_u2 mysql -p{S}_u3"
        );
        let out = r.redact(&line);
        assert!(
            !out.contains(S),
            "leaked secret near multibyte UTF-8: {out}"
        );
        assert!(out.contains("b\u{FFFD}xyz"));
    }

    #[test]
    fn high10_poisoned_rwlock_fails_closed_without_panic() {
        let r = SecretRedactor::new();
        r.register_secret("BEFORE_PANIC_SECRET");
        let r_clone = r.clone();
        let _ = std::thread::spawn(move || {
            let _guard = r_clone.registered.write().unwrap();
            panic!("intentional test panic to poison RwLock");
        })
        .join();

        // Must NOT panic and must NOT leak either registered or unregistered content!
        let out = r.redact(&format!("normal text BEFORE_PANIC_SECRET {S}"));
        assert_eq!(out, POISONED_LOCK_REDACTED_MARKER);
        assert!(!out.contains("BEFORE_PANIC_SECRET"));
        assert!(!out.contains(S));
        assert!(!out.contains("normal text"));
    }
}
