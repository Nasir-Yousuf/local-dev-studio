use std::collections::BTreeSet;

use crate::error::DomainError;
use crate::hosts_parser::{compute_bytes_sha256, parse_hosts_bytes, render_hosts_bytes};
use crate::model::{
    ConflictKind, DiffLineKind, HostsConflict, HostsDiffLine, HostsDiffPreview, HostsEntry,
    MANAGED_BLOCK_END, MANAGED_BLOCK_START,
};
use crate::validate::validate_hosts_entry;

/// Detects conflicts between desired managed `*.test` entries and existing unmanaged entries
/// outside LocalDev Studio's marker block. Never modifies or removes external entries.
pub fn detect_external_conflicts(
    raw_hosts: &[u8],
    desired_entries: &[HostsEntry],
) -> Result<Vec<HostsConflict>, DomainError> {
    let parsed = parse_hosts_bytes(raw_hosts)?;
    let desired_domains: BTreeSet<String> = desired_entries
        .iter()
        .map(|e| e.domain.to_ascii_lowercase())
        .collect();

    let mut conflicts = Vec::new();
    for ext in parsed.external_entries {
        if desired_domains.contains(&ext.domain) {
            let kind = if ext.is_loopback {
                ConflictKind::ExternalLoopback
            } else {
                ConflictKind::ExternalNonLoopback
            };
            let detail = match kind {
                ConflictKind::ExternalLoopback => format!(
                    "Line {} already maps '{}' to loopback '{}' outside LocalDev's managed block.",
                    ext.line_number, ext.domain, ext.ip
                ),
                ConflictKind::ExternalNonLoopback => format!(
                    "Line {} already maps '{}' to non-loopback '{}' outside LocalDev's managed block.",
                    ext.line_number, ext.domain, ext.ip
                ),
            };
            conflicts.push(HostsConflict {
                domain: ext.domain,
                existing_ip: ext.ip,
                line_number: ext.line_number,
                kind,
                detail,
            });
        }
    }
    Ok(conflicts)
}

/// Builds a deterministic, read-only diff preview of changes to LocalDev's managed hosts block.
/// Strictly validates every desired entry and refuses malformed marker blocks.
pub fn build_hosts_diff_preview(
    raw_hosts: &[u8],
    desired_entries: &[HostsEntry],
) -> Result<HostsDiffPreview, DomainError> {
    let parsed = parse_hosts_bytes(raw_hosts)?;
    let mut normalized: Vec<HostsEntry> = Vec::with_capacity(desired_entries.len());
    for entry in desired_entries {
        normalized.push(validate_hosts_entry(entry)?);
    }
    normalized.sort();
    normalized.dedup();

    let conflicts = detect_external_conflicts(raw_hosts, &normalized)?;
    let candidate_bytes = render_hosts_bytes(&parsed, &normalized)?;
    let candidate_sha256 = compute_bytes_sha256(&candidate_bytes);

    let current_set: BTreeSet<HostsEntry> = parsed.managed_entries.iter().cloned().collect();
    let desired_set: BTreeSet<HostsEntry> = normalized.iter().cloned().collect();

    let added: Vec<HostsEntry> = desired_set.difference(&current_set).cloned().collect();
    let removed: Vec<HostsEntry> = current_set.difference(&desired_set).cloned().collect();
    let has_changes = !added.is_empty()
        || !removed.is_empty()
        || (parsed.has_managed_block && normalized.is_empty());

    let mut diff_lines = Vec::new();
    if has_changes {
        diff_lines.push(HostsDiffLine {
            kind: DiffLineKind::Context,
            text: MANAGED_BLOCK_START.to_string(),
        });
        for r in &removed {
            diff_lines.push(HostsDiffLine {
                kind: DiffLineKind::Remove,
                text: format!("{} {}", r.ip, r.domain),
            });
        }
        for e in current_set.intersection(&desired_set) {
            diff_lines.push(HostsDiffLine {
                kind: DiffLineKind::Context,
                text: format!("{} {}", e.ip, e.domain),
            });
        }
        for a in &added {
            diff_lines.push(HostsDiffLine {
                kind: DiffLineKind::Add,
                text: format!("{} {}", a.ip, a.domain),
            });
        }
        diff_lines.push(HostsDiffLine {
            kind: DiffLineKind::Context,
            text: MANAGED_BLOCK_END.to_string(),
        });
    }

    let can_apply = has_changes && conflicts.is_empty();

    Ok(HostsDiffPreview {
        has_changes,
        expected_hosts_sha256: parsed.sha256,
        candidate_hosts_sha256: candidate_sha256,
        current_managed_entries: parsed.managed_entries,
        desired_managed_entries: normalized,
        added,
        removed,
        conflicts,
        diff_lines,
        can_apply,
    })
}
