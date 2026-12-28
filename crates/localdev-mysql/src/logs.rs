use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use localdev_core::{SecretRedactor, StoragePaths};

use crate::config::{managed_error_log_path, managed_instance_logs_dir};
use crate::error::MysqlError;
use crate::instance::validate_instance_id;
use crate::model::MysqlLogResult;

const MAX_READ_BYTES: u64 = 256 * 1024;
const MAX_LINE_BYTES: usize = 4096;

/// Bounded, path-guarded, lossy-UTF-8, secret-redacted MySQL error log tail reader.
pub fn read_mysql_error_log_tail(
    paths: &StoragePaths,
    instance_id: &str,
    max_lines: usize,
    redactor: &SecretRedactor,
) -> Result<MysqlLogResult, MysqlError> {
    validate_instance_id(instance_id)?;
    let logs_dir = managed_instance_logs_dir(paths, instance_id);
    let target = managed_error_log_path(paths, instance_id);
    if logs_dir.is_dir() {
        StoragePaths::ensure_within(&logs_dir, &target)?;
    }

    let capped = max_lines.clamp(1, 2000);
    if !target.is_file() {
        return Ok(MysqlLogResult {
            file_path: target.display().to_string(),
            lines: Vec::new(),
            truncated: false,
        });
    }

    let mut file = File::open(&target).map_err(|source| MysqlError::Io {
        path: target.display().to_string(),
        source,
    })?;
    let file_len = file
        .metadata()
        .map_err(|source| MysqlError::Io {
            path: target.display().to_string(),
            source,
        })?
        .len();

    let truncated_bytes = file_len > MAX_READ_BYTES;
    if truncated_bytes {
        file.seek(SeekFrom::End(-(MAX_READ_BYTES as i64)))
            .map_err(|source| MysqlError::Io {
                path: target.display().to_string(),
                source,
            })?;
    }

    let mut buf = Vec::new();
    file.read_to_end(&mut buf)
        .map_err(|source| MysqlError::Io {
            path: target.display().to_string(),
            source,
        })?;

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

    if truncated_bytes && !lines.is_empty() {
        lines.remove(0);
    }
    let truncated_lines = lines.len() > capped;
    if truncated_lines {
        let drop_count = lines.len() - capped;
        lines.drain(0..drop_count);
    }

    Ok(MysqlLogResult {
        file_path: target.display().to_string(),
        lines,
        truncated: truncated_bytes || truncated_lines,
    })
}
