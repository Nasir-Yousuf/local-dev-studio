use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

use localdev_core::{SecretRedactor, StoragePaths};

use crate::error::ApacheError;
use crate::model::ApacheLogResult;

const MAX_READ_BYTES: u64 = 256 * 1024; // 256 KiB tail cap
const MAX_LINE_BYTES: usize = 4096;

/// Strictly allow-listed Apache log reader (`"error"` or `"access"` only).
/// Bounded file read, invalid-UTF-8 safe, path-boundary guarded, and secret-redacted.
pub fn read_apache_log_tail(
    paths: &StoragePaths,
    log_kind: &str,
    max_lines: usize,
    redactor: &SecretRedactor,
) -> Result<ApacheLogResult, ApacheError> {
    let filename = match log_kind {
        "error" => "error.log",
        "access" => "access.log",
        other => {
            return Err(ApacheError::Validation(format!(
                "Unsupported Apache log kind '{other}'. Expected 'error' or 'access'."
            )));
        }
    };

    let logs_dir = paths.apache_logs_dir();
    let target: PathBuf = StoragePaths::ensure_within(&logs_dir, &logs_dir.join(filename))?;
    let capped = max_lines.clamp(1, 2000);

    if !target.is_file() {
        return Ok(ApacheLogResult {
            log_kind: log_kind.to_string(),
            file_path: target.display().to_string(),
            lines: Vec::new(),
            truncated: false,
        });
    }

    let mut file = File::open(&target).map_err(|source| ApacheError::Io {
        path: target.display().to_string(),
        source,
    })?;
    let file_len = file
        .metadata()
        .map_err(|source| ApacheError::Io {
            path: target.display().to_string(),
            source,
        })?
        .len();

    let truncated_bytes = file_len > MAX_READ_BYTES;
    if truncated_bytes {
        file.seek(SeekFrom::End(-(MAX_READ_BYTES as i64)))
            .map_err(|source| ApacheError::Io {
                path: target.display().to_string(),
                source,
            })?;
    }

    let mut buf = Vec::new();
    file.read_to_end(&mut buf)
        .map_err(|source| ApacheError::Io {
            path: target.display().to_string(),
            source,
        })?;

    // Lossy decode guarantees invalid byte sequences never panic or fail the reader.
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<String> = text
        .lines()
        .map(|l| {
            let mut scrubbed = redactor.redact(l);
            if scrubbed.len() > MAX_LINE_BYTES {
                let mut end = MAX_LINE_BYTES;
                while !scrubbed.is_char_boundary(end) && end > 0 {
                    end -= 1;
                }
                scrubbed.truncate(end);
                scrubbed.push_str("…[truncated]");
            }
            scrubbed
        })
        .collect();

    // If we seeked mid-line, drop the partial leading fragment.
    if truncated_bytes && !lines.is_empty() {
        lines.remove(0);
    }

    let truncated_lines = lines.len() > capped;
    if truncated_lines {
        let drop_count = lines.len() - capped;
        lines.drain(0..drop_count);
    }

    Ok(ApacheLogResult {
        log_kind: log_kind.to_string(),
        file_path: target.display().to_string(),
        lines,
        truncated: truncated_bytes || truncated_lines,
    })
}
