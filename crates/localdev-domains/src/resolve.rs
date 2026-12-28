use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::validate::validate_local_domain;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainCheckResult {
    pub domain: String,
    pub port: u16,
    pub resolves: bool,
    pub resolved_ips: Vec<String>,
    pub is_loopback_only: bool,
    pub http_status_code: Option<u16>,
    pub detail: String,
}

fn probe_http_status(host_header: &str, port: u16) -> Option<u16> {
    let mut stream = TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_secs(2),
    )
    .ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let req = format!("HEAD / HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).ok()?;
    let mut buf = [0u8; 128];
    let n = stream.read(&mut buf).ok()?;
    let line = String::from_utf8_lossy(&buf[..n]);
    line.lines()
        .next()?
        .split_whitespace()
        .nth(1)?
        .parse::<u16>()
        .ok()
}

/// Checks live OS hostname resolution (ensuring loopback-only!) and optionally probes Apache HTTP.
/// Never fails merely because Apache is stopped.
pub fn check_domain_resolution(domain: &str, port: u16) -> DomainCheckResult {
    let Ok(clean) = validate_local_domain(domain) else {
        return DomainCheckResult {
            domain: domain.to_string(),
            port,
            resolves: false,
            resolved_ips: vec![],
            is_loopback_only: false,
            http_status_code: None,
            detail: "Invalid *.test domain name.".into(),
        };
    };

    let addrs = format!("{clean}:{port}")
        .to_socket_addrs()
        .map(|it| it.map(|a| a.ip()).collect::<Vec<_>>())
        .unwrap_or_default();

    let mut unique_ips: Vec<String> = addrs.iter().map(|ip| ip.to_string()).collect();
    unique_ips.sort();
    unique_ips.dedup();

    let resolves = !unique_ips.is_empty();
    let is_loopback_only = resolves && addrs.iter().all(|ip| ip.is_loopback());

    let http_status_code = if port > 0 && is_loopback_only {
        probe_http_status(&clean, port)
    } else {
        None
    };

    let detail = if !resolves {
        "Domain does not currently resolve via OS DNS/hosts.".into()
    } else if !is_loopback_only {
        format!(
            "Warning: domain resolved to non-loopback IP(s): {}.",
            unique_ips.join(", ")
        )
    } else if let Some(code) = http_status_code {
        format!(
            "Resolves to {} · Apache responded HTTP {code}.",
            unique_ips.join(", ")
        )
    } else {
        format!(
            "Resolves to {} · Apache not listening on port {port}.",
            unique_ips.join(", ")
        )
    };

    DomainCheckResult {
        domain: clean,
        port,
        resolves,
        resolved_ips: unique_ips,
        is_loopback_only,
        http_status_code,
        detail,
    }
}
