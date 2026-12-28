use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use sha2::{Digest, Sha256, Sha384};
use tokio_util::sync::CancellationToken;

use crate::error::RuntimeError;
use crate::model::{
    ChecksumAlgorithm, ChecksumInfo, SignatureFormat, SignatureInfo, VerificationStatus,
};

const HASH_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    Phar,
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Validates actual file magic bytes — never trusts file extensions alone.
pub fn validate_archive_magic(path: &Path) -> Result<ArchiveFormat, RuntimeError> {
    let mut file = File::open(path).map_err(|source| RuntimeError::Io {
        path: path.display().to_string(),
        source,
    })?;

    let mut header = [0u8; 4];
    let n = file.read(&mut header).map_err(|source| RuntimeError::Io {
        path: path.display().to_string(),
        source,
    })?;

    // Standard ZIP magic headers: local file header, empty archive EOCD, or spanned archive.
    if n >= 4
        && (header == [0x50, 0x4B, 0x03, 0x04]
            || header == [0x50, 0x4B, 0x05, 0x06]
            || header == [0x50, 0x4B, 0x07, 0x08])
    {
        return Ok(ArchiveFormat::Zip);
    }

    // Check PHAR archives by inspecting the beginning/shebang or `__HALT_COMPILER();` stub.
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("phar"))
    {
        file.seek(SeekFrom::Start(0))
            .map_err(|source| RuntimeError::Io {
                path: path.display().to_string(),
                source,
            })?;
        let mut prefix = vec![0u8; 16 * 1024];
        let read_n = file.read(&mut prefix).map_err(|source| RuntimeError::Io {
            path: path.display().to_string(),
            source,
        })?;
        let slice = &prefix[..read_n];
        if slice
            .windows(b"__HALT_COMPILER()".len())
            .any(|w| w == b"__HALT_COMPILER()")
        {
            return Ok(ArchiveFormat::Phar);
        }
    }

    Err(RuntimeError::InvalidArchive(format!(
        "{} is not a valid ZIP or PHAR archive (magic bytes check failed).",
        path.display()
    )))
}

/// Streams a file through SHA-256 or SHA-384 with cooperative cancellation support.
pub fn compute_file_hash(
    path: &Path,
    algorithm: ChecksumAlgorithm,
    cancel: &CancellationToken,
) -> Result<String, RuntimeError> {
    let mut file = File::open(path).map_err(|source| RuntimeError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut buf = vec![0u8; HASH_CHUNK_BYTES];

    match algorithm {
        ChecksumAlgorithm::Sha256 => {
            let mut hasher = Sha256::new();
            loop {
                if cancel.is_cancelled() {
                    return Err(RuntimeError::Cancelled);
                }
                let n = file.read(&mut buf).map_err(|source| RuntimeError::Io {
                    path: path.display().to_string(),
                    source,
                })?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            Ok(bytes_to_hex(&hasher.finalize()))
        }
        ChecksumAlgorithm::Sha384 => {
            let mut hasher = Sha384::new();
            loop {
                if cancel.is_cancelled() {
                    return Err(RuntimeError::Cancelled);
                }
                let n = file.read(&mut buf).map_err(|source| RuntimeError::Io {
                    path: path.display().to_string(),
                    source,
                })?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            Ok(bytes_to_hex(&hasher.finalize()))
        }
    }
}

fn constant_time_eq_ascii(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Computes the archive checksum and compares against an optional official expected digest.
pub fn verify_archive_checksum(
    path: &Path,
    algorithm: ChecksumAlgorithm,
    expected_hex: Option<&str>,
    cancel: &CancellationToken,
) -> Result<(ChecksumInfo, VerificationStatus), RuntimeError> {
    let actual = compute_file_hash(path, algorithm, cancel)?;

    let Some(raw_expected) = expected_hex.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok((
            ChecksumInfo {
                algorithm,
                expected: None,
                actual,
                matched: None,
            },
            VerificationStatus::Unverified,
        ));
    };

    let normalized = raw_expected.to_ascii_lowercase();
    let expected_len = match algorithm {
        ChecksumAlgorithm::Sha256 => 64,
        ChecksumAlgorithm::Sha384 => 96,
    };
    if normalized.len() != expected_len || !normalized.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(RuntimeError::Validation(format!(
            "Expected {} digest must be {expected_len} hexadecimal characters.",
            algorithm.as_str()
        )));
    }

    let matched = constant_time_eq_ascii(&actual, &normalized);
    let info = ChecksumInfo {
        algorithm,
        expected: Some(normalized.clone()),
        actual: actual.clone(),
        matched: Some(matched),
    };

    if matched {
        Ok((info, VerificationStatus::Verified))
    } else {
        Ok((info, VerificationStatus::ChecksumMismatch))
    }
}

/// Inspects an optional detached signature file (`.asc` / `.sig`).
///
/// Honesty policy: until an embedded OpenPGP/OpenSSL verifier is wired with pinned
/// vendor public keys (Phase 3B–3E), this NEVER reports `verified = true` from file
/// presence alone — it clearly records `SignatureUnavailable`.
pub fn inspect_signature_file(archive_path: &Path, explicit_sig: Option<&Path>) -> SignatureInfo {
    let candidate = if let Some(p) = explicit_sig {
        Some(p.to_path_buf())
    } else {
        let asc = archive_path.with_extension(format!(
            "{}.asc",
            archive_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
        ));
        let sig = archive_path.with_extension(format!(
            "{}.sig",
            archive_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
        ));
        if asc.is_file() {
            Some(asc)
        } else if sig.is_file() {
            Some(sig)
        } else {
            None
        }
    };

    let Some(sig_path) = candidate else {
        return SignatureInfo {
            format: SignatureFormat::None,
            signature_path: None,
            verified: false,
            note: "No detached signature file supplied.".into(),
        };
    };

    if !sig_path.is_file() {
        return SignatureInfo {
            format: SignatureFormat::None,
            signature_path: Some(sig_path.display().to_string()),
            verified: false,
            note: "Specified signature file does not exist.".into(),
        };
    }

    let ext = sig_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ext == "asc" {
        let content = std::fs::read_to_string(&sig_path).unwrap_or_default();
        let has_armor = content.contains("-----BEGIN PGP SIGNATURE-----")
            && content.contains("-----END PGP SIGNATURE-----");
        SignatureInfo {
            format: SignatureFormat::GpgAsc,
            signature_path: Some(sig_path.display().to_string()),
            verified: false,
            note: if has_armor {
                "PGP signature file found, but cryptographic verification is not yet enabled (pinned vendor keyring pending)."
                    .into()
            } else {
                "File with .asc extension does not contain a valid ASCII-armored PGP signature header."
                    .into()
            },
        }
    } else if ext == "sig" {
        let len = std::fs::metadata(&sig_path).map(|m| m.len()).unwrap_or(0);
        SignatureInfo {
            format: SignatureFormat::OpenSslSig,
            signature_path: Some(sig_path.display().to_string()),
            verified: false,
            note: if len > 0 {
                "Detached .sig file found, but cryptographic verification is not yet enabled (pinned vendor public key pending)."
                    .into()
            } else {
                "Detached .sig file is empty.".into()
            },
        }
    } else {
        SignatureInfo {
            format: SignatureFormat::None,
            signature_path: Some(sig_path.display().to_string()),
            verified: false,
            note: "Unsupported detached signature format.".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_and_verifies_sha256_and_detects_mismatch() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("sample.bin");
        std::fs::write(&file, b"localdev-runtime-test").unwrap();

        let cancel = CancellationToken::new();
        let digest = compute_file_hash(&file, ChecksumAlgorithm::Sha256, &cancel).unwrap();
        assert_eq!(digest.len(), 64);

        let (info, status) =
            verify_archive_checksum(&file, ChecksumAlgorithm::Sha256, Some(&digest), &cancel)
                .unwrap();
        assert_eq!(status, VerificationStatus::Verified);
        assert_eq!(info.matched, Some(true));

        let wrong = "0".repeat(64);
        let (bad_info, bad_status) =
            verify_archive_checksum(&file, ChecksumAlgorithm::Sha256, Some(&wrong), &cancel)
                .unwrap();
        assert_eq!(bad_status, VerificationStatus::ChecksumMismatch);
        assert_eq!(bad_info.matched, Some(false));

        let (unv_info, unv_status) =
            verify_archive_checksum(&file, ChecksumAlgorithm::Sha256, None, &cancel).unwrap();
        assert_eq!(unv_status, VerificationStatus::Unverified);
        assert_eq!(unv_info.matched, None);
    }

    #[test]
    fn rejects_invalid_magic_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = tmp.path().join("fake.zip");
        std::fs::write(&fake, b"this is definitely not a zip").unwrap();
        assert!(matches!(
            validate_archive_magic(&fake),
            Err(RuntimeError::InvalidArchive(_))
        ));
    }

    #[test]
    fn inspects_asc_signature_honestly_without_faking_verification() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("mysql.zip");
        let sig = tmp.path().join("mysql.zip.asc");
        std::fs::write(&archive, b"PK\x05\x06").unwrap();
        std::fs::write(
            &sig,
            "-----BEGIN PGP SIGNATURE-----\nabc\n-----END PGP SIGNATURE-----\n",
        )
        .unwrap();

        let info = inspect_signature_file(&archive, None);
        assert_eq!(info.format, SignatureFormat::GpgAsc);
        assert!(!info.verified);
    }
}
