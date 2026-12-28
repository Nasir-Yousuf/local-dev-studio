use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Utc};
use localdev_core::SecretRedactor;
use localdev_core::paths::{ensure_no_reparse_point_below, is_reparse_point, is_within_normalized};

use crate::error::LaravelError;
use crate::model::{LaravelLogFile, LaravelLogTailResult};

const MAX_TAIL_READ_BYTES: u64 = 1024 * 1024; // 1 MiB bounded read window
const MAX_LINES_LIMIT: usize = 1000;
const MAX_LINE_CHARS: usize = 2048;

fn validated_logs_dir(project_root: &Path) -> Result<PathBuf, LaravelError> {
    if is_reparse_point(project_root).map_err(|e| LaravelError::UnsafePath(e.to_string()))? {
        return Err(LaravelError::UnsafePath(
            "Refused to access logs through a symlink or reparse-point project root.".into(),
        ));
    }
    let logs_dir = project_root.join("storage").join("logs");
    if !logs_dir.exists() {
        return Ok(logs_dir);
    }
    ensure_no_reparse_point_below(project_root, &logs_dir)
        .map_err(|e| LaravelError::UnsafePath(e.to_string()))?;
    let canon_root = project_root
        .canonicalize()
        .map_err(|source| LaravelError::Io {
            path: project_root.display().to_string(),
            source,
        })?;
    let canon_logs = logs_dir.canonicalize().map_err(|source| LaravelError::Io {
        path: logs_dir.display().to_string(),
        source,
    })?;
    if !is_within_normalized(&canon_logs, &canon_root) {
        return Err(LaravelError::UnsafePath(
            "storage/logs escapes project root boundary.".into(),
        ));
    }
    Ok(canon_logs)
}

fn validate_log_filename(filename: &str) -> Result<String, LaravelError> {
    let trimmed = filename.trim();
    if trimmed.is_empty()
        || trimmed.contains('\0')
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains(':')
        || !trimmed.to_ascii_lowercase().ends_with(".log")
    {
        return Err(LaravelError::UnsafePath(format!(
            "Invalid Laravel log filename '{filename}'."
        )));
    }
    let p = Path::new(trimmed);
    if p.components().count() != 1 || !matches!(p.components().next(), Some(Component::Normal(_))) {
        return Err(LaravelError::UnsafePath(format!(
            "Log filename escapes storage/logs/: '{filename}'."
        )));
    }
    Ok(trimmed.to_string())
}

/// Lists available `*.log` files strictly inside `<project_root>/storage/logs/`.
pub fn list_laravel_logs(project_root: &Path) -> Result<Vec<LaravelLogFile>, LaravelError> {
    let logs_dir = validated_logs_dir(project_root)?;
    if !logs_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(&logs_dir).map_err(|source| LaravelError::Io {
        path: logs_dir.display().to_string(),
        source,
    })? {
        let Ok(entry) = entry else {
            continue;
        };
        let path = entry.path();
        if is_reparse_point(&path).unwrap_or(true) {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.to_ascii_lowercase().ends_with(".log") {
            continue;
        }
        if let Ok(meta) = fs::symlink_metadata(&path)
            && meta.is_file()
        {
            let modified_at = meta
                .modified()
                .ok()
                .map(|t| DateTime::<Utc>::from(t).to_rfc3339());
            out.push(LaravelLogFile {
                name: name.to_string(),
                size_bytes: meta.len(),
                modified_at,
            });
        }
    }
    out.sort_by(|a, b| b.modified_at.cmp(&a.modified_at).then(a.name.cmp(&b.name)));
    Ok(out)
}

/// Reads a bounded, paginated tail of a Laravel log file strictly inside `storage/logs/`,
/// safely handling invalid UTF-8, huge files, and redacting credentials/tokens via `SecretRedactor`.
pub fn read_laravel_log_tail(
    project_root: &Path,
    filename: &str,
    max_lines: usize,
    offset_from_end: usize,
    redactor: &SecretRedactor,
) -> Result<LaravelLogTailResult, LaravelError> {
    let logs_dir = validated_logs_dir(project_root)?;
    let clean_name = validate_log_filename(filename)?;
    let log_path = logs_dir.join(&clean_name);

    if !log_path.exists() {
        return Err(LaravelError::NotFound(format!(
            "Laravel log file not found: {clean_name}"
        )));
    }
    if is_reparse_point(&log_path).map_err(|e| LaravelError::UnsafePath(e.to_string()))? {
        return Err(LaravelError::UnsafePath(format!(
            "Refused to read symlink or reparse-point log file: {clean_name}"
        )));
    }
    let canon_file = log_path.canonicalize().map_err(|source| LaravelError::Io {
        path: log_path.display().to_string(),
        source,
    })?;
    if !is_within_normalized(&canon_file, &logs_dir) {
        return Err(LaravelError::UnsafePath(format!(
            "Log path escapes storage/logs/: {clean_name}"
        )));
    }

    let meta = fs::symlink_metadata(&canon_file).map_err(|source| LaravelError::Io {
        path: canon_file.display().to_string(),
        source,
    })?;
    let file_size = meta.len();
    let truncated = file_size > MAX_TAIL_READ_BYTES;

    let mut f = File::open(&canon_file).map_err(|source| LaravelError::Io {
        path: canon_file.display().to_string(),
        source,
    })?;
    if truncated {
        f.seek(SeekFrom::End(-(MAX_TAIL_READ_BYTES as i64)))
            .map_err(|source| LaravelError::Io {
                path: canon_file.display().to_string(),
                source,
            })?;
    }

    let mut buf = Vec::with_capacity(file_size.min(MAX_TAIL_READ_BYTES) as usize);
    f.take(MAX_TAIL_READ_BYTES)
        .read_to_end(&mut buf)
        .map_err(|source| LaravelError::Io {
            path: canon_file.display().to_string(),
            source,
        })?;

    let text = String::from_utf8_lossy(&buf);
    let mut all_lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    if truncated && !all_lines.is_empty() {
        // Drop likely-partial first line when seeking into the middle of a large log.
        all_lines.remove(0);
    }
    if all_lines.last() == Some(&"") {
        all_lines.pop();
    }

    let total = all_lines.len();
    let limit = max_lines.clamp(1, MAX_LINES_LIMIT);
    let end = total.saturating_sub(offset_from_end);
    let start = end.saturating_sub(limit);
    let has_more = start > 0 || truncated;

    let lines = all_lines[start..end]
        .iter()
        .map(|raw| {
            let mut scrubbed = redactor.redact(raw);
            if scrubbed.len() > MAX_LINE_CHARS {
                let mut cut = MAX_LINE_CHARS;
                while !scrubbed.is_char_boundary(cut) && cut > 0 {
                    cut -= 1;
                }
                scrubbed.truncate(cut);
                scrubbed.push_str("…[truncated]");
            }
            scrubbed
        })
        .collect();

    Ok(LaravelLogTailResult {
        filename: clean_name,
        file_size_bytes: file_size,
        total_lines_scanned: total,
        offset_from_end,
        lines,
        has_more,
        truncated,
    })
}
