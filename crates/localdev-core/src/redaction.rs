use std::sync::{Arc, RwLock};

pub const REDACTED_MARKER: &str = "[REDACTED]";
pub const POISONED_LOCK_REDACTED_MARKER: &str = "[REDACTED: redactor lock poisoned]";
const MAX_JSON_NESTING_DEPTH: usize = 32;
const REDACTED_DEPTH_LIMIT_MARKER: &str = "[REDACTED_DEPTH_LIMIT]";

/// Thread-safe secret redactor used across structured logs, task output,
/// IPC error details, and diagnostic export bundles.
///
/// Fails closed if the internal `RwLock` is ever poisoned so an unexpected panic
/// in another thread can never cause unredacted credentials to be emitted.
#[derive(Debug, Clone, Default)]
pub struct SecretRedactor {
    registered: Arc<RwLock<Vec<String>>>,
}

fn percent_encode_secret(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

fn json_escape_secret(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

impl SecretRedactor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a concrete secret value (plus JSON-escaped and percent-encoded variants when
    /// distinct) so any future occurrence is scrubbed. Empty strings and very short (< 3 char)
    /// strings are ignored to avoid corrupting normal log messages.
    pub fn register_secret(&self, secret: &str) {
        if secret.len() < 3 {
            return;
        }
        // Do NOT clear lock poisoning on write error so subsequent `redact()` calls fail closed.
        if let Ok(mut list) = self.registered.write() {
            let candidates = [
                secret.to_string(),
                json_escape_secret(secret),
                percent_encode_secret(secret),
            ];
            let mut added = false;
            for cand in candidates {
                if cand.len() >= 3 && !list.iter().any(|s| s == &cand) {
                    list.push(cand);
                    added = true;
                }
            }
            if added {
                // Keep longest first so partial overlaps don't leave fragments behind.
                list.sort_by_key(|s| std::cmp::Reverse(s.len()));
            }
        }
    }

    /// Returns the byte length of the longest registered secret (0 if none or poisoned).
    pub(crate) fn max_registered_secret_len(&self) -> usize {
        match self.registered.read() {
            Ok(list) => list.first().map_or(0, String::len),
            Err(_) => 0,
        }
    }

    /// Scrubs registered secrets and supported credential formats (URLs, JSON / double-encoded /
    /// triple-encoded JSON, `.env` / key-value pairs, `Authorization` headers, and CLI flags).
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
        out = redact_key_value_and_json_depth(&out, 0);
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
    "passphrase",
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
    "cookie",
    "set-cookie",
    "set_cookie",
    "session_id",
    "session-id",
    "dsn",
    "db_url",
    "db_uri",
    "database_url",
    "database_uri",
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
    "_passphrase",
    "-passphrase",
    "_secret",
    "-secret",
    "_secretkey",
    "_secret_key",
    "-secret-key",
    "_token",
    "-token",
    "_api_key",
    "-api-key",
    "_apikey",
    "-apikey",
    "_private_key",
    "-private-key",
    "_access_key",
    "-access-key",
    "_dsn",
    "-dsn",
    "_uri",
];

const AUTH_SCHEMES: &[&str] = &["bearer", "basic", "digest", "token"];

const CLI_SENSITIVE_LONG_FLAGS: &[&str] = &[
    "--password",
    "--passwd",
    "--pwd",
    "--pass",
    "--passphrase",
    "--db-password",
    "--db-pass",
    "--root-password",
    "--token",
    "--access-token",
    "--access_token",
    "--refresh-token",
    "--refresh_token",
    "--api-key",
    "--api_key",
    "--secret",
    "--secret-key",
    "--client-secret",
    "--client_secret",
    "--mysql-pwd",
    "--mysql_pwd",
    "--auth-token",
    "--auth_token",
    "--private-key",
    "--private_key",
];

/// Flags that are clearly unrelated options when appearing immediately after `-p `.
const CLI_KNOWN_NON_SECRET_FLAGS: &[&str] = &[
    "--help",
    "-h",
    "--version",
    "-v",
    "-V",
    "-u",
    "--user",
    "-P",
    "--port",
    "--host",
    "-S",
    "--socket",
    "-m",
    "--message",
    "-e",
    "--execute",
    "--defaults-file",
    "--defaults-extra-file",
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

/// Matches a JSON-escaped quote at `pos` with backslash count `run` belonging to `{1, 3, 7}`
/// (double-, triple-, or quadruple-encoded JSON strings). Returns `Some(run)`.
fn match_escaped_quote(bytes: &[u8], pos: usize) -> Option<usize> {
    if pos >= bytes.len() || bytes[pos] != b'\\' {
        return None;
    }
    let mut run = 0;
    while pos + run < bytes.len() && bytes[pos + run] == b'\\' {
        run += 1;
    }
    if pos + run < bytes.len() && bytes[pos + run] == b'"' && matches!(run, 1 | 3 | 7) {
        Some(run)
    } else {
        None
    }
}

/// Scans for `scheme://userinfo@host` and redacts credentials inside `userinfo`
/// (supports URL-encoded passwords, multiple `@`, and leading digits like `1https://`).
fn redact_url_userinfo(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;

    while let Some(rel) = input[cursor..].find("://") {
        let sep_pos = cursor + rel;
        // Walk backwards across scheme chars, then strip any leading non-alpha prefix (`1https://`).
        let mut scheme_start = sep_pos;
        while scheme_start > cursor
            && (bytes[scheme_start - 1].is_ascii_alphanumeric()
                || matches!(bytes[scheme_start - 1], b'+' | b'.' | b'-'))
        {
            scheme_start -= 1;
        }
        while scheme_start < sep_pos && !bytes[scheme_start].is_ascii_alphabetic() {
            scheme_start += 1;
        }
        let valid_scheme = scheme_start < sep_pos;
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
        // Split on the LAST '@' in case password contains raw '@'.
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

/// Consumes a quoted value starting immediately after the opening quote.
/// When `escape_run > 0`, matches JSON-escaped quotes at encoding depth `R = escape_run`
/// (`1` = double-encoded `\"`, `3` = triple-encoded `\\\"`, `7` = quadruple-encoded `\\\\\\\"`):
/// - Closing quote: `run % (2 * (R + 1)) == R`
/// - Escaped inner quote: `run % (2 * (R + 1)) == 2 * R + 1`
/// - Shallower outer boundary quote: anything else (`run < R` or even) -> stops without crossing boundary.
fn scan_quoted_value_run(
    input: &str,
    start: usize,
    quote: u8,
    escape_run: usize,
) -> (usize, bool) {
    let bytes = input.as_bytes();
    let mut i = start;
    while i < bytes.len() {
        if escape_run > 0 {
            let period = 2 * (escape_run + 1);
            if bytes[i] == b'\\' {
                let mut run = 0;
                while i + run < bytes.len() && bytes[i + run] == b'\\' {
                    run += 1;
                }
                if i + run < bytes.len() && bytes[i + run] == b'"' {
                    if run >= escape_run && run % period == escape_run {
                        return (i + run + 1, true);
                    }
                    if run >= escape_run && run % period == 2 * escape_run + 1 {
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

/// Scrubs the interior of a value slice for `Authorization` schemes or raw secret text.
fn redact_auth_value(val: &str, out: &mut String) {
    let trimmed = val.trim_start_matches([' ', '\t']);
    let leading_len = val.len() - trimmed.len();
    out.push_str(&val[..leading_len]);

    let tb = trimmed.as_bytes();
    for scheme in AUTH_SCHEMES {
        if tb.len() > scheme.len()
            && tb[..scheme.len()].eq_ignore_ascii_case(scheme.as_bytes())
            && is_horiz_ws(tb[scheme.len()])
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

/// Recursively redacts elements of a JSON array starting right after `[`.
/// Enforces `MAX_JSON_NESTING_DEPTH` and handles nested arrays and object+raw elements cleanly.
fn redact_array_value(
    input: &str,
    start: usize,
    auth_mode: bool,
    depth: usize,
    out: &mut String,
) -> usize {
    if depth > MAX_JSON_NESTING_DEPTH {
        out.push_str(REDACTED_DEPTH_LIMIT_MARKER);
        // Consume to matching line/end to fail closed without risking stack overflow.
        let end = input[start..]
            .find('\n')
            .map_or(input.len(), |rel| start + rel);
        return end;
    }

    let bytes = input.as_bytes();
    let mut j = start;
    while j < bytes.len() && bytes[j] != b']' {
        while j < bytes.len() && (bytes[j].is_ascii_whitespace() || bytes[j] == b',') {
            out.push(bytes[j] as char);
            j += 1;
        }
        if j >= bytes.len() || bytes[j] == b']' {
            break;
        }

        if bytes[j] == b'[' {
            out.push('[');
            j = redact_array_value(input, j + 1, auth_mode, depth + 1, out);
            continue;
        }
        if bytes[j] == b'{' {
            // Find matching `}` respecting quotes and recurse on the nested object, then continue array!
            let obj_end = find_matching_brace(input, j);
            let obj_slice = &input[j..obj_end];
            out.push_str(&redact_key_value_and_json_depth(obj_slice, depth + 1));
            j = obj_end;
            continue;
        }
        if let Some(run) = match_escaped_quote(bytes, j) {
            let open_len = run + 1;
            let (end, closed) = scan_quoted_value_run(input, j + open_len, b'"', run);
            out.push_str(&input[j..j + open_len]);
            if closed {
                let inner = &input[j + open_len..end - open_len];
                if auth_mode {
                    redact_auth_value(inner, out);
                } else if !inner.is_empty() {
                    out.push_str(REDACTED_MARKER);
                }
                out.push_str(&input[end - open_len..end]);
            } else {
                out.push_str(REDACTED_MARKER);
            }
            j = end;
            continue;
        }
        if bytes[j] == b'"' || bytes[j] == b'\'' {
            let q = bytes[j];
            let (end, closed) = scan_quoted_value_run(input, j + 1, q, 0);
            out.push(q as char);
            if closed {
                let inner = &input[j + 1..end - 1];
                if auth_mode {
                    redact_auth_value(inner, out);
                } else if !inner.is_empty() {
                    out.push_str(REDACTED_MARKER);
                }
                out.push(q as char);
            } else {
                out.push_str(REDACTED_MARKER);
            }
            j = end;
            continue;
        }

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
    if j < bytes.len() && bytes[j] == b']' {
        out.push(']');
        j += 1;
    }
    j
}

fn find_matching_brace(input: &str, open_pos: usize) -> usize {
    let bytes = input.as_bytes();
    let mut depth = 0usize;
    let mut i = open_pos;
    let mut in_quote: Option<(u8, usize)> = None;

    while i < bytes.len() {
        if let Some((q, esc_run)) = in_quote {
            if esc_run > 0 {
                let (end, _) = scan_quoted_value_run(input, i, b'"', esc_run);
                in_quote = None;
                i = end;
                continue;
            }
            let (end, _) = scan_quoted_value_run(input, i, q, 0);
            in_quote = None;
            i = end;
            continue;
        }
        if let Some(run) = match_escaped_quote(bytes, i) {
            in_quote = Some((b'"', run));
            i += run + 1;
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            in_quote = Some((bytes[i], 0));
            i += 1;
            continue;
        }
        if bytes[i] == b'{' {
            depth += 1;
        } else if bytes[i] == b'}' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return i + 1;
            }
        }
        i += 1;
    }
    bytes.len()
}

/// Skips horizontal whitespace, JSON-escaped `\t`/`\r`/`\n`, and optional newlines after `=`/`:`.
/// Returns the index where the value begins.
fn skip_post_separator_ws(bytes: &[u8], mut pos: usize, quoted_key: bool) -> usize {
    loop {
        if pos < bytes.len() && is_horiz_ws(bytes[pos]) {
            pos += 1;
            continue;
        }
        if pos + 1 < bytes.len()
            && bytes[pos] == b'\\'
            && matches!(bytes[pos + 1], b't' | b'r' | b'n')
        {
            pos += 2;
            continue;
        }
        if pos < bytes.len() && matches!(bytes[pos], b'\r' | b'\n') {
            // Look ahead past newline + indentation so we redact `"password":\n  "secret"` and
            // `password:\r\n  secret` without swallowing unrelated subsequent log lines.
            let mut look = pos;
            while look < bytes.len() && bytes[look].is_ascii_whitespace() {
                look += 1;
            }
            let indented = look > pos && bytes.get(look.saturating_sub(1)).is_some_and(|&b| is_horiz_ws(b));
            let starts_quote = look < bytes.len()
                && (bytes[look] == b'"'
                    || bytes[look] == b'\''
                    || match_escaped_quote(bytes, look).is_some());
            if quoted_key || starts_quote || indented {
                pos = look;
                continue;
            }
        }
        break;
    }
    pos
}

/// Handles single-pass case-insensitive key/value, `.env`, query-string, JSON, double-encoded
/// JSON, and triple-encoded JSON credential redaction, including nested objects and arrays.
fn redact_key_value_and_json_depth(input: &str, depth: usize) -> String {
    if depth > MAX_JSON_NESTING_DEPTH {
        return REDACTED_DEPTH_LIMIT_MARKER.to_string();
    }

    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        // Detect optional opening quote: JSON-escaped (`\"`, `\\\"`, `\\\\\\\"`), `"`, or `'`.
        let (key_start, quote_kind, esc_run): (usize, u8, usize) =
            if let Some(run) = match_escaped_quote(bytes, i)
                && i + run + 1 < bytes.len()
                && is_key_char(bytes[i + run + 1])
            {
                (i + run + 1, b'E', run)
            } else if (bytes[i] == b'"' || bytes[i] == b'\'')
                && i + 1 < bytes.len()
                && is_key_char(bytes[i + 1])
            {
                (i + 1, bytes[i], 0)
            } else if is_key_char(bytes[i]) {
                let boundary_ok = i == 0 || !is_key_char(bytes[i - 1]);
                if !boundary_ok {
                    let ch = input[i..].chars().next().unwrap();
                    out.push(ch);
                    i += ch.len_utf8();
                    continue;
                }
                (i, 0, 0)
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

        // Match closing quote of the key.
        let after_key = match quote_kind {
            b'E' => {
                if let Some(run) = match_escaped_quote(bytes, key_end)
                    && run == esc_run
                {
                    key_end + run + 1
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

        // Allow horizontal whitespace between sensitive keys and `=` / `:` (e.g. `password = secret`).
        let mut sep_pos = after_key;
        while sep_pos < bytes.len() && is_horiz_ws(bytes[sep_pos]) {
            sep_pos += 1;
        }

        let is_valid_sep = sep_pos < bytes.len()
            && (bytes[sep_pos] == b':' || bytes[sep_pos] == b'=')
            && is_sensitive_key(key_str);

        if !is_valid_sep {
            out.push_str(&input[i..key_end]);
            i = key_end;
            continue;
        }

        let val_start = skip_post_separator_ws(bytes, sep_pos + 1, quote_kind != 0);

        if val_start >= bytes.len() {
            out.push_str(&input[i..val_start]);
            i = val_start;
            continue;
        }

        let auth_mode = is_auth_key(key_str);
        out.push_str(&input[i..val_start]);

        // Value case 1: JSON array `[...]`.
        if bytes[val_start] == b'[' {
            out.push('[');
            i = redact_array_value(input, val_start + 1, auth_mode, depth + 1, &mut out);
            continue;
        }

        // Value case 2: JSON-escaped quoted string (`\"...\"`, `\\\"...\\\"`, etc.).
        if let Some(val_esc_run) = match_escaped_quote(bytes, val_start) {
            let open_len = val_esc_run + 1;
            let (end, closed) =
                scan_quoted_value_run(input, val_start + open_len, b'"', val_esc_run);
            out.push_str(&input[val_start..val_start + open_len]);
            if closed {
                let inner = &input[val_start + open_len..end - open_len];
                if auth_mode {
                    redact_auth_value(inner, &mut out);
                } else if !inner.is_empty() {
                    out.push_str(REDACTED_MARKER);
                }
                out.push_str(&input[end - open_len..end]);
            } else {
                let inner = &input[val_start + open_len..end];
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
            let (end, closed) = scan_quoted_value_run(input, val_start + 1, q, 0);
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

        // Value case 4: Nested JSON object `{ ... }` — continue scanning inner keys with depth bound.
        if bytes[val_start] == b'{' {
            let obj_end = find_matching_brace(input, val_start);
            let obj_slice = &input[val_start..obj_end];
            out.push_str(&redact_key_value_and_json_depth(obj_slice, depth + 1));
            i = obj_end;
            continue;
        }

        // Value case 5: Unquoted value (zero-allocation prefix comparison — fixes H10-3 O(n²) DoS!).
        if auth_mode {
            let mut end = val_start;
            let mut matched_scheme = false;
            for scheme in AUTH_SCHEMES {
                if val_start + scheme.len() < bytes.len()
                    && bytes[val_start..val_start + scheme.len()]
                        .eq_ignore_ascii_case(scheme.as_bytes())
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

/// Returns `true` if `tok` looks credential-like rather than an ordinary lowercase English word
/// (prevents `"Apache basic auth enabled"` false positives outside `Authorization:` headers).
fn looks_like_basic_credential(tok: &str) -> bool {
    if tok.len() < 8 {
        return false;
    }
    tok.bytes().any(|b| {
        b.is_ascii_digit() || b.is_ascii_uppercase() || matches!(b, b'+' | b'/' | b'=' | b'_' | b'-')
    })
}

/// Catches standalone `Bearer <token>` / credential-like `Basic <token>` occurrences outside
/// `Authorization:`. Stops cleanly before JSON-escaped `\"` so JSON structure stays valid.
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
                        if match_escaped_quote(bytes, p).is_some() {
                            break;
                        }
                        p += 1;
                    }
                    if p > tok_start {
                        let tok = &input[tok_start..p];
                        let should_redact = tok != REDACTED_MARKER
                            && (scheme == "bearer" || looks_like_basic_credential(tok));
                        if should_redact {
                            out.push_str(&input[i..tok_start]);
                            out.push_str(REDACTED_MARKER);
                            i = p;
                            matched = true;
                            break;
                        }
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

fn is_known_non_secret_cli_flag(tok: &str) -> bool {
    CLI_KNOWN_NON_SECRET_FLAGS.contains(&tok)
}

/// Redacts CLI password/secret arguments (`--password=val`, `--password val`, `-pval`, `-p val`,
/// `-p -secret`, JSON-escaped `--password=\"my secret\"`, and values with `,`/`;`/`)`).
fn redact_cli_sensitive_flags(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let boundary_ok = i == 0
            || bytes[i - 1].is_ascii_whitespace()
            || matches!(bytes[i - 1], b'"' | b'\'' | b'(' | b'[');

        if boundary_ok && bytes[i] == b'-' {
            // 1. Check long flags.
            let mut matched = false;
            for flag in CLI_SENSITIVE_LONG_FLAGS {
                if i + flag.len() <= bytes.len()
                    && bytes[i..i + flag.len()].eq_ignore_ascii_case(flag.as_bytes())
                {
                    let after = i + flag.len();
                    if after < bytes.len() && bytes[after] == b'=' {
                        out.push_str(&input[i..after + 1]);
                        let (end, esc_run) = consume_cli_arg_value(input, after + 1);
                        if end > after + 1 {
                            write_redacted_cli_arg(&input[after + 1..end], esc_run, &mut out);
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
                            let (end, esc_run) = consume_cli_arg_value(input, p);
                            if end > p {
                                write_redacted_cli_arg(&input[p..end], esc_run, &mut out);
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
                    let mut p = after;
                    while p < bytes.len() && is_horiz_ws(bytes[p]) {
                        p += 1;
                    }
                    if p < bytes.len() && !bytes[p].is_ascii_whitespace() {
                        let (end, esc_run) = consume_cli_arg_value(input, p);
                        let tok = &input[p..end];
                        if !is_known_non_secret_cli_flag(tok) && end > p {
                            out.push_str(&input[i..p]);
                            write_redacted_cli_arg(tok, esc_run, &mut out);
                            i = end;
                            continue;
                        }
                    }
                } else if after < bytes.len()
                    && !bytes[after].is_ascii_whitespace()
                    && !matches!(bytes[after], b'"' | b'\'')
                {
                    out.push_str("-p");
                    let (end, esc_run) = consume_cli_arg_value(input, after);
                    if end > after {
                        write_redacted_cli_arg(&input[after..end], esc_run, &mut out);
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

/// Returns `(end_offset, json_escape_run)` where `json_escape_run > 0` indicates `\"` / `\\\"` quoting.
fn consume_cli_arg_value(input: &str, start: usize) -> (usize, usize) {
    let bytes = input.as_bytes();
    if start >= bytes.len() {
        return (start, 0);
    }
    if let Some(run) = match_escaped_quote(bytes, start) {
        let (end, _) = scan_quoted_value_run(input, start + run + 1, b'"', run);
        return (end, run);
    }
    if bytes[start] == b'"' || bytes[start] == b'\'' {
        let (end, _) = scan_quoted_value_run(input, start + 1, bytes[start], 0);
        return (end, 0);
    }
    let mut end = start;
    while end < bytes.len()
        && !bytes[end].is_ascii_whitespace()
        && !matches!(bytes[end], b'"' | b'\'' | b'}' | b']')
    {
        if match_escaped_quote(bytes, end).is_some() {
            break;
        }
        end += 1;
    }
    (end, 0)
}

fn write_redacted_cli_arg(raw_arg: &str, esc_run: usize, out: &mut String) {
    let bytes = raw_arg.as_bytes();
    if esc_run > 0 {
        let wrap_len = esc_run + 1;
        if bytes.len() >= wrap_len * 2 && raw_arg[..wrap_len] == raw_arg[bytes.len() - wrap_len..] {
            out.push_str(&raw_arg[..wrap_len]);
            out.push_str(REDACTED_MARKER);
            out.push_str(&raw_arg[bytes.len() - wrap_len..]);
        } else if bytes.len() >= wrap_len {
            out.push_str(&raw_arg[..wrap_len]);
            out.push_str(REDACTED_MARKER);
        } else {
            out.push_str(REDACTED_MARKER);
        }
        return;
    }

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
    fn h10_8_redacts_encoded_registered_secrets_and_new_keys_flags() {
        let r = SecretRedactor::new();
        let raw_pw = r#"p@ss"w\ord:123"#;
        r.register_secret(raw_pw);
        assert!(!r.redact(&json_escape_secret(raw_pw)).contains("ord:123"));
        assert!(!r.redact(&percent_encode_secret(raw_pw)).contains("p%40ss"));

        for s in [
            format!("passphrase={S}"),
            format!("dsn={S}"),
            format!("cookie: session={S}"),
            format!("set-cookie: sid={S}"),
            format!("db_uri={S}"),
            format!("tool.exe --pass {S}"),
            format!("tool.exe --db-password={S}"),
            format!("tool.exe --root-password {S}"),
        ] {
            let out = r.redact(&s);
            assert!(!out.contains(S), "leaked H10-8 secret in: {s} -> {out}");
        }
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
        assert_eq!(
            r.redact("Apache basic auth enabled"),
            "Apache basic auth enabled"
        );
    }

    #[test]
    fn h10_3_repeated_authorization_headers_run_linearly() {
        let r = SecretRedactor::new();
        let payload = "authorization:a ".repeat(10_000); // ~160 KB
        let start = std::time::Instant::now();
        let out = r.redact(&payload);
        let elapsed = start.elapsed();
        assert!(
            elapsed.as_secs() < 2,
            "authorization redaction showed quadratic slowdown: {elapsed:?}"
        );
        assert!(out.contains("authorization:[REDACTED]"));
    }

    #[test]
    fn h10_4_redacts_spaced_equals_newlines_and_json_escaped_tab_space() {
        let r = SecretRedactor::new();
        for s in [
            format!("password = {S}"),
            format!("DB_PASSWORD = \"{S}\""),
            format!("api_key : {S}"),
            format!("Authorization : Digest {S}"),
            format!("\"password\":\n  \"{S}\""),
            format!("password:\r\n  {S}"),
            format!(r#"\"password\":\t \"{S}\""#),
            format!("DB_PASSWORD=\\t {S}"),
        ] {
            let out = r.redact(&s);
            assert!(!out.contains(S), "leaked H10-4 secret in: {s} -> {out}");
        }
    }

    #[test]
    fn h10_5_redacts_nested_arrays_object_plus_raw_digest_and_triple_encoded_json() {
        let r = SecretRedactor::new();
        let nested_arr = format!(r#"{{"password":[["{S}_1"],"{S}_2"]}}"#);
        let out1 = r.redact(&nested_arr);
        assert!(!out1.contains(S), "nested array leaked: {out1}");

        let obj_plus_digest = format!(
            r#"{{"Authorization":[{{"token":"{S}_1"}},"Digest {S}_2"]}}"#
        );
        let out2 = r.redact(&obj_plus_digest);
        assert!(!out2.contains(S), "obj+Digest array leaked: {out2}");

        let obj_plus_raw = format!(r#"{{"password":[{{"a":1}},"{S}_2"]}}"#);
        let out3 = r.redact(&obj_plus_raw);
        assert!(!out3.contains(S), "obj+raw array leaked: {out3}");

        // Triple-encoded JSON (`\\\"password\\\":\\\"SECRET\\\"`).
        let inner = format!(r#"{{"password":"{S}"}}"#);
        let double_enc = serde_json::to_string(&inner).unwrap();
        let triple_enc = serde_json::to_string(&double_enc).unwrap();
        let out4 = r.redact(&triple_enc);
        assert!(!out4.contains(S), "triple-encoded JSON leaked: {triple_enc} -> {out4}");

        // Deeply nested JSON hits explicit depth bound safely (no stack overflow).
        let deep = format!(
            "{}password=\"{S}\"{}",
            "[".repeat(80),
            "]".repeat(80)
        );
        let out5 = r.redact(&format!(r#"{{"password":{deep}}}"#));
        assert!(!out5.contains(S), "deeply nested JSON leaked: {out5}");
        assert!(out5.contains(REDACTED_DEPTH_LIMIT_MARKER));
    }

    #[test]
    fn h10_6_redacts_hyphen_secret_json_escaped_cli_and_delimiter_values() {
        let r = SecretRedactor::new();
        for s in [
            format!("mysql -p -{S} -u root"),
            format!("mysql -p{S},comma -u root"),
            format!("mysql --password={S};semi -u root"),
            format!("mysql --password={S})paren -u root"),
            format!(r#"{{"cmd":"mysql --password=\"my {S} pass\" -u root"}}"#),
            format!("mysql.exe --password {S} -P 3306"),
            format!("mysql.exe --password={S} -P 3306"),
            format!("mysql.exe -p {S} -u root"),
            format!("mysql.exe -p{S} -u root"),
            format!("tool.exe --token {S} --verbose"),
            format!("tool.exe --api-key=\"{S} spaced\" --dry-run"),
        ] {
            let out = r.redact(&s);
            assert!(!out.contains(S), "leaked H10-6 CLI secret: {s} -> {out}");
        }
        assert!(
            r.redact(r#"{"cmd":"mysql --password=\"my secret pass\" -u root"}"#)
                .contains(r#"\"[REDACTED]\""#),
            "JSON-escaped quotes around CLI password must be preserved"
        );
        assert_eq!(
            r.redact("mysql.exe -P 3306 -u root --host=127.0.0.1"),
            "mysql.exe -P 3306 -u root --host=127.0.0.1"
        );
        assert_eq!(
            r.redact("mysql.exe -p -u root"),
            "mysql.exe -p -u root"
        );
    }

    #[test]
    fn h10_7_standalone_bearer_preserves_json_escaped_quote() {
        let r = SecretRedactor::new();
        let line = format!(r#"{{"msg":"{{\"x\":\"Bearer {S}\"}}"}}"#);
        let out = r.redact(&line);
        assert!(!out.contains(S), "leaked Bearer secret: {out}");
        assert!(out.contains(r#"Bearer [REDACTED]\""#), "corrupted quote: {out}");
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
            format!("1https://devuser:{S}@example.test/edge"),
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
    fn high10_redacts_whitespace_variants_and_multiple_secrets() {
        let r = SecretRedactor::new();
        let line = format!("DB_PASSWORD=\t{S}_1\tAPI_KEY: \t{S}_2\r\nAuthorization:\tBearer\t{S}_3");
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

        let out = r.redact(&format!("normal text BEFORE_PANIC_SECRET {S}"));
        assert_eq!(out, POISONED_LOCK_REDACTED_MARKER);
        assert!(!out.contains("BEFORE_PANIC_SECRET"));
        assert!(!out.contains(S));
        assert!(!out.contains("normal text"));
    }
}
