use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use localdev_core::StoragePaths;
use tokio_util::sync::CancellationToken;
use zip::ZipArchive;

use crate::error::RuntimeError;

const COPY_CHUNK_BYTES: usize = 64 * 1024;
const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

#[derive(Debug, Clone)]
pub struct ExtractionLimits {
    pub max_files: usize,
    pub max_total_bytes: u64,
    pub max_single_file_bytes: u64,
    pub max_compression_ratio: u64,
    /// Optional explicit deny list of lowercase extensions (without leading dot).
    pub denied_extensions: HashSet<String>,
}

impl Default for ExtractionLimits {
    fn default() -> Self {
        Self {
            max_files: 15_000,
            max_total_bytes: 2 * 1024 * 1024 * 1024,  // 2 GiB
            max_single_file_bytes: 512 * 1024 * 1024, // 512 MiB
            max_compression_ratio: 100,
            denied_extensions: HashSet::new(),
        }
    }
}

impl ExtractionLimits {
    /// Extraction limits tailored for official Oracle MySQL 8.4 LTS Win64 ZIPs, whose
    /// `bin/mysqld.pdb` symbol file exceeds 512 MiB (~576 MiB; total archive ~1.2 GiB).
    pub fn for_mysql() -> Self {
        Self {
            max_single_file_bytes: 768 * 1024 * 1024, // 768 MiB
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractionReport {
    pub files_extracted: usize,
    pub dirs_created: usize,
    pub total_bytes_written: u64,
}

/// Validates and normalizes a raw ZIP entry name into safe relative path segments.
fn sanitize_entry_path(raw_name: &str) -> Result<PathBuf, RuntimeError> {
    if raw_name.is_empty() {
        return Err(RuntimeError::SecurityViolation(
            "Empty archive entry path.".into(),
        ));
    }
    if raw_name.contains('\0') {
        return Err(RuntimeError::SecurityViolation(format!(
            "Null byte in archive entry '{raw_name}'."
        )));
    }
    if raw_name.starts_with('/') || raw_name.starts_with('\\') {
        return Err(RuntimeError::SecurityViolation(format!(
            "Absolute archive path rejected: '{raw_name}'."
        )));
    }
    if raw_name.starts_with("\\\\") {
        return Err(RuntimeError::SecurityViolation(format!(
            "UNC path rejected: '{raw_name}'."
        )));
    }

    // Reject Windows drive prefixes (e.g. `C:\...`) and NTFS Alternate Data Streams (`foo:bar`).
    if raw_name.contains(':') {
        return Err(RuntimeError::SecurityViolation(format!(
            "Drive letter or NTFS alternate data stream rejected: '{raw_name}'."
        )));
    }

    let mut clean = PathBuf::new();
    for part in raw_name.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(RuntimeError::SecurityViolation(format!(
                "Path traversal ('..') rejected: '{raw_name}'."
            )));
        }
        if part.ends_with(' ') || part.ends_with('.') {
            return Err(RuntimeError::SecurityViolation(format!(
                "Trailing dot/space segment rejected on Windows: '{raw_name}'."
            )));
        }
        let stem = part.split('.').next().unwrap_or(part).to_ascii_uppercase();
        if WINDOWS_RESERVED_NAMES.contains(&stem.as_str()) {
            return Err(RuntimeError::SecurityViolation(format!(
                "Reserved Windows device name rejected: '{raw_name}'."
            )));
        }
        clean.push(part);
    }

    Ok(clean)
}

fn check_unix_file_type(entry_name: &str, unix_mode: Option<u32>) -> Result<(), RuntimeError> {
    if let Some(mode) = unix_mode {
        let file_type = mode & 0o170000;
        // 0 = unspecified, 0o100000 = regular file, 0o040000 = directory.
        // Anything else (symlinks 0o120000, FIFOs, sockets, char/block devices) is rejected.
        if file_type != 0 && file_type != 0o100000 && file_type != 0o040000 {
            return Err(RuntimeError::SecurityViolation(format!(
                "Unsupported special file type (mode {mode:#o}) in entry '{entry_name}'."
            )));
        }
    }
    Ok(())
}

/// Securely extracts a ZIP archive into `staging_dir`.
///
/// Enforces:
/// - No Zip Slip / `..` / absolute paths / UNC / drive letters / NTFS ADS / reserved names
/// - No symlinks or special Unix file types
/// - No case-insensitive duplicate files or file/directory collisions
/// - Actual decompressed byte limits (never trusts headers alone) & compression-ratio guard
/// - Cooperative cancellation checked between entries and every 64 KB chunk
/// - Strict `ensure_within(staging_dir, ...)` boundary enforcement
pub fn extract_zip_securely(
    archive_path: &Path,
    staging_dir: &Path,
    limits: &ExtractionLimits,
    cancel: &CancellationToken,
) -> Result<ExtractionReport, RuntimeError> {
    fs::create_dir_all(staging_dir).map_err(|source| RuntimeError::Io {
        path: staging_dir.display().to_string(),
        source,
    })?;

    let file = File::open(archive_path).map_err(|source| RuntimeError::Io {
        path: archive_path.display().to_string(),
        source,
    })?;
    let mut archive = ZipArchive::new(file)?;

    if archive.len() > limits.max_files {
        return Err(RuntimeError::LimitExceeded(format!(
            "Archive contains {} entries (maximum allowed: {}).",
            archive.len(),
            limits.max_files
        )));
    }

    let mut seen_files_lower: HashSet<String> = HashSet::new();
    let mut seen_dirs_lower: HashSet<String> = HashSet::new();
    let mut files_extracted: usize = 0;
    let mut dirs_created: usize = 0;
    let mut total_bytes_written: u64 = 0;
    let mut buf = vec![0u8; COPY_CHUNK_BYTES];

    for i in 0..archive.len() {
        if cancel.is_cancelled() {
            return Err(RuntimeError::Cancelled);
        }

        let mut entry = archive.by_index(i)?;
        let raw_name = entry.name().to_string();

        if entry.is_symlink() {
            return Err(RuntimeError::SecurityViolation(format!(
                "Symbolic link rejected: '{raw_name}'."
            )));
        }
        check_unix_file_type(&raw_name, entry.unix_mode())?;

        let rel_path = sanitize_entry_path(&raw_name)?;
        if rel_path.as_os_str().is_empty() {
            continue;
        }

        let lower_key = rel_path
            .to_string_lossy()
            .replace('/', "\\")
            .to_ascii_lowercase();

        let target = StoragePaths::ensure_within(staging_dir, &rel_path)?;

        if entry.is_dir() {
            if seen_files_lower.contains(&lower_key) {
                return Err(RuntimeError::SecurityViolation(format!(
                    "Conflicting directory/file entry '{raw_name}'."
                )));
            }
            if seen_dirs_lower.insert(lower_key) {
                fs::create_dir_all(&target).map_err(|source| RuntimeError::Io {
                    path: target.display().to_string(),
                    source,
                })?;
                dirs_created += 1;
            }
            continue;
        }

        // Check denied extensions policy.
        if let Some(ext) = rel_path.extension().and_then(|e| e.to_str())
            && limits.denied_extensions.contains(&ext.to_ascii_lowercase())
        {
            return Err(RuntimeError::SecurityViolation(format!(
                "Disallowed file extension '.{ext}' in entry '{raw_name}'."
            )));
        }

        // Detect duplicate or case-conflicting entries (Windows NTFS is case-insensitive).
        if !seen_files_lower.insert(lower_key.clone()) {
            return Err(RuntimeError::SecurityViolation(format!(
                "Duplicate or case-conflicting entry rejected: '{raw_name}'."
            )));
        }
        if seen_dirs_lower.contains(&lower_key) {
            return Err(RuntimeError::SecurityViolation(format!(
                "File conflicts with existing directory entry: '{raw_name}'."
            )));
        }

        // Track implicit parent directories to detect later file-vs-dir collisions.
        let mut parent_walk = rel_path.parent();
        while let Some(parent) = parent_walk {
            if parent.as_os_str().is_empty() {
                break;
            }
            let pk = parent
                .to_string_lossy()
                .replace('/', "\\")
                .to_ascii_lowercase();
            if seen_files_lower.contains(&pk) {
                return Err(RuntimeError::SecurityViolation(format!(
                    "Parent directory conflicts with existing file: '{raw_name}'."
                )));
            }
            seen_dirs_lower.insert(pk);
            parent_walk = parent.parent();
        }

        // Declared header pre-check (in addition to real byte counting below).
        if entry.size() > limits.max_single_file_bytes {
            return Err(RuntimeError::LimitExceeded(format!(
                "Entry '{raw_name}' declares {} bytes (max single file: {}).",
                entry.size(),
                limits.max_single_file_bytes
            )));
        }

        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|source| RuntimeError::Io {
                path: parent.display().to_string(),
                source,
            })?;
        }

        let mut out_file = File::create(&target).map_err(|source| RuntimeError::Io {
            path: target.display().to_string(),
            source,
        })?;

        let compressed_size = entry.compressed_size().max(1);
        let mut file_bytes: u64 = 0;

        loop {
            if cancel.is_cancelled() {
                return Err(RuntimeError::Cancelled);
            }
            let n = entry.read(&mut buf).map_err(|source| RuntimeError::Io {
                path: raw_name.clone(),
                source,
            })?;
            if n == 0 {
                break;
            }
            file_bytes = file_bytes.saturating_add(n as u64);
            total_bytes_written = total_bytes_written.saturating_add(n as u64);

            if file_bytes > limits.max_single_file_bytes {
                return Err(RuntimeError::LimitExceeded(format!(
                    "Entry '{raw_name}' exceeded max single-file limit ({} bytes).",
                    limits.max_single_file_bytes
                )));
            }
            if total_bytes_written > limits.max_total_bytes {
                return Err(RuntimeError::LimitExceeded(format!(
                    "Archive exceeded max total extraction size ({} bytes).",
                    limits.max_total_bytes
                )));
            }
            // Only apply ratio guard once at least 1 MiB is decompressed so tiny text files never false-positive.
            if file_bytes >= 1024 * 1024
                && (file_bytes / compressed_size) > limits.max_compression_ratio
            {
                return Err(RuntimeError::LimitExceeded(format!(
                    "Potential zip bomb detected in '{raw_name}' (ratio > {}:1).",
                    limits.max_compression_ratio
                )));
            }

            out_file
                .write_all(&buf[..n])
                .map_err(|source| RuntimeError::Io {
                    path: target.display().to_string(),
                    source,
                })?;
        }

        out_file.flush().map_err(|source| RuntimeError::Io {
            path: target.display().to_string(),
            source,
        })?;
        files_extracted += 1;
    }

    if files_extracted == 0 {
        return Err(RuntimeError::InvalidArchive(
            "Archive contained no extractable files.".into(),
        ));
    }

    Ok(ExtractionReport {
        files_extracted,
        dirs_created,
        total_bytes_written,
    })
}

/// Copies a single standalone archive (e.g. `composer.phar`) safely into `staging_dir`.
pub fn stage_single_file(
    source_path: &Path,
    staging_dir: &Path,
    target_filename: &str,
    max_bytes: u64,
    cancel: &CancellationToken,
) -> Result<ExtractionReport, RuntimeError> {
    let rel = sanitize_entry_path(target_filename)?;
    if rel.components().count() != 1 {
        return Err(RuntimeError::SecurityViolation(format!(
            "Target filename must be a single path segment: '{target_filename}'."
        )));
    }
    fs::create_dir_all(staging_dir).map_err(|source| RuntimeError::Io {
        path: staging_dir.display().to_string(),
        source,
    })?;
    let target = StoragePaths::ensure_within(staging_dir, &rel)?;

    let mut input = File::open(source_path).map_err(|source| RuntimeError::Io {
        path: source_path.display().to_string(),
        source,
    })?;
    let mut output = File::create(&target).map_err(|source| RuntimeError::Io {
        path: target.display().to_string(),
        source,
    })?;

    let mut total: u64 = 0;
    let mut buf = vec![0u8; COPY_CHUNK_BYTES];
    loop {
        if cancel.is_cancelled() {
            return Err(RuntimeError::Cancelled);
        }
        let n = input.read(&mut buf).map_err(|source| RuntimeError::Io {
            path: source_path.display().to_string(),
            source,
        })?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > max_bytes {
            return Err(RuntimeError::LimitExceeded(format!(
                "Single file exceeded max size ({max_bytes} bytes)."
            )));
        }
        output
            .write_all(&buf[..n])
            .map_err(|source| RuntimeError::Io {
                path: target.display().to_string(),
                source,
            })?;
    }
    output.flush().map_err(|source| RuntimeError::Io {
        path: target.display().to_string(),
        source,
    })?;

    Ok(ExtractionReport {
        files_extracted: 1,
        dirs_created: 0,
        total_bytes_written: total,
    })
}

/// Best-effort recursive removal of a staging directory created by LocalDev Studio.
pub fn cleanup_staging_dir(path: &Path) {
    let _ = fs::remove_dir_all(path);
}
