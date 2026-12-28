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

/// Wraps a `Write` sink so every serialized log chunk is passed through `SecretRedactor`.
struct RedactingWriter<W: Write> {
    inner: W,
    redactor: SecretRedactor,
}

impl<W: Write> Write for RedactingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        let scrubbed = self.redactor.redact(&text);
        self.inner.write_all(scrubbed.as_bytes())?;
        // Report original input length consumed per `std::io::Write` contract.
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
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
        RedactingWriter {
            inner: self.inner.clone(),
            redactor: self.redactor.clone(),
        }
    }
}

/// Initializes structured daily rolling JSONL logging inside `logs_dir`.
/// Secrets matching `redactor` patterns or registered values are scrubbed before writing.
pub fn init_logging(
    logs_dir: &Path,
    redactor: SecretRedactor,
) -> Result<LoggingGuard, CoreError> {
    std::fs::create_dir_all(logs_dir).map_err(|source| CoreError::Io {
        path: logs_dir.display().to_string(),
        source,
    })?;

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

fn find_latest_log_file(logs_dir: &Path) -> Result<Option<PathBuf>, CoreError> {
    if !logs_dir.exists() {
        return Ok(None);
    }
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    let entries = std::fs::read_dir(logs_dir).map_err(|source| CoreError::Io {
        path: logs_dir.display().to_string(),
        source,
    })?;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if !name.starts_with(APP_LOG_PREFIX) {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        match &best {
            Some((best_time, _)) if modified <= *best_time => {}
            _ => best = Some((modified, path)),
        }
    }

    Ok(best.map(|(_, p)| p))
}

fn read_file_tail(
    path: &Path,
    max_lines: usize,
    redactor: &SecretRedactor,
) -> Result<LogTailResult, CoreError> {
    let mut file = std::fs::File::open(path).map_err(|source| CoreError::Io {
        path: path.display().to_string(),
        source,
    })?;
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
    file.read_to_end(&mut raw).map_err(|source| CoreError::Io {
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
            let mut writer = RedactingWriter {
                inner: &mut sink,
                redactor,
            };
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
}
