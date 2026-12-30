use localdev_core::ApiError;
use localdev_runtime::{fetch_composer_latest, fetch_php_latest_nts_x64, fetch_phpmyadmin_latest};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeUpdateItem {
    pub kind: String,
    pub installed_version: Option<String>,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeUpdateReport {
    pub checked_at: String,
    pub items: Vec<RuntimeUpdateItem>,
}

pub fn parse_numeric_version(raw: &str) -> Vec<u64> {
    raw.trim()
        .trim_start_matches(['v', 'V'])
        .split(['.', '-', '+'])
        .take_while(|seg| seg.bytes().all(|b| b.is_ascii_digit()) && !seg.is_empty())
        .filter_map(|seg| seg.parse::<u64>().ok())
        .collect()
}

pub fn is_version_newer(latest: &str, installed: &str) -> bool {
    let a = parse_numeric_version(latest);
    let b = parse_numeric_version(installed);
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let max_len = a.len().max(b.len());
    for i in 0..max_len {
        let av = *a.get(i).unwrap_or(&0);
        let bv = *b.get(i).unwrap_or(&0);
        if av != bv {
            return av > bv;
        }
    }
    false
}

/// Strictly read-only update check against allowlisted HTTPS feeds (`windows.php.net`,
/// `getcomposer.org`, `www.phpmyadmin.net`). Never downloads or auto-updates binaries.
pub async fn check_runtime_updates(
    installed_php: Option<String>,
    installed_composer: Option<String>,
    installed_pma: Option<String>,
) -> Result<RuntimeUpdateReport, ApiError> {
    let (php_res, comp_res, pma_res) = tokio::join!(
        fetch_php_latest_nts_x64(),
        fetch_composer_latest(),
        fetch_phpmyadmin_latest(),
    );

    let build_item = |kind: &str,
                      installed: Option<String>,
                      fetched: Result<
        localdev_runtime::AvailableRuntimeOffer,
        localdev_runtime::RuntimeError,
    >| {
        match fetched {
            Ok(offer) => {
                let newer = installed
                    .as_deref()
                    .is_some_and(|cur| is_version_newer(&offer.version, cur));
                RuntimeUpdateItem {
                    kind: kind.into(),
                    installed_version: installed.clone(),
                    latest_version: Some(offer.version.clone()),
                    update_available: newer,
                    detail: if newer {
                        format!(
                            "Update available: {} → {} (manual upgrade only).",
                            installed.unwrap_or_default(),
                            offer.version
                        )
                    } else if installed.is_some() {
                        format!("Up to date ({}).", offer.version)
                    } else {
                        format!("Latest official release: {}.", offer.version)
                    },
                }
            }
            Err(e) => RuntimeUpdateItem {
                kind: kind.into(),
                installed_version: installed,
                latest_version: None,
                update_available: false,
                detail: format!("Could not check updates: {e}"),
            },
        }
    };

    Ok(RuntimeUpdateReport {
        checked_at: chrono::Utc::now().to_rfc3339(),
        items: vec![
            build_item("php", installed_php, php_res),
            build_item("composer", installed_composer, comp_res),
            build_item("phpmyadmin", installed_pma, pma_res),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_patch_versions_accurately() {
        assert!(is_version_newer("8.4.30", "8.4.29"));
        assert!(is_version_newer("2.12.0", "2.11.4"));
        assert!(is_version_newer("5.2.3", "5.2.2"));
        assert!(!is_version_newer("8.4.29", "8.4.29"));
        assert!(!is_version_newer("8.4.28", "8.4.29"));
        assert!(!is_version_newer("invalid", "8.4.29"));
    }
}
