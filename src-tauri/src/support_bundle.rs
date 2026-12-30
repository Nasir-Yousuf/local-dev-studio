use std::fs::File;
use std::io::Write;
use std::path::Path;

use chrono::Utc;
use localdev_core::logging::read_latest_app_log_tail;
use localdev_core::{ApiError, ErrorCode, SecretRedactor, StoragePaths};
use serde::{Deserialize, Serialize};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::DoctorSnapshot;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportBundlePreview {
    pub included_files: Vec<String>,
    pub guarantees: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportBundleResult {
    pub zip_path: String,
    pub size_bytes: u64,
    pub included_files: Vec<String>,
}

pub fn preview_support_bundle() -> SupportBundlePreview {
    SupportBundlePreview {
        included_files: vec![
            "summary.json (app version, OS/arch, Data Root path warnings)".into(),
            "doctor.json (Windows prerequisites, port conflicts, storage layout)".into(),
            "app-log-redacted.txt (last 500 redacted application log lines)".into(),
            "runtimes.json (managed runtime IDs, kinds, and versions — zero credentials)".into(),
        ],
        guarantees: vec![
            "All text payloads are passed through SecretRedactor before zipping.".into(),
            "Zero Windows Credential Manager passwords, API keys, or .env files are included."
                .into(),
            "Bundle is saved locally only and is never uploaded automatically.".into(),
        ],
    }
}

/// Builds a redacted support diagnostic `.zip` bundle strictly on disk.
pub fn export_support_bundle_zip(
    paths: &StoragePaths,
    doctor: &DoctorSnapshot,
    runtime_summaries: &[String],
    redactor: &SecretRedactor,
    dest_override: Option<&Path>,
) -> Result<SupportBundleResult, ApiError> {
    let dest_dir = paths.backups_dir().join("support");
    let ts = Utc::now().format("%Y%m%d-%H%M%S");
    let zip_path = match dest_override {
        Some(p) => p.to_path_buf(),
        None => {
            std::fs::create_dir_all(&dest_dir).map_err(|e| {
                ApiError::new(
                    ErrorCode::IoError,
                    "Failed to create support bundle folder.",
                )
                .with_detail(e.to_string())
            })?;
            dest_dir.join(format!("localdev-support-{ts}.zip"))
        }
    };

    let summary_json = serde_json::json!({
        "app": "LocalDev Studio",
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "generated_at": Utc::now().to_rfc3339(),
        "data_root": doctor.data_root,
        "is_loopback_bind": doctor.is_loopback_bind,
        "path_warnings": doctor.path_warnings,
    });
    let doctor_json = serde_json::to_string_pretty(doctor).unwrap_or_else(|_| "{}".into());
    let runtimes_json =
        serde_json::to_string_pretty(runtime_summaries).unwrap_or_else(|_| "[]".into());
    let log_text = read_latest_app_log_tail(&paths.app_logs_dir(), 500, redactor)
        .map(|res| res.lines.join("\n"))
        .unwrap_or_else(|_| "No app log lines available.".into());

    let files: Vec<(&str, String)> = vec![
        (
            "summary.json",
            redactor.redact(&serde_json::to_string_pretty(&summary_json).unwrap_or_default()),
        ),
        ("doctor.json", redactor.redact(&doctor_json)),
        ("runtimes.json", redactor.redact(&runtimes_json)),
        ("app-log-redacted.txt", redactor.redact(&log_text)),
    ];

    let tmp_path = zip_path.with_extension("zip.tmp");
    let write_res = (|| -> Result<u64, ApiError> {
        let file = File::create(&tmp_path).map_err(|e| {
            ApiError::new(ErrorCode::IoError, "Failed to create support bundle file.")
                .with_detail(e.to_string())
        })?;
        let mut zip = ZipWriter::new(file);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, body) in &files {
            zip.start_file(*name, opts).map_err(|e| {
                ApiError::new(ErrorCode::IoError, format!("Failed adding {name} to ZIP."))
                    .with_detail(e.to_string())
            })?;
            zip.write_all(body.as_bytes()).map_err(|e| {
                ApiError::new(ErrorCode::IoError, format!("Failed writing {name} to ZIP."))
                    .with_detail(e.to_string())
            })?;
        }
        let finished = zip.finish().map_err(|e| {
            ApiError::new(ErrorCode::IoError, "Failed finalizing support ZIP.")
                .with_detail(e.to_string())
        })?;
        finished.sync_all().map_err(|e| {
            ApiError::new(ErrorCode::IoError, "Failed syncing support ZIP to disk.")
                .with_detail(e.to_string())
        })?;
        drop(finished);
        std::fs::rename(&tmp_path, &zip_path).map_err(|e| {
            ApiError::new(ErrorCode::IoError, "Failed publishing support ZIP.")
                .with_detail(e.to_string())
        })?;
        let size = std::fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);
        Ok(size)
    })();

    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    let size_bytes = write_res?;
    Ok(SupportBundleResult {
        zip_path: zip_path.display().to_string(),
        size_bytes,
        included_files: files.into_iter().map(|(n, _)| n.to_string()).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use localdev_core::PathWarnings;

    #[test]
    fn exports_redacted_support_bundle_zip_with_zero_secrets() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
        paths.ensure_layout().unwrap();
        std::fs::write(
            paths.app_logs_dir().join("localdev.jsonl.2026-12-30"),
            "INFO started DB_PASSWORD=my-canary-password-999\n",
        )
        .unwrap();

        let redactor = SecretRedactor::new();
        redactor.register_secret("my-canary-password-999");
        let doctor = DoctorSnapshot {
            data_root: paths.data_root().display().to_string(),
            metadata_dir: paths.metadata_dir().display().to_string(),
            app_logs_dir: paths.app_logs_dir().display().to_string(),
            path_warnings: PathWarnings {
                has_spaces: false,
                exceeds_recommended_length: false,
                in_program_files: false,
            },
            prerequisites: vec![],
            port_conflicts: vec![],
            is_loopback_bind: true,
        };

        let res =
            export_support_bundle_zip(&paths, &doctor, &["php-8.4.29-nts".into()], &redactor, None)
                .unwrap();
        assert!(res.size_bytes > 0);
        assert!(Path::new(&res.zip_path).is_file());

        let file = File::open(&res.zip_path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        assert_eq!(archive.len(), 4);
        let mut log_entry = String::new();
        std::io::Read::read_to_string(
            &mut archive.by_name("app-log-redacted.txt").unwrap(),
            &mut log_entry,
        )
        .unwrap();
        assert!(!log_entry.contains("my-canary-password-999"));
        assert!(log_entry.contains("[REDACTED]"));
    }
}
