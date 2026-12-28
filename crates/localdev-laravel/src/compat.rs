use std::path::Path;

use localdev_apache::{ApacheBuildInfo, validate_fastcgi_integration};
use localdev_mysql::{DatabaseEngine, DatabaseVersion};
use localdev_php::{LARAVEL_EXTENSIONS, PhpBuildInfo};

use crate::model::{
    CompatibilityCheck, CompatibilityReport, CompatibilityStatus, ProjectDiscoveryReport,
};

/// Parses a semver-ish string (`^8.2`, `v12.4.1`, `8.3.*`, `8.2`) into `(major, minor, patch)`.
pub fn parse_semver_tuple(raw: &str) -> Option<(u32, u32, u32)> {
    let cleaned = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?
        .trim();
    if cleaned.is_empty() {
        return None;
    }
    let mut nums = Vec::new();
    for part in cleaned.split('.') {
        if matches!(part, "*" | "x" | "X") {
            break;
        }
        nums.push(part.parse::<u32>().ok()?);
    }
    if nums.is_empty() {
        return None;
    }
    Some((
        nums[0],
        *nums.get(1).unwrap_or(&0),
        *nums.get(2).unwrap_or(&0),
    ))
}

fn parse_partial_parts(raw: &str) -> Option<Vec<u32>> {
    let cleaned = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?
        .trim();
    if cleaned.is_empty() || matches!(cleaned, "*" | "x" | "X") {
        return Some(vec![]);
    }
    let mut nums = Vec::new();
    for part in cleaned.split('.') {
        if matches!(part, "*" | "x" | "X") {
            break;
        }
        nums.push(part.parse::<u32>().ok()?);
    }
    Some(nums)
}

fn matches_single_clause(clause: &str, actual: (u32, u32, u32)) -> Option<bool> {
    let c = clause.trim();
    if c.is_empty() || matches!(c, "*" | "x" | "X") {
        return Some(true);
    }
    if let Some(rest) = c.strip_prefix(">=") {
        let bound = parse_semver_tuple(rest)?;
        return Some(actual >= bound);
    }
    if let Some(rest) = c.strip_prefix("<=") {
        let parts = parse_partial_parts(rest)?;
        if parts.is_empty() {
            return Some(true);
        }
        let upper = match parts.len() {
            1 => (parts[0], u32::MAX, u32::MAX),
            2 => (parts[0], parts[1], u32::MAX),
            _ => (parts[0], parts[1], parts[2]),
        };
        return Some(actual <= upper);
    }
    if let Some(rest) = c.strip_prefix('>') {
        let bound = parse_semver_tuple(rest)?;
        return Some(actual > bound);
    }
    if let Some(rest) = c.strip_prefix('<') {
        let bound = parse_semver_tuple(rest)?;
        return Some(actual < bound);
    }
    if let Some(rest) = c.strip_prefix('=') {
        let bound = parse_semver_tuple(rest)?;
        return Some(actual == bound);
    }
    if let Some(rest) = c.strip_prefix('^') {
        let parts = parse_partial_parts(rest)?;
        let low = parse_semver_tuple(rest)?;
        let high = if parts.first().copied().unwrap_or(0) == 0 && parts.len() >= 2 {
            if parts[1] == 0 && parts.len() >= 3 {
                (0, 0, parts[2] + 1)
            } else {
                (0, parts[1] + 1, 0)
            }
        } else {
            (low.0 + 1, 0, 0)
        };
        return Some(actual >= low && actual < high);
    }
    if let Some(rest) = c.strip_prefix('~') {
        let parts = parse_partial_parts(rest)?;
        let low = parse_semver_tuple(rest)?;
        let high = match parts.len() {
            1 => (low.0 + 1, 0, 0),
            2 => (low.0 + 1, 0, 0),
            _ => (low.0, low.1 + 1, 0),
        };
        return Some(actual >= low && actual < high);
    }
    // Wildcard / exact (`8.3.*`, `8.2`, `8.3.1`).
    let parts = parse_partial_parts(c)?;
    Some(match parts.len() {
        0 => true,
        1 => actual.0 == parts[0],
        2 => actual.0 == parts[0] && actual.1 == parts[1],
        _ => actual == (parts[0], parts[1], parts[2]),
    })
}

/// Evaluates Composer-style PHP version constraints (`^8.2`, `>=8.2 <8.5`, `^8.2 || ^8.3`, `8.3.*`).
/// Returns `None` if the constraint string cannot be parsed safely.
pub fn matches_php_constraint(
    constraint: &str,
    major: u32,
    minor: u32,
    patch: u32,
) -> Option<bool> {
    let actual = (major, minor, patch);
    let normalized = constraint.replace("||", "|");
    let mut matched_any = false;
    let mut parsed_any_group = false;

    for or_group in normalized.split('|') {
        let g = or_group.trim();
        if g.is_empty() {
            continue;
        }
        parsed_any_group = true;
        // Split AND constraints by comma or whitespace, keeping operators glued to versions.
        let tokens: Vec<String> =
            g.split([',', ' '])
                .filter(|s| !s.is_empty())
                .fold(Vec::new(), |mut acc, tok| {
                    if matches!(tok, ">=" | "<=" | ">" | "<" | "=" | "^" | "~") {
                        acc.push(tok.to_string());
                    } else if let Some(last) = acc.last_mut()
                        && matches!(last.as_str(), ">=" | "<=" | ">" | "<" | "=" | "^" | "~")
                    {
                        last.push_str(tok);
                    } else {
                        acc.push(tok.to_string());
                    }
                    acc
                });
        let mut all_ok = true;
        for tok in tokens {
            if !matches_single_clause(&tok, actual)? {
                all_ok = false;
                break;
            }
        }
        if all_ok {
            matched_any = true;
        }
    }

    parsed_any_group.then_some(matched_any)
}

fn minimum_php_for_laravel_version(discovery: &ProjectDiscoveryReport) -> Option<(u32, u32)> {
    let raw = discovery
        .laravel_installed_version
        .as_deref()
        .or(discovery.laravel_requirement.as_deref())?;
    let digits: String = raw
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let major: u32 = digits.parse().ok()?;
    match major {
        13.. => Some((8, 3)),
        11..=12 => Some((8, 2)),
        10 => Some((8, 1)),
        9 => Some((8, 0)),
        _ => None,
    }
}

fn push_overall(current: &mut CompatibilityStatus, status: CompatibilityStatus) {
    if status > *current {
        *current = status;
    }
}

/// Evaluates compatibility of a discovered Laravel project against selected PHP, Composer,
/// Apache, and MySQL metadata. Read-only: never modifies PHP versions or project files.
pub fn evaluate_project_compatibility(
    discovery: &ProjectDiscoveryReport,
    php: Option<&PhpBuildInfo>,
    composer_version: Option<&str>,
    apache: Option<&ApacheBuildInfo>,
    fcgid_override: Option<&Path>,
    mysql_version: Option<&DatabaseVersion>,
) -> CompatibilityReport {
    let mut checks = Vec::new();
    let mut overall = CompatibilityStatus::Compatible;

    // 1. Laravel project validity.
    if discovery.is_laravel_project {
        let ver_label = discovery
            .laravel_installed_version
            .as_deref()
            .or(discovery.laravel_requirement.as_deref())
            .unwrap_or("detected");
        checks.push(CompatibilityCheck {
            id: "laravel_structure".into(),
            label: "Laravel Structure".into(),
            status: CompatibilityStatus::Compatible,
            message: format!("Valid Laravel project ({ver_label})."),
            remediation: None,
        });
    } else {
        let status = CompatibilityStatus::Incompatible;
        push_overall(&mut overall, status);
        checks.push(CompatibilityCheck {
            id: "laravel_structure".into(),
            label: "Laravel Structure".into(),
            status,
            message: discovery.issues.join(" "),
            remediation: Some(
                "Select a directory with valid composer.json (laravel/framework) and artisan."
                    .into(),
            ),
        });
    }

    // 2. PHP runtime version compatibility.
    match php {
        None => {
            let status = CompatibilityStatus::MissingRequirement;
            push_overall(&mut overall, status);
            checks.push(CompatibilityCheck {
                id: "php_version".into(),
                label: "PHP Version".into(),
                status,
                message: "No managed PHP runtime is selected for this project.".into(),
                remediation: Some("Import and select a managed PHP NTS x64 runtime.".into()),
            });
        }
        Some(p) => {
            let req = discovery
                .php_requirement
                .as_deref()
                .or(discovery.php_lock_requirement.as_deref());
            if let Some(constraint) = req {
                match matches_php_constraint(constraint, p.major, p.minor, p.patch) {
                    Some(true) => {
                        checks.push(CompatibilityCheck {
                            id: "php_version".into(),
                            label: "PHP Version".into(),
                            status: CompatibilityStatus::Compatible,
                            message: format!(
                                "PHP {} satisfies requirement '{constraint}'.",
                                p.version
                            ),
                            remediation: None,
                        });
                    }
                    Some(false) => {
                        let status = CompatibilityStatus::Incompatible;
                        push_overall(&mut overall, status);
                        checks.push(CompatibilityCheck {
                            id: "php_version".into(),
                            label: "PHP Version".into(),
                            status,
                            message: format!(
                                "PHP {} does not satisfy requirement '{constraint}'.",
                                p.version
                            ),
                            remediation: Some(
                                "Assign a compatible managed PHP runtime to this project.".into(),
                            ),
                        });
                    }
                    None => {
                        let status = CompatibilityStatus::Warning;
                        push_overall(&mut overall, status);
                        checks.push(CompatibilityCheck {
                            id: "php_version".into(),
                            label: "PHP Version".into(),
                            status,
                            message: format!(
                                "Could not parse PHP constraint '{constraint}' automatically (using PHP {}).",
                                p.version
                            ),
                            remediation: Some("Verify PHP compatibility with Composer validate.".into()),
                        });
                    }
                }
            } else if let Some((min_maj, min_min)) = minimum_php_for_laravel_version(discovery) {
                let ok = (p.major, p.minor) >= (min_maj, min_min);
                let status = if ok {
                    CompatibilityStatus::Compatible
                } else {
                    CompatibilityStatus::Incompatible
                };
                push_overall(&mut overall, status);
                checks.push(CompatibilityCheck {
                    id: "php_version".into(),
                    label: "PHP Version".into(),
                    status,
                    message: if ok {
                        format!(
                            "PHP {} meets Laravel baseline >= {min_maj}.{min_min}.",
                            p.version
                        )
                    } else {
                        format!(
                            "PHP {} is below Laravel baseline >= {min_maj}.{min_min}.",
                            p.version
                        )
                    },
                    remediation: (!ok)
                        .then(|| format!("Select PHP {min_maj}.{min_min}+ for this project.")),
                });
            }

            // 3. Required PHP extensions (Laravel matrix + composer.json `ext-*`).
            let enabled: Vec<String> = p
                .enabled_extensions
                .iter()
                .map(|e| e.to_ascii_lowercase())
                .collect();
            let dlls: Vec<String> = p
                .available_extension_dlls
                .iter()
                .map(|d| d.to_ascii_lowercase())
                .collect();

            let mut required: Vec<String> = LARAVEL_EXTENSIONS
                .iter()
                .filter(|(_, _, is_req)| *is_req)
                .map(|(name, _, _)| (*name).to_string())
                .collect();
            for ext in &discovery.required_extensions {
                if !required.contains(ext) {
                    required.push(ext.clone());
                }
            }
            let mut missing_dll = Vec::new();
            let mut disabled_but_present = Vec::new();
            for ext in required {
                if enabled.contains(&ext) {
                    continue;
                }
                let expected_dll = format!("php_{ext}.dll");
                if dlls.contains(&expected_dll) {
                    disabled_but_present.push(ext);
                } else {
                    missing_dll.push(ext);
                }
            }

            if !missing_dll.is_empty() {
                let status = CompatibilityStatus::MissingRequirement;
                push_overall(&mut overall, status);
                checks.push(CompatibilityCheck {
                    id: "php_extensions".into(),
                    label: "PHP Extensions".into(),
                    status,
                    message: format!("Missing PHP extension DLL(s): {}.", missing_dll.join(", ")),
                    remediation: Some(
                        "Verify the selected PHP runtime package includes the required extensions."
                            .into(),
                    ),
                });
            } else if !disabled_but_present.is_empty() {
                let status = CompatibilityStatus::MissingRequirement;
                push_overall(&mut overall, status);
                checks.push(CompatibilityCheck {
                    id: "php_extensions".into(),
                    label: "PHP Extensions".into(),
                    status,
                    message: format!(
                        "Required extension(s) disabled in php.ini (DLL present): {}.",
                        disabled_but_present.join(", ")
                    ),
                    remediation: Some(
                        "Enable these extensions in the runtime's shared managed php.ini (Runtimes → PHP)."
                            .into(),
                    ),
                });
            } else {
                checks.push(CompatibilityCheck {
                    id: "php_extensions".into(),
                    label: "PHP Extensions".into(),
                    status: CompatibilityStatus::Compatible,
                    message: "All required Laravel and composer.json PHP extensions are enabled."
                        .into(),
                    remediation: None,
                });
            }

            // 4. Apache + mod_fcgid FastCGI compatibility (reuses `localdev-apache`).
            if let Some(ap) = apache {
                let fc = validate_fastcgi_integration(ap, fcgid_override, p);
                if fc.compatible {
                    checks.push(CompatibilityCheck {
                        id: "apache_fastcgi".into(),
                        label: "Apache FastCGI".into(),
                        status: CompatibilityStatus::Compatible,
                        message: format!(
                            "Apache {} + mod_fcgid + PHP {} NTS x64 compatible.",
                            ap.version, p.version
                        ),
                        remediation: None,
                    });
                } else {
                    let status = CompatibilityStatus::Incompatible;
                    push_overall(&mut overall, status);
                    checks.push(CompatibilityCheck {
                        id: "apache_fastcgi".into(),
                        label: "Apache FastCGI".into(),
                        status,
                        message: fc.errors.join(" "),
                        remediation: Some(
                            "Select a PHP Non-Thread-Safe (NTS) x64 runtime with php-cgi.exe and matching mod_fcgid.so."
                                .into(),
                        ),
                    });
                }
            }
        }
    }

    // 5. Composer runtime requirement check.
    if let Some(comp_ver) = composer_version {
        let status = if comp_ver.starts_with("2.") {
            CompatibilityStatus::Compatible
        } else {
            CompatibilityStatus::Warning
        };
        push_overall(&mut overall, status);
        checks.push(CompatibilityCheck {
            id: "composer_runtime".into(),
            label: "Composer".into(),
            status,
            message: format!("Composer {comp_ver} available."),
            remediation: (!comp_ver.starts_with("2."))
                .then(|| "Composer 2.x is recommended for modern Laravel projects.".into()),
        });
    } else if !discovery.has_vendor_autoload {
        let status = CompatibilityStatus::MissingRequirement;
        push_overall(&mut overall, status);
        checks.push(CompatibilityCheck {
            id: "composer_runtime".into(),
            label: "Composer".into(),
            status,
            message: "vendor/autoload.php is missing and no managed Composer runtime is selected."
                .into(),
            remediation: Some("Install/select Composer under Runtimes → Composer.".into()),
        });
    }

    // 6. Apache DocumentRoot check.
    if discovery.apache_docroot_compatible {
        checks.push(CompatibilityCheck {
            id: "apache_docroot".into(),
            label: "Apache DocumentRoot".into(),
            status: CompatibilityStatus::Compatible,
            message: discovery
                .apache_docroot_note
                .clone()
                .unwrap_or_else(|| "public/ is ready.".into()),
            remediation: None,
        });
    } else {
        let status = CompatibilityStatus::MissingRequirement;
        push_overall(&mut overall, status);
        checks.push(CompatibilityCheck {
            id: "apache_docroot".into(),
            label: "Apache DocumentRoot".into(),
            status,
            message: discovery
                .apache_docroot_note
                .clone()
                .unwrap_or_else(|| "public/ document root is unavailable.".into()),
            remediation: Some("Ensure the project contains a valid public/index.php.".into()),
        });
    }

    // 7. MySQL compatibility when project configures MySQL/MariaDB.
    if discovery.database.is_mysql_like {
        match mysql_version {
            Some(v) => {
                if v.is_lts && v.major == 8 && v.minor == 4 {
                    checks.push(CompatibilityCheck {
                        id: "mysql_compat".into(),
                        label: "MySQL Compatibility".into(),
                        status: CompatibilityStatus::Compatible,
                        message: format!("MySQL {} LTS is compatible with Laravel.", v.raw),
                        remediation: None,
                    });
                } else {
                    let status = CompatibilityStatus::Warning;
                    push_overall(&mut overall, status);
                    checks.push(CompatibilityCheck {
                        id: "mysql_compat".into(),
                        label: "MySQL Compatibility".into(),
                        status,
                        message: format!(
                            "Detected database version {}; LocalDev Studio targets MySQL 8.4 LTS.",
                            v.raw
                        ),
                        remediation: Some(
                            "Verify connection and SQL mode compatibility on MySQL 8.4 LTS.".into(),
                        ),
                    });
                }
            }
            None => {
                let status = CompatibilityStatus::Warning;
                push_overall(&mut overall, status);
                checks.push(CompatibilityCheck {
                    id: "mysql_compat".into(),
                    label: "MySQL Compatibility".into(),
                    status,
                    message:
                        "Project expects MySQL, but no managed MySQL 8.4 LTS instance is selected."
                            .into(),
                    remediation: Some(
                        "Create/select a managed MySQL 8.4 LTS instance before running migrations."
                            .into(),
                    ),
                });
            }
        }
    }

    let _ = DatabaseEngine::MySql;

    CompatibilityReport {
        overall,
        php_runtime_id: php.and_then(|p| p.runtime_id.clone()),
        php_version: php.map(|p| p.version.clone()),
        checks,
    }
}
