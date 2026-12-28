use crate::error::DomainError;
use crate::model::{
    HELPER_REQUEST_SCHEMA_VERSION, HelperOperation, HelperRequest, HostsEntry, MAX_MANAGED_ENTRIES,
};
use chrono::{DateTime, Utc};

/// Allowed IP mappings inside LocalDev Studio's managed hosts block.
pub const ALLOWED_LOOPBACK_IPS: &[&str] = &["127.0.0.1", "::1"];

/// Strictly validates a local development domain name under RFC 2606 `.test`.
///
/// Rejects:
/// - non-`.test` TLDs (e.g. `.com`, `.dev`, `.local`, `localhost`)
/// - wildcards (`*.test`), IP literals, ports, schemes, paths, whitespace, underscores
/// - leading/trailing dots or hyphens, empty or >63-char labels, >253-char total
/// - any non-ASCII or control/newline characters
pub fn validate_local_domain(raw: &str) -> Result<String, DomainError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DomainError::InvalidDomain(
            "Domain name cannot be empty.".into(),
        ));
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(DomainError::InvalidDomain(format!(
            "Domain '{raw}' cannot contain whitespace or control characters."
        )));
    }
    if !trimmed.is_ascii() {
        return Err(DomainError::InvalidDomain(format!(
            "Domain '{raw}' must use ASCII characters only (punycode/non-ASCII rejected in v1.0)."
        )));
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.len() > 253 {
        return Err(DomainError::InvalidDomain(format!(
            "Domain '{raw}' exceeds 253 characters."
        )));
    }
    if lower.starts_with('.') || lower.ends_with('.') || lower.contains("..") {
        return Err(DomainError::InvalidDomain(format!(
            "Domain '{raw}' has malformed dots."
        )));
    }
    if !lower.ends_with(".test") || lower == ".test" || lower == "test" {
        return Err(DomainError::InvalidDomain(format!(
            "Domain '{raw}' must be a subdomain of RFC 2606 '.test' (e.g. 'myapp.test')."
        )));
    }

    let labels: Vec<&str> = lower.split('.').collect();
    if labels.len() < 2 {
        return Err(DomainError::InvalidDomain(format!(
            "Domain '{raw}' must include at least one label before '.test'."
        )));
    }
    for label in &labels {
        if label.is_empty() || label.len() > 63 {
            return Err(DomainError::InvalidDomain(format!(
                "Domain '{raw}' contains an empty or >63-character label."
            )));
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Err(DomainError::InvalidDomain(format!(
                "Label '{label}' in '{raw}' cannot start or end with '-'."
            )));
        }
        if !label
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(DomainError::InvalidDomain(format!(
                "Label '{label}' in '{raw}' contains disallowed characters."
            )));
        }
    }

    Ok(lower)
}

/// Strictly validates a hosts entry IP against the loopback-only allow-list (`127.0.0.1` / `::1`).
pub fn validate_loopback_ip(raw: &str) -> Result<String, DomainError> {
    let trimmed = raw.trim();
    if ALLOWED_LOOPBACK_IPS.contains(&trimmed) {
        Ok(trimmed.to_string())
    } else {
        Err(DomainError::InvalidIp(format!(
            "IP '{raw}' is not allowed. LocalDev Studio only permits '127.0.0.1' or '::1'."
        )))
    }
}

/// Validates and normalizes a `HostsEntry`.
pub fn validate_hosts_entry(entry: &HostsEntry) -> Result<HostsEntry, DomainError> {
    Ok(HostsEntry {
        ip: validate_loopback_ip(&entry.ip)?,
        domain: validate_local_domain(&entry.domain)?,
    })
}

/// Validates a full SHA-256 hex digest string (exactly 64 ASCII hex chars).
pub fn validate_sha256_hex(hex: &str, label: &str) -> Result<String, DomainError> {
    let trimmed = hex.trim();
    if trimmed.len() != 64 || !trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(DomainError::InvalidRequest(format!(
            "{label} must be a 64-character hexadecimal SHA-256 digest."
        )));
    }
    Ok(trimmed.to_ascii_lowercase())
}

/// Independently validates an entire `HelperRequest` payload against all security invariants.
/// Called by both the unelevated client and the elevated `localdev-helper.exe`.
pub fn validate_helper_request(
    req: &HelperRequest,
    now: DateTime<Utc>,
) -> Result<Vec<HostsEntry>, DomainError> {
    if req.schema != HELPER_REQUEST_SCHEMA_VERSION {
        return Err(DomainError::InvalidRequest(format!(
            "Unsupported request schema version {} (expected {HELPER_REQUEST_SCHEMA_VERSION}).",
            req.schema
        )));
    }
    if req.nonce.trim().len() < 8 || req.nonce.len() > 128 {
        return Err(DomainError::InvalidRequest("Invalid request nonce.".into()));
    }
    let created = DateTime::parse_from_rfc3339(&req.created_at)
        .map_err(|_| DomainError::InvalidRequest("Invalid created_at timestamp.".into()))?
        .with_timezone(&Utc);
    let expires = DateTime::parse_from_rfc3339(&req.expires_at)
        .map_err(|_| DomainError::InvalidRequest("Invalid expires_at timestamp.".into()))?
        .with_timezone(&Utc);
    if expires <= created {
        return Err(DomainError::InvalidRequest(
            "Request expires_at must be after created_at.".into(),
        ));
    }
    if now > expires {
        return Err(DomainError::InvalidRequest(
            "Hosts helper request has expired. Please preview and confirm again.".into(),
        ));
    }
    if (expires - created).num_seconds() > 300 {
        return Err(DomainError::InvalidRequest(
            "Request validity window exceeds maximum allowed duration (300 s).".into(),
        ));
    }

    validate_sha256_hex(&req.expected_hosts_sha256, "expected_hosts_sha256")?;

    if req.entries.len() > MAX_MANAGED_ENTRIES {
        return Err(DomainError::TooManyEntries {
            max: MAX_MANAGED_ENTRIES,
        });
    }

    if req.operation == HelperOperation::RemoveManagedHosts && !req.entries.is_empty() {
        return Err(DomainError::InvalidRequest(
            "remove_managed_hosts must have an empty entries list.".into(),
        ));
    }

    let mut normalized = Vec::with_capacity(req.entries.len());
    for entry in &req.entries {
        normalized.push(validate_hosts_entry(entry)?);
    }
    normalized.sort();
    normalized.dedup();
    Ok(normalized)
}
