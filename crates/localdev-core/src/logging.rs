use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_appender::rolling;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

use crate::error::CoreError;
use crate::redaction::SecretRedactor;

const APP_LOG_PREFIX: &str = "localdev.jsonl";
/// Maximum bytes scanned from the tail of a log file so large logs never spike RAM.
const MAX_TAIL_BYTES: u64 = 512 * 1024;
/// Maximum bytes buffered inside `RedactingWriter` for an incomplete single line.
const REDACTING_WRITER_MAX_BUF: usize = 64 * 1024;
/// Minimum overlap retained when flushing an oversized unbroken line at a safe delimiter.
const REDACTING_WRITER_MIN_OVERLAP: usize = 4096;
const REDACTED_OVERSIZED_SEGMENT: &str = "[REDACTED_OVERSIZED_SEGMENT]";

/// Keeps the non-blocking log writer thread alive for the lifetime of the app.
pub struct LoggingGuard {
    _worker_guard: WorkerGuard,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogTailResult {
    pub file_path: Option<String>,
    pub lines: Vec<String>,
    pub truncated: bool,
}

/// Wraps a `Write` sink with bounded line buffering so secrets split across `write()`
/// boundaries cannot leak. Complete lines (ending in `\n`) are redacted immediately;
/// partial lines are held across `flush()` and finalized on `finish()` / `Drop`.
///
/// `pending` is strictly capped at `REDACTING_WRITER_MAX_BUF` (64 KiB). If an unbroken line
/// exceeds `REDACTING_WRITER_MAX_BUF` with no safe unquoted split point (or when a registered
/// secret exceeds `REDACTING_WRITER_MAX_BUF / 2`), the writer fails closed by emitting
/// `REDACTED_OVERSIZED_SEGMENT` once and discarding all subsequent bytes until the next `\n`
/// (`discarding_oversized_line`).
struct RedactingWriter<W: Write> {
    inner: W,
    redactor: SecretRedactor,
    pending: Vec<u8>,
    discarding_oversized_line: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SplitQuoteState {
    None,
    Single,
    Double,
    /// Tracks the opening backslash run length (e.g. `1` for `\"`, `3` for `\\\"`,
    /// `7` for `\\\\\\\"`, `15` for quadruple-encoded JSON) so inner escaped quotes
    /// match `redaction.rs`'s `period = 2 * (esc_run + 1)` parity rule without false closes.
    JsonEscaped(usize),
}

/// Returns `true` if `tok` is an exact sensitive CLI flag (`-p` or any entry in
/// `CLI_SENSITIVE_LONG_FLAGS`, case-insensitive for long flags).
#[inline]
fn is_sensitive_cli_flag_token(tok: &[u8]) -> bool {
    tok == b"-p"
        || crate::redaction::CLI_SENSITIVE_LONG_FLAGS
            .iter()
            .any(|flag| tok.eq_ignore_ascii_case(flag.as_bytes()))
}

/// Returns the latest unquoted delimiter inside `search_start..search_end` that is safe to split
/// on without bisecting a quoted/JSON string, an active `key=` / `key:` value, an auth scheme
/// (`Bearer`/`Basic`/`Digest`/`Token`, including `Authorization:Bearer` and `Authorization=Bearer`),
/// a URL authority containing `&` (`S3-H10-DOS-AMP`), an unquoted CLI password containing `;`/`,`/`&`
/// (`NEW-3`), or any registered secret spanning the split boundary (`S3-H10-SPLIT-AMPLIFY`).
///
/// Strictly **O(n)** with incremental token/whitespace/CLI/URL tracking (zero backward
/// `trim_ascii_end()` or `rposition()` rescans — `NEW-1`).
fn find_safe_oversized_split(
    buf: &[u8],
    search_start: usize,
    search_end: usize,
    redactor: &SecretRedactor,
) -> Option<usize> {
    let mut quote = SplitQuoteState::None;
    let mut in_url_authority = false;
    let mut cli_expects_value = false;
    let mut in_cli_unquoted_value = false;

    // Incremental O(1) tracking replacing `buf[..i].trim_ascii_end()` and `rposition()` (`NEW-1`).
    let mut last_non_ws_byte: Option<u8> = None;
    let mut tok_start: usize = 0;
    let mut tok_end: usize = 0;
    let mut auth_tok_start: usize = 0;
    let mut prev_was_ws = true;
    let mut cur_tok_has_eq = false;

    let mut candidates: Vec<usize> = Vec::new();
    let mut i = 0;
    let limit = search_end.min(buf.len());

    while i < limit {
        let b = buf[i];
        match quote {
            SplitQuoteState::None => {
                // Incremental O(1)-per-byte URL authority state tracking.
                if in_url_authority {
                    if b.is_ascii_whitespace()
                        || matches!(
                            b,
                            b'/' | b'?'
                                | b'#'
                                | b'"'
                                | b'\''
                                | b'<'
                                | b'>'
                                | b','
                                | b';'
                                | b')'
                                | b'}'
                                | b']'
                        )
                    {
                        in_url_authority = false;
                    }
                } else if b == b':'
                    && i > 0
                    && i + 2 < buf.len()
                    && buf[i + 1] == b'/'
                    && buf[i + 2] == b'/'
                    && (buf[i - 1].is_ascii_alphanumeric()
                        || matches!(buf[i - 1], b'+' | b'.' | b'-'))
                {
                    in_url_authority = true;
                    if prev_was_ws {
                        tok_start = i;
                        auth_tok_start = i;
                        cur_tok_has_eq = false;
                        prev_was_ws = false;
                    }
                    tok_end = i + 3;
                    last_non_ws_byte = Some(b'/');
                    i += 3;
                    continue;
                }

                if b == b'\\' {
                    let run = crate::redaction::count_backslash_run(buf, i);
                    if buf.get(i + run) == Some(&b'"') && matches!(run, 1 | 3 | 7 | 15) {
                        in_url_authority = false;
                        cli_expects_value = false;
                        in_cli_unquoted_value = false;
                        quote = SplitQuoteState::JsonEscaped(run);
                        i += run + 1;
                        continue;
                    }
                    if prev_was_ws {
                        if cli_expects_value {
                            cli_expects_value = false;
                            in_cli_unquoted_value = true;
                        }
                        tok_start = i;
                        auth_tok_start = i;
                        cur_tok_has_eq = false;
                        prev_was_ws = false;
                    }
                    tok_end = i + run;
                    last_non_ws_byte = Some(b'\\');
                    i += run;
                    continue;
                }
                if b == b'"' {
                    in_url_authority = false;
                    cli_expects_value = false;
                    in_cli_unquoted_value = false;
                    quote = SplitQuoteState::Double;
                    i += 1;
                    continue;
                }
                if b == b'\'' {
                    in_url_authority = false;
                    cli_expects_value = false;
                    in_cli_unquoted_value = false;
                    quote = SplitQuoteState::Single;
                    i += 1;
                    continue;
                }

                let is_split_delim = matches!(b, b' ' | b'\t' | b',' | b';' | b'}' | b']' | b'&');
                let is_ws = b.is_ascii_whitespace();
                let is_tok_sep = is_ws || matches!(b, b',' | b';' | b'{' | b'[' | b'(' | b'&');

                // Update CLI unquoted-value state before deciding whether `b` is a safe split (`NEW-3`).
                if is_ws {
                    if in_cli_unquoted_value {
                        in_cli_unquoted_value = false;
                    } else if tok_end > tok_start
                        && !cur_tok_has_eq
                        && is_sensitive_cli_flag_token(&buf[tok_start..tok_end])
                    {
                        cli_expects_value = true;
                    }
                } else if matches!(b, b'}' | b']') {
                    in_cli_unquoted_value = false;
                    cli_expects_value = false;
                }

                if is_split_delim && i >= search_start && !in_cli_unquoted_value {
                    let prev_tok = &buf[tok_start..tok_end];
                    let auth_tok = if auth_tok_start <= tok_end {
                        &buf[auth_tok_start..tok_end]
                    } else {
                        prev_tok
                    };
                    let url_authority_amp = b == b'&' && in_url_authority;
                    let unsafe_after_tok = url_authority_amp
                        || cli_expects_value
                        || matches!(last_non_ws_byte, Some(b'=' | b':'))
                        || prev_tok == b"-p"
                        || auth_tok.eq_ignore_ascii_case(b"bearer")
                        || auth_tok.eq_ignore_ascii_case(b"basic")
                        || auth_tok.eq_ignore_ascii_case(b"digest")
                        || auth_tok.eq_ignore_ascii_case(b"token")
                        || is_sensitive_cli_flag_token(prev_tok);
                    if !unsafe_after_tok {
                        candidates.push(i);
                    }
                }

                if is_tok_sep {
                    if !is_ws && !in_cli_unquoted_value {
                        // Reset token on structural delimiter (outside active CLI value).
                        tok_start = i + 1;
                        tok_end = i + 1;
                        auth_tok_start = i + 1;
                        cur_tok_has_eq = false;
                        last_non_ws_byte = Some(b);
                    } else if is_ws {
                        prev_was_ws = true;
                    } else {
                        // Inside an unquoted CLI value containing `,`/`;`/`&`.
                        tok_end = i + 1;
                        last_non_ws_byte = Some(b);
                    }
                } else {
                    if prev_was_ws {
                        if cli_expects_value {
                            cli_expects_value = false;
                            in_cli_unquoted_value = true;
                        }
                        tok_start = i;
                        auth_tok_start = i;
                        cur_tok_has_eq = false;
                        prev_was_ws = false;
                    }
                    if b == b'=' {
                        let cur_tok = &buf[tok_start..tok_end];
                        if is_sensitive_cli_flag_token(cur_tok) && cur_tok != b"-p" {
                            in_cli_unquoted_value = true;
                        }
                        cur_tok_has_eq = true;
                        auth_tok_start = i + 1;
                    } else if b == b':' {
                        auth_tok_start = i + 1;
                    } else if tok_end == tok_start + 2
                        && buf.get(tok_start..tok_end) == Some(b"-p")
                        && !in_cli_unquoted_value
                    {
                        // Attached short `-p<value>` (exact lowercase `-p`; never `-P` port).
                        in_cli_unquoted_value = true;
                    }
                    tok_end = i + 1;
                    last_non_ws_byte = Some(b);
                }
                i += 1;
            }
            SplitQuoteState::Single => {
                if b == b'\\' && i + 1 < buf.len() {
                    i += 2;
                    continue;
                }
                if b == b'\'' {
                    quote = SplitQuoteState::None;
                    prev_was_ws = true;
                    tok_start = i + 1;
                    tok_end = i + 1;
                    auth_tok_start = i + 1;
                    cur_tok_has_eq = false;
                }
                i += 1;
            }
            SplitQuoteState::Double => {
                if b == b'\\' && i + 1 < buf.len() {
                    i += 2;
                    continue;
                }
                if b == b'"' {
                    quote = SplitQuoteState::None;
                    prev_was_ws = true;
                    tok_start = i + 1;
                    tok_end = i + 1;
                    auth_tok_start = i + 1;
                    cur_tok_has_eq = false;
                }
                i += 1;
            }
            SplitQuoteState::JsonEscaped(esc_run) => {
                if b == b'\\' {
                    let run = crate::redaction::count_backslash_run(buf, i);
                    if buf.get(i + run) == Some(&b'"') {
                        let period = 2 * (esc_run + 1);
                        if run >= esc_run && run % period == esc_run {
                            quote = SplitQuoteState::None;
                            prev_was_ws = true;
                            tok_start = i + run + 1;
                            tok_end = i + run + 1;
                            auth_tok_start = i + run + 1;
                            cur_tok_has_eq = false;
                            i += run + 1;
                            continue;
                        } else if run.is_multiple_of(2) {
                            quote = SplitQuoteState::None;
                            prev_was_ws = true;
                            tok_start = i + run;
                            tok_end = i + run;
                            auth_tok_start = i + run;
                            cur_tok_has_eq = false;
                            i += run;
                            continue;
                        }
                        i += run + 1;
                        continue;
                    }
                    i += run;
                    continue;
                }
                if b == b'"' {
                    quote = SplitQuoteState::None;
                    prev_was_ws = true;
                    tok_start = i + 1;
                    tok_end = i + 1;
                    auth_tok_start = i + 1;
                    cur_tok_has_eq = false;
                }
                i += 1;
            }
        }
    }

    // Single lock acquisition + merged blocked-interval binary search (`S3-H10-SPLIT-AMPLIFY`).
    redactor.pick_last_safe_split(&candidates, buf)
}

impl<W: Write> RedactingWriter<W> {
    fn new(inner: W, redactor: SecretRedactor) -> Self {
        Self {
            inner,
            redactor,
            pending: Vec::new(),
            discarding_oversized_line: false,
        }
    }

    fn emit_redacted(&mut self, raw: &[u8]) -> io::Result<()> {
        if raw.is_empty() {
            return Ok(());
        }
        let text = String::from_utf8_lossy(raw);
        let scrubbed = self.redactor.redact(&text);
        self.inner.write_all(scrubbed.as_bytes())
    }

    fn enter_oversized_discard(&mut self) -> io::Result<()> {
        // Transition state BEFORE writing so an inner I/O error can never expose buffered bytes.
        self.pending.clear();
        self.discarding_oversized_line = true;
        self.inner.write_all(REDACTED_OVERSIZED_SEGMENT.as_bytes())
    }

    fn drain_complete_lines(&mut self) -> io::Result<()> {
        while let Some(pos) = self.pending.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=pos).collect();
            self.emit_redacted(&line)?;
        }
        Ok(())
    }

    fn drain_oversized_if_needed(&mut self, force_at_cap: bool) -> io::Result<()> {
        let (fail_closed, max_secret) = self.redactor.streaming_state();
        let needs_drain = |len: usize| {
            if force_at_cap {
                len >= REDACTING_WRITER_MAX_BUF
            } else {
                len > REDACTING_WRITER_MAX_BUF
            }
        };
        while needs_drain(self.pending.len()) {
            // Short-circuit immediately when the redactor is poisoned/overflowed or any
            // registered secret exceeds half the buffer cap (`S3-H10-SPLIT-AMPLIFY`).
            if fail_closed || max_secret >= REDACTING_WRITER_MAX_BUF / 2 {
                self.enter_oversized_discard()?;
                return Ok(());
            }
            let overlap = REDACTING_WRITER_MIN_OVERLAP
                .max(max_secret)
                .min(REDACTING_WRITER_MAX_BUF / 2);
            let search_end = self.pending.len().saturating_sub(overlap);
            let search_start = self.pending.len() / 4;

            if let Some(idx) =
                find_safe_oversized_split(&self.pending, search_start, search_end, &self.redactor)
            {
                let prefix: Vec<u8> = self.pending.drain(..=idx).collect();
                self.emit_redacted(&prefix)?;
            } else {
                // Single massive unbroken token or open quote/value (>64 KiB): fail closed and
                // discard all remaining bytes until the next `\n`.
                self.enter_oversized_discard()?;
                return Ok(());
            }
        }
        Ok(())
    }

    fn drain_final(&mut self) -> io::Result<()> {
        if !self.discarding_oversized_line && !self.pending.is_empty() {
            let tail = std::mem::take(&mut self.pending);
            self.emit_redacted(&tail)?;
        } else {
            self.pending.clear();
        }
        self.inner.flush()
    }

    #[cfg(test)]
    fn finish(mut self) -> io::Result<()> {
        self.drain_final()
    }
}

impl<W: Write> Write for RedactingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut offset = 0;
        while offset < buf.len() {
            if self.discarding_oversized_line {
                if let Some(rel_nl) = buf[offset..].iter().position(|&b| b == b'\n') {
                    // Consume through `\n`, exit discard mode, and emit newline framing.
                    offset += rel_nl + 1;
                    self.discarding_oversized_line = false;
                    self.inner.write_all(b"\n")?;
                } else {
                    // Entire remaining chunk belongs to the discarded oversized line.
                    return Ok(buf.len());
                }
                continue;
            }

            // Keep `pending` strictly <= REDACTING_WRITER_MAX_BUF (64 KiB) at all times.
            let space = REDACTING_WRITER_MAX_BUF.saturating_sub(self.pending.len());
            if space == 0 {
                if buf[offset] == b'\n' {
                    let line = std::mem::take(&mut self.pending);
                    offset += 1;
                    self.emit_redacted(&line)?;
                    self.inner.write_all(b"\n")?;
                    continue;
                }
                self.drain_oversized_if_needed(true)?;
                continue;
            }
            let chunk_end = (offset + space).min(buf.len());
            self.pending.extend_from_slice(&buf[offset..chunk_end]);
            offset = chunk_end;

            self.drain_complete_lines()?;
            let more_non_nl = offset < buf.len() && buf[offset] != b'\n';
            self.drain_oversized_if_needed(more_non_nl)?;
        }
        // Report original input length consumed per `std::io::Write` contract.
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        // Deliberately do NOT emit an incomplete trailing line on `flush()`, because a secret
        // split across two `write()` calls could leak before its remainder arrives.
        self.inner.flush()
    }
}

impl<W: Write> Drop for RedactingWriter<W> {
    fn drop(&mut self) {
        let _ = self.drain_final();
    }
}

#[derive(Clone)]
struct RedactingMakeWriter {
    inner: NonBlocking,
    redactor: SecretRedactor,
}

impl<'a> MakeWriter<'a> for RedactingMakeWriter {
    type Writer = RedactingWriter<NonBlocking>;

    fn make_writer(&'a self) -> Self::Writer {
        RedactingWriter::new(self.inner.clone(), self.redactor.clone())
    }
}

/// Walks every existing ancestor of `dir` using a single `symlink_metadata()` call per segment,
/// propagating non-`NotFound` errors and rejecting symlinks/junctions or non-directory ancestors.
fn ensure_no_reparse_in_logs_hierarchy(dir: &Path) -> Result<Option<std::fs::Metadata>, CoreError> {
    let mut leaf_meta: Option<std::fs::Metadata> = None;
    for (idx, ancestor) in dir.ancestors().enumerate() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        match std::fs::symlink_metadata(ancestor) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(source) => {
                return Err(CoreError::Io {
                    path: ancestor.display().to_string(),
                    source,
                });
            }
            Ok(meta) => {
                if metadata_is_reparse_point(&meta) {
                    return Err(CoreError::PathBoundary(format!(
                        "Refused symlink or reparse point in logs directory hierarchy: {}",
                        ancestor.display()
                    )));
                }
                if !meta.is_dir() {
                    return Err(CoreError::Validation(format!(
                        "Logs directory ancestor is not a directory: {}",
                        ancestor.display()
                    )));
                }
                if idx == 0 {
                    leaf_meta = Some(meta);
                }
            }
        }
    }
    Ok(leaf_meta)
}

/// Validates `logs_dir` and its full ancestor hierarchy (including CWD for relative paths)
/// before creating or writing log files; re-walks after `create_dir_all()` (`S3-H10-INIT-REPARSE`).
fn ensure_logs_dir_safe(logs_dir: &Path) -> Result<(), CoreError> {
    let raw = logs_dir.to_string_lossy();
    if raw.trim().is_empty() || raw.contains('\0') || raw.contains('\r') || raw.contains('\n') {
        return Err(CoreError::Validation(
            "Logs directory path is empty or contains invalid characters.".into(),
        ));
    }
    let resolved = if logs_dir.is_absolute() {
        logs_dir.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|source| CoreError::Io {
                path: ".".into(),
                source,
            })?
            .join(logs_dir)
    };
    let leaf = ensure_no_reparse_in_logs_hierarchy(&resolved)?;
    if leaf.is_none() {
        std::fs::create_dir_all(logs_dir).map_err(|source| CoreError::Io {
            path: logs_dir.display().to_string(),
            source,
        })?;
        let post_leaf = ensure_no_reparse_in_logs_hierarchy(&resolved)?;
        if post_leaf.is_none() {
            return Err(CoreError::Io {
                path: logs_dir.display().to_string(),
                source: io::Error::new(
                    io::ErrorKind::NotFound,
                    "Logs directory disappeared immediately after creation.",
                ),
            });
        }
    }
    Ok(())
}

/// Initializes structured daily rolling JSONL logging inside `logs_dir`.
/// Secrets matching `redactor` patterns or registered values are scrubbed before writing.
pub fn init_logging(logs_dir: &Path, redactor: SecretRedactor) -> Result<LoggingGuard, CoreError> {
    ensure_logs_dir_safe(logs_dir)?;

    let file_appender = rolling::daily(logs_dir, APP_LOG_PREFIX);
    let (non_blocking, worker_guard) = tracing_appender::non_blocking(file_appender);
    let make_writer = RedactingMakeWriter {
        inner: non_blocking,
        redactor,
    };

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,localdev_studio=debug"));

    let _ = tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .with_writer(make_writer)
        .with_target(true)
        .with_current_span(false)
        .try_init();

    Ok(LoggingGuard {
        _worker_guard: worker_guard,
    })
}

/// Finds the most recently modified log file in `logs_dir` and returns up to `max_lines`
/// redacted lines from its tail (capped at `MAX_TAIL_BYTES`).
pub fn read_latest_app_log_tail(
    logs_dir: &Path,
    max_lines: usize,
    redactor: &SecretRedactor,
) -> Result<LogTailResult, CoreError> {
    let latest = find_latest_log_file(logs_dir)?;
    let Some(path) = latest else {
        return Ok(LogTailResult {
            file_path: None,
            lines: Vec::new(),
            truncated: false,
        });
    };

    read_file_tail(&path, max_lines, redactor)
}

fn metadata_is_reparse_point(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

fn find_latest_log_file(logs_dir: &Path) -> Result<Option<PathBuf>, CoreError> {
    match std::fs::symlink_metadata(logs_dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(CoreError::Io {
                path: logs_dir.display().to_string(),
                source,
            });
        }
        Ok(meta) => {
            if metadata_is_reparse_point(&meta) || !meta.is_dir() {
                return Err(CoreError::PathBoundary(format!(
                    "Refused symlink or non-directory logs path: {}",
                    logs_dir.display()
                )));
            }
        }
    }
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    let entries = std::fs::read_dir(logs_dir).map_err(|source| CoreError::Io {
        path: logs_dir.display().to_string(),
        source,
    })?;

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || metadata_is_reparse_point(&meta) {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if !name.starts_with(APP_LOG_PREFIX) {
            continue;
        }
        let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        match &best {
            Some((best_time, _)) if modified <= *best_time => {}
            _ => best = Some((modified, path)),
        }
    }

    Ok(best.map(|(_, p)| p))
}

#[cfg(windows)]
fn open_regular_log_file(path: &Path) -> Result<std::fs::File, CoreError> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_OPEN_REPARSE_POINT, GetFileInformationByHandle,
    };

    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|source| CoreError::Io {
            path: path.display().to_string(),
            source,
        })?;
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::zeroed();
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, info.as_mut_ptr()) };
    if ok == 0 {
        return Err(CoreError::Io {
            path: path.display().to_string(),
            source: io::Error::last_os_error(),
        });
    }
    let info = unsafe { info.assume_init() };
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(CoreError::PathBoundary(format!(
            "Refused symlink or reparse point log file: {}",
            path.display()
        )));
    }
    if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
        return Err(CoreError::Validation(format!(
            "Log path is a directory, not a regular file: {}",
            path.display()
        )));
    }
    Ok(file)
}

#[cfg(not(windows))]
fn open_regular_log_file(path: &Path) -> Result<std::fs::File, CoreError> {
    let meta = std::fs::symlink_metadata(path).map_err(|source| CoreError::Io {
        path: path.display().to_string(),
        source,
    })?;
    if metadata_is_reparse_point(&meta) || !meta.is_file() {
        return Err(CoreError::PathBoundary(format!(
            "Refused symlink or non-regular log file: {}",
            path.display()
        )));
    }
    std::fs::File::open(path).map_err(|source| CoreError::Io {
        path: path.display().to_string(),
        source,
    })
}

fn read_file_tail(
    path: &Path,
    max_lines: usize,
    redactor: &SecretRedactor,
) -> Result<LogTailResult, CoreError> {
    let mut file = open_regular_log_file(path)?;
    let file_len = file
        .metadata()
        .map_err(|source| CoreError::Io {
            path: path.display().to_string(),
            source,
        })?
        .len();

    let byte_truncated = file_len > MAX_TAIL_BYTES;
    if byte_truncated {
        file.seek(SeekFrom::End(-(MAX_TAIL_BYTES as i64)))
            .map_err(|source| CoreError::Io {
                path: path.display().to_string(),
                source,
            })?;
    }

    let mut raw = Vec::new();
    file.take(MAX_TAIL_BYTES)
        .read_to_end(&mut raw)
        .map_err(|source| CoreError::Io {
            path: path.display().to_string(),
            source,
        })?;

    let text = String::from_utf8_lossy(&raw);
    let mut all_lines: Vec<&str> = text.lines().collect();
    if byte_truncated && !all_lines.is_empty() {
        // Drop potentially partial first line when seeking mid-file.
        all_lines.remove(0);
    }

    let line_truncated = all_lines.len() > max_lines;
    let start = all_lines.len().saturating_sub(max_lines);
    let lines = all_lines[start..]
        .iter()
        .map(|l| redactor.redact(l))
        .collect();

    Ok(LogTailResult {
        file_path: Some(path.display().to_string()),
        lines,
        truncated: byte_truncated || line_truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacting_writer_scrubs_secrets_before_flush() {
        let redactor = SecretRedactor::new();
        redactor.register_secret("MY_RUNTIME_SECRET");
        let mut sink = Vec::new();
        {
            let mut writer = RedactingWriter::new(&mut sink, redactor);
            writer
                .write_all(b"DB_PASSWORD=abc123 token=MY_RUNTIME_SECRET ok\n")
                .unwrap();
        }
        let text = String::from_utf8(sink).unwrap();
        assert!(!text.contains("abc123"));
        assert!(!text.contains("MY_RUNTIME_SECRET"));
        assert!(text.contains("[REDACTED]"));
    }

    #[test]
    fn high10_writer_never_leaks_secret_split_at_any_byte_boundary() {
        let secret = "SYNTHETIC_TEST_SECRET_123";
        let line = format!("INFO DB_PASSWORD={secret} user=dev\n");
        let bytes = line.as_bytes();

        for split in 1..bytes.len() {
            let redactor = SecretRedactor::new();
            redactor.register_secret(secret);
            let mut sink = Vec::new();
            {
                let mut writer = RedactingWriter::new(&mut sink, redactor);
                writer.write_all(&bytes[..split]).unwrap();
                // Explicit mid-line flush MUST NOT emit incomplete sensitive fragment!
                writer.flush().unwrap();
                let mid = String::from_utf8_lossy(writer.inner);
                assert!(
                    !mid.contains("SYNTHETIC"),
                    "mid-line flush leaked partial secret at split {split}: {mid}"
                );
                writer.write_all(&bytes[split..]).unwrap();
                writer.finish().unwrap();
            }
            let final_text = String::from_utf8(sink).unwrap();
            assert!(
                !final_text.contains(secret) && !final_text.contains("SYNTHETIC"),
                "split at {split} leaked secret: {final_text}"
            );
            assert!(final_text.contains("user=dev"));
            assert!(final_text.contains("[REDACTED]"));
        }
    }

    #[test]
    fn high10_writer_handles_partial_inner_writes_and_final_unterminated_line() {
        struct ShortWriter {
            buf: Vec<u8>,
            max_chunk: usize,
        }
        impl Write for ShortWriter {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                let n = data.len().min(self.max_chunk);
                self.buf.extend_from_slice(&data[..n]);
                Ok(n)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let secret = "SYNTHETIC_TEST_SECRET_123";
        let redactor = SecretRedactor::new();
        redactor.register_secret(secret);
        let mut inner = ShortWriter {
            buf: Vec::new(),
            max_chunk: 3,
        };
        {
            let mut writer = RedactingWriter::new(&mut inner, redactor);
            // No trailing newline — finalized on finish().
            writer
                .write_all(format!("Authorization: Bearer {secret}").as_bytes())
                .unwrap();
            writer.finish().unwrap();
        }
        let text = String::from_utf8(inner.buf).unwrap();
        assert!(!text.contains(secret));
        assert!(text.contains("Authorization: Bearer [REDACTED]"));
    }

    #[test]
    fn high10_writer_bounds_oversized_single_line_and_fails_closed_on_huge_token() {
        // Case 1: Large single line WITH whitespace delimiters flushes bounded prefixes safely.
        let secret = "SYNTHETIC_TEST_SECRET_123";
        let redactor = SecretRedactor::new();
        redactor.register_secret(secret);
        let mut sink = Vec::new();
        {
            let mut writer = RedactingWriter::new(&mut sink, redactor.clone());
            let mut payload = String::new();
            for i in 0..5000 {
                payload.push_str(&format!("entry{i}=ok "));
            }
            payload.push_str(&format!("DB_PASSWORD={secret} tail=done"));
            for chunk in payload.as_bytes().chunks(4096) {
                writer.write_all(chunk).unwrap();
            }
            assert!(
                writer.pending.len() <= REDACTING_WRITER_MAX_BUF,
                "writer pending buffer exceeded bound: {}",
                writer.pending.len()
            );
            writer.finish().unwrap();
        }
        let text = String::from_utf8(sink).unwrap();
        assert!(!text.contains(secret));
        assert!(text.contains("entry0=ok"));
        assert!(text.contains("tail=done"));
        assert!(text.contains("[REDACTED]"));

        // Case 2: Unbroken >64 KiB token without delimiters fails closed (no partial prefix leak).
        let mut sink2 = Vec::new();
        {
            let mut writer = RedactingWriter::new(&mut sink2, redactor);
            let giant = format!("{}X", "A".repeat(REDACTING_WRITER_MAX_BUF + 128));
            writer.write_all(giant.as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        let text2 = String::from_utf8(sink2).unwrap();
        assert!(text2.contains(REDACTED_OVERSIZED_SEGMENT));
    }

    #[test]
    fn high10_tracing_json_subscriber_scrubs_escaped_secret_end_to_end() {
        let secret = "SYNTHETIC_TEST_SECRET_123";
        let redactor = SecretRedactor::new();
        let sink = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        #[derive(Clone)]
        struct SharedSink(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
        impl Write for SharedSink {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        struct SharedMakeWriter {
            sink: SharedSink,
            redactor: SecretRedactor,
        }
        impl<'a> MakeWriter<'a> for SharedMakeWriter {
            type Writer = RedactingWriter<SharedSink>;
            fn make_writer(&'a self) -> Self::Writer {
                RedactingWriter::new(self.sink.clone(), self.redactor.clone())
            }
        }

        let subscriber = tracing_subscriber::fmt()
            .json()
            .with_writer(SharedMakeWriter {
                sink: SharedSink(sink.clone()),
                redactor,
            })
            .with_target(true)
            .with_current_span(false)
            .finish();

        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(
                payload = format!(r#"{{"password":"{secret}"}}"#),
                url = format!("mysql://root:{secret}@127.0.0.1:3306/app"),
                "synthetic structured event"
            );
        });

        let logged = String::from_utf8(sink.lock().unwrap().clone()).unwrap();
        assert!(!logged.contains(secret), "JSON log leaked secret: {logged}");
        assert!(logged.contains("synthetic structured event"));
        assert!(logged.contains("[REDACTED]"));
    }

    #[test]
    fn h10_1_multi_write_oversized_unbroken_secret_discards_until_newline() {
        let secret = "SYNTHETIC_TEST_SECRET_123";
        let redactor = SecretRedactor::new();
        let mut sink = Vec::new();
        {
            let mut writer = RedactingWriter::new(&mut sink, redactor);
            let huge = format!("password={}", "A".repeat(REDACTING_WRITER_MAX_BUF + 16));
            writer.write_all(huge.as_bytes()).unwrap();
            writer.flush().unwrap();
            // Subsequent chunk on the SAME oversized line MUST be discarded!
            writer
                .write_all(format!("FINAL_{secret}_TAIL\r\n").as_bytes())
                .unwrap();
            // Recovery on the next line MUST emit normally and still redact.
            writer
                .write_all(format!("INFO ok next=1 password={secret}\n").as_bytes())
                .unwrap();
            // Second oversized segment finalized without newline.
            writer
                .write_all(
                    format!("token={}", "B".repeat(REDACTING_WRITER_MAX_BUF + 32)).as_bytes(),
                )
                .unwrap();
            writer.write_all(secret.as_bytes()).unwrap();
            writer.flush().unwrap();
            writer.finish().unwrap();
        }
        let text = String::from_utf8(sink).unwrap();
        assert!(!text.contains(secret), "leaked oversized tail: {text}");
        assert!(text.contains(REDACTED_OVERSIZED_SEGMENT));
        assert!(text.contains("INFO ok next=1 password=[REDACTED]"));
    }

    #[test]
    fn h10_2_oversized_quoted_secret_with_delimiter_and_long_registered_secret_never_leak() {
        let secret = "SYNTHETIC_TEST_SECRET_123";
        // Case 1: Space/comma/semicolon inside open quoted `password="..."` on >64 KiB line
        // arriving before `\n` triggers quote-aware split check and fails closed.
        let redactor = SecretRedactor::new();
        let mut sink = Vec::new();
        {
            let mut writer = RedactingWriter::new(&mut sink, redactor);
            let chunk1 = format!("password=\"{} ,;() ", "x".repeat(61_420));
            let chunk2 = format!("{}{}", "y".repeat(5_000), secret);
            writer.write_all(chunk1.as_bytes()).unwrap();
            writer.write_all(chunk2.as_bytes()).unwrap();
            assert!(writer.discarding_oversized_line);
            writer
                .write_all(format!("{secret}\"\nINFO after=ok\n").as_bytes())
                .unwrap();
            writer.finish().unwrap();
        }
        let text = String::from_utf8(sink).unwrap();
        assert!(!text.contains(secret), "leaked quoted suffix: {text}");
        assert!(text.contains(REDACTED_OVERSIZED_SEGMENT));
        assert!(text.contains("INFO after=ok"));

        // Case 2: Registered secret > 32 KiB on a > 64 KiB line (before `\n`) fails closed.
        let huge_secret = format!("{}SYNTHETIC_END", "Q".repeat(36_000));
        let redactor2 = SecretRedactor::new();
        redactor2.register_secret(&huge_secret);
        let mut sink2 = Vec::new();
        {
            let mut writer = RedactingWriter::new(&mut sink2, redactor2);
            let prefix = format!("prefix ok {huge_secret} ");
            writer.write_all(prefix.as_bytes()).unwrap();
            writer.write_all("z".repeat(32_000).as_bytes()).unwrap();
            assert!(writer.discarding_oversized_line);
            writer.write_all(b" suffix\nINFO recovered2=ok\n").unwrap();
            writer.finish().unwrap();
        }
        let text2 = String::from_utf8(sink2).unwrap();
        assert!(
            !text2.contains("SYNTHETIC_END"),
            "leaked huge registered secret"
        );
        assert!(text2.contains(REDACTED_OVERSIZED_SEGMENT));
        assert!(text2.contains("INFO recovered2=ok"));
    }

    #[test]
    fn h10_1_writer_error_during_oversized_transition_stays_discarding() {
        struct FailOnceWriter {
            fail_next: bool,
            buf: Vec<u8>,
        }
        impl Write for FailOnceWriter {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                if self.fail_next {
                    self.fail_next = false;
                    return Err(io::Error::new(io::ErrorKind::BrokenPipe, "transient"));
                }
                self.buf.extend_from_slice(data);
                Ok(data.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let secret = "SYNTHETIC_TEST_SECRET_123";
        let mut inner = FailOnceWriter {
            fail_next: true,
            buf: Vec::new(),
        };
        {
            let mut writer = RedactingWriter::new(&mut inner, SecretRedactor::new());
            let huge = format!("password={}", "X".repeat(REDACTING_WRITER_MAX_BUF + 16));
            assert!(writer.write_all(huge.as_bytes()).is_err());
            assert!(writer.discarding_oversized_line);
            writer
                .write_all(format!("LEAK_{secret}\nINFO recovered\n").as_bytes())
                .unwrap();
            writer.finish().unwrap();
        }
        let text = String::from_utf8(inner.buf).unwrap();
        assert!(!text.contains(secret));
        assert!(text.contains("INFO recovered"));
    }

    #[test]
    fn high10_writer_propagates_inner_write_errors() {
        struct FailingWriter;
        impl Write for FailingWriter {
            fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::BrokenPipe, "sink broken"))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut writer = RedactingWriter::new(FailingWriter, SecretRedactor::new());
        let err = writer.write_all(b"complete line\n").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn tail_reader_returns_bounded_redacted_lines() {
        let tmp = tempfile::tempdir().unwrap();
        let log_path = tmp.path().join("localdev.jsonl.2026-12-28");
        let mut content = String::new();
        for i in 1..=25 {
            content.push_str(&format!("line {i} DB_PASSWORD=secret{i}\n"));
        }
        std::fs::write(&log_path, content).unwrap();

        let redactor = SecretRedactor::new();
        let result = read_latest_app_log_tail(tmp.path(), 5, &redactor).unwrap();
        assert!(result.truncated);
        assert_eq!(result.lines.len(), 5);
        assert!(result.lines[0].starts_with("line 21 "));
        assert!(result.lines[4].starts_with("line 25 "));
        assert!(!result.lines.iter().any(|l| l.contains("secret25")));
    }

    #[test]
    fn returns_empty_when_no_logs_exist() {
        let tmp = tempfile::tempdir().unwrap();
        let redactor = SecretRedactor::new();
        let result = read_latest_app_log_tail(tmp.path(), 100, &redactor).unwrap();
        assert!(result.file_path.is_none());
        assert!(result.lines.is_empty());
        assert!(!result.truncated);
    }

    #[test]
    fn s2_h10_split_protects_registered_delimited_secret_cli_flags_url_auth_and_json() {
        let redactor = SecretRedactor::new();
        // 1. Registered secret containing space, comma, semicolon, and `&` straddling `split_idx`.
        let delim_secret = "SYNTH_PART1 SYNTH_PART2,SYNTH_PART3;SYNTH_PART4&SYNTH_PART5";
        redactor.register_secret(delim_secret);
        let pad = "a ".repeat(31_000); // 62,000 bytes
        let buf = format!("{pad}{delim_secret} {}", "b".repeat(5_000));
        let split = find_safe_oversized_split(
            buf.as_bytes(),
            buf.len() / 4,
            buf.len().saturating_sub(4096),
            &redactor,
        );
        if let Some(idx) = split {
            let left = &buf[..=idx];
            assert!(
                !left.contains("SYNTH_PART1") || left.contains(delim_secret),
                "split at {idx} bisected delimited registered secret"
            );
        }

        // 2. Previously missing CLI flags (`--api_key`, `--passphrase`) cannot be split right after flag.
        for flag in [
            "--api_key",
            "--passphrase",
            "--client_secret",
            "--auth_token",
        ] {
            let s = format!("{}cmd {flag} {}", "x ".repeat(100), "y ".repeat(100));
            let pos = s.find(flag).unwrap() + flag.len();
            let chosen = find_safe_oversized_split(s.as_bytes(), pos - 2, pos + 1, &redactor);
            assert_ne!(chosen, Some(pos), "split immediately after {flag}");
        }

        // 3. `Authorization:Bearer SECRET` (no space after `:`) cannot split right after `Bearer`.
        let auth_s = format!(
            "{} Authorization:Bearer {}",
            "x ".repeat(100),
            "y ".repeat(100)
        );
        let after_bearer = auth_s.find("Bearer").unwrap() + "Bearer".len();
        assert_ne!(
            find_safe_oversized_split(
                auth_s.as_bytes(),
                after_bearer - 2,
                after_bearer + 1,
                &redactor
            ),
            Some(after_bearer)
        );

        // 4. `&` inside URL authority (`https://user:p&ss@host`) is not a safe split point.
        let url_s = format!("{} https://user:p&ss@example.test/ok", "x ".repeat(100));
        let amp_pos = url_s.find('&').unwrap();
        assert_ne!(
            find_safe_oversized_split(url_s.as_bytes(), amp_pos - 2, amp_pos + 1, &redactor),
            Some(amp_pos)
        );

        // 5. `\\"` in `None` must not desync into `JsonEscaped`, so the following space inside
        //    the real double-quoted string is NOT treated as an unquoted split point.
        let esc_s = format!(
            "{} path=dir\\\\\"secret inside quotes\" after",
            "x ".repeat(100)
        );
        let inside_space = esc_s.find("inside").unwrap() - 1;
        let outside_space = esc_s.find("after").unwrap() - 1;
        assert_ne!(
            find_safe_oversized_split(
                esc_s.as_bytes(),
                inside_space - 2,
                inside_space + 1,
                &redactor
            ),
            Some(inside_space)
        );
        assert_eq!(
            find_safe_oversized_split(
                esc_s.as_bytes(),
                outside_space - 2,
                outside_space + 1,
                &redactor
            ),
            Some(outside_space)
        );

        // 6. Triple-encoded `\\\"` (`run == 3`) closes properly without false discard.
        let triple = format!("{} \\\\\\\"okval\\\\\\\" tail_ok ", "x ".repeat(100));
        let tail_space = triple.find("tail_ok").unwrap() - 1;
        assert_eq!(
            find_safe_oversized_split(triple.as_bytes(), tail_space - 2, tail_space + 1, &redactor),
            Some(tail_space)
        );
    }

    #[test]
    fn s2_h10_log_pending_never_exceeds_max_buf_and_exact_64k_line_preserves_data() {
        let secret = "SYNTHETIC_TEST_SECRET_123";
        let redactor = SecretRedactor::new();
        let mut sink = Vec::new();
        {
            let mut writer = RedactingWriter::new(&mut sink, redactor);
            // Exact 64 KiB line ending with `\n` does NOT trigger oversized discard.
            let prefix = format!("INFO password={secret} ");
            let line = format!(
                "{prefix}{}\n",
                "k".repeat(REDACTING_WRITER_MAX_BUF - prefix.len())
            );
            assert_eq!(line.len(), REDACTING_WRITER_MAX_BUF + 1);
            writer.write_all(line.as_bytes()).unwrap();
            assert!(!writer.discarding_oversized_line);
            assert!(writer.pending.len() <= REDACTING_WRITER_MAX_BUF);

            // Feed large multi-chunk input and confirm `pending` stays strictly <= 64 KiB.
            let big = format!("{} ", "entry=ok ".repeat(15_000));
            for chunk in big.as_bytes().chunks(50_000) {
                writer.write_all(chunk).unwrap();
                assert!(
                    writer.pending.len() <= REDACTING_WRITER_MAX_BUF,
                    "pending exceeded 64 KiB: {}",
                    writer.pending.len()
                );
            }
            writer.finish().unwrap();
        }
        let text = String::from_utf8(sink).unwrap();
        assert!(!text.contains(secret));
        assert!(!text.contains(REDACTED_OVERSIZED_SEGMENT));
        assert!(text.contains("password=[REDACTED]"));
    }

    #[cfg(windows)]
    #[test]
    fn s2_h10_log_refuses_junction_logs_dir_and_reads_regular_file() {
        let tmp = tempfile::tempdir().unwrap();
        let real_dir = tmp.path().join("real_logs");
        std::fs::create_dir_all(&real_dir).unwrap();
        let log_file = real_dir.join("localdev.jsonl.2026-12-29");
        std::fs::write(&log_file, "INFO ok password=SYNTHETIC_TEST_SECRET_123\n").unwrap();

        // Real directory succeeds and redacts.
        let res = read_latest_app_log_tail(&real_dir, 10, &SecretRedactor::new()).unwrap();
        assert_eq!(res.lines.len(), 1);
        assert!(!res.lines[0].contains("SYNTHETIC_TEST_SECRET_123"));

        // Junction logs dir MUST be refused.
        let junc_dir = tmp.path().join("junc_logs");
        let st = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junc_dir.to_string_lossy(),
                &real_dir.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(st.success());
        assert!(matches!(
            read_latest_app_log_tail(&junc_dir, 10, &SecretRedactor::new()),
            Err(CoreError::PathBoundary(_))
        ));
    }

    #[test]
    fn s3_h10_dos_amp_linear_and_split_eq_authorization() {
        let redactor = SecretRedactor::new();
        // S3-H10-DOS-AMP: Adversarial `"a".repeat(16_384) + "&".repeat(45_000)` + 100k input.
        let t0 = std::time::Instant::now();
        let adv = format!("{}{}", "a".repeat(16_384), "&".repeat(45_000));
        let _ = find_safe_oversized_split(
            adv.as_bytes(),
            adv.len() / 4,
            adv.len().saturating_sub(4096),
            &redactor,
        );
        let adv2 = format!("https://u:{}@host/ok", "&".repeat(100_000));
        let _ = find_safe_oversized_split(
            adv2.as_bytes(),
            adv2.len() / 4,
            adv2.len().saturating_sub(4096),
            &redactor,
        );
        assert!(
            t0.elapsed().as_secs_f64() < 2.0,
            "URL authority scanning took {:?}",
            t0.elapsed()
        );

        // S3-H10-SPLIT-EQ: `Authorization=Bearer SECRET`, `authorization=bearer`, `AUTHORIZATION=Basic`, `token=Bearer`.
        for header in [
            "Authorization=Bearer",
            "authorization=bearer",
            "AUTHORIZATION=Basic",
            "token=Bearer",
        ] {
            let s = format!("{} {header} {}", "x ".repeat(100), "y ".repeat(100));
            let after_hdr = s.find(header).unwrap() + header.len();
            assert_ne!(
                find_safe_oversized_split(s.as_bytes(), after_hdr - 2, after_hdr + 1, &redactor),
                Some(after_hdr),
                "split immediately after {header}"
            );
        }

        // Cross-component real RedactingWriter test across multi-write splits.
        let secret = "SYNTHETIC_TEST_SECRET_123";
        let mut sink = Vec::new();
        {
            let mut writer = RedactingWriter::new(&mut sink, redactor);
            let combined = format!(
                "mysql --password=ab;cd{secret} {{\"password\":{{\"b\":\"{secret}\"}}}} {{\"password\":\\u0020\"{secret}\"}} Authorization=Bearer {secret}\n"
            );
            for chunk in combined.as_bytes().chunks(7) {
                writer.write_all(chunk).unwrap();
            }
            writer.finish().unwrap();
        }
        let text = String::from_utf8(sink).unwrap();
        assert!(!text.contains(secret), "writer leaked secret: {text}");
        assert!(!text.contains("[REDACTED]]"), "stray bracket in: {text}");
    }

    #[test]
    fn s3_h10_split_amplify_overflow_and_large_registry() {
        // 1. Overflowed registry immediately fails closed on oversized write without lock storm.
        let r_ov = SecretRedactor::new();
        for i in 0..520 {
            r_ov.register_secret(&format!("OVERFLOW_SECRET_{i:04}"));
        }
        let mut sink = Vec::new();
        {
            let mut writer = RedactingWriter::new(&mut sink, r_ov);
            let line = format!("{} ", "entry=ok ".repeat(10_000));
            writer.write_all(line.as_bytes()).unwrap();
            assert!(writer.discarding_oversized_line);
            writer.write_all(b"TAIL_SECRET\n").unwrap();
            writer.finish().unwrap();
        }
        let text = String::from_utf8(sink).unwrap();
        assert!(text.contains(REDACTED_OVERSIZED_SEGMENT));
        assert!(!text.contains("TAIL_SECRET"));

        // 2. 500 unique secrets + 64 KiB line with many delimiters runs quickly and stays safe.
        let r_big = SecretRedactor::new();
        for i in 0..499 {
            r_big.register_secret(&format!("REG_SEC_{i:04}"));
        }
        let delim_sec = "PART_A PART_B,PART_C&PART_D";
        r_big.register_secret(delim_sec);
        let buf = format!("{}{delim_sec} {}", "k=v ".repeat(15_500), "z ".repeat(2500));
        let t0 = std::time::Instant::now();
        let split = find_safe_oversized_split(
            buf.as_bytes(),
            buf.len() / 4,
            buf.len().saturating_sub(4096),
            &r_big,
        );
        assert!(
            t0.elapsed().as_secs_f64() < 2.0,
            "large registry split took {:?}",
            t0.elapsed()
        );
        if let Some(idx) = split {
            let left = &buf[..=idx];
            assert!(!left.contains("PART_A") || left.contains(delim_sec));
        }
    }

    #[cfg(windows)]
    #[test]
    fn s3_h10_init_reparse_refuses_junction_file_and_invalid_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let real_dir = tmp.path().join("real_init_logs");
        std::fs::create_dir_all(&real_dir).unwrap();
        let junc_dir = tmp.path().join("junc_init_logs");
        let st = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junc_dir.to_string_lossy(),
                &real_dir.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(st.success());

        assert!(matches!(
            ensure_logs_dir_safe(&junc_dir),
            Err(CoreError::PathBoundary(_))
        ));
        assert!(matches!(
            ensure_logs_dir_safe(&junc_dir.join("nested")),
            Err(CoreError::PathBoundary(_))
        ));

        let file_path = tmp.path().join("not_a_dir");
        std::fs::write(&file_path, b"x").unwrap();
        assert!(matches!(
            ensure_logs_dir_safe(&file_path),
            Err(CoreError::Validation(_))
        ));
        assert!(matches!(
            ensure_logs_dir_safe(Path::new("")),
            Err(CoreError::Validation(_))
        ));

        let nested = tmp.path().join("safe_nested").join("logs");
        ensure_logs_dir_safe(&nested).unwrap();
        assert!(nested.is_dir());
    }

    #[test]
    fn m036_new1_whitespace_flood_linear_and_new3_cli_unquoted_delimiters() {
        let redactor = SecretRedactor::new();

        // NEW-1: Contiguous space/tab floods MUST complete strictly linearly (zero trim_ascii_end O(n²)).
        let t0 = std::time::Instant::now();
        for case in [
            format!("a{}", " ".repeat(64_000)),
            format!("password={}", " ".repeat(64_000)),
            format!("a{}", " \t".repeat(32_000)),
        ] {
            let _ = find_safe_oversized_split(
                case.as_bytes(),
                case.len() / 4,
                case.len().saturating_sub(4096),
                &redactor,
            );
        }
        assert!(
            t0.elapsed().as_secs_f64() < 1.0,
            "NEW-1 whitespace flood took {:?}",
            t0.elapsed()
        );
        // `password=` followed by 64 KiB of spaces MUST return None (fail closed).
        let pw_spaces = format!("password={}", " ".repeat(64_000));
        assert_eq!(
            find_safe_oversized_split(
                pw_spaces.as_bytes(),
                pw_spaces.len() / 4,
                pw_spaces.len().saturating_sub(4096),
                &redactor
            ),
            None
        );

        // NEW-3: Unquoted CLI passwords containing `;`, `,`, `&` MUST NOT split on >64 KiB lines.
        let secret = "SYNTHETIC_TEST_SECRET_123";
        for cli in [
            format!("mysql --password=ab;cd{secret}"),
            format!("mysql --password=ab,cd{secret}"),
            format!("mysql --password=ab&cd{secret}"),
            format!("mysql --password ab;cd{secret}"),
            format!("mysql -pab;cd{secret}"),
            format!("mysql -p ab;cd{secret}"),
        ] {
            // Direct boundary check: `;`, `,`, or `&` inside CLI value MUST NOT be chosen.
            let direct = format!("{} {cli} tail", "ok ".repeat(100));
            let delim_pos = direct
                .find([';', ',', '&'])
                .expect("cli fixture must contain delimiter");
            assert_ne!(
                find_safe_oversized_split(
                    direct.as_bytes(),
                    delim_pos - 1,
                    delim_pos + 1,
                    &redactor
                ),
                Some(delim_pos),
                "NEW-3 chose delimiter inside unquoted CLI password: {cli}"
            );

            // End-to-end streaming check through real RedactingWriter (>64 KiB line).
            let pad = "ok ".repeat(20_500); // ~61,500 bytes
            let line = format!("{pad}{cli} tail {}\n", "z".repeat(6_000));
            assert!(line.len() > REDACTING_WRITER_MAX_BUF);
            let mut sink = Vec::new();
            {
                let mut writer = RedactingWriter::new(&mut sink, redactor.clone());
                for chunk in line.as_bytes().chunks(4096) {
                    writer.write_all(chunk).unwrap();
                }
                writer.finish().unwrap();
            }
            let out = String::from_utf8(sink).unwrap();
            assert!(
                !out.contains(secret) && !out.contains("cdSYNTHETIC"),
                "NEW-3 leaked CLI suffix for {cli:?}: tail={:?}",
                &out[out.len().saturating_sub(120)..]
            );
            assert!(out.contains("tail"));
        }
        // Uppercase `-P` port flag must NOT trigger unquoted password mode.
        let port_line = format!("{} mysql -P 3306;ok next", "x ".repeat(100));
        let semi = port_line.find(';').unwrap();
        assert_eq!(
            find_safe_oversized_split(port_line.as_bytes(), semi - 2, semi + 1, &redactor),
            Some(semi)
        );
    }
}
