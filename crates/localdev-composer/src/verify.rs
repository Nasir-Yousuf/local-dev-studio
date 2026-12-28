use std::fs;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

use localdev_runtime::{
    ChecksumAlgorithm, ChecksumInfo, SignatureFormat, SignatureInfo, VerificationStatus,
    verify_archive_checksum,
};
use localdev_win::CREATE_NO_WINDOW;
use tokio_util::sync::CancellationToken;

use crate::detect::strip_verbatim_path;
use crate::error::ComposerError;

/// Static PHP script invoked only when verifying a user-supplied Composer `.sig`
/// against a user-supplied official Composer PEM public key (`composer.github.io/pubkeys.html`).
/// Never interpolates user input into PHP code — paths are passed via argv!
const VERIFY_SIG_PHP_SCRIPT: &str = r#"
$phar = $argv[1] ?? '';
$sig  = $argv[2] ?? '';
$pub  = $argv[3] ?? '';
if (!extension_loaded('openssl')) { fwrite(STDERR, 'OPENSSL_MISSING'); exit(3); }
$data = @file_get_contents($phar);
$sigRaw = @file_get_contents($sig);
$pubRaw = @file_get_contents($pub);
if ($data === false || $sigRaw === false || $pubRaw === false) { fwrite(STDERR, 'READ_ERROR'); exit(4); }
$sigBin = base64_decode(trim($sigRaw), true);
if ($sigBin === false) { $sigBin = $sigRaw; }
$res = openssl_verify($data, $sigBin, $pubRaw, OPENSSL_ALGO_SHA384);
if ($res === 1) { echo 'SIG_OK'; exit(0); }
if ($res === 0) { echo 'SIG_INVALID'; exit(10); }
fwrite(STDERR, 'OPENSSL_ERROR'); exit(5);
"#;

/// Verifies a Composer PHAR file's SHA-384 digest using `localdev-runtime`'s streaming verifier.
/// Clearly distinguishes checksum verification from cryptographic signature verification.
pub fn verify_composer_sha384(
    phar_path: &Path,
    expected_sha384: Option<&str>,
    cancel: &CancellationToken,
) -> Result<(ChecksumInfo, VerificationStatus), ComposerError> {
    let (info, status) = verify_archive_checksum(
        phar_path,
        ChecksumAlgorithm::Sha384,
        expected_sha384,
        cancel,
    )?;

    if status == VerificationStatus::ChecksumMismatch {
        return Err(ComposerError::ChecksumMismatch {
            expected: info.expected.unwrap_or_default(),
            actual: info.actual,
        });
    }

    Ok((info, status))
}

/// Cryptographically verifies a detached Composer `.sig` file using OpenSSL inside
/// the explicitly selected `php.exe` and a **user-supplied official public key**
/// downloaded from `https://composer.github.io/pubkeys.html`.
///
/// Honesty policy: LocalDev Studio does NOT embed invented or unverified keys.
/// When no `.sig` or public key is supplied, returns `verified: false` clearly.
pub fn verify_composer_signature(
    php_exe: Option<&Path>,
    php_ini: Option<&Path>,
    phar_path: &Path,
    sig_path: Option<&Path>,
    pubkey_path: Option<&Path>,
) -> Result<SignatureInfo, ComposerError> {
    let Some(sig) = sig_path else {
        return Ok(SignatureInfo {
            format: SignatureFormat::None,
            signature_path: None,
            verified: false,
            note: "No detached .sig file supplied (checksum and signature are distinct).".into(),
        });
    };

    if !sig.is_file() {
        return Err(ComposerError::Validation(format!(
            "Detached signature file does not exist: {}",
            sig.display()
        )));
    }
    if fs::metadata(sig).map(|m| m.len()).unwrap_or(0) == 0 {
        return Err(ComposerError::SignatureInvalid(
            "Detached signature file is empty.".into(),
        ));
    }

    let Some(pub_key) = pubkey_path else {
        return Ok(SignatureInfo {
            format: SignatureFormat::OpenSslSig,
            signature_path: Some(sig.display().to_string()),
            verified: false,
            note: "Detached .sig found, but no pinned official public key (composer.github.io/pubkeys.html) was provided — signature NOT verified."
                .into(),
        });
    };

    if !pub_key.is_file() {
        return Err(ComposerError::Validation(format!(
            "Public key file does not exist: {}",
            pub_key.display()
        )));
    }

    let Some(php) = php_exe else {
        return Ok(SignatureInfo {
            format: SignatureFormat::OpenSslSig,
            signature_path: Some(sig.display().to_string()),
            verified: false,
            note: "No PHP runtime selected to run OpenSSL signature verification.".into(),
        });
    };

    let clean_php = strip_verbatim_path(php);
    let mut cmd = Command::new(&clean_php);
    if let Some(ini) = php_ini
        && ini.is_file()
    {
        cmd.arg("-c").arg(strip_verbatim_path(ini));
    }
    cmd.arg("-r")
        .arg(VERIFY_SIG_PHP_SCRIPT)
        .arg("--")
        .arg(strip_verbatim_path(phar_path))
        .arg(strip_verbatim_path(sig))
        .arg(strip_verbatim_path(pub_key))
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let output = cmd.output().map_err(|source| ComposerError::Io {
        path: clean_php.display().to_string(),
        source,
    })?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    match output.status.code() {
        Some(0) if stdout.contains("SIG_OK") => Ok(SignatureInfo {
            format: SignatureFormat::OpenSslSig,
            signature_path: Some(sig.display().to_string()),
            verified: true,
            note: "Cryptographically verified via OpenSSL SHA-384 signature against supplied public key."
                .into(),
        }),
        Some(10) => Err(ComposerError::SignatureInvalid(
            "OpenSSL reported an INVALID signature for composer.phar.".into(),
        )),
        code => Err(ComposerError::SignatureInvalid(format!(
            "OpenSSL signature verification could not complete (exit {code:?}): {}",
            stderr.trim()
        ))),
    }
}
