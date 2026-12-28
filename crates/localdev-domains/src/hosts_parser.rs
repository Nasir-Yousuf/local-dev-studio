use sha2::{Digest, Sha256};

use crate::error::DomainError;
use crate::model::{
    ExternalHostsEntry, HostsEntry, MANAGED_BLOCK_END, MANAGED_BLOCK_START, MAX_MANAGED_ENTRIES,
};
use crate::validate::{validate_hosts_entry, validate_local_domain};

/// Lossless byte-level parse of a Windows `hosts` file.
/// Bytes outside the managed marker block (`prefix_bytes`, `suffix_bytes`) are kept verbatim
/// so comments, tabs, encodings (including UTF-8 BOM / legacy ANSI), and line endings never drift.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedHosts {
    pub has_bom: bool,
    pub eol: &'static str,
    pub has_managed_block: bool,
    pub prefix_bytes: Vec<u8>,
    pub suffix_bytes: Vec<u8>,
    pub managed_entries: Vec<HostsEntry>,
    pub external_entries: Vec<ExternalHostsEntry>,
    pub sha256: String,
}

pub fn compute_bytes_sha256(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn detect_eol(bytes: &[u8]) -> &'static str {
    let crlf = bytes.windows(2).filter(|w| *w == b"\r\n").count();
    let lf = bytes.iter().filter(|b| **b == b'\n').count();
    if crlf > 0 || lf == 0 { "\r\n" } else { "\n" }
}

fn strip_line_eol(line: &[u8]) -> &[u8] {
    let s = line.strip_suffix(b"\n").unwrap_or(line);
    s.strip_suffix(b"\r").unwrap_or(s)
}

fn is_loopback_ip(ip: &str) -> bool {
    matches!(ip, "127.0.0.1" | "::1")
}

fn parse_external_line(raw_line: &[u8], line_number: usize, out: &mut Vec<ExternalHostsEntry>) {
    let text = String::from_utf8_lossy(strip_line_eol(raw_line));
    let body = text.split('#').next().unwrap_or("").trim();
    if body.is_empty() {
        return;
    }
    let mut parts = body.split_whitespace();
    let Some(ip) = parts.next() else {
        return;
    };
    let loopback = is_loopback_ip(ip);
    for host in parts {
        out.push(ExternalHostsEntry {
            line_number,
            ip: ip.to_string(),
            domain: host.to_ascii_lowercase(),
            is_loopback: loopback,
        });
    }
}

/// Parses raw `hosts` bytes losslessly and validates managed block marker integrity.
/// Refuses duplicate, inverted, or unclosed LocalDev marker lines.
pub fn parse_hosts_bytes(raw: &[u8]) -> Result<ParsedHosts, DomainError> {
    let sha256 = compute_bytes_sha256(raw);
    let has_bom = raw.starts_with(b"\xEF\xBB\xBF");
    let eol = detect_eol(raw);

    let mut start_indices = Vec::new();
    let mut end_indices = Vec::new();
    let mut line_spans: Vec<(usize, usize)> = Vec::new();

    let mut offset = 0usize;
    while offset < raw.len() {
        let next_nl = raw[offset..]
            .iter()
            .position(|b| *b == b'\n')
            .map(|rel| offset + rel + 1)
            .unwrap_or(raw.len());
        let line = &raw[offset..next_nl];
        let trimmed = String::from_utf8_lossy(strip_line_eol(line))
            .trim()
            .to_string();
        if trimmed == MANAGED_BLOCK_START {
            start_indices.push(line_spans.len());
        } else if trimmed == MANAGED_BLOCK_END {
            end_indices.push(line_spans.len());
        }
        line_spans.push((offset, next_nl));
        offset = next_nl;
    }

    if start_indices.len() > 1 || end_indices.len() > 1 {
        return Err(DomainError::MalformedMarkers(
            "Multiple LocalDev Studio marker lines found in hosts file.".into(),
        ));
    }
    if start_indices.len() != end_indices.len() {
        return Err(DomainError::MalformedMarkers(
            "Unmatched LocalDev Studio start/end marker in hosts file.".into(),
        ));
    }

    let mut external_entries = Vec::new();
    let mut managed_entries = Vec::new();

    if let (Some(&s_idx), Some(&e_idx)) = (start_indices.first(), end_indices.first()) {
        if e_idx <= s_idx {
            return Err(DomainError::MalformedMarkers(
                "LocalDev Studio end marker appears before start marker.".into(),
            ));
        }
        let block_start_byte = line_spans[s_idx].0;
        let block_end_byte = line_spans[e_idx].1;

        for (i, &(a, b)) in line_spans.iter().enumerate() {
            if i < s_idx || i > e_idx {
                parse_external_line(&raw[a..b], i + 1, &mut external_entries);
            } else if i > s_idx && i < e_idx {
                let text = String::from_utf8_lossy(strip_line_eol(&raw[a..b]));
                let body = text.split('#').next().unwrap_or("").trim();
                if body.is_empty() {
                    continue;
                }
                let mut parts = body.split_whitespace();
                if let (Some(ip), Some(host)) = (parts.next(), parts.next())
                    && parts.next().is_none()
                    && let Ok(domain) = validate_local_domain(host)
                {
                    managed_entries.push(HostsEntry {
                        ip: ip.to_string(),
                        domain,
                    });
                }
            }
        }

        managed_entries.sort();
        managed_entries.dedup();

        Ok(ParsedHosts {
            has_bom,
            eol,
            has_managed_block: true,
            prefix_bytes: raw[..block_start_byte].to_vec(),
            suffix_bytes: raw[block_end_byte..].to_vec(),
            managed_entries,
            external_entries,
            sha256,
        })
    } else {
        for (i, &(a, b)) in line_spans.iter().enumerate() {
            parse_external_line(&raw[a..b], i + 1, &mut external_entries);
        }
        Ok(ParsedHosts {
            has_bom,
            eol,
            has_managed_block: false,
            prefix_bytes: raw.to_vec(),
            suffix_bytes: Vec::new(),
            managed_entries,
            external_entries,
            sha256,
        })
    }
}

/// Renders candidate `hosts` bytes replacing **only** LocalDev's managed marker block.
/// If `desired_entries` is empty, the managed marker block is cleanly removed.
/// Guarantees `prefix_bytes` and `suffix_bytes` remain byte-for-byte identical.
pub fn render_hosts_bytes(
    parsed: &ParsedHosts,
    desired_entries: &[HostsEntry],
) -> Result<Vec<u8>, DomainError> {
    if desired_entries.len() > MAX_MANAGED_ENTRIES {
        return Err(DomainError::TooManyEntries {
            max: MAX_MANAGED_ENTRIES,
        });
    }

    let mut clean: Vec<HostsEntry> = Vec::with_capacity(desired_entries.len());
    for entry in desired_entries {
        clean.push(validate_hosts_entry(entry)?);
    }
    clean.sort();
    clean.dedup();

    let mut out = Vec::with_capacity(
        parsed.prefix_bytes.len() + parsed.suffix_bytes.len() + clean.len() * 40 + 160,
    );

    if clean.is_empty() {
        if parsed.has_managed_block {
            // When removing a trailing managed block, strip the single blank separator line
            // that LocalDev inserts ahead of a new block so add -> remove restores exact bytes.
            let prefix = if parsed.suffix_bytes.is_empty() {
                let eol = parsed.eol.as_bytes();
                let mut double_eol = Vec::with_capacity(eol.len() * 2);
                double_eol.extend_from_slice(eol);
                double_eol.extend_from_slice(eol);
                if parsed.prefix_bytes.ends_with(&double_eol) {
                    &parsed.prefix_bytes[..parsed.prefix_bytes.len() - eol.len()]
                } else {
                    &parsed.prefix_bytes
                }
            } else {
                &parsed.prefix_bytes
            };
            out.extend_from_slice(prefix);
            out.extend_from_slice(&parsed.suffix_bytes);
        } else {
            out.extend_from_slice(&parsed.prefix_bytes);
        }
        return Ok(out);
    }

    out.extend_from_slice(&parsed.prefix_bytes);
    if !out.is_empty() && !out.ends_with(b"\n") {
        out.extend_from_slice(parsed.eol.as_bytes());
    }
    if !parsed.has_managed_block && !out.is_empty() {
        out.extend_from_slice(parsed.eol.as_bytes());
    }

    out.extend_from_slice(MANAGED_BLOCK_START.as_bytes());
    out.extend_from_slice(parsed.eol.as_bytes());
    for entry in &clean {
        out.extend_from_slice(entry.ip.as_bytes());
        out.push(b' ');
        out.extend_from_slice(entry.domain.as_bytes());
        out.extend_from_slice(parsed.eol.as_bytes());
    }
    out.extend_from_slice(MANAGED_BLOCK_END.as_bytes());
    out.extend_from_slice(parsed.eol.as_bytes());
    out.extend_from_slice(&parsed.suffix_bytes);

    Ok(out)
}
