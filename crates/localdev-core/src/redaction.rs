use std::sync::{Arc, RwLock};

pub const REDACTED_MARKER: &str = "[REDACTED]";
pub const POISONED_LOCK_REDACTED_MARKER: &str = "[REDACTED: redactor lock poisoned]";
pub const REGISTRY_LIMIT_REDACTED_MARKER: &str = "[REDACTED: redactor registry limit exceeded]";
const MAX_JSON_NESTING_DEPTH: usize = 32;
const REDACTED_DEPTH_LIMIT_MARKER: &str = "[REDACTED_DEPTH_LIMIT]";
/// Bounds registered-secret memory while failing closed rather than silently dropping secrets.
const MAX_REGISTERED_SECRETS: usize = 512;
const MAX_REGISTERED_SECRET_BYTES: usize = 256 * 1024;

#[derive(Debug, Default)]
struct SecretRegistry {
    entries: Vec<String>,
    total_bytes: usize,
    overflowed: bool,
}

/// Thread-safe secret redactor used across structured logs, task output,
/// IPC error details, and diagnostic export bundles.
///
/// Fails closed if the internal `RwLock` is ever poisoned or if the bounded
/// secret registry exceeds `MAX_REGISTERED_SECRETS` / `MAX_REGISTERED_SECRET_BYTES`.
#[derive(Debug, Clone, Default)]
pub struct SecretRedactor {
    registered: Arc<RwLock<SecretRegistry>>,
}

fn percent_encode_secret(s: &str, uppercase: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            if uppercase {
                let _ = write!(&mut out, "%{b:02X}");
            } else {
                let _ = write!(&mut out, "%{b:02x}");
            }
        }
    }
    out
}

fn form_encode_secret(s: &str, uppercase: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b == b' ' {
            out.push('+');
        } else if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            if uppercase {
                let _ = write!(&mut out, "%{b:02X}");
            } else {
                let _ = write!(&mut out, "%{b:02x}");
            }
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

    /// Registers a concrete secret value plus single/double JSON-escaped, uppercase/lowercase
    /// percent-encoded, and form-encoded (`+` space) variants when distinct.
    ///
    /// Duplicate entries do not consume extra slots. Exceeding `MAX_REGISTERED_SECRETS` or
    /// `MAX_REGISTERED_SECRET_BYTES` marks the registry overflowed so `redact()` fails closed
    /// instead of silently dropping previously registered secrets.
    pub fn register_secret(&self, secret: &str) {
        if secret.len() < 3 {
            return;
        }
        // Do NOT clear lock poisoning on write error so subsequent `redact()` calls fail closed.
        if let Ok(mut reg) = self.registered.write() {
            if reg.overflowed {
                return;
            }
            let esc1 = json_escape_secret(secret);
            let esc2 = json_escape_secret(&esc1);
            let candidates = [
                secret.to_string(),
                esc1,
                esc2,
                percent_encode_secret(secret, true),
                percent_encode_secret(secret, false),
                form_encode_secret(secret, true),
                form_encode_secret(secret, false),
            ];
            let mut added = false;
            for cand in candidates {
                if cand.len() < 3 || reg.entries.iter().any(|s| s == &cand) {
                    continue;
                }
                if reg.entries.len() >= MAX_REGISTERED_SECRETS
                    || reg.total_bytes.saturating_add(cand.len()) > MAX_REGISTERED_SECRET_BYTES
                {
                    reg.overflowed = true;
                    return;
                }
                reg.total_bytes = reg.total_bytes.saturating_add(cand.len());
                reg.entries.push(cand);
                added = true;
            }
            if added {
                // Keep longest first so partial overlaps don't leave fragments behind.
                reg.entries.sort_by_key(|s| std::cmp::Reverse(s.len()));
            }
        }
    }

    /// Returns the byte length of the longest registered secret (0 if none, overflowed, or poisoned).
    pub(crate) fn max_registered_secret_len(&self) -> usize {
        match self.registered.read() {
            Ok(reg) if !reg.overflowed => reg.entries.first().map_or(0, String::len),
            _ => 0,
        }
    }

    /// Returns `true` if `split_idx` (splitting `buf` into `..=split_idx` and `split_idx+1..`)
    /// would bisect any registered secret (including secrets containing spaces/delimiters).
    pub(crate) fn split_bisects_registered_secret(&self, buf: &[u8], split_idx: usize) -> bool {
        let reg = match self.registered.read() {
            Ok(guard) => guard,
            Err(_) => return true,
        };
        if reg.overflowed {
            return true;
        }
        let split_after = split_idx.saturating_add(1);
        for secret in &reg.entries {
            let sb = secret.as_bytes();
            let slen = sb.len();
            if slen < 2 {
                continue;
            }
            let win_start = split_after.saturating_sub(slen - 1);
            let win_end = split_after.saturating_add(slen - 1).min(buf.len());
            if win_end < slen || win_start >= split_after {
                continue;
            }
            if buf[win_start..win_end].windows(slen).any(|w| w == sb) {
                return true;
            }
        }
        false
    }

    /// Scrubs registered secrets and supported credential formats (URLs, JSON / double-encoded /
    /// triple-encoded / quadruple-encoded JSON, `.env` / key-value pairs, `Authorization` headers,
    /// and CLI flags).
    ///
    /// Fails closed on poisoned lock or overflowed registry rather than risking unredacted output.
    pub fn redact(&self, input: &str) -> String {
        let mut out = input.to_string();

        let reg = match self.registered.read() {
            Ok(guard) => guard,
            Err(_) => return POISONED_LOCK_REDACTED_MARKER.to_string(),
        };
        if reg.overflowed {
            return REGISTRY_LIMIT_REDACTED_MARKER.to_string();
        }
        for secret in reg.entries.iter() {
            if out.contains(secret.as_str()) {
                out = out.replace(secret.as_str(), REDACTED_MARKER);
            }
        }
        drop(reg);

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

/// Shared single source of truth used by both `redaction.rs` and `logging.rs`.
pub(crate) const CLI_SENSITIVE_LONG_FLAGS: &[&str] = &[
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

/// Option names that indicate `-p ` was followed by another CLI flag rather than an inline password.
/// Includes sensitive flags like `--password` so `-p --password SECRET` does not consume `--password`
/// as `-p`'s value and leak `SECRET`!
const CLI_KNOWN_FLAG_NAMES: &[&str] = &[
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
    "-D",
    "--database",
    "-B",
    "-N",
    "--ssl-mode",
    "-m",
    "--message",
    "-e",
    "--execute",
    "--defaults-file",
    "--defaults-extra-file",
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

/// Counts contiguous `\` bytes starting at `pos` (used to advance past non-matching runs in O(n)).
#[inline]
pub(crate) fn count_backslash_run(bytes: &[u8], pos: usize) -> usize {
    let mut run = 0;
    while pos + run < bytes.len() && bytes[pos + run] == b'\\' {
        run += 1;
    }
    run
}

/// Given an already-counted contiguous backslash run starting at `pos`, returns `Some(run)`
/// if it forms a JSON-escaped quote at double-, triple-, or quadruple-encoding depth (`1 | 3 | 7`).
#[inline]
fn escaped_quote_from_run(bytes: &[u8], pos: usize, run: usize) -> Option<usize> {
    if pos + run < bytes.len() && bytes[pos + run] == b'"' && matches!(run, 1 | 3 | 7) {
        Some(run)
    } else {
        None
    }
}

/// Matches a JSON-escaped quote at `pos` with backslash count `run ∈ {1, 3, 7}`.
#[inline]
fn match_escaped_quote(bytes: &[u8], pos: usize) -> Option<usize> {
    if pos >= bytes.len() || bytes[pos] != b'\\' {
        return None;
    }
    let run = count_backslash_run(bytes, pos);
    escaped_quote_from_run(bytes, pos, run)
}

/// Scans for `scheme://userinfo@host` and redacts credentials inside `userinfo`
/// (supports URL-encoded passwords, multiple `@`, and leading digits like `1https://`).
fn redact_url_userinfo(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;

    while let Some(rel) = input[cursor..].find("://") {
        let sep_pos = cursor + rel;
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
/// - Shallower outer boundary quote: stops without crossing boundary.
fn scan_quoted_value_run(input: &str, start: usize, quote: u8, escape_run: usize) -> (usize, bool) {
    let bytes = input.as_bytes();
    let mut i = start;
    while i < bytes.len() {
        if escape_run > 0 {
            let period = 2 * (escape_run + 1);
            if bytes[i] == b'\\' {
                let run = count_backslash_run(bytes, i);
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

/// Redacts **all** values inside a JSON object that lives inside a sensitive parent key's value
/// (e.g. `{"password":[{"b":"SECRET"}]}` or `{"Authorization":[{"header":"Digest SECRET"}]}`).
fn redact_object_values_forced(input: &str, auth_mode: bool, depth: usize, out: &mut String) {
    if depth > MAX_JSON_NESTING_DEPTH {
        out.push_str(REDACTED_DEPTH_LIMIT_MARKER);
        return;
    }

    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b':' || bytes[i] == b'=' {
            let val_start = skip_post_separator_ws(bytes, i + 1, true);
            out.push_str(&input[i..val_start]);
            if val_start >= bytes.len() {
                break;
            }
            if bytes[val_start] == b'[' {
                out.push('[');
                i = redact_array_value(input, val_start + 1, auth_mode, depth + 1, out);
                continue;
            }
            if bytes[val_start] == b'{' {
                let obj_end = find_matching_brace(input, val_start);
                redact_object_values_forced(&input[val_start..obj_end], auth_mode, depth + 1, out);
                i = obj_end;
                continue;
            }
            if bytes[val_start] == b'\\' {
                let run = count_backslash_run(bytes, val_start);
                if let Some(esc_run) = escaped_quote_from_run(bytes, val_start, run) {
                    let open_len = esc_run + 1;
                    let (end, closed) =
                        scan_quoted_value_run(input, val_start + open_len, b'"', esc_run);
                    out.push_str(&input[val_start..val_start + open_len]);
                    if closed {
                        let inner = &input[val_start + open_len..end - open_len];
                        if auth_mode {
                            redact_auth_value(inner, out);
                        } else if !inner.is_empty() {
                            out.push_str(REDACTED_MARKER);
                        }
                        out.push_str(&input[end - open_len..end]);
                    } else {
                        out.push_str(REDACTED_MARKER);
                    }
                    i = end;
                    continue;
                }
            }
            if bytes[val_start] == b'"' || bytes[val_start] == b'\'' {
                let q = bytes[val_start];
                let (end, closed) = scan_quoted_value_run(input, val_start + 1, q, 0);
                out.push(q as char);
                if closed {
                    let inner = &input[val_start + 1..end - 1];
                    if auth_mode {
                        redact_auth_value(inner, out);
                    } else if !inner.is_empty() {
                        out.push_str(REDACTED_MARKER);
                    }
                    out.push(q as char);
                } else {
                    out.push_str(REDACTED_MARKER);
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
            continue;
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
}

/// Recursively redacts elements of a JSON array starting right after `[`.
/// Enforces `MAX_JSON_NESTING_DEPTH` and propagates sensitive parent context into nested objects!
fn redact_array_value(
    input: &str,
    start: usize,
    auth_mode: bool,
    depth: usize,
    out: &mut String,
) -> usize {
    if depth > MAX_JSON_NESTING_DEPTH {
        out.push_str(REDACTED_DEPTH_LIMIT_MARKER);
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
            // S2-H10-ARR: Force-redact ALL values inside objects nested under a sensitive key's array!
            let obj_end = find_matching_brace(input, j);
            redact_object_values_forced(&input[j..obj_end], auth_mode, depth + 1, out);
            j = obj_end;
            continue;
        }
        if bytes[j] == b'\\' {
            let run = count_backslash_run(bytes, j);
            if let Some(esc_run) = escaped_quote_from_run(bytes, j, run) {
                let open_len = esc_run + 1;
                let (end, closed) = scan_quoted_value_run(input, j + open_len, b'"', esc_run);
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
            // Non-quote backslash run: emit redacted token up to array delimiter in O(n).
            let mut end = j + run;
            while end < bytes.len()
                && bytes[end] != b','
                && bytes[end] != b']'
                && !bytes[end].is_ascii_whitespace()
            {
                end += 1;
            }
            out.push_str(REDACTED_MARKER);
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
            let (end, _) = scan_quoted_value_run(input, i, q, esc_run);
            in_quote = None;
            i = end;
            continue;
        }
        if bytes[i] == b'\\' {
            let run = count_backslash_run(bytes, i);
            if let Some(esc_run) = escaped_quote_from_run(bytes, i, run) {
                in_quote = Some((b'"', esc_run));
                i += esc_run + 1;
                continue;
            }
            // S2-H10-DOS: Advance past the entire non-matching backslash run in O(1) step!
            i += run;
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

/// Skips horizontal whitespace, single- or multi-backslash JSON-escaped `\t`/`\r`/`\n`
/// (e.g. `\t`, `\\r\\n`, `\\\\t`), and optional newlines after `=`/`:`.
fn skip_post_separator_ws(bytes: &[u8], mut pos: usize, quoted_key: bool) -> usize {
    loop {
        if pos < bytes.len() && is_horiz_ws(bytes[pos]) {
            pos += 1;
            continue;
        }
        if pos < bytes.len() && bytes[pos] == b'\\' {
            let run = count_backslash_run(bytes, pos);
            if pos + run < bytes.len() && matches!(bytes[pos + run], b't' | b'r' | b'n') {
                pos += run + 1;
                continue;
            }
        }
        if pos < bytes.len() && matches!(bytes[pos], b'\r' | b'\n') {
            let mut look = pos;
            while look < bytes.len() && bytes[look].is_ascii_whitespace() {
                look += 1;
            }
            let indented = look > pos
                && bytes
                    .get(look.saturating_sub(1))
                    .is_some_and(|&b| is_horiz_ws(b));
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

/// Handles single-pass case-insensitive key/value, `.env`, query-string, JSON, double-encoded,
/// triple-encoded, and quadruple-encoded JSON credential redaction, including nested objects/arrays.
fn redact_key_value_and_json_depth(input: &str, depth: usize) -> String {
    if depth > MAX_JSON_NESTING_DEPTH {
        return REDACTED_DEPTH_LIMIT_MARKER.to_string();
    }

    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        // S2-H10-DOS: If we hit a backslash run that does NOT start an escaped key quote,
        // emit and skip the ENTIRE run in one step (eliminating O(n²) rescanning!).
        if bytes[i] == b'\\' {
            let run = count_backslash_run(bytes, i);
            let Some(esc_run) = escaped_quote_from_run(bytes, i, run) else {
                out.push_str(&input[i..i + run]);
                i += run;
                continue;
            };
            if i + esc_run + 1 >= bytes.len() || !is_key_char(bytes[i + esc_run + 1]) {
                out.push_str(&input[i..i + esc_run + 1]);
                i += esc_run + 1;
                continue;
            }
            let key_start = i + esc_run + 1;
            let (next_i, consumed) =
                process_candidate_key(input, bytes, i, key_start, b'E', esc_run, depth, &mut out);
            if consumed {
                i = next_i;
                continue;
            }
            out.push_str(&input[i..next_i]);
            i = next_i;
            continue;
        }

        let (key_start, quote_kind): (usize, u8) = if (bytes[i] == b'"' || bytes[i] == b'\'')
            && i + 1 < bytes.len()
            && is_key_char(bytes[i + 1])
        {
            (i + 1, bytes[i])
        } else if is_key_char(bytes[i]) {
            let boundary_ok = i == 0 || !is_key_char(bytes[i - 1]);
            if !boundary_ok {
                let ch = input[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
                continue;
            }
            (i, 0)
        } else {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        };

        let (next_i, consumed) =
            process_candidate_key(input, bytes, i, key_start, quote_kind, 0, depth, &mut out);
        if !consumed {
            out.push_str(&input[i..next_i]);
        }
        i = next_i;
    }

    out
}

#[allow(clippy::too_many_arguments)]
fn process_candidate_key(
    input: &str,
    bytes: &[u8],
    i: usize,
    key_start: usize,
    quote_kind: u8,
    esc_run: usize,
    depth: usize,
    out: &mut String,
) -> (usize, bool) {
    let mut key_end = key_start;
    while key_end < bytes.len() && is_key_char(bytes[key_end]) {
        key_end += 1;
    }
    let key_str = &input[key_start..key_end];

    let after_key = match quote_kind {
        b'E' => {
            if let Some(run) = match_escaped_quote(bytes, key_end)
                && run == esc_run
            {
                key_end + run + 1
            } else {
                return (key_end, false);
            }
        }
        b'"' | b'\'' => {
            if key_end < bytes.len() && bytes[key_end] == quote_kind {
                key_end + 1
            } else {
                return (key_end, false);
            }
        }
        _ => key_end,
    };

    let mut sep_pos = after_key;
    while sep_pos < bytes.len() && is_horiz_ws(bytes[sep_pos]) {
        sep_pos += 1;
    }

    let is_valid_sep = sep_pos < bytes.len()
        && (bytes[sep_pos] == b':' || bytes[sep_pos] == b'=')
        && is_sensitive_key(key_str);

    if !is_valid_sep {
        return (key_end, false);
    }

    let val_start = skip_post_separator_ws(bytes, sep_pos + 1, quote_kind != 0);
    if val_start >= bytes.len() {
        out.push_str(&input[i..val_start]);
        return (val_start, true);
    }

    let auth_mode = is_auth_key(key_str);
    out.push_str(&input[i..val_start]);

    // Value case 1: JSON array `[...]`.
    if bytes[val_start] == b'[' {
        out.push('[');
        let next_i = redact_array_value(input, val_start + 1, auth_mode, depth + 1, out);
        return (next_i, true);
    }

    // Value case 2: JSON-escaped quoted string (`\"...\"`, `\\\"...\\\"`, etc.).
    if bytes[val_start] == b'\\' {
        let run = count_backslash_run(bytes, val_start);
        if let Some(val_esc_run) = escaped_quote_from_run(bytes, val_start, run) {
            let open_len = val_esc_run + 1;
            let (end, closed) =
                scan_quoted_value_run(input, val_start + open_len, b'"', val_esc_run);
            out.push_str(&input[val_start..val_start + open_len]);
            if closed {
                let inner = &input[val_start + open_len..end - open_len];
                if auth_mode {
                    redact_auth_value(inner, out);
                } else if !inner.is_empty() {
                    out.push_str(REDACTED_MARKER);
                }
                out.push_str(&input[end - open_len..end]);
            } else {
                let inner = &input[val_start + open_len..end];
                if auth_mode {
                    redact_auth_value(inner, out);
                } else if !inner.is_empty() {
                    out.push_str(REDACTED_MARKER);
                }
            }
            return (end, true);
        }
    }

    // Value case 3: Plain double- or single-quoted string.
    if bytes[val_start] == b'"' || bytes[val_start] == b'\'' {
        let q = bytes[val_start];
        let (end, closed) = scan_quoted_value_run(input, val_start + 1, q, 0);
        out.push(q as char);
        if closed {
            let inner = &input[val_start + 1..end - 1];
            if auth_mode {
                redact_auth_value(inner, out);
            } else if !inner.is_empty() {
                out.push_str(REDACTED_MARKER);
            }
            out.push(q as char);
        } else {
            let inner = &input[val_start + 1..end];
            if auth_mode {
                redact_auth_value(inner, out);
            } else if !inner.is_empty() {
                out.push_str(REDACTED_MARKER);
            }
        }
        return (end, true);
    }

    // Value case 4: Nested JSON object `{ ... }` — continue scanning inner keys with depth bound.
    if bytes[val_start] == b'{' {
        let obj_end = find_matching_brace(input, val_start);
        out.push_str(&redact_key_value_and_json_depth(
            &input[val_start..obj_end],
            depth + 1,
        ));
        return (obj_end, true);
    }

    // Value case 5: Unquoted value (zero-alloc prefix check).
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
        return (end, true);
    }

    let mut end = val_start;
    while end < bytes.len() && !is_unquoted_value_stop(bytes[end]) {
        end += 1;
    }
    if end > val_start {
        out.push_str(REDACTED_MARKER);
    }
    (end, true)
}

/// Returns `true` if `tok` looks credential-like rather than an ordinary lowercase English word.
fn looks_like_basic_credential(tok: &str) -> bool {
    if tok.len() < 8 {
        return false;
    }
    tok.bytes().any(|b| {
        b.is_ascii_digit()
            || b.is_ascii_uppercase()
            || matches!(b, b'+' | b'/' | b'=' | b'_' | b'-')
    })
}

/// Catches standalone `Bearer <token>` / credential-like `Basic <token>` occurrences outside
/// `Authorization:`. Stops cleanly before any JSON-escaped odd backslash quote (`\"`, `\\\"`, `\\\\\"`).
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
                        if bytes[p] == b'\\' {
                            // S2-H10-DOS & H10-7: Count full run once and stop before any odd `\"` quote.
                            let run = count_backslash_run(bytes, p);
                            if p + run < bytes.len() && bytes[p + run] == b'"' && run % 2 == 1 {
                                break;
                            }
                            p += run;
                            continue;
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

fn is_known_cli_flag_name(tok: &str) -> bool {
    let base = tok.split_once('=').map_or(tok, |(k, _)| k);
    CLI_KNOWN_FLAG_NAMES.contains(&base)
}

/// Redacts CLI password/secret arguments (`--password=val`, `--password val`, `-pval`, `-p val`,
/// `-p"val"`, `-p'val'`, `-p -secret`, JSON-escaped `--password=\"my secret\"`, and values with `,`/`;`/`)`).
fn redact_cli_sensitive_flags(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let boundary_ok = i == 0
            || bytes[i - 1].is_ascii_whitespace()
            || matches!(bytes[i - 1], b'"' | b'\'' | b'(' | b'[');

        if boundary_ok && bytes[i] == b'-' {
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

            // Short `-p` flag (exact lowercase `-p`; never `-P` port!).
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
                        // S2-H10-CLI: Skip known CLI flags (incl. `--password`, `--host=...`) so
                        // `mysql -p --password SECRET` never consumes `--password` as `-p`'s value!
                        if !is_known_cli_flag_name(tok) && end > p {
                            out.push_str(&input[i..p]);
                            write_redacted_cli_arg(tok, esc_run, &mut out);
                            i = end;
                            continue;
                        }
                    }
                } else if after < bytes.len() && !bytes[after].is_ascii_whitespace() {
                    // S2-H10-CLI: Guard JSON key `"-p":` while redacting attached `-p"SECRET"` and `-p'SECRET'`!
                    let is_json_key = (bytes[after] == b'"' || bytes[after] == b'\'')
                        && bytes.get(after + 1) == Some(&b':');
                    if !is_json_key {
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
    if bytes[start] == b'\\' {
        let run = count_backslash_run(bytes, start);
        if let Some(esc_run) = escaped_quote_from_run(bytes, start, run) {
            let (end, _) = scan_quoted_value_run(input, start + esc_run + 1, b'"', esc_run);
            return (end, esc_run);
        }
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
        if bytes[end] == b'\\' {
            // S2-H10-DOS: Count full run once!
            let run = count_backslash_run(bytes, end);
            if escaped_quote_from_run(bytes, end, run).is_some() {
                break;
            }
            end += run;
            continue;
        }
        end += 1;
    }
    (end, 0)
}

/// S2-H10-PANIC: Compare raw byte slices instead of slicing `raw_arg` at `bytes.len() - wrap_len`
/// (which panicked on unclosed JSON-escaped UTF-8 values like `mysql --password=\"€` or `\"🔒`).
fn write_redacted_cli_arg(raw_arg: &str, esc_run: usize, out: &mut String) {
    let bytes = raw_arg.as_bytes();
    if esc_run > 0 {
        let wrap_len = esc_run + 1;
        if bytes.len() >= wrap_len * 2 && bytes[..wrap_len] == bytes[bytes.len() - wrap_len..] {
            // Opening/closing wrappers are strictly ASCII (`\` and `"`), so `from_utf8` always succeeds.
            let wrap_str = std::str::from_utf8(&bytes[..wrap_len]).unwrap_or("\\\"");
            out.push_str(wrap_str);
            out.push_str(REDACTED_MARKER);
            out.push_str(wrap_str);
        } else if bytes.len() >= wrap_len {
            let wrap_str = std::str::from_utf8(&bytes[..wrap_len]).unwrap_or("\\\"");
            out.push_str(wrap_str);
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
    fn s2_h10_panic_unclosed_utf8_json_escaped_cli_never_panics_or_leaks() {
        let r = SecretRedactor::new();
        for s in [
            r#"mysql --password=\"€"#.to_string(),
            r#"mysql --password=\"🔒"#.to_string(),
            r#"mysql -p\"€"#.to_string(),
            r#"mysql --password=\"€SYNTHETIC_TEST_SECRET_123"#.to_string(),
            r#"mysql --password=\\\"€€"#.to_string(),
            format!(r#"mysql -p\"€{S}🔒\""#),
        ] {
            let out = r.redact(&s);
            assert!(!out.contains('€'), "leaked € in: {s} -> {out}");
            assert!(!out.contains('🔒'), "leaked 🔒 in: {s} -> {out}");
            assert!(!out.contains(S), "leaked secret in: {s} -> {out}");
        }
    }

    #[test]
    fn s2_h10_dos_long_backslash_runs_complete_linearly() {
        let r = SecretRedactor::new();
        let bs = "\\".repeat(100_000);
        let cases = [
            bs.clone(),
            format!("Bearer {bs}"),
            format!("mysql -p{bs}"),
            format!("{{\"password\":{{{bs}}}}}"),
        ];
        let start = std::time::Instant::now();
        for c in cases {
            let _ = r.redact(&c);
        }
        assert!(
            start.elapsed().as_secs() < 2,
            "backslash run scanning showed quadratic slowdown: {:?}",
            start.elapsed()
        );
    }

    #[test]
    fn s2_h10_cli_redacts_attached_quotes_and_adjacent_password_flag() {
        let r = SecretRedactor::new();
        for s in [
            format!(r#"mysql -p"{S}" -u root"#),
            format!(r#"mysql -p'{S}' -u root"#),
            format!(r#"mysql -p --password {S}"#),
            format!(r#"mysql -p --host=127.0.0.1 --password={S}"#),
            format!(r#"mysql -p"€{S}🔒" -P 3306"#),
            format!(r#"mysql -p"has \"esc\" {S}" -u root"#),
            format!(r#"mysql --password "{S}" -u root"#),
            format!(r#"mysql --password={S} -u root"#),
            format!(r#"mysql -p{S} -u root"#),
        ] {
            let out = r.redact(&s);
            assert!(!out.contains(S), "leaked S2-H10-CLI secret: {s} -> {out}");
        }
        assert_eq!(r.redact("mysql -P 3306 -u root"), "mysql -P 3306 -u root");
        assert_eq!(r.redact("mysql -p -u root"), "mysql -p -u root");
        assert_eq!(r.redact(r#"{"-p": "val"}"#), r#"{"-p": "val"}"#);
    }

    #[test]
    fn s2_h10_ws_redacts_double_escaped_whitespace_variants() {
        let r = SecretRedactor::new();
        for s in [
            format!(r#"\"password\":\\r\\n\"{S}\""#),
            format!(r#"\"password\":\\t\"{S}\""#),
            format!(r#"\"password\":\\n\\t \"{S}\""#),
            format!(r#"password:\t{S}"#),
            format!(r#"password:\n  {S}"#),
        ] {
            let out = r.redact(&s);
            assert!(!out.contains(S), "leaked S2-H10-WS secret: {s} -> {out}");
        }
    }

    #[test]
    fn s2_h10_arr_force_redacts_objects_inside_sensitive_arrays() {
        let r = SecretRedactor::new();
        for s in [
            format!(r#"{{"password":[{{"b":"{S}"}}]}}"#),
            format!(r#"{{"password":[{{"value":"{S}_1"}},{{"nested":{{"x":"{S}_2"}}}}]}}"#),
            format!(r#"{{"Authorization":[{{"header":"Digest {S}"}}]}}"#),
            format!(r#"{{"password":[["{S}_1"],"{S}_2"]}}"#),
        ] {
            let out = r.redact(&s);
            assert!(!out.contains(S), "leaked S2-H10-ARR secret: {s} -> {out}");
        }
    }

    #[test]
    fn s2_h10_enc_lowercase_percent_form_plus_double_escape_and_registry_limit() {
        let r = SecretRedactor::new();
        let raw_pw = r#"my p@ss:123/a"b\c"#;
        r.register_secret(raw_pw);
        // Duplicate registration is a no-op.
        r.register_secret(raw_pw);
        let pct_lower = percent_encode_secret(raw_pw, false);
        let pct_upper = percent_encode_secret(raw_pw, true);
        let form_plus = form_encode_secret(raw_pw, false);
        let esc2 = json_escape_secret(&json_escape_secret(raw_pw));
        for encoded in [pct_lower, pct_upper, form_plus, esc2] {
            let out = r.redact(&format!("log={encoded}"));
            assert!(!out.contains("123"), "leaked encoded secret: {out}");
        }

        // Overflowing registry fails closed instead of dropping secrets.
        let r_lim = SecretRedactor::new();
        for i in 0..(MAX_REGISTERED_SECRETS + 5) {
            r_lim.register_secret(&format!("SYNTHETIC_ITEM_{i:04}"));
        }
        assert_eq!(
            r_lim.redact("SYNTHETIC_ITEM_0000"),
            REGISTRY_LIMIT_REDACTED_MARKER
        );
    }

    #[test]
    fn h10_8_redacts_encoded_registered_secrets_and_new_keys_flags() {
        let r = SecretRedactor::new();
        let raw_pw = r#"p@ss"w\ord:123"#;
        r.register_secret(raw_pw);
        assert!(!r.redact(&json_escape_secret(raw_pw)).contains("ord:123"));
        assert!(
            !r.redact(&percent_encode_secret(raw_pw, true))
                .contains("p%40ss")
        );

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
        let payload = "authorization:a ".repeat(10_000);
        let start = std::time::Instant::now();
        let out = r.redact(&payload);
        assert!(start.elapsed().as_secs() < 2);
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
        assert!(!r.redact(&nested_arr).contains(S));

        let obj_plus_digest =
            format!(r#"{{"Authorization":[{{"token":"{S}_1"}},"Digest {S}_2"]}}"#);
        assert!(!r.redact(&obj_plus_digest).contains(S));

        let obj_plus_raw = format!(r#"{{"password":[{{"a":1}},"{S}_2"]}}"#);
        assert!(!r.redact(&obj_plus_raw).contains(S));

        let inner = format!(r#"{{"password":"{S}"}}"#);
        let double_enc = serde_json::to_string(&inner).unwrap();
        let triple_enc = serde_json::to_string(&double_enc).unwrap();
        assert!(!r.redact(&triple_enc).contains(S));

        let deep = format!("{}password=\"{S}\"{}", "[".repeat(80), "]".repeat(80));
        let out5 = r.redact(&format!(r#"{{"password":{deep}}}"#));
        assert!(!out5.contains(S));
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
                .contains(r#"\"[REDACTED]\""#)
        );
        assert_eq!(
            r.redact("mysql.exe -P 3306 -u root --host=127.0.0.1"),
            "mysql.exe -P 3306 -u root --host=127.0.0.1"
        );
        assert_eq!(r.redact("mysql.exe -p -u root"), "mysql.exe -p -u root");
    }

    #[test]
    fn h10_7_standalone_bearer_preserves_json_escaped_quote() {
        let r = SecretRedactor::new();
        let line = format!(r#"{{"msg":"{{\"x\":\"Bearer {S}\"}}"}}"#);
        let out = r.redact(&line);
        assert!(!out.contains(S));
        assert!(out.contains(r#"Bearer [REDACTED]\""#));
    }

    #[test]
    fn high10_redacts_mixed_case_keys_and_auth_headers() {
        let r = SecretRedactor::new();
        for s in [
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
        ] {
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
        assert!(!out.contains(S));
        assert!(out.contains("INFO"));

        let nested_plain = format!(
            r#"{{"users":[{{"token":"{S}_A"}},{{"nested":{{"client_secret":"{S}_B"}}}}],"headers":{{"Authorization":["Bearer {S}_C","Basic {S}_D"]}}}}"#
        );
        let out2 = r.redact(&nested_plain);
        assert!(!out2.contains(S));
        assert!(out2.contains("users"));
        assert!(out2.contains("headers"));
    }

    #[test]
    fn high10_redacts_url_userinfo_encoded_and_query_params() {
        let r = SecretRedactor::new();
        for s in [
            format!("https://devuser:{S}@example.test/api/v1"),
            format!("mysql://root:{S}%40encoded@127.0.0.1:3306/app"),
            format!("1https://devuser:{S}@example.test/edge"),
            format!("https://example.test/callback?token={S}&ok=1"),
            format!("https://example.test/api?api_key={S}&password={S}_p"),
        ] {
            let out = r.redact(&s);
            assert!(!out.contains(S), "leaked URL secret: {s} -> {out}");
            assert!(out.contains("example.test") || out.contains("127.0.0.1:3306"));
        }
    }

    #[test]
    fn high10_redacts_whitespace_variants_and_multiple_secrets() {
        let r = SecretRedactor::new();
        let line =
            format!("DB_PASSWORD=\t{S}_1\tAPI_KEY: \t{S}_2\r\nAuthorization:\tBearer\t{S}_3");
        assert!(!r.redact(&line).contains(S));
    }

    #[test]
    fn high10_handles_multibyte_utf8_and_replacement_chars_without_panic() {
        let r = SecretRedactor::new();
        let line = format!(
            "err b\u{FFFD}xyz \u{1F512} Bearer {S} --\u{FFFD}test password={S}_u2 mysql -p{S}_u3"
        );
        let out = r.redact(&line);
        assert!(!out.contains(S));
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
