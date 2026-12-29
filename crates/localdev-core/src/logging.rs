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
struct RedactingWriter<W: Write> {
    inner: W,
    redactor: SecretRedactor,
    pending: Vec<u8>,
}

impl<W: Write> RedactingWriter<W> {
    fn new(inner: W, redactor: SecretRedactor) -> Self {
        Self {
            inner,
            redactor,
            pending: Vec::new(),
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

    fn drain_complete_lines(&mut self) -> io::Result<()> {
        while let Some(pos) = self.pending.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=pos).collect();
            self.emit_redacted(&line)?;
        }
        Ok(())
    }

    fn drain_oversized_if_needed(&mut self) -> io::Result<()> {
        while self.pending.len() > REDACTING_WRITER_MAX_BUF {
            let overlap = REDACTING_WRITER_MIN_OVERLAP
                .max(self.redactor.max_registered_secret_len())
                .min(REDACTING_WRITER_MAX_BUF / 2);
            let search_end = self.pending.len().saturating_sub(overlap);
            let search_start = self.pending.len() / 4;
            let split_idx = self.pending[search_start..search_end]
                .iter()
                .rposition(|&b| {
                    matches!(
                        b,
                        b' ' | b'\t' | b',' | b';' | b'}' | b']' | b'&'
                    )
                })
                .map(|rel| search_start + rel);

            if let Some(idx) = split_idx {
                let prefix: Vec<u8> = self.pending.drain(..=idx).collect();
                self.emit_redacted(&prefix)?;
            } else {
                // Single massive unbroken token (>64 KiB): fail closed rather than emit a partial secret prefix.
                self.pending.clear();
                self.inner
                    .write_all(REDACTED_OVERSIZED_SEGMENT.as_bytes())?;
            }
        }
        Ok(())
    }

    fn drain_final(&mut self) -> io::Result<()> {
        if !self.pending.is_empty() {
            let tail = std::mem::take(&mut self.pending);
            self.emit_redacted(&tail)?;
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
        self.pending.extend_from_slice(buf);
        self.drain_complete_lines()?;
        self.drain_oversized_if_needed()?;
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

/// Initializes structured daily rolling JSONL logging inside `logs_dir`.
/// Secrets matching `redactor` patterns or registered values are scrubbed before writing.
pub fn init_logging(logs_dir: &Path, redactor: SecretRedactor) -> Result<LoggingGuard, CoreError> {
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
}
