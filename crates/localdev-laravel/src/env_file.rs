use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use localdev_core::StoragePaths;
use localdev_core::paths::is_reparse_point;
use sha2::{Digest, Sha256};

use crate::error::LaravelError;
use crate::model::{
    EnvApplyResult, EnvDiffKind, EnvDiffLine, EnvDiffPreview, EnvEdit, EnvEntryView, EnvView,
};

const MAX_ENV_BACKUPS: usize = 20;
const MASKED_VALUE: &str = "[MASKED]";

pub fn compute_bytes_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Identifies `.env` keys whose values must be masked in UI, previews, and diagnostics.
pub fn is_secret_env_key(key: &str) -> bool {
    let upper = key.trim().to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "APP_KEY" | "DATABASE_URL" | "REDIS_URL" | "MAIL_URL" | "AWS_SECRET_ACCESS_KEY"
    ) {
        return true;
    }
    upper.ends_with("_PASSWORD")
        || upper.ends_with("_PASSWD")
        || upper.ends_with("_SECRET")
        || upper.ends_with("_TOKEN")
        || upper.ends_with("_API_KEY")
        || upper.ends_with("_PRIVATE_KEY")
        || upper == "PASSWORD"
        || upper == "SECRET"
}

pub fn validate_env_key(key: &str) -> Result<String, LaravelError> {
    let trimmed = key.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || !trimmed
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(LaravelError::Validation(format!(
            "Invalid .env key '{key}'. Use ASCII letters, digits, and '_' (not starting with a digit)."
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_env_value(value: &str) -> Result<(), LaravelError> {
    if value.contains('\0') || value.contains('\r') || value.contains('\n') {
        return Err(LaravelError::Validation(
            ".env values cannot contain newline or null characters.".into(),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone)]
enum EnvLine {
    Raw(String),
    Entry {
        key: String,
        leading_ws: String,
        raw_value: String,
        unquoted_value: String,
        quoted: Option<char>,
        trailing_comment: String,
    },
}

/// Line-preserving `.env` document model (preserves comments, blank lines, quotes, ordering,
/// line endings, and trailing newline byte-for-byte on untouched lines).
#[derive(Debug, Clone)]
pub struct EnvDocument {
    lines: Vec<EnvLine>,
    eol: &'static str,
    ends_with_newline: bool,
}

fn split_value_and_comment(raw: &str) -> (String, String, Option<char>) {
    let trimmed = raw.trim_start();
    if let Some(after_q) = trimmed.strip_prefix('"') {
        let mut escaped = false;
        for (idx, ch) in after_q.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            if ch == '\\' {
                escaped = true;
                continue;
            }
            if ch == '"' {
                let inner = &after_q[..idx];
                let rest = &after_q[idx + 1..];
                return (inner.to_string(), rest.to_string(), Some('"'));
            }
        }
        return (after_q.to_string(), String::new(), Some('"'));
    }
    if let Some(after_q) = trimmed.strip_prefix('\'') {
        if let Some(end) = after_q.find('\'') {
            return (
                after_q[..end].to_string(),
                after_q[end + 1..].to_string(),
                Some('\''),
            );
        }
        return (after_q.to_string(), String::new(), Some('\''));
    }
    // Unquoted: inline comment starts at whitespace followed by `#`.
    let bytes = trimmed.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'#' && i > 0 && bytes[i - 1].is_ascii_whitespace() {
            let val_end = trimmed[..i].trim_end().len();
            return (
                trimmed[..val_end].to_string(),
                trimmed[val_end..].to_string(),
                None,
            );
        }
    }
    (trimmed.trim_end().to_string(), String::new(), None)
}

fn format_env_value(value: &str, prefer_quote: Option<char>) -> String {
    if let Some(q) = prefer_quote {
        if q == '"' {
            let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
            return format!("\"{escaped}\"");
        }
        if q == '\'' && !value.contains('\'') {
            return format!("'{value}'");
        }
    }
    let needs_quotes = value.contains(' ')
        || value.contains('#')
        || value.contains('\t')
        || value.contains('"')
        || value.contains('\'');
    if needs_quotes {
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        value.to_string()
    }
}

impl EnvDocument {
    pub fn parse(content: &str) -> Self {
        let eol = if content.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let ends_with_newline = content.ends_with('\n');
        let mut raw_lines: Vec<&str> = content.split('\n').collect();
        if ends_with_newline && raw_lines.last() == Some(&"") {
            raw_lines.pop();
        }

        let lines = raw_lines
            .into_iter()
            .map(|r| {
                let line = r.strip_suffix('\r').unwrap_or(r);
                let trimmed = line.trim_start();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    return EnvLine::Raw(line.to_string());
                }
                let leading_len = line.len() - trimmed.len();
                let leading_ws = line[..leading_len].to_string();
                if let Some((k, v)) = trimmed.split_once('=') {
                    let clean_key = k.trim();
                    if validate_env_key(clean_key).is_ok() {
                        let (unquoted, comment, quoted) = split_value_and_comment(v);
                        return EnvLine::Entry {
                            key: clean_key.to_string(),
                            leading_ws,
                            raw_value: v.to_string(),
                            unquoted_value: unquoted,
                            quoted,
                            trailing_comment: comment,
                        };
                    }
                }
                EnvLine::Raw(line.to_string())
            })
            .collect();

        Self {
            lines,
            eol,
            ends_with_newline,
        }
    }

    pub fn get_value(&self, key: &str) -> Option<String> {
        let mut found = None;
        for line in &self.lines {
            if let EnvLine::Entry {
                key: k,
                unquoted_value,
                ..
            } = line
                && k == key
            {
                found = Some(unquoted_value.clone());
            }
        }
        found
    }

    pub fn eol(&self) -> &'static str {
        self.eol
    }

    pub fn render(&self) -> String {
        let rendered_lines: Vec<String> = self
            .lines
            .iter()
            .map(|line| match line {
                EnvLine::Raw(raw) => raw.clone(),
                EnvLine::Entry {
                    key,
                    leading_ws,
                    raw_value,
                    trailing_comment,
                    ..
                } => format!("{leading_ws}{key}={raw_value}{trailing_comment}"),
            })
            .collect();
        let mut out = rendered_lines.join(self.eol);
        if self.ends_with_newline && !self.lines.is_empty() {
            out.push_str(self.eol);
        }
        out
    }

    /// Applies validated edits while preserving comments, blank lines, quotes, and untouched entries.
    /// Returns the list of redacted diff lines.
    pub fn apply_edits(&mut self, edits: &[EnvEdit]) -> Result<Vec<EnvDiffLine>, LaravelError> {
        let mut diff = Vec::new();
        for edit in edits {
            let key = validate_env_key(&edit.key)?;
            let is_secret = is_secret_env_key(&key);
            if edit.remove {
                let before_val = self.get_value(&key);
                if before_val.is_some() {
                    self.lines
                        .retain(|l| !matches!(l, EnvLine::Entry { key: k, .. } if k == &key));
                    diff.push(EnvDiffLine {
                        kind: EnvDiffKind::Remove,
                        key,
                        before: before_val.map(|v| if is_secret { MASKED_VALUE.into() } else { v }),
                        after: None,
                        is_secret,
                    });
                }
                continue;
            }

            validate_env_value(&edit.value)?;
            let mut updated_any = false;
            let mut prev_val = None;
            for line in &mut self.lines {
                if let EnvLine::Entry {
                    key: k,
                    raw_value,
                    unquoted_value,
                    quoted,
                    ..
                } = line
                    && k == &key
                {
                    prev_val = Some(unquoted_value.clone());
                    let formatted = format_env_value(&edit.value, *quoted);
                    *raw_value = formatted;
                    *unquoted_value = edit.value.clone();
                    updated_any = true;
                }
            }

            if updated_any {
                if prev_val.as_deref() != Some(edit.value.as_str()) {
                    diff.push(EnvDiffLine {
                        kind: EnvDiffKind::Modify,
                        key,
                        before: prev_val.map(|v| if is_secret { MASKED_VALUE.into() } else { v }),
                        after: Some(if is_secret {
                            MASKED_VALUE.into()
                        } else {
                            edit.value.clone()
                        }),
                        is_secret,
                    });
                }
            } else {
                let formatted = format_env_value(&edit.value, None);
                self.lines.push(EnvLine::Entry {
                    key: key.clone(),
                    leading_ws: String::new(),
                    raw_value: formatted,
                    unquoted_value: edit.value.clone(),
                    quoted: None,
                    trailing_comment: String::new(),
                });
                diff.push(EnvDiffLine {
                    kind: EnvDiffKind::Add,
                    key,
                    before: None,
                    after: Some(if is_secret {
                        MASKED_VALUE.into()
                    } else {
                        edit.value.clone()
                    }),
                    is_secret,
                });
            }
        }
        Ok(diff)
    }

    pub fn to_view(&self, file_path: &Path, sha256: String, reveal_keys: &[String]) -> EnvView {
        let entries = self
            .lines
            .iter()
            .enumerate()
            .filter_map(|(idx, line)| match line {
                EnvLine::Entry {
                    key,
                    unquoted_value,
                    quoted,
                    ..
                } => {
                    let is_secret = is_secret_env_key(key);
                    let revealed = reveal_keys.iter().any(|r| r == key);
                    let masked = is_secret && !revealed && !unquoted_value.is_empty();
                    Some(EnvEntryView {
                        key: key.clone(),
                        value: if masked {
                            MASKED_VALUE.to_string()
                        } else {
                            unquoted_value.clone()
                        },
                        is_secret,
                        masked,
                        line_number: idx + 1,
                        quoted: *quoted,
                    })
                }
                EnvLine::Raw(_) => None,
            })
            .collect();

        EnvView {
            file_path: file_path.display().to_string(),
            sha256,
            entries,
            line_ending: if self.eol == "\r\n" {
                "CRLF".into()
            } else {
                "LF".into()
            },
        }
    }
}

fn read_env_bytes_safe(env_path: &Path) -> Result<Vec<u8>, LaravelError> {
    if !env_path.exists() {
        return Err(LaravelError::NotFound(format!(
            ".env file not found: {}",
            env_path.display()
        )));
    }
    if is_reparse_point(env_path).map_err(|e| LaravelError::UnsafePath(e.to_string()))? {
        return Err(LaravelError::UnsafePath(format!(
            "Refused to access symlink or reparse-point .env file: {}",
            env_path.display()
        )));
    }
    fs::read(env_path).map_err(|source| LaravelError::Io {
        path: env_path.display().to_string(),
        source,
    })
}

/// Reads a project's `.env` file read-only with secret values masked by default.
pub fn read_env_view(project_root: &Path, reveal_keys: &[String]) -> Result<EnvView, LaravelError> {
    let env_path = project_root.join(".env");
    let raw = read_env_bytes_safe(&env_path)?;
    let sha = compute_bytes_sha256(&raw);
    let doc = EnvDocument::parse(&String::from_utf8_lossy(&raw));
    Ok(doc.to_view(&env_path, sha, reveal_keys))
}

/// Computes a redacted before/after preview without touching `.env`.
pub fn preview_env_updates(
    project_root: &Path,
    edits: &[EnvEdit],
) -> Result<EnvDiffPreview, LaravelError> {
    let env_path = project_root.join(".env");
    let raw = read_env_bytes_safe(&env_path)?;
    let sha = compute_bytes_sha256(&raw);
    let mut doc = EnvDocument::parse(&String::from_utf8_lossy(&raw));
    let changes = doc.apply_edits(edits)?;
    Ok(EnvDiffPreview {
        file_path: env_path.display().to_string(),
        current_sha256: sha,
        has_changes: !changes.is_empty(),
        changes,
    })
}

fn backup_env_file(
    paths: &StoragePaths,
    project_id: &str,
    env_path: &Path,
) -> Result<PathBuf, LaravelError> {
    let clean_id = crate::create::validate_project_id(project_id)?;
    let backup_dir = paths.backups_config_dir().join("env");
    fs::create_dir_all(&backup_dir).map_err(|source| LaravelError::Io {
        path: backup_dir.display().to_string(),
        source,
    })?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S-%3f");
    let dest = backup_dir.join(format!("{clean_id}.env.{stamp}.bak"));
    StoragePaths::ensure_within(&backup_dir, &dest)
        .map_err(|e| LaravelError::UnsafePath(e.to_string()))?;
    fs::copy(env_path, &dest).map_err(|source| LaravelError::Io {
        path: dest.display().to_string(),
        source,
    })?;

    let prefix = format!("{clean_id}.env.");
    if let Ok(entries) = fs::read_dir(&backup_dir) {
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".bak"))
            })
            .collect();
        files.sort();
        if files.len() > MAX_ENV_BACKUPS {
            let remove_count = files.len() - MAX_ENV_BACKUPS;
            for old in files.into_iter().take(remove_count) {
                let _ = fs::remove_file(old);
            }
        }
    }
    Ok(dest)
}

fn write_atomic_with_rollback(
    target: &Path,
    new_bytes: &[u8],
    backup_path: &Path,
) -> Result<(), LaravelError> {
    let tmp = target.with_file_name(".env.localdev.tmp");
    {
        let mut f = File::create(&tmp).map_err(|source| LaravelError::Io {
            path: tmp.display().to_string(),
            source,
        })?;
        f.write_all(new_bytes).map_err(|source| LaravelError::Io {
            path: tmp.display().to_string(),
            source,
        })?;
        f.sync_all().map_err(|source| LaravelError::Io {
            path: tmp.display().to_string(),
            source,
        })?;
    }
    if let Err(source) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        // Best-effort rollback from verified backup if rename disturbed target.
        let _ = fs::copy(backup_path, target);
        return Err(LaravelError::Io {
            path: target.display().to_string(),
            source,
        });
    }
    Ok(())
}

/// Applies explicitly confirmed `.env` updates safely:
/// 1. Requires `confirmed == true`
/// 2. Refuses symlinks / reparse points
/// 3. Verifies live SHA-256 matches `expected_sha256` (TOCTOU guard)
/// 4. Creates a timestamped backup under `<DataRoot>\backups\config\env\`
/// 5. Writes atomically (same-dir `.tmp` + `sync_all` + rename) with backup rollback on failure
pub fn apply_env_updates(
    paths: &StoragePaths,
    project_id: &str,
    project_root: &Path,
    expected_sha256: &str,
    edits: &[EnvEdit],
    confirmed: bool,
) -> Result<EnvApplyResult, LaravelError> {
    if !confirmed {
        return Err(LaravelError::Validation(
            "Explicit user confirmation is required before modifying .env.".into(),
        ));
    }
    let env_path = project_root.join(".env");
    let raw = read_env_bytes_safe(&env_path)?;
    let live_sha = compute_bytes_sha256(&raw);
    if live_sha != expected_sha256.trim().to_ascii_lowercase() {
        return Err(LaravelError::Conflict(
            ".env changed on disk since preview was generated. Refresh and review again.".into(),
        ));
    }

    let mut doc = EnvDocument::parse(&String::from_utf8_lossy(&raw));
    let changes = doc.apply_edits(edits)?;
    if changes.is_empty() {
        return Ok(EnvApplyResult {
            file_path: env_path.display().to_string(),
            backup_path: None,
            new_sha256: live_sha,
            applied_changes: 0,
        });
    }

    let backup = backup_env_file(paths, project_id, &env_path)?;
    let new_content = doc.render();
    let new_bytes = new_content.as_bytes();
    write_atomic_with_rollback(&env_path, new_bytes, &backup)?;

    Ok(EnvApplyResult {
        file_path: env_path.display().to_string(),
        backup_path: Some(backup.display().to_string()),
        new_sha256: compute_bytes_sha256(new_bytes),
        applied_changes: changes.len(),
    })
}
