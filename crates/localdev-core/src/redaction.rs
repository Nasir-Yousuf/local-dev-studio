use std::sync::{Arc, RwLock};

pub const REDACTED_MARKER: &str = "[REDACTED]";
pub const POISONED_LOCK_REDACTED_MARKER: &str = "[REDACTED: redactor lock poisoned]";
pub const REGISTRY_LIMIT_REDACTED_MARKER: &str = "[REDACTED: redactor registry limit exceeded]";
const MAX_JSON_NESTING_DEPTH: usize = 32;
const REDACTED_DEPTH_LIMIT_MARKER: &str = "[REDACTED_DEPTH_LIMIT]";
/// Bounds unique logical registered secrets (1 slot per logical secret — zero variant inflation!).
/// Encoded variants (JSON escapes, PHP `\/`, mixed-case percent/form encoding, `\u00XX`) are
/// matched directly without consuming extra registry slots.
const MAX_REGISTERED_SECRETS: usize = 512;
const MAX_REGISTERED_SECRET_BYTES: usize = 256 * 1024;

#[derive(Debug, Default)]
struct SecretRegistry {
    /// Deduplicated raw logical secrets sorted longest-first.
    entries: Vec<String>,
    total_bytes: usize,
    overflowed: bool,
}

/// Thread-safe secret redactor used across structured logs, task output,
/// IPC error details, and diagnostic export bundles.
///
/// Fails closed if the internal `RwLock` is ever poisoned or if the bounded
/// secret registry exceeds `MAX_REGISTERED_SECRETS` (unique logical secrets) or
/// `MAX_REGISTERED_SECRET_BYTES`.
#[derive(Debug, Clone, Default)]
pub struct SecretRedactor {
    registered: Arc<RwLock<SecretRegistry>>,
}

/// Returns `true` if `b` is an unreserved RFC 3986 byte (never percent-encoded).
#[inline]
fn is_unreserved_url_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~')
}

/// Returns the worst-case byte length a secret can expand to under single/double JSON escaping,
/// PHP `\/` escaping, `\u00XX` escaping, or percent/form encoding.
fn secret_max_encoded_len(secret: &str) -> usize {
    let mut len = 0usize;
    for b in secret.bytes() {
        let expansion = match b {
            b'\\' | b'"' => 4, // double JSON escape `\\\\` / `\\\"`
            b'\n' | b'\r' | b'\t' => 4,
            b'/' => 4,
            b if !is_unreserved_url_byte(b) => 6, // `\u00XX` or `%XX`
            _ => 1,
        };
        len = len.saturating_add(expansion);
    }
    len
}

fn json_escape_secret(s: &str, escape_slash: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '/' if escape_slash => out.push_str("\\/"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

#[inline]
fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Attempts to match a single logical secret byte `sb` starting at `hay[pos]`, accepting:
/// - the literal byte `sb`
/// - case-insensitive percent-encoding `%XX` (when `allow_percent` is true)
/// - form-encoded `+` for ASCII space `0x20` (when `allow_percent` is true)
/// - JSON Unicode escape `\u00XX` (1+ leading backslashes, case-insensitive hex, when `allow_json_u`)
/// - PHP escaped slash `\/` (when `sb == b'/'` and `allow_json_u`)
///
/// Returns `Some(bytes_consumed)` on match.
#[inline]
fn match_encoded_secret_byte(
    hay: &[u8],
    pos: usize,
    sb: u8,
    allow_percent: bool,
    allow_json_u: bool,
) -> Option<usize> {
    if pos >= hay.len() {
        return None;
    }
    // Check `%XX` BEFORE literal `hay[pos] == sb` so a secret containing literal `%`
    // matches its percent-encoded `%25` form (`M036-LIVE-3`).
    if allow_percent
        && hay[pos] == b'%'
        && pos + 2 < hay.len()
        && let (Some(hi), Some(lo)) = (hex_nibble(hay[pos + 1]), hex_nibble(hay[pos + 2]))
        && (hi << 4 | lo) == sb
    {
        return Some(3);
    }
    if hay[pos] == sb {
        return Some(1);
    }
    if allow_percent && sb == b' ' && hay[pos] == b'+' {
        return Some(1);
    }
    if allow_json_u && hay[pos] == b'\\' {
        let run = count_backslash_run(hay, pos);
        if sb == b'/' && pos + run < hay.len() && hay[pos + run] == b'/' && run % 2 == 1 {
            return Some(run + 1);
        }
        if pos + run + 4 < hay.len()
            && matches!(hay[pos + run], b'u' | b'U')
            && hay[pos + run + 1] == b'0'
            && hay[pos + run + 2] == b'0'
            && let (Some(hi), Some(lo)) = (
                hex_nibble(hay[pos + run + 3]),
                hex_nibble(hay[pos + run + 4]),
            )
            && (hi << 4 | lo) == sb
        {
            return Some(run + 5);
        }
    }
    None
}

/// Checks whether `secret` matches starting at `hay[start]` under mixed-case percent/form/unicode
/// encoding. Returns `Some(end_offset)` if the entire secret matches.
fn match_encoded_secret_at(
    hay: &[u8],
    start: usize,
    secret: &[u8],
    allow_percent: bool,
    allow_json_u: bool,
) -> Option<usize> {
    let mut h = start;
    for &sb in secret {
        let step = match_encoded_secret_byte(hay, h, sb, allow_percent, allow_json_u)?;
        h += step;
    }
    Some(h)
}

/// Replaces occurrences of `secret` allowing mixed-case `%XX`, `+` spaces, PHP `\/`, and `\u00XX`.
/// Fast-skips completely when the input cannot contain an encoded form of `secret`.
fn replace_encoded_secret(
    input: &str,
    secret: &str,
    allow_percent: bool,
    allow_json_u: bool,
) -> Option<String> {
    if (!allow_percent && !allow_json_u) || secret.is_empty() {
        return None;
    }
    let hay = input.as_bytes();
    let sb = secret.as_bytes();
    let first = sb[0];
    let mut out: Option<String> = None;
    let mut last_copy = 0usize;
    let mut i = 0usize;

    while i < hay.len() {
        let can_start = hay[i] == first
            || (allow_percent && first == b' ' && hay[i] == b'+')
            || (allow_percent && hay[i] == b'%')
            || (allow_json_u && hay[i] == b'\\');
        if can_start
            && let Some(end) = match_encoded_secret_at(hay, i, sb, allow_percent, allow_json_u)
        {
            let buf = out.get_or_insert_with(|| String::with_capacity(input.len()));
            buf.push_str(&input[last_copy..i]);
            buf.push_str(REDACTED_MARKER);
            last_copy = end;
            i = end;
            continue;
        }
        // Advance past non-matching backslash runs cleanly in O(n) to prevent DoS.
        if hay[i] == b'\\' {
            let run = count_backslash_run(hay, i);
            i += run;
            continue;
        }
        i += 1;
    }
    if let Some(mut buf) = out {
        buf.push_str(&input[last_copy..]);
        Some(buf)
    } else {
        None
    }
}

/// Collects blocked byte spans `[start, end)` inside `buf[scan_start..scan_end]` where splitting
/// would bisect `secret` (raw, JSON-escaped, PHP `\/`, or mixed-case `%XX`/`+`/`\u00XX`).
fn collect_secret_blocked_spans(
    buf: &[u8],
    scan_start: usize,
    scan_end: usize,
    secret: &str,
    has_pct_or_plus: bool,
    has_backslash: bool,
    spans: &mut Vec<(usize, usize)>,
) {
    let slice = &buf[scan_start..scan_end];
    let sb = secret.as_bytes();

    // 1. Raw + JSON-escaped literal matches via linear byte scan.
    let mut literal_variants: Vec<String> = Vec::with_capacity(4);
    literal_variants.push(secret.to_string());
    if has_backslash {
        let esc1 = json_escape_secret(secret, false);
        if esc1 != secret {
            let esc2 = json_escape_secret(&esc1, false);
            literal_variants.push(esc1);
            if esc2 != *literal_variants.last().unwrap() {
                literal_variants.push(esc2);
            }
        }
        if secret.contains('/') {
            let slash = json_escape_secret(secret, true);
            if !literal_variants.contains(&slash) {
                literal_variants.push(slash);
            }
        }
    }
    for pat in &literal_variants {
        let pb = pat.as_bytes();
        if pb.len() < 2 || pb.len() > slice.len() {
            continue;
        }
        let first = pb[0];
        let mut pos = 0usize;
        while pos + pb.len() <= slice.len() {
            let Some(rel) = slice[pos..].iter().position(|&b| b == first) else {
                break;
            };
            let abs = pos + rel;
            if abs + pb.len() > slice.len() {
                break;
            }
            if &slice[abs..abs + pb.len()] == pb {
                spans.push((scan_start + abs, scan_start + abs + pb.len()));
                pos = abs + 1;
            } else {
                pos = abs + 1;
            }
        }
    }

    // 2. Mixed-case percent/form/unicode encoded match only when indicator bytes exist.
    let need_pct = has_pct_or_plus && sb.iter().any(|&b| !is_unreserved_url_byte(b));
    let need_u =
        has_backslash && (sb.contains(&b'/') || sb.iter().any(|&b| !is_unreserved_url_byte(b)));
    if need_pct || need_u {
        let first = sb[0];
        let mut i = 0usize;
        while i < slice.len() {
            let can_start = slice[i] == first
                || (need_pct && first == b' ' && slice[i] == b'+')
                || (need_pct && slice[i] == b'%')
                || (need_u && slice[i] == b'\\');
            if can_start
                && let Some(end) = match_encoded_secret_at(slice, i, sb, need_pct, need_u)
                && end > i + 1
            {
                spans.push((scan_start + i, scan_start + end));
                i = end;
                continue;
            }
            if slice[i] == b'\\' {
                i += count_backslash_run(slice, i);
                continue;
            }
            i += 1;
        }
    }
}

impl SecretRedactor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a concrete logical secret value (1 registry slot per unique logical secret).
    ///
    /// Single/double JSON-escaped, PHP `\/`, mixed-case percent-encoded, form-encoded (`+` space),
    /// and `\u00XX` variants are matched dynamically during `redact()` without inflating registry
    /// slot counts. Duplicates do not consume extra slots.
    ///
    /// Exceeding `MAX_REGISTERED_SECRETS` or `MAX_REGISTERED_SECRET_BYTES` marks the registry
    /// overflowed so `redact()` fails closed instead of silently dropping previously registered secrets.
    pub fn register_secret(&self, secret: &str) {
        if secret.len() < 3 {
            return;
        }
        // Do NOT clear lock poisoning on write error so subsequent `redact()` calls fail closed.
        if let Ok(mut reg) = self.registered.write() {
            if reg.overflowed || reg.entries.iter().any(|s| s == secret) {
                return;
            }
            if reg.entries.len() >= MAX_REGISTERED_SECRETS
                || reg.total_bytes.saturating_add(secret.len()) > MAX_REGISTERED_SECRET_BYTES
            {
                reg.overflowed = true;
                return;
            }
            reg.total_bytes = reg.total_bytes.saturating_add(secret.len());
            reg.entries.push(secret.to_string());
            // Keep longest first so partial overlaps don't leave fragments behind.
            reg.entries.sort_by_key(|s| std::cmp::Reverse(s.len()));
        }
    }

    /// Returns `(is_fail_closed, max_encoded_secret_len)` under a **single** read lock acquisition
    /// (`S3-H10-SPLIT-AMPLIFY`).
    pub(crate) fn streaming_state(&self) -> (bool, usize) {
        match self.registered.read() {
            Ok(reg) if !reg.overflowed => {
                let max_len = reg
                    .entries
                    .iter()
                    .map(|s| secret_max_encoded_len(s))
                    .max()
                    .unwrap_or(0);
                (false, max_len)
            }
            _ => (true, 0),
        }
    }

    /// Picks the latest candidate split index in `candidates` (sorted ascending, all `< buf.len()`)
    /// that does NOT bisect any registered secret (raw or encoded).
    ///
    /// Acquires the registry `RwLock` **once**, returns immediately on fail-closed/empty registry,
    /// computes merged blocked intervals once over the candidate window, and checks candidates in
    /// `O(log K)` via binary search (`S3-H10-SPLIT-AMPLIFY`).
    pub(crate) fn pick_last_safe_split(&self, candidates: &[usize], buf: &[u8]) -> Option<usize> {
        let reg = self.registered.read().ok()?;
        if reg.overflowed {
            return None;
        }
        if candidates.is_empty() {
            return None;
        }
        if reg.entries.is_empty() {
            return candidates.last().copied();
        }
        let max_enc_len = reg
            .entries
            .iter()
            .map(|s| secret_max_encoded_len(s))
            .max()
            .unwrap_or(0);
        let min_cand = *candidates.first().unwrap_or(&0);
        let max_cand = *candidates.last().unwrap_or(&0);
        let scan_start = min_cand.saturating_sub(max_enc_len);
        let scan_end = max_cand.saturating_add(max_enc_len).min(buf.len());
        if scan_start >= scan_end {
            return candidates.last().copied();
        }
        let slice = &buf[scan_start..scan_end];
        let has_pct_or_plus = slice.iter().any(|&b| b == b'%' || b == b'+');
        let has_backslash = slice.contains(&b'\\');

        let mut spans: Vec<(usize, usize)> = Vec::new();
        for secret in &reg.entries {
            collect_secret_blocked_spans(
                buf,
                scan_start,
                scan_end,
                secret,
                has_pct_or_plus,
                has_backslash,
                &mut spans,
            );
        }
        if spans.is_empty() {
            return candidates.last().copied();
        }
        // Convert each secret occurrence `[s, e)` into blocked split-index range `[s, e - 1)`
        // (splitting after `idx` bisects `[s, e)` iff `s <= idx && idx + 1 < e`).
        spans.sort_unstable_by_key(|&(s, _)| s);
        let mut merged: Vec<(usize, usize)> = Vec::with_capacity(spans.len());
        for (s, e) in spans {
            let block_end = e.saturating_sub(1);
            if s >= block_end {
                continue;
            }
            if let Some(last) = merged.last_mut()
                && s <= last.1
            {
                last.1 = last.1.max(block_end);
                continue;
            }
            merged.push((s, block_end));
        }

        candidates.iter().rev().copied().find(|&idx| {
            let pos = merged.partition_point(|&(s, _)| s <= idx);
            pos == 0 || idx >= merged[pos - 1].1
        })
    }

    /// Scrubs supported credential formats FIRST (URLs -> CLI flags -> KV/JSON -> Bearer/Basic),
    /// then scrubs registered secrets (raw, JSON-escaped, PHP `\/`, mixed-case percent/form/`\u00XX`).
    ///
    /// Running structural redaction BEFORE registered-secret replacement prevents short common
    /// passwords (e.g. `"password"`, `"token"`, `"bearer"`) from destroying structural keys/flags
    /// and leaking other unregistered secrets on the same line (`S3-H10-ORDER`).
    ///
    /// Fails closed on poisoned lock or overflowed registry rather than risking unredacted output.
    pub fn redact(&self, input: &str) -> String {
        // Check lock health & overflow FIRST so fail-closed state never processes or leaks input.
        let reg_guard = match self.registered.read() {
            Ok(guard) => guard,
            Err(_) => return POISONED_LOCK_REDACTED_MARKER.to_string(),
        };
        if reg_guard.overflowed {
            return REGISTRY_LIMIT_REDACTED_MARKER.to_string();
        }
        let has_registered = !reg_guard.entries.is_empty();
        // Pre-pass (`NEW-2`): Scrub registered secrets containing structural stop characters
        // BEFORE Passes 1–4 so unquoted KV/Bearer/URL truncation cannot leave their suffixes exposed.
        let mut out = input.to_string();
        if has_registered {
            let has_bs = out.contains('\\');
            let has_pct = out.contains('%') || out.contains('+');
            for secret in &reg_guard.entries {
                if secret_has_structural_stop(secret) {
                    out = apply_registered_secret(out, secret, has_bs, has_pct);
                }
            }
        }
        drop(reg_guard);

        // Pass 1..4: structural redaction (CLI runs before KV so `;`/`,` inside `--password=ab;cd`
        // cannot be split by KV pass — S3-H10-CLI-DELIM).
        out = redact_url_userinfo(&out);
        out = redact_cli_sensitive_flags(&out);
        out = redact_key_value_and_json_depth(&out, 0);
        out = redact_bearer_and_basic_tokens(&out);

        if !has_registered {
            return out;
        }

        // Pass 5 (`S3-H10-ORDER`): Scrub single-token registered secrets AFTER structural passes
        // so common words (`"password"`, `"token"`, `"bearer"`) cannot break structural redaction.
        let reg = match self.registered.read() {
            Ok(guard) => guard,
            Err(_) => return POISONED_LOCK_REDACTED_MARKER.to_string(),
        };
        if reg.overflowed {
            return REGISTRY_LIMIT_REDACTED_MARKER.to_string();
        }
        let has_backslash_in = out.contains('\\');
        let has_pct_or_plus_in = out.contains('%') || out.contains('+');
        for secret in &reg.entries {
            if !secret_has_structural_stop(secret) {
                out = apply_registered_secret(out, secret, has_backslash_in, has_pct_or_plus_in);
            }
        }
        out
    }
}

/// Returns `true` if `secret` contains any structural stop/delimiter character (`' '`, `;`, `,`,
/// `&`, `)`, `]`, `}`, `:`, `/`, `?`, `#`, `=`, quotes, backslash, or whitespace).
///
/// Such secrets cannot collide with structural keys/flags/auth schemes and MUST be scrubbed
/// **before** structural Passes 1–4 so unquoted truncation cannot leave suffixes exposed (`NEW-2`).
#[inline]
fn secret_has_structural_stop(secret: &str) -> bool {
    secret.bytes().any(|b| {
        b.is_ascii_whitespace()
            || matches!(
                b,
                b';' | b','
                    | b'&'
                    | b')'
                    | b']'
                    | b'}'
                    | b':'
                    | b'/'
                    | b'?'
                    | b'#'
                    | b'='
                    | b'"'
                    | b'\''
                    | b'\\'
            )
    })
}

fn apply_registered_secret(
    mut out: String,
    secret: &str,
    has_backslash_in: bool,
    has_pct_or_plus_in: bool,
) -> String {
    if out.contains(secret) {
        out = out.replace(secret, REDACTED_MARKER);
    }
    if has_backslash_in {
        let esc1 = json_escape_secret(secret, false);
        if esc1 != secret {
            let esc2 = json_escape_secret(&esc1, false);
            if out.contains(esc2.as_str()) {
                out = out.replace(esc2.as_str(), REDACTED_MARKER);
            }
            if out.contains(esc1.as_str()) {
                out = out.replace(esc1.as_str(), REDACTED_MARKER);
            }
        }
        if secret.contains('/') {
            let slash = json_escape_secret(secret, true);
            if out.contains(slash.as_str()) {
                out = out.replace(slash.as_str(), REDACTED_MARKER);
            }
        }
    }
    let allow_pct = has_pct_or_plus_in && secret.bytes().any(|b| !is_unreserved_url_byte(b));
    let allow_u = has_backslash_in
        && (secret.contains('/') || secret.bytes().any(|b| !is_unreserved_url_byte(b)));
    if let Some(replaced) = replace_encoded_secret(&out, secret, allow_pct, allow_u) {
        out = replaced;
    }
    out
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
    "-p",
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
/// (e.g. `{"password":{"b":"SECRET"}}`, `{"password":[{"b":"SECRET"}]}`, or
/// `{"Authorization":[{"header":"Digest SECRET"}]}`).
fn redact_object_values_forced(input: &str, auth_mode: bool, depth: usize, out: &mut String) {
    if depth > MAX_JSON_NESTING_DEPTH {
        out.push_str(REDACTED_DEPTH_LIMIT_MARKER);
        return;
    }

    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Skip quoted object keys verbatim so keys containing `:` or `=` (e.g. `{"a:b":"SECRET"}`)
        // cannot trigger a premature separator match inside the key name.
        if bytes[i] == b'\\' {
            let run = count_backslash_run(bytes, i);
            if let Some(esc_run) = escaped_quote_from_run(bytes, i, run) {
                let open_len = esc_run + 1;
                let (end, _) = scan_quoted_value_run(input, i + open_len, b'"', esc_run);
                out.push_str(&input[i..end]);
                i = end;
                continue;
            }
            out.push_str(&input[i..i + run]);
            i += run;
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            let (end, _) = scan_quoted_value_run(input, i + 1, q, 0);
            out.push_str(&input[i..end]);
            i = end;
            continue;
        }
        if bytes[i] == b':' || bytes[i] == b'=' {
            let val_start = skip_post_separator_ws(bytes, i + 1, true);
            out.push_str(&input[i..val_start]);
            if val_start >= bytes.len() {
                break;
            }
            // Preserve an already-emitted exact `[REDACTED]` marker BEFORE `[` array handling,
            // and consume concatenated spoofs like `[REDACTED]SECRET` as a single marker (`M036-LIVE-1`).
            if input[val_start..].starts_with(REDACTED_MARKER) {
                let after_marker = val_start + REDACTED_MARKER.len();
                if after_marker >= bytes.len() || is_unquoted_value_stop(bytes[after_marker]) {
                    out.push_str(REDACTED_MARKER);
                    i = after_marker;
                    continue;
                }
                let mut end = after_marker;
                while end < bytes.len() && !is_unquoted_value_stop(bytes[end]) {
                    end += 1;
                }
                out.push_str(REDACTED_MARKER);
                i = end;
                continue;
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
            i = redact_unquoted_value(input, val_start, auth_mode, out);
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

#[inline]
fn is_unicode_ws_codepoint(code: u32) -> bool {
    char::from_u32(code).is_some_and(|c| c.is_whitespace() || c == '\u{FEFF}')
}

/// Matches raw UTF-8 Unicode whitespace / BOM sequences at `bytes[pos]` (`NEW-4`).
#[inline]
fn match_raw_unicode_ws(bytes: &[u8], pos: usize) -> Option<usize> {
    match bytes.get(pos..) {
        Some([0xC2, 0xA0 | 0x85, ..]) => Some(pos + 2),
        Some([0xE2, 0x80, 0xA8 | 0xA9, ..]) => Some(pos + 3),
        Some([0xE3, 0x80, 0x80, ..]) => Some(pos + 3),
        Some([0xEF, 0xBB, 0xBF, ..]) => Some(pos + 3),
        _ => None,
    }
}

/// Matches a JSON- or Rust-escaped whitespace sequence at `bytes[pos]` (single- or multi-backslash):
/// `\t`, `\r`, `\n`, `\f`, `\v`, case-insensitive `\uXXXX` Unicode whitespace/`\uFEFF`, and
/// bounded `\u{HEX}` (1..=6 hex digits, `NEW-4`). Returns `Some(next_pos)` immediately after the escape.
fn match_escaped_ws(bytes: &[u8], pos: usize) -> Option<usize> {
    if pos >= bytes.len() || bytes[pos] != b'\\' {
        return None;
    }
    let run = count_backslash_run(bytes, pos);
    let next = pos + run;
    if next >= bytes.len() {
        return None;
    }
    if matches!(bytes[next], b't' | b'r' | b'n' | b'f' | b'v') {
        return Some(next + 1);
    }
    if matches!(bytes[next], b'u' | b'U') {
        // 4-hex form: `\uXXXX` (covers `\u0020`, `\u00a0`, `\u2028`, `\u2029`, `\u3000`, `\ufeff`, etc.).
        if next + 4 < bytes.len()
            && let (Some(h0), Some(h1), Some(h2), Some(h3)) = (
                hex_nibble(bytes[next + 1]),
                hex_nibble(bytes[next + 2]),
                hex_nibble(bytes[next + 3]),
                hex_nibble(bytes[next + 4]),
            )
        {
            let code = ((h0 as u32) << 12) | ((h1 as u32) << 8) | ((h2 as u32) << 4) | (h3 as u32);
            if is_unicode_ws_codepoint(code) {
                return Some(next + 5);
            }
        }
        // Bounded Rust-style form: `\u{HEX}` (1..=6 hex digits, e.g. `\u{00A0}`, `\u{2028}`).
        if next + 2 < bytes.len() && bytes[next + 1] == b'{' {
            let mut p = next + 2;
            let mut code = 0u32;
            let mut digits = 0usize;
            while p < bytes.len() && digits < 6 {
                if let Some(d) = hex_nibble(bytes[p]) {
                    code = (code << 4) | (d as u32);
                    digits += 1;
                    p += 1;
                } else {
                    break;
                }
            }
            if digits > 0 && p < bytes.len() && bytes[p] == b'}' && is_unicode_ws_codepoint(code) {
                return Some(p + 1);
            }
        }
    }
    None
}

/// Skips horizontal whitespace, single- or multi-backslash JSON/Rust-escaped whitespace
/// (`\t`/`\r`/`\n`/`\f`/`\v`/`\u0020`/`\u00a0`/`\u2028`/`\u2029`/`\u3000`/`\ufeff`/`\u{...}`),
/// raw UTF-8 Unicode whitespace/BOM, and optional newlines after `=`/`:`.
///
/// For unquoted keys (`quoted_key == false`), escaped whitespace is only skipped when it leads
/// to a quote/escaped-quote or additional whitespace (so `DB_PASSWORD=\\root` keeps `\\r` redacted).
fn skip_post_separator_ws(bytes: &[u8], mut pos: usize, quoted_key: bool) -> usize {
    loop {
        if pos < bytes.len() && is_horiz_ws(bytes[pos]) {
            pos += 1;
            continue;
        }
        if let Some(after_raw) = match_raw_unicode_ws(bytes, pos) {
            pos = after_raw;
            continue;
        }
        if let Some(after_esc) = match_escaped_ws(bytes, pos) {
            if quoted_key {
                pos = after_esc;
                continue;
            }
            // Look ahead past any consecutive escaped/raw ws to see if a quote or whitespace follows
            // (so `DB_PASSWORD=\t SECRET` and `password:\n  SECRET` still redact the secret, while
            // `DB_PASSWORD=\\root` keeps `\\r` inside the redacted value!).
            let mut look = after_esc;
            while look < bytes.len() {
                if is_horiz_ws(bytes[look]) {
                    look += 1;
                } else if let Some(next_raw) = match_raw_unicode_ws(bytes, look) {
                    look = next_raw;
                } else if let Some(next_esc) = match_escaped_ws(bytes, look) {
                    look = next_esc;
                } else {
                    break;
                }
            }
            let ws_follows = look > after_esc;
            let starts_quote = look < bytes.len()
                && (bytes[look] == b'"'
                    || bytes[look] == b'\''
                    || match_escaped_quote(bytes, look).is_some());
            if starts_quote || ws_follows {
                pos = after_esc;
                continue;
            }
            break;
        }
        if pos < bytes.len() && matches!(bytes[pos], b'\r' | b'\n') {
            let mut look = pos;
            let mut last_was_horiz = false;
            while look < bytes.len() {
                if bytes[look].is_ascii_whitespace() {
                    last_was_horiz = is_horiz_ws(bytes[look]);
                    look += 1;
                } else if let Some(next_raw) = match_raw_unicode_ws(bytes, look) {
                    last_was_horiz = true;
                    look = next_raw;
                } else if let Some(next_esc) = match_escaped_ws(bytes, look) {
                    last_was_horiz = true;
                    look = next_esc;
                } else {
                    break;
                }
            }
            let indented = look > pos && last_was_horiz;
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

    // Preserve an already-emitted exact `[REDACTED]` marker BEFORE Value case 1 (`[` array)
    // so earlier passes (e.g. CLI pass) never turn `[REDACTED]` into `[[REDACTED]]` (`S3-H10-CLI-DELIM`),
    // and consume concatenated spoofs like `password=[REDACTED]SECRET` as a single marker (`M036-LIVE-1`).
    if input[val_start..].starts_with(REDACTED_MARKER) {
        let after_marker = val_start + REDACTED_MARKER.len();
        if after_marker >= bytes.len() || is_unquoted_value_stop(bytes[after_marker]) {
            out.push_str(REDACTED_MARKER);
            return (after_marker, true);
        }
        let mut end = after_marker;
        while end < bytes.len() && !is_unquoted_value_stop(bytes[end]) {
            end += 1;
        }
        out.push_str(REDACTED_MARKER);
        return (end, true);
    }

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

    // Value case 4: Nested JSON object `{ ... }` under a sensitive parent key — force-redact
    // ALL descendant values with depth bound (`S3-H10-OBJ`).
    if bytes[val_start] == b'{' {
        let obj_end = find_matching_brace(input, val_start);
        redact_object_values_forced(&input[val_start..obj_end], auth_mode, depth + 1, out);
        return (obj_end, true);
    }

    // Value case 5: Unquoted value (zero-alloc prefix check; handles `token=Bearer SECRET` via
    // `M036-LIVE-2` and concatenated `[REDACTED]SECRET` spoofs via `M036-LIVE-1`).
    let end = redact_unquoted_value(input, val_start, auth_mode, out);
    (end, true)
}

#[inline]
fn starts_with_auth_scheme(bytes: &[u8], pos: usize) -> Option<usize> {
    AUTH_SCHEMES.iter().find_map(|scheme| {
        if pos + scheme.len() < bytes.len()
            && bytes[pos..pos + scheme.len()].eq_ignore_ascii_case(scheme.as_bytes())
            && is_horiz_ws(bytes[pos + scheme.len()])
        {
            Some(scheme.len())
        } else {
            None
        }
    })
}

/// Redacts an unquoted value starting at `val_start`, preserving an optional auth scheme
/// (`Authorization: Bearer ...` or `token=Bearer ...`, `M036-LIVE-2`) and consuming
/// concatenated `[REDACTED]SECRET` spoofs (`M036-LIVE-1`) as a single `[REDACTED]`.
fn redact_unquoted_value(
    input: &str,
    val_start: usize,
    auth_mode: bool,
    out: &mut String,
) -> usize {
    let bytes = input.as_bytes();
    let effective_auth_mode = auth_mode || starts_with_auth_scheme(bytes, val_start).is_some();
    if effective_auth_mode && let Some(scheme_len) = starts_with_auth_scheme(bytes, val_start) {
        let mut p = val_start + scheme_len;
        while p < bytes.len() && is_horiz_ws(bytes[p]) {
            p += 1;
        }
        let tok_start = p;
        if input[tok_start..].starts_with(REDACTED_MARKER) {
            let after_marker = tok_start + REDACTED_MARKER.len();
            if after_marker >= bytes.len() || is_unquoted_value_stop(bytes[after_marker]) {
                out.push_str(&input[val_start..after_marker]);
                return after_marker;
            }
            // M036-LIVE-1: Concatenated spoof (`Bearer [REDACTED]SECRET`) — scan past `]`.
            p = after_marker;
        }
        while p < bytes.len() && !is_unquoted_value_stop(bytes[p]) {
            p += 1;
        }
        if p > tok_start {
            out.push_str(&input[val_start..tok_start]);
            out.push_str(REDACTED_MARKER);
            return p;
        }
    }

    let mut end = val_start;
    while end < bytes.len() && !is_unquoted_value_stop(bytes[end]) {
        end += 1;
    }
    if end > val_start {
        out.push_str(REDACTED_MARKER);
    }
    end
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
                    // Preserve an already-emitted exact `[REDACTED]` marker without leaving a stray `]`,
                    // and consume concatenated spoofs like `Bearer [REDACTED]SECRET` (`M036-LIVE-1`).
                    if input[tok_start..].starts_with(REDACTED_MARKER) {
                        let after_marker = tok_start + REDACTED_MARKER.len();
                        if after_marker >= bytes.len()
                            || bytes[after_marker].is_ascii_whitespace()
                            || matches!(
                                bytes[after_marker],
                                b'"' | b'\'' | b',' | b';' | b'}' | b']'
                            )
                        {
                            out.push_str(&input[i..after_marker]);
                            i = after_marker;
                            matched = true;
                            break;
                        }
                        p = after_marker;
                    }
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
    // S3-H10-CLI-CASE: Case-insensitive matching for long `--` flags across both non-sensitive
    // and sensitive lists so `mysql -p --PASSWORD SECRET` never consumes `--PASSWORD` as `-p`'s value.
    // Short single-dash flags remain case-sensitive (e.g. `-P` port vs `-p` password).
    if base.starts_with("--") {
        CLI_KNOWN_FLAG_NAMES
            .iter()
            .any(|f| f.starts_with("--") && f.eq_ignore_ascii_case(base))
            || CLI_SENSITIVE_LONG_FLAGS
                .iter()
                .any(|f| f.eq_ignore_ascii_case(base))
    } else {
        CLI_KNOWN_FLAG_NAMES.contains(&base)
    }
}

#[derive(Clone, Copy, Debug)]
struct CliStopCtx {
    stop_rbracket: bool,
    stop_rbrace: bool,
    stop_dquote: bool,
    stop_squote: bool,
}

impl CliStopCtx {
    #[inline]
    fn is_stop(self, b: u8) -> bool {
        b.is_ascii_whitespace()
            || (self.stop_dquote && b == b'"')
            || (self.stop_squote && b == b'\'')
            || (self.stop_rbrace && b == b'}')
            || (self.stop_rbracket && b == b']')
    }
}

/// Redacts CLI password/secret arguments (`--password=val`, `--password val`, `-pval`, `-p val`,
/// `-p"val"`, `-p'val'`, `-p -secret`, JSON-escaped `--password=\"my secret\"`, and values containing
/// `,`/`;`/`)` or unmatched `]`/`'`/`"` (`NEW-5`)).
fn redact_cli_sensitive_flags(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut open_brackets = 0usize;
    let mut open_braces = 0usize;
    let mut in_dq = false;
    let mut in_sq = false;

    while i < bytes.len() {
        let stop_ctx = CliStopCtx {
            stop_rbracket: open_brackets > 0 && !in_dq && !in_sq,
            stop_rbrace: open_braces > 0 && !in_dq && !in_sq,
            stop_dquote: in_dq,
            stop_squote: in_sq,
        };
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
                        let (end, esc_run) = consume_cli_arg_value(input, after + 1, stop_ctx);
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
                            let (end, esc_run) = consume_cli_arg_value(input, p, stop_ctx);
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
                        let (end, esc_run) = consume_cli_arg_value(input, p, stop_ctx);
                        let tok = &input[p..end];
                        // S2-H10-CLI / NEW-5: Skip known CLI flags (incl. `--password`, `-p`, `--host=...`)
                        // so `mysql -p --password SECRET` and `mysql -p -p SECRET` never leak `SECRET`!
                        if !is_known_cli_flag_name(tok) && end > p {
                            out.push_str(&input[i..p]);
                            write_redacted_cli_arg(tok, esc_run, &mut out);
                            i = end;
                            continue;
                        }
                    }
                } else if after < bytes.len() && !bytes[after].is_ascii_whitespace() {
                    // S3-H10-CLI-COLON: Require matching opening quote BEFORE `-p` so `mysql -p":SECRET"`
                    // and `mysql -p':SECRET'` are redacted instead of misclassified as JSON keys!
                    let is_json_key = i > 0
                        && (bytes[after] == b'"' || bytes[after] == b'\'')
                        && bytes[i - 1] == bytes[after]
                        && bytes.get(after + 1) == Some(&b':');
                    if !is_json_key {
                        out.push_str("-p");
                        let (end, esc_run) = consume_cli_arg_value(input, after, stop_ctx);
                        if end > after {
                            write_redacted_cli_arg(&input[after..end], esc_run, &mut out);
                        }
                        i = end;
                        continue;
                    }
                }
            }
        }

        // Advance backslash runs in O(1) step and avoid mis-toggling quote state on `\"` / `\'`.
        if bytes[i] == b'\\' {
            let run = count_backslash_run(bytes, i);
            if run % 2 == 1
                && i + run < bytes.len()
                && ((bytes[i + run] == b'"' && !in_sq) || (bytes[i + run] == b'\'' && in_sq))
            {
                let end = i + run + 1;
                out.push_str(&input[i..end]);
                i = end;
                continue;
            }
            out.push_str(&input[i..i + run]);
            i += run;
            continue;
        }

        match bytes[i] {
            b'"' if !in_sq => in_dq = !in_dq,
            b'\'' if !in_dq && (in_sq || i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) => {
                in_sq = !in_sq;
            }
            b'[' if !in_dq && !in_sq => open_brackets = open_brackets.saturating_add(1),
            b']' if !in_dq && !in_sq => open_brackets = open_brackets.saturating_sub(1),
            b'{' if !in_dq && !in_sq => open_braces = open_braces.saturating_add(1),
            b'}' if !in_dq && !in_sq => open_braces = open_braces.saturating_sub(1),
            _ => {}
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

/// Returns `(end_offset, json_escape_run)` where `json_escape_run > 0` indicates `\"` / `\\\"` quoting.
fn consume_cli_arg_value(input: &str, start: usize, ctx: CliStopCtx) -> (usize, usize) {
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
    // Keep exact `[REDACTED]` marker intact so repeated redaction passes never emit `[REDACTED]]`,
    // and consume concatenated spoofs like `mysql --password=[REDACTED]SECRET` (`M036-LIVE-1`).
    let mut end = start;
    if input[start..].starts_with(REDACTED_MARKER) {
        let after_marker = start + REDACTED_MARKER.len();
        if after_marker >= bytes.len() || ctx.is_stop(bytes[after_marker]) {
            return (after_marker, 0);
        }
        end = after_marker;
    }
    while end < bytes.len() && !ctx.is_stop(bytes[end]) {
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
    if raw_arg == REDACTED_MARKER {
        out.push_str(REDACTED_MARKER);
        return;
    }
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
        let pct_lower = "my%20p%40ss%3a123%2fa%22b%5cc";
        let pct_upper = "my%20p%40ss%3A123%2Fa%22b%5Cc";
        let form_plus = "my+p%40ss%3a123%2fa%22b%5cc";
        let esc2 = json_escape_secret(&json_escape_secret(raw_pw, false), false);
        for encoded in [pct_lower, pct_upper, form_plus, esc2.as_str()] {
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
        assert!(
            !r.redact(&json_escape_secret(raw_pw, false))
                .contains("ord:123")
        );
        assert!(!r.redact("p%40ss%22w%5Cord%3A123").contains("p%40ss"));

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

    #[test]
    fn s3_h10_cli_case_colon_and_delim_no_leak_or_stray_bracket() {
        let r = SecretRedactor::new();
        // S3-H10-CLI-CASE: mixed/upper case long flags after `-p`.
        for case in [
            format!("mysql -p --PASSWORD {S}"),
            format!("mysql -p --Password {S}"),
            format!("mysql -p --PASSWD {S}"),
            format!("mysql -p --TOKEN {S}"),
            format!("mysql -p --API-KEY {S}"),
            format!("mysql -p --HOST=127.0.0.1 --password={S}"),
            // S3-H10-CLI-COLON: attached quoted passwords starting with `:`.
            format!("mysql -p\":{S}\""),
            format!("mysql -p':{S}'"),
            // S3-H10-CLI-DELIM: `;`, `,`, `&`, `:`, `=` inside unquoted CLI password values.
            format!("mysql --password=ab;cd{S}"),
            format!("mysql --password=ab,cd{S}"),
            format!("mysql --password=a&b:c=d{S}"),
        ] {
            let out = r.redact(&case);
            assert!(!out.contains(S), "leaked CLI secret in {case:?} -> {out:?}");
            assert!(
                !out.contains("[REDACTED]]"),
                "stray bracket in {case:?} -> {out:?}"
            );
            // Redaction must stay idempotent without duplicating brackets.
            let out2 = r.redact(&out);
            assert!(
                !out2.contains("[REDACTED]]"),
                "double redact corrupted marker in {case:?} -> {out2:?}"
            );
        }
        // Valid JSON keys resembling `-p` stay intact.
        assert_eq!(r.redact(r#"{"-p":"PUBLIC_VAL"}"#), r#"{"-p":"PUBLIC_VAL"}"#);
        assert_eq!(r.redact("{'-p':'PUBLIC_VAL'}"), "{'-p':'PUBLIC_VAL'}");
        // Double-redact of `Authorization: Bearer` stays idempotent without `[REDACTED]]`.
        let auth_once = r.redact(&format!("Authorization: Bearer {S}"));
        assert_eq!(r.redact(&auth_once), auth_once);
        assert!(!auth_once.contains("[REDACTED]]"));
    }

    #[test]
    fn s3_h10_obj_force_redacts_direct_nested_object_and_preserves_siblings() {
        let r = SecretRedactor::new();
        for case in [
            format!(r#"{{"password":{{"b":"{S}"}}}}"#),
            format!(r#"{{"Authorization":{{"header":"Digest {S}"}}}}"#),
            format!(r#"{{"password":{{"a:b":"{S}","nested":[{{"c":"{S}"}}]}},"user":"alice"}}"#),
            format!(r#"{{\"password\":{{\"b\":\"{S}\"}}}}"#),
            format!(r#"{{"password":{{"deep":{{"deeper":["{S}"]}}}}}}"#),
        ] {
            let out = r.redact(&case);
            assert!(
                !out.contains(S),
                "leaked nested object secret: {case} -> {out}"
            );
        }
        let with_sibling = r.redact(&format!(r#"{{"password":{{"b":"{S}"}},"user":"alice"}}"#));
        assert!(with_sibling.contains("alice"));
        assert!(!with_sibling.contains(S));
        // Empty nested object & deep nesting beyond limit stay safe.
        assert_eq!(r.redact(r#"{"password":{}}"#), r#"{"password":{}}"#);
        let deep = format!(
            "{{\"password\":{}{{\"b\":\"{S}\"}}{}}}",
            "{".repeat(40),
            "}".repeat(40)
        );
        assert!(!r.redact(&deep).contains(S));
    }

    #[test]
    fn s3_h10_ws_uni_redacts_unicode_and_control_escaped_whitespace() {
        let r = SecretRedactor::new();
        for case in [
            format!(r#"{{"password":\u0020"{S}"}}"#),
            format!(r#"{{"password":\u0009"{S}"}}"#),
            format!(r#"{{"password":\u000a"{S}"}}"#),
            format!(r#"{{"password":\u000A"{S}"}}"#),
            format!(r#"{{"password":\u000d"{S}"}}"#),
            format!(r#"{{"password":\u000D"{S}"}}"#),
            format!(r#"{{"password":\u000b"{S}"}}"#),
            format!(r#"{{"password":\u000c"{S}"}}"#),
            format!(r#"{{"password":\u00a0"{S}"}}"#),
            format!(r#"{{"password":\f\v"{S}"}}"#),
            format!(r#"{{"msg":"{{\"password\":\\u0020\"{S}\"}}"}}"#),
            format!(r#"{{"password":\u000d\u000a  "{S}"}}"#),
            format!("{{\"password\":\u{00A0}\"{S}\"}}"),
        ] {
            let out = r.redact(&case);
            assert!(
                !out.contains(S),
                "leaked ws-uni secret: {case:?} -> {out:?}"
            );
        }
        // Unquoted backslash password must NOT leak `\\r` prefix.
        let unquoted = r.redact(r"DB_PASSWORD=\\root");
        assert!(
            !unquoted.contains(r"\\r"),
            "leaked \\\\r prefix: {unquoted}"
        );
        assert!(unquoted.contains("[REDACTED]"));
    }

    #[test]
    fn s3_h10_enc_blackout_order_and_mixed_encodings() {
        // 1. S3-H10-ENC-BLACKOUT: 512 distinct symbol-bearing secrets fit cleanly (1 slot each!).
        let r_cap = SecretRedactor::new();
        for i in 0..MAX_REGISTERED_SECRETS {
            r_cap.register_secret(&format!("sec:{i}/val test"));
        }
        // Duplicates at exact capacity MUST NOT overflow.
        r_cap.register_secret("sec:0/val test");
        assert_eq!(r_cap.redact("ordinary log line ok"), "ordinary log line ok");
        assert!(!r_cap.redact("x=sec:0/val test").contains("sec:0"));
        assert!(!r_cap.redact("x=sec:511/val test").contains("sec:511"));
        // Secret #513 overflows and fails closed.
        r_cap.register_secret("sec:overflow/val test");
        assert_eq!(
            r_cap.redact("ordinary log line ok"),
            REGISTRY_LIMIT_REDACTED_MARKER
        );

        // 2. S3-H10-ORDER: Common-word registered secrets cannot break structural redaction.
        let r_ord = SecretRedactor::new();
        for word in ["password", "token", "bearer", "secret"] {
            r_ord.register_secret(word);
        }
        for line in [
            format!(r#"{{"password":"{S}"}}"#),
            format!("Authorization: Bearer {S}"),
            format!("mysql --password={S}"),
        ] {
            let out = r_ord.redact(&line);
            assert!(!out.contains(S), "ordering leak in {line} -> {out}");
        }

        // 3. S3-H10-ENC-MIX: Mixed-case percent/form, PHP `\/`, and JSON `\u00XX`.
        let r_mix = SecretRedactor::new();
        r_mix.register_secret("a:b/c d");
        for encoded in [
            "val=a%3ab%2Fc%20d",
            "val=a%3Ab%2fc+d",
            r"val=a:b\/c d",
            r"val=a\u003ab\u002fc\u0020d",
            r"val=a\\u003Ab\\u002Fc d",
        ] {
            let out = r_mix.redact(encoded);
            assert!(
                !out.contains("b%2F")
                    && !out.contains("b%2f")
                    && !out.contains(r"b\/")
                    && !out.contains(r"\u003"),
                "mixed encoding leak: {encoded} -> {out}"
            );
            assert!(
                out.contains(REDACTED_MARKER),
                "expected redacted marker: {out}"
            );
        }
    }

    #[test]
    fn m036_new2_stop_char_registered_secrets_and_live3_literal_percent() {
        // NEW-2: Registered secrets containing unquoted stop chars (` `, `;`, `,`, `&`) MUST NOT
        // leak trailing suffixes in KV, Bearer, or URL authority contexts.
        let r = SecretRedactor::new();
        for sec in ["foo barbaz", "abc;def", "foo;bar", "sec;ret", "p,q&r"] {
            r.register_secret(sec);
        }
        for word in ["password", "token", "bearer"] {
            r.register_secret(word);
        }
        for (input, leaked) in [
            ("password=foo barbaz ok", "barbaz"),
            ("password=abc;def ok", "def"),
            ("Authorization: Bearer foo;bar ok", ";bar"),
            ("https://u:sec;ret@host/path", "ret"),
            ("token=p,q&r ok", "q&r"),
            // Single-word registered keywords still do NOT break structural redaction!
            (&format!(r#"{{"password":"{S}"}}"#), S),
            (&format!("Authorization: Bearer {S}"), S),
            (&format!("mysql --password={S}"), S),
        ] {
            let out = r.redact(input);
            assert!(
                !out.contains(leaked),
                "NEW-2 leak in {input:?} -> {out:?} (needle={leaked:?})"
            );
            assert!(out.contains(REDACTED_MARKER), "expected redaction: {out:?}");
        }

        // M036-LIVE-3: Registered secret containing literal `%` MUST match percent-encoded `%25`.
        let r_pct = SecretRedactor::new();
        r_pct.register_secret(r"p%q+r\s");
        let enc_out = r_pct.redact(r"x=p%25q%2Br%5Cs");
        assert_eq!(enc_out, format!("x={REDACTED_MARKER}"));
        let raw_out = r_pct.redact(r"x=p%q+r\s");
        assert_eq!(raw_out, format!("x={REDACTED_MARKER}"));
    }

    #[test]
    fn m036_medium_live1_live2_new4_new5() {
        let r = SecretRedactor::new();

        // M036-LIVE-1: `[REDACTED]SECRET` concatenation spoofing must emit a single `[REDACTED]`.
        for (input, expected) in [
            (
                format!("password={REDACTED_MARKER}{S}"),
                format!("password={REDACTED_MARKER}"),
            ),
            (
                format!("password={REDACTED_MARKER}baz"),
                format!("password={REDACTED_MARKER}"),
            ),
            (
                format!("mysql --password={REDACTED_MARKER}{S}"),
                format!("mysql --password={REDACTED_MARKER}"),
            ),
            (
                format!("Authorization: Bearer {REDACTED_MARKER}{S}"),
                format!("Authorization: Bearer {REDACTED_MARKER}"),
            ),
            (
                format!(r#"{{"password":{REDACTED_MARKER}{S}}}"#),
                format!(r#"{{"password":{REDACTED_MARKER}}}"#),
            ),
            (
                format!(r#"{{"wrapper":{{"password":{REDACTED_MARKER}{S}}}}}"#),
                format!(r#"{{"wrapper":{{"password":{REDACTED_MARKER}}}}}"#),
            ),
            // Standalone marker remains idempotent and uncorrupted.
            (
                format!("password={REDACTED_MARKER}"),
                format!("password={REDACTED_MARKER}"),
            ),
            (
                format!("Authorization: Bearer {REDACTED_MARKER}"),
                format!("Authorization: Bearer {REDACTED_MARKER}"),
            ),
        ] {
            let out = r.redact(&input);
            assert_eq!(out, expected, "M036-LIVE-1 mismatch for {input:?}");
            assert!(!out.contains(S), "M036-LIVE-1 leak: {out:?}");
        }

        // M036-LIVE-2: Auth schemes on non-Authorization sensitive keys (`token=Bearer SECRET`).
        for (input, expected) in [
            (
                format!("token=Bearer {S}"),
                format!("token=Bearer {REDACTED_MARKER}"),
            ),
            (
                format!("api_key=Basic {S}"),
                format!("api_key=Basic {REDACTED_MARKER}"),
            ),
            (
                format!("token=Bearer {REDACTED_MARKER}{S}"),
                format!("token=Bearer {REDACTED_MARKER}"),
            ),
            (
                format!("token=Bearer {S};next=ok"),
                format!("token=Bearer {REDACTED_MARKER};next=ok"),
            ),
            (
                format!(r#"{{"wrapper":{{"token":Bearer {S}}}}}"#),
                format!(r#"{{"wrapper":{{"token":Bearer {REDACTED_MARKER}}}}}"#),
            ),
        ] {
            let out = r.redact(&input);
            assert_eq!(out, expected, "M036-LIVE-2 mismatch for {input:?}");
            assert!(!out.contains(S), "M036-LIVE-2 leak: {out:?}");
        }

        // NEW-4: Non-0x00XX Unicode whitespace escapes, raw Unicode ws, and `\n\u0020`.
        for input in [
            format!(r#"{{"password":\u2028"{S}"}}"#),
            format!(r#"{{"password":\u2029"{S}"}}"#),
            format!(r#"{{"password":\u3000"{S}"}}"#),
            format!(r#"{{"password":\uFEFF"{S}"}}"#),
            format!(r#"{{"password":\u{{00A0}}"{S}"}}"#),
            format!(r#"{{"password":\u{{2028}}"{S}"}}"#),
            format!("password:\n\\u0020\"{S}\""),
            format!("{{\"password\":\u{2028}\"{S}\"}}"),
            format!("{{\"password\":\u{3000}\"{S}\"}}"),
        ] {
            let out = r.redact(&input);
            assert!(!out.contains(S), "NEW-4 leak: {input:?} -> {out:?}");
            assert!(
                out.contains(REDACTED_MARKER),
                "NEW-4 missing marker: {out:?}"
            );
        }
        // Bare newline without indentation or quotes still does not cross into unrelated text.
        assert_eq!(r.redact("password:\nhello"), "password:\nhello");

        // NEW-5: Duplicate `mysql -p -p SECRET` and unquoted `]`/`'`/`"` inside CLI password values.
        for (input, expected) in [
            (
                format!("mysql -p -p {S}"),
                format!("mysql -p -p {REDACTED_MARKER}"),
            ),
            (
                format!("mysql --password=ab]cd{S}"),
                format!("mysql --password={REDACTED_MARKER}"),
            ),
            (
                format!("[INFO] mysql --password=ab]cd{S}"),
                format!("[INFO] mysql --password={REDACTED_MARKER}"),
            ),
            (
                format!("mysql --password=ab'cd{S}"),
                format!("mysql --password={REDACTED_MARKER}"),
            ),
            (
                format!("mysql --password=ab\"cd{S}"),
                format!("mysql --password={REDACTED_MARKER}"),
            ),
            // JSON container boundaries are still preserved!
            (
                format!(r#"{{"cmd":"mysql --password={S}","user":"alice"}}"#),
                format!(r#"{{"cmd":"mysql --password={REDACTED_MARKER}","user":"alice"}}"#),
            ),
            (
                format!(r#"{{"cmd":"mysql --password=ab]cd{S}","user":"alice"}}"#),
                format!(r#"{{"cmd":"mysql --password={REDACTED_MARKER}","user":"alice"}}"#),
            ),
        ] {
            let out = r.redact(&input);
            assert_eq!(out, expected, "NEW-5 mismatch for {input:?}");
            assert!(!out.contains(S), "NEW-5 leak: {out:?}");
        }
        // `-P` (port) remains distinct from `-p` (password).
        assert_eq!(r.redact("mysql -P 3306 -u root"), "mysql -P 3306 -u root");
    }
}
