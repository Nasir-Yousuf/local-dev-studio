use std::path::{Path, PathBuf};

use localdev_core::paths::is_reparse_point;
use localdev_core::{ApiError, ErrorCode};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ManifestDatabaseKind {
    Sqlite,
    Mysql,
}

/// Strictly declarative team environment manifest (`localdev.yml` / JSON).
/// Zero shell commands, zero scripts, zero executable hooks allowed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamEnvManifest {
    pub schema: u32,
    pub php_version: String,
    #[serde(default)]
    pub required_extensions: Vec<String>,
    pub database: ManifestDatabaseKind,
    pub domain_suffix: String,
}

impl TeamEnvManifest {
    pub fn validate(&self) -> Result<(), ApiError> {
        if self.schema != 1 {
            return Err(ApiError::new(
                ErrorCode::ValidationFailed,
                format!(
                    "Unsupported manifest schema version {} (expected 1).",
                    self.schema
                ),
            ));
        }
        let ver = self.php_version.trim();
        if ver.is_empty()
            || !ver
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.' || c == '*')
        {
            return Err(ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Invalid php_version '{ver}' in localdev.yml."),
            ));
        }
        for ext in &self.required_extensions {
            if ext.is_empty() || !ext.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(ApiError::new(
                    ErrorCode::ValidationFailed,
                    format!("Invalid extension name '{ext}' in localdev.yml."),
                ));
            }
        }
        if self.domain_suffix != ".test" {
            return Err(ApiError::new(
                ErrorCode::ValidationFailed,
                "domain_suffix must strictly be '.test' (RFC 2606).",
            ));
        }
        Ok(())
    }

    pub fn to_yaml(&self) -> String {
        let mut out = format!(
            "# LocalDev Studio Team Environment Manifest (strictly declarative — no scripts)\n\
schema: {}\n\
php_version: \"{}\"\n\
database: {}\n\
domain_suffix: \"{}\"\n",
            self.schema,
            self.php_version,
            match self.database {
                ManifestDatabaseKind::Sqlite => "sqlite",
                ManifestDatabaseKind::Mysql => "mysql",
            },
            self.domain_suffix
        );
        if self.required_extensions.is_empty() {
            out.push_str("required_extensions: []\n");
        } else {
            out.push_str("required_extensions:\n");
            for ext in &self.required_extensions {
                out.push_str(&format!("  - {ext}\n"));
            }
        }
        out
    }
}

/// Parses a `TeamEnvManifest` from JSON or a strict, safe flat YAML subset.
/// Rejects unknown keys, script/command fields, anchors (`&`), aliases (`*`), and tags (`!`).
pub fn parse_manifest_str(raw: &str) -> Result<TeamEnvManifest, ApiError> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Manifest content is empty.",
        ));
    }
    if trimmed.starts_with('{') {
        let m: TeamEnvManifest = serde_json::from_str(trimmed).map_err(|e| {
            ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Invalid JSON manifest: {e}"),
            )
        })?;
        m.validate()?;
        return Ok(m);
    }

    let mut schema: Option<u32> = None;
    let mut php_version: Option<String> = None;
    let mut database: Option<ManifestDatabaseKind> = None;
    let mut domain_suffix: Option<String> = None;
    let mut extensions: Vec<String> = Vec::new();
    let mut in_ext_list = false;

    for (idx, raw_line) in trimmed.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.contains('&') || line.contains('!') || line.starts_with("* ") {
            return Err(ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Disallowed YAML anchor/alias/tag on line {line_no}."),
            ));
        }
        if in_ext_list && let Some(item) = line.strip_prefix("- ") {
            let val = item.trim().trim_matches('"').trim_matches('\'');
            extensions.push(val.to_string());
            continue;
        }
        in_ext_list = false;
        let Some((k, v)) = line.split_once(':') else {
            return Err(ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Invalid YAML syntax on line {line_no}: '{line}'."),
            ));
        };
        let key = k.trim();
        let val = v.trim().trim_matches('"').trim_matches('\'');
        match key {
            "schema" => {
                schema = Some(val.parse::<u32>().map_err(|_| {
                    ApiError::new(
                        ErrorCode::ValidationFailed,
                        format!("Invalid integer for 'schema' on line {line_no}."),
                    )
                })?);
            }
            "php_version" => php_version = Some(val.to_string()),
            "database" => {
                database = Some(match val.to_ascii_lowercase().as_str() {
                    "sqlite" => ManifestDatabaseKind::Sqlite,
                    "mysql" => ManifestDatabaseKind::Mysql,
                    other => {
                        return Err(ApiError::new(
                            ErrorCode::ValidationFailed,
                            format!("Unsupported database '{other}' (expected sqlite or mysql)."),
                        ));
                    }
                });
            }
            "domain_suffix" => domain_suffix = Some(val.to_string()),
            "required_extensions" => {
                if val == "[]" {
                    extensions.clear();
                } else if val.is_empty() {
                    in_ext_list = true;
                } else {
                    return Err(ApiError::new(
                        ErrorCode::ValidationFailed,
                        format!("Use a YAML list or [] for required_extensions on line {line_no}."),
                    ));
                }
            }
            other => {
                return Err(ApiError::new(
                    ErrorCode::ValidationFailed,
                    format!(
                        "Disallowed or unknown key '{other}' on line {line_no}. Scripts and shell commands are strictly forbidden in localdev.yml."
                    ),
                ));
            }
        }
    }

    let manifest = TeamEnvManifest {
        schema: schema.ok_or_else(|| {
            ApiError::new(
                ErrorCode::ValidationFailed,
                "Missing required field 'schema'.",
            )
        })?,
        php_version: php_version.ok_or_else(|| {
            ApiError::new(
                ErrorCode::ValidationFailed,
                "Missing required field 'php_version'.",
            )
        })?,
        required_extensions: extensions,
        database: database.ok_or_else(|| {
            ApiError::new(
                ErrorCode::ValidationFailed,
                "Missing required field 'database'.",
            )
        })?,
        domain_suffix: domain_suffix.unwrap_or_else(|| ".test".into()),
    };
    manifest.validate()?;
    Ok(manifest)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedManifest {
    pub path: String,
    pub manifest: Option<TeamEnvManifest>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestApplyReport {
    pub applied_items: Vec<String>,
    pub warnings: Vec<String>,
    pub assigned_php_runtime_id: Option<String>,
}

pub fn detect_manifest_file(project_root: &Path) -> Option<PathBuf> {
    for name in ["localdev.yml", "localdev.yaml", "localdev.json"] {
        let candidate = project_root.join(name);
        if candidate.symlink_metadata().is_ok() && candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn read_manifest_file(path: &Path) -> Result<TeamEnvManifest, ApiError> {
    if !path.is_file() {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("Manifest file not found: {}", path.display()),
        ));
    }
    if is_reparse_point(path).map_err(ApiError::from)? {
        return Err(ApiError::new(
            ErrorCode::PathOutsideBoundary,
            "Refused to read symlink or reparse-point manifest file.",
        ));
    }
    let raw = std::fs::read_to_string(path).map_err(|e| {
        ApiError::new(ErrorCode::IoError, "Failed to read localdev.yml.").with_detail(e.to_string())
    })?;
    parse_manifest_str(&raw)
}

pub fn php_version_matches(requested: &str, installed: &str) -> bool {
    let req = requested.trim().trim_end_matches('*').trim_end_matches('.');
    if req.is_empty() {
        return false;
    }
    let inst = installed.trim();
    inst == req || inst.starts_with(&format!("{req}."))
}

pub fn export_manifest_file(
    project_root: &Path,
    manifest: &TeamEnvManifest,
) -> Result<String, ApiError> {
    manifest.validate()?;
    if !project_root.is_dir() {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            "Project directory does not exist.",
        ));
    }
    let target = project_root.join("localdev.yml");
    if target.symlink_metadata().is_ok() && is_reparse_point(&target).map_err(ApiError::from)? {
        return Err(ApiError::new(
            ErrorCode::PathOutsideBoundary,
            "Refused to overwrite symlink localdev.yml.",
        ));
    }
    std::fs::write(&target, manifest.to_yaml()).map_err(|e| {
        ApiError::new(ErrorCode::IoError, "Failed to write localdev.yml.")
            .with_detail(e.to_string())
    })?;
    Ok(target.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_safe_yaml_and_json_and_rejects_scripts() {
        let m = TeamEnvManifest {
            schema: 1,
            php_version: "8.4".into(),
            required_extensions: vec!["mbstring".into(), "pdo_sqlite".into()],
            database: ManifestDatabaseKind::Sqlite,
            domain_suffix: ".test".into(),
        };
        let yaml = m.to_yaml();
        let parsed = parse_manifest_str(&yaml).unwrap();
        assert_eq!(parsed, m);

        let json = serde_json::to_string(&m).unwrap();
        assert_eq!(parse_manifest_str(&json).unwrap(), m);

        assert!(
            parse_manifest_str("schema: 1\nphp_version: 8.4\ndatabase: sqlite\nscripts: echo hi\n")
                .is_err()
        );
        assert!(
            parse_manifest_str(
                "schema: 1\nphp_version: 8.4\ndatabase: sqlite\ndomain_suffix: .com\n"
            )
            .is_err()
        );
        assert!(parse_manifest_str("{\"schema\":1,\"php_version\":\"8.4\",\"database\":\"sqlite\",\"domain_suffix\":\".test\",\"command\":\"dir\"}").is_err());
        assert!(parse_manifest_str("schema: 1\nphp_version: \"8.4\"\ndatabase: sqlite\ndomain_suffix: \".test\"\nfoo: &anchor bar\n").is_err());
        assert!(php_version_matches("8.4", "8.4.29"));
        assert!(php_version_matches("8.4.*", "8.4.12"));
        assert!(!php_version_matches("8.3", "8.4.29"));
    }
}
