use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::redirect::Policy;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::RuntimeError;
use crate::model::ChecksumAlgorithm;

pub const ALLOWED_DOWNLOAD_HOSTS: &[&str] = &[
    "windows.php.net",
    "getcomposer.org",
    "curl.se",
    "files.phpmyadmin.net",
    "www.phpmyadmin.net",
];

pub const PHP_RELEASES_JSON_URL: &str = "https://windows.php.net/downloads/releases/releases.json";
pub const PHP_RELEASES_BASE_URL: &str = "https://windows.php.net/downloads/releases/";
pub const COMPOSER_VERSIONS_JSON_URL: &str = "https://getcomposer.org/versions";
pub const COMPOSER_ORIGIN: &str = "https://getcomposer.org";
pub const CURL_CA_BUNDLE_URL: &str = "https://curl.se/ca/cacert.pem";
pub const CURL_CA_BUNDLE_SHA256_URL: &str = "https://curl.se/ca/cacert.pem.sha256";

pub const MAX_PHP_DOWNLOAD_BYTES: u64 = 150 * 1024 * 1024;
pub const MAX_COMPOSER_DOWNLOAD_BYTES: u64 = 15 * 1024 * 1024;
pub const MAX_CA_BUNDLE_DOWNLOAD_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_PHPMYADMIN_DOWNLOAD_BYTES: u64 = 40 * 1024 * 1024;
pub const PHPMYADMIN_FALLBACK_VERSION: &str = "5.2.2";
pub const PHPMYADMIN_LATEST_JSON_URL: &str = "https://www.phpmyadmin.net/home_page/version.json";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_FETCH_ATTEMPTS: usize = 3;

/// Formats a `reqwest::Error` including its underlying source chain so users see actionable
/// diagnostics (DNS, TLS, timeout, reset) instead of a bare "error sending request" message.
pub fn format_reqwest_error(err: &reqwest::Error) -> String {
    use std::error::Error as _;
    let mut parts = vec![err.to_string()];
    let mut cur = err.source();
    while let Some(src) = cur {
        parts.push(src.to_string());
        cur = src.source();
    }
    parts.join(": ")
}

async fn get_text_with_retry(
    client: &Client,
    url: &str,
    label: &str,
) -> Result<String, RuntimeError> {
    validate_allowed_download_url(url)?;
    let mut last_err = String::new();
    for attempt in 1..=MAX_FETCH_ATTEMPTS {
        match client.get(url).send().await {
            Ok(resp) => match resp.error_for_status() {
                Ok(ok) => match ok.text().await {
                    Ok(text) => return Ok(text),
                    Err(e) => last_err = format_reqwest_error(&e),
                },
                Err(e) => last_err = format_reqwest_error(&e),
            },
            Err(e) => last_err = format_reqwest_error(&e),
        }
        if attempt < MAX_FETCH_ATTEMPTS {
            tokio::time::sleep(Duration::from_secs(attempt as u64)).await;
        }
    }
    Err(RuntimeError::Validation(format!(
        "Failed to reach {label} after {MAX_FETCH_ATTEMPTS} attempts: {last_err}"
    )))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvailableRuntimeOffer {
    /// `"php"`, `"composer"`, or `"ca_bundle"`.
    pub offer_kind: String,
    pub display_name: String,
    pub id: String,
    pub version: String,
    pub arch: String,
    pub filename: String,
    pub download_url: String,
    pub checksum_algorithm: ChecksumAlgorithm,
    pub expected_checksum: String,
    pub license: String,
    pub notes: String,
}

/// Validates that a URL uses HTTPS and targets one of our strictly allowlisted official hosts.
pub fn validate_allowed_download_url(raw: &str) -> Result<Url, RuntimeError> {
    let url = Url::parse(raw)
        .map_err(|e| RuntimeError::Validation(format!("Invalid download URL '{raw}': {e}")))?;
    if url.scheme() != "https" {
        return Err(RuntimeError::SecurityViolation(format!(
            "Refused non-HTTPS download URL: {raw}"
        )));
    }
    let host = url
        .host_str()
        .ok_or_else(|| RuntimeError::Validation(format!("Download URL missing host: {raw}")))?
        .to_ascii_lowercase();
    if !ALLOWED_DOWNLOAD_HOSTS.iter().any(|h| *h == host) {
        return Err(RuntimeError::SecurityViolation(format!(
            "Refused download host '{host}' (not in official allowlist)."
        )));
    }
    Ok(url)
}

fn build_http_client() -> Result<Client, RuntimeError> {
    let redirect = Policy::custom(|attempt| {
        if attempt.previous().len() >= 4 {
            return attempt.error("Too many redirects");
        }
        let target = attempt.url().as_str();
        if validate_allowed_download_url(target).is_err() {
            return attempt.error("Redirect target is not an allowlisted HTTPS host");
        }
        attempt.follow()
    });
    Client::builder()
        .redirect(redirect)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .user_agent("LocalDevStudio/0.1.0")
        .build()
        .map_err(|e| RuntimeError::Validation(format!("Failed to initialize HTTPS client: {e}")))
}

/// Parses a `<64-hex>` or `<64-hex> *filename` SHA-256 checksum line.
pub fn parse_sha256_sum_line(text: &str) -> Option<String> {
    let first_line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let token = first_line.split_whitespace().next()?;
    if token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(token.to_ascii_lowercase())
    } else {
        None
    }
}

/// Parses `windows.php.net/downloads/releases/releases.json` and selects the recommended
/// supported **NTS x64** build (prefers 8.4, then 8.5, then 8.3).
pub fn parse_php_releases_json(json_str: &str) -> Result<AvailableRuntimeOffer, RuntimeError> {
    let root: serde_json::Value = serde_json::from_str(json_str)
        .map_err(|e| RuntimeError::Validation(format!("Invalid PHP releases.json: {e}")))?;
    let obj = root.as_object().ok_or_else(|| {
        RuntimeError::Validation("PHP releases.json root is not an object.".into())
    })?;

    let preferred_branches = ["8.4", "8.5", "8.3", "8.2"];
    for branch in preferred_branches {
        let Some(entry) = obj.get(branch).and_then(|v| v.as_object()) else {
            continue;
        };
        let Some(version) = entry.get("version").and_then(|v| v.as_str()) else {
            continue;
        };
        // Find the first NTS x64 zip build (e.g. `nts-vs17-x64` or `nts-vs16-x64`).
        let candidate = entry.iter().find_map(|(key, val)| {
            let k = key.to_ascii_lowercase();
            if !(k.starts_with("nts-") && k.ends_with("-x64")) {
                return None;
            }
            let zip = val.get("zip")?.as_object()?;
            let path = zip.get("path")?.as_str()?;
            let sha256 = zip.get("sha256")?.as_str()?;
            if path.contains("..") || path.contains('/') || path.contains('\\') {
                return None;
            }
            if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            Some((path.to_string(), sha256.to_ascii_lowercase(), key.clone()))
        });
        if let Some((filename, sha256, variant_key)) = candidate {
            let download_url = format!("{PHP_RELEASES_BASE_URL}{filename}");
            validate_allowed_download_url(&download_url)?;
            return Ok(AvailableRuntimeOffer {
                offer_kind: "php".into(),
                display_name: format!("PHP {version} (NTS x64)"),
                id: format!("php-{version}-nts"),
                version: version.to_string(),
                arch: "x64".into(),
                filename,
                download_url,
                checksum_algorithm: ChecksumAlgorithm::Sha256,
                expected_checksum: sha256,
                license: "PHP License v3.01".into(),
                notes: format!(
                    "Official windows.php.net build ({variant_key}) with SHA-256 verification."
                ),
            });
        }
    }

    Err(RuntimeError::NotFound(
        "No supported PHP NTS x64 release found in windows.php.net manifest.".into(),
    ))
}

/// Parses `getcomposer.org/versions` and returns `(version, download_url, sha256sum_url)`.
pub fn parse_composer_versions_json(
    json_str: &str,
) -> Result<(String, String, String), RuntimeError> {
    let root: serde_json::Value = serde_json::from_str(json_str)
        .map_err(|e| RuntimeError::Validation(format!("Invalid Composer versions JSON: {e}")))?;
    let stable = root
        .get("stable")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| {
            RuntimeError::NotFound("No stable Composer release found in versions feed.".into())
        })?;
    let version = stable
        .get("version")
        .and_then(|v| v.as_str())
        .ok_or_else(|| RuntimeError::Validation("Composer release missing version.".into()))?;
    let rel_path = stable
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| RuntimeError::Validation("Composer release missing path.".into()))?;
    if !rel_path.starts_with("/download/") || rel_path.contains("..") {
        return Err(RuntimeError::SecurityViolation(format!(
            "Refused unexpected Composer download path: {rel_path}"
        )));
    }
    let download_url = format!("{COMPOSER_ORIGIN}{rel_path}");
    let sha256_url = format!("{download_url}.sha256sum");
    validate_allowed_download_url(&download_url)?;
    validate_allowed_download_url(&sha256_url)?;
    Ok((version.to_string(), download_url, sha256_url))
}

pub async fn fetch_php_latest_nts_x64() -> Result<AvailableRuntimeOffer, RuntimeError> {
    let client = build_http_client()?;
    let text = get_text_with_retry(&client, PHP_RELEASES_JSON_URL, "windows.php.net").await?;
    parse_php_releases_json(&text)
}

pub async fn fetch_composer_latest() -> Result<AvailableRuntimeOffer, RuntimeError> {
    let client = build_http_client()?;
    let text = get_text_with_retry(&client, COMPOSER_VERSIONS_JSON_URL, "getcomposer.org").await?;
    let (version, download_url, sha256_url) = parse_composer_versions_json(&text)?;
    let sum_text = get_text_with_retry(&client, &sha256_url, "getcomposer.org checksum").await?;
    let sha256 = parse_sha256_sum_line(&sum_text).ok_or_else(|| {
        RuntimeError::Validation("Could not parse SHA-256 digest from getcomposer.org.".into())
    })?;
    Ok(AvailableRuntimeOffer {
        offer_kind: "composer".into(),
        display_name: format!("Composer {version}"),
        id: format!("composer-{version}"),
        version: version.clone(),
        arch: "x64".into(),
        filename: format!("composer-{version}.phar"),
        download_url,
        checksum_algorithm: ChecksumAlgorithm::Sha256,
        expected_checksum: sha256,
        license: "MIT License".into(),
        notes: "Official getcomposer.org stable PHAR with SHA-256 verification.".into(),
    })
}

pub async fn fetch_ca_bundle_latest() -> Result<AvailableRuntimeOffer, RuntimeError> {
    let client = build_http_client()?;
    validate_allowed_download_url(CURL_CA_BUNDLE_URL)?;
    let sum_text = get_text_with_retry(&client, CURL_CA_BUNDLE_SHA256_URL, "curl.se").await?;
    let sha256 = parse_sha256_sum_line(&sum_text).ok_or_else(|| {
        RuntimeError::Validation("Could not parse SHA-256 digest from curl.se.".into())
    })?;
    Ok(AvailableRuntimeOffer {
        offer_kind: "ca_bundle".into(),
        display_name: "Mozilla CA Bundle (cacert.pem)".into(),
        id: "cacert-latest".into(),
        version: "latest".into(),
        arch: "x64".into(),
        filename: "cacert.pem".into(),
        download_url: CURL_CA_BUNDLE_URL.into(),
        checksum_algorithm: ChecksumAlgorithm::Sha256,
        expected_checksum: sha256,
        license: "MPL-2.0".into(),
        notes: "Official curl.se CA certificate bundle for HTTPS in PHP/Composer.".into(),
    })
}

/// Downloads an allowlisted HTTPS resource to `dest_path` using streaming SHA-256 verification.
/// Never leaves partial or mismatched files behind.
pub async fn download_verified_file(
    url: &str,
    dest_path: &Path,
    expected_sha256: &str,
    max_bytes: u64,
) -> Result<PathBuf, RuntimeError> {
    validate_allowed_download_url(url)?;
    let expected = expected_sha256.trim().to_ascii_lowercase();
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(RuntimeError::Validation(
            "Expected SHA-256 digest must be 64 hex characters.".into(),
        ));
    }

    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent).map_err(|source| RuntimeError::Io {
            path: parent.display().to_string(),
            source,
        })?;
    }

    let tmp_path = dest_path.with_extension(format!("part-{}", uuid::Uuid::new_v4()));
    let client = build_http_client()?;
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|e| {
            RuntimeError::Validation(format!("Download failed: {}", format_reqwest_error(&e)))
        })?
        .error_for_status()
        .map_err(|e| {
            RuntimeError::Validation(format!("Download HTTP error: {}", format_reqwest_error(&e)))
        })?;

    if let Some(len) = response.content_length()
        && len > max_bytes
    {
        return Err(RuntimeError::LimitExceeded(format!(
            "Remote file size ({len} bytes) exceeds allowed limit ({max_bytes} bytes)."
        )));
    }

    let mut file = File::create(&tmp_path).map_err(|source| RuntimeError::Io {
        path: tmp_path.display().to_string(),
        source,
    })?;
    let mut hasher = Sha256::new();
    let mut total: u64 = 0;

    while let Some(chunk) = response.chunk().await.map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        RuntimeError::Validation(format!("Download interrupted: {e}"))
    })? {
        total = total.saturating_add(chunk.len() as u64);
        if total > max_bytes {
            let _ = fs::remove_file(&tmp_path);
            return Err(RuntimeError::LimitExceeded(format!(
                "Download exceeded allowed size limit ({max_bytes} bytes)."
            )));
        }
        hasher.update(&chunk);
        if let Err(source) = file.write_all(&chunk) {
            let _ = fs::remove_file(&tmp_path);
            return Err(RuntimeError::Io {
                path: tmp_path.display().to_string(),
                source,
            });
        }
    }

    if let Err(source) = file.sync_all() {
        let _ = fs::remove_file(&tmp_path);
        return Err(RuntimeError::Io {
            path: tmp_path.display().to_string(),
            source,
        });
    }
    drop(file);

    let actual = format!("{:x}", hasher.finalize());
    if actual != expected {
        let _ = fs::remove_file(&tmp_path);
        return Err(RuntimeError::ChecksumMismatch {
            archive: dest_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| dest_path.display().to_string()),
            expected,
            actual,
        });
    }

    fs::rename(&tmp_path, dest_path).map_err(|source| {
        let _ = fs::remove_file(&tmp_path);
        RuntimeError::Io {
            path: dest_path.display().to_string(),
            source,
        }
    })?;

    Ok(dest_path.to_path_buf())
}

/// Parses `https://www.phpmyadmin.net/home_page/version.json` to discover the latest stable
/// phpMyAdmin release and returns a verified download offer (with `.sha256` checksum).
pub fn build_phpmyadmin_offer(
    version: &str,
    expected_sha256: String,
) -> Result<AvailableRuntimeOffer, RuntimeError> {
    let clean_ver = version.trim();
    if clean_ver.is_empty()
        || !clean_ver
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return Err(RuntimeError::Validation(format!(
            "Invalid phpMyAdmin version string '{clean_ver}'."
        )));
    }
    let sha = expected_sha256.trim().to_ascii_lowercase();
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(RuntimeError::Validation(
            "phpMyAdmin SHA-256 checksum is invalid.".into(),
        ));
    }
    let filename = format!("phpMyAdmin-{clean_ver}-all-languages.zip");
    let download_url = format!("https://files.phpmyadmin.net/phpMyAdmin/{clean_ver}/{filename}");
    validate_allowed_download_url(&download_url)?;
    Ok(AvailableRuntimeOffer {
        offer_kind: "phpmyadmin".into(),
        display_name: format!("phpMyAdmin {clean_ver}"),
        id: format!("phpmyadmin-{clean_ver}"),
        version: clean_ver.to_string(),
        arch: "all".into(),
        filename,
        download_url,
        checksum_algorithm: ChecksumAlgorithm::Sha256,
        expected_checksum: sha,
        license: "GPLv2".into(),
        notes: "Official phpMyAdmin web interface served locally on 127.0.0.1 only.".into(),
    })
}

/// Fetches the latest stable phpMyAdmin release metadata and SHA-256 checksum from official HTTPS.
pub async fn fetch_phpmyadmin_latest() -> Result<AvailableRuntimeOffer, RuntimeError> {
    let client = build_http_client()?;
    let json_text = get_text_with_retry(
        &client,
        PHPMYADMIN_LATEST_JSON_URL,
        "phpMyAdmin version.json",
    )
    .await?;
    let val: serde_json::Value = serde_json::from_str(&json_text)
        .map_err(|e| RuntimeError::Validation(format!("Invalid phpMyAdmin version.json: {e}")))?;
    let version = val
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or(PHPMYADMIN_FALLBACK_VERSION)
        .trim()
        .to_string();
    let sha_url = format!(
        "https://files.phpmyadmin.net/phpMyAdmin/{version}/phpMyAdmin-{version}-all-languages.zip.sha256"
    );
    let sha_text = get_text_with_retry(&client, &sha_url, "phpMyAdmin SHA-256").await?;
    let sha = parse_sha256_sum_line(&sha_text).ok_or_else(|| {
        RuntimeError::Validation("Could not parse phpMyAdmin SHA-256 checksum.".into())
    })?;
    build_phpmyadmin_offer(&version, sha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_accepts_official_https_and_rejects_others() {
        assert!(
            validate_allowed_download_url(
                "https://windows.php.net/downloads/releases/php-8.4.5-nts-Win32-vs17-x64.zip"
            )
            .is_ok()
        );
        assert!(validate_allowed_download_url("https://getcomposer.org/versions").is_ok());
        assert!(validate_allowed_download_url("https://curl.se/ca/cacert.pem").is_ok());

        for bad in [
            "http://windows.php.net/downloads/releases/releases.json",
            "https://evil.example/php.zip",
            "https://windows.php.net.evil.com/a.zip",
            "file:///C:/Windows/System32/cmd.exe",
        ] {
            assert!(
                validate_allowed_download_url(bad).is_err(),
                "expected rejection for {bad}"
            );
        }
    }

    #[test]
    fn parses_php_releases_json_and_picks_nts_x64() {
        let sha = "a".repeat(64);
        let sample = format!(
            r#"{{
                "8.4": {{
                    "version": "8.4.5",
                    "nts-vs17-x64": {{
                        "zip": {{
                            "path": "php-8.4.5-nts-Win32-vs17-x64.zip",
                            "sha256": "{sha}"
                        }}
                    }}
                }}
            }}"#
        );
        let offer = parse_php_releases_json(&sample).unwrap();
        assert_eq!(offer.offer_kind, "php");
        assert_eq!(offer.version, "8.4.5");
        assert_eq!(offer.id, "php-8.4.5-nts");
        assert_eq!(offer.expected_checksum, sha);
        assert!(offer.download_url.starts_with(PHP_RELEASES_BASE_URL));
    }

    #[test]
    fn parses_composer_versions_json_and_sha256_sum() {
        let sample = r#"{
            "stable": [
                { "path": "/download/2.8.12/composer.phar", "version": "2.8.12", "min-php": 70205 }
            ]
        }"#;
        let (ver, dl, sum_url) = parse_composer_versions_json(sample).unwrap();
        assert_eq!(ver, "2.8.12");
        assert_eq!(dl, "https://getcomposer.org/download/2.8.12/composer.phar");
        assert_eq!(
            sum_url,
            "https://getcomposer.org/download/2.8.12/composer.phar.sha256sum"
        );

        let digest = "b".repeat(64);
        assert_eq!(
            parse_sha256_sum_line(&format!("{digest} *cacert.pem\n")),
            Some(digest.clone())
        );
        assert_eq!(parse_sha256_sum_line("not-a-hash"), None);
    }

    #[test]
    fn parses_runtime_filenames_for_one_click_import() {
        let php = crate::model::parse_runtime_filename("php-8.4.5-nts-Win32-vs17-x64.zip").unwrap();
        assert_eq!(php.kind, crate::model::RuntimeKind::Php);
        assert_eq!(php.version.as_deref(), Some("8.4.5"));
        assert_eq!(php.suggested_id, "php-8.4.5-nts");
        assert_eq!(php.is_nts, Some(true));

        let apache =
            crate::model::parse_runtime_filename("httpd-2.4.63-250207-win64-VS17.zip").unwrap();
        assert_eq!(apache.kind, crate::model::RuntimeKind::Apache);
        assert_eq!(apache.version.as_deref(), Some("2.4.63"));
        assert_eq!(apache.suggested_id, "apache-2.4.63");

        let mysql = crate::model::parse_runtime_filename("mysql-8.4.4-winx64.zip").unwrap();
        assert_eq!(mysql.kind, crate::model::RuntimeKind::Mysql);
        assert_eq!(mysql.version.as_deref(), Some("8.4.4"));
        assert_eq!(mysql.suggested_id, "mysql-8.4.4");

        let comp = crate::model::parse_runtime_filename("composer.phar").unwrap();
        assert_eq!(comp.kind, crate::model::RuntimeKind::Composer);
        assert_eq!(comp.suggested_id, "composer-local");

        assert!(crate::model::parse_runtime_filename("random-file.zip").is_none());
    }
}
