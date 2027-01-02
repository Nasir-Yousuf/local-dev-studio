use std::collections::BTreeSet;
use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::windows::ffi::OsStringExt;

use localdev_core::config::{SUGGESTED_ALT_APACHE_PORT, SUGGESTED_ALT_MYSQL_PORT};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6TABLE_OWNER_PID, MIB_TCPTABLE_OWNER_PID,
    TCP_TABLE_OWNER_PID_LISTENER,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListeningPort {
    pub local_address: String,
    pub port: u16,
    pub pid: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortOwner {
    pub pid: u32,
    pub process_name: Option<String>,
    pub executable_path: Option<String>,
    pub addresses: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortConflictReport {
    pub service: String,
    pub configured_port: u16,
    pub in_use: bool,
    pub owners: Vec<PortOwner>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggested_port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
}

/// Lists all TCP listening sockets across IPv4 and IPv6 using `GetExtendedTcpTable`.
/// Purely read-only — never interacts with or terminates external processes.
pub fn list_listening_tcp_ports() -> Vec<ListeningPort> {
    let mut ports = list_tcp_v4();
    ports.extend(list_tcp_v6());
    ports.sort_by_key(|p| (p.port, p.pid));
    ports
}

fn fetch_tcp_table(family: u32) -> Option<(Vec<u64>, usize)> {
    const MAX_ATTEMPTS: usize = 4;
    let mut size: u32 = 0;

    // Query required buffer size first.
    let first = unsafe {
        GetExtendedTcpTable(
            std::ptr::null_mut(),
            &mut size,
            0,
            family,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        )
    };
    if first != ERROR_INSUFFICIENT_BUFFER || size == 0 {
        return None;
    }

    for _ in 0..MAX_ATTEMPTS {
        // Allocate as Vec<u64> to guarantee >= 8-byte alignment (MIB_TCP*TABLE_OWNER_PID require 4-byte alignment).
        let alloc_bytes = (size as usize).saturating_add(64);
        let words = alloc_bytes.div_ceil(std::mem::size_of::<u64>());
        let mut buf = vec![0u64; words];
        let mut call_size = (words * std::mem::size_of::<u64>()) as u32;
        let ret = unsafe {
            GetExtendedTcpTable(
                buf.as_mut_ptr().cast(),
                &mut call_size,
                0,
                family,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        if ret == NO_ERROR {
            let valid_bytes = (call_size as usize).min(words * std::mem::size_of::<u64>());
            return Some((buf, valid_bytes));
        }
        if ret == ERROR_INSUFFICIENT_BUFFER && call_size > 0 {
            size = call_size;
            continue;
        }
        return None;
    }
    None
}

fn list_tcp_v4() -> Vec<ListeningPort> {
    let Some((buf, valid_bytes)) = fetch_tcp_table(AF_INET as u32) else {
        return Vec::new();
    };
    if valid_bytes < std::mem::size_of::<u32>() {
        return Vec::new();
    }

    let mut results = Vec::new();
    // SAFETY: `buf` is 8-byte aligned (`Vec<u64>`), and we verify `dwNumEntries` fits inside `valid_bytes`.
    unsafe {
        let table = &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
        let count = table.dwNumEntries as usize;
        let row_size = std::mem::size_of::<
            windows_sys::Win32::NetworkManagement::IpHelper::MIB_TCPROW_OWNER_PID,
        >();
        let header_offset = std::mem::offset_of!(MIB_TCPTABLE_OWNER_PID, table);
        let max_rows = valid_bytes.saturating_sub(header_offset) / row_size;
        let safe_count = count.min(max_rows);
        if safe_count == 0 {
            return results;
        }
        let rows = std::slice::from_raw_parts(table.table.as_ptr(), safe_count);
        for row in rows {
            let ip = Ipv4Addr::from(row.dwLocalAddr.to_ne_bytes());
            let port = u16::from_be((row.dwLocalPort & 0xFFFF) as u16);
            results.push(ListeningPort {
                local_address: ip.to_string(),
                port,
                pid: row.dwOwningPid,
            });
        }
    }
    results
}

fn list_tcp_v6() -> Vec<ListeningPort> {
    let Some((buf, valid_bytes)) = fetch_tcp_table(AF_INET6 as u32) else {
        return Vec::new();
    };
    if valid_bytes < std::mem::size_of::<u32>() {
        return Vec::new();
    }

    let mut results = Vec::new();
    // SAFETY: `buf` is 8-byte aligned (`Vec<u64>`), and we verify `dwNumEntries` fits inside `valid_bytes`.
    unsafe {
        let table = &*(buf.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID);
        let count = table.dwNumEntries as usize;
        let row_size = std::mem::size_of::<
            windows_sys::Win32::NetworkManagement::IpHelper::MIB_TCP6ROW_OWNER_PID,
        >();
        let header_offset = std::mem::offset_of!(MIB_TCP6TABLE_OWNER_PID, table);
        let max_rows = valid_bytes.saturating_sub(header_offset) / row_size;
        let safe_count = count.min(max_rows);
        if safe_count == 0 {
            return results;
        }
        let rows = std::slice::from_raw_parts(table.table.as_ptr(), safe_count);
        for row in rows {
            let ip = Ipv6Addr::from(row.ucLocalAddr);
            let port = u16::from_be((row.dwLocalPort & 0xFFFF) as u16);
            results.push(ListeningPort {
                local_address: IpAddr::V6(ip).to_string(),
                port,
                pid: row.dwOwningPid,
            });
        }
    }
    results
}

/// Resolves executable path and process name for a PID if permitted by Windows.
fn resolve_process_info(pid: u32) -> (Option<String>, Option<String>) {
    if pid == 0 {
        return (Some("System Idle Process".into()), None);
    }
    if pid == 4 {
        return (Some("System".into()), None);
    }

    // SAFETY: Standard Win32 handle open/query/close lifecycle.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return (None, None);
    }

    let mut buf = vec![0u16; 1024];
    let mut len: u32 = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) };
    unsafe { CloseHandle(handle) };

    if ok == 0 || len == 0 {
        return (None, None);
    }

    let path = OsString::from_wide(&buf[..len as usize])
        .to_string_lossy()
        .into_owned();
    let name = std::path::Path::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned());
    (name, Some(path))
}

/// Returns `true` if a loopback TCP port is neither listed in `GetExtendedTcpTable` nor
/// fails an immediate `127.0.0.1` bind probe. Purely read-only (probe listener drops immediately).
pub fn is_loopback_port_available(port: u16) -> bool {
    if port == 0 {
        return false;
    }
    let occupied: BTreeSet<u16> = list_listening_tcp_ports()
        .into_iter()
        .map(|l| l.port)
        .collect();
    is_loopback_port_available_with_set(port, &occupied)
}

fn is_loopback_port_available_with_set(port: u16, occupied: &BTreeSet<u16>) -> bool {
    if port == 0 || occupied.contains(&port) {
        return false;
    }
    std::net::TcpListener::bind(("127.0.0.1", port)).is_ok()
}

/// Pure helper selecting the first free port: tries `preferred` first, then
/// `fallback_start..=fallback_start.saturating_add(max_offset)`.
/// Returns `(chosen_port, shifted_from)` where `shifted_from` is `Some(preferred)` only when
/// `preferred` was occupied and a fallback port had to be selected.
pub fn pick_free_loopback_port(
    preferred: u16,
    fallback_start: u16,
    max_offset: u16,
    is_free: impl Fn(u16) -> bool,
) -> Option<(u16, Option<u16>)> {
    if preferred != 0 && is_free(preferred) {
        return Some((preferred, None));
    }
    let end = fallback_start.saturating_add(max_offset);
    for candidate in fallback_start..=end {
        if candidate == 0 || candidate == preferred {
            continue;
        }
        if is_free(candidate) {
            return Some((candidate, (preferred != 0).then_some(preferred)));
        }
    }
    None
}

/// Finds the first genuinely free loopback TCP port on `127.0.0.1`, checking both
/// `GetExtendedTcpTable` (IPv4 + IPv6 listeners) and a live loopback bind probe.
pub fn allocate_loopback_port(
    preferred: u16,
    fallback_start: u16,
    max_offset: u16,
) -> Option<(u16, Option<u16>)> {
    let occupied: BTreeSet<u16> = list_listening_tcp_ports()
        .into_iter()
        .map(|l| l.port)
        .collect();
    pick_free_loopback_port(preferred, fallback_start, max_offset, |p| {
        is_loopback_port_available_with_set(p, &occupied)
    })
}

fn find_free_fallback(preferred: u16, occupied: &BTreeSet<u16>) -> u16 {
    if !occupied.contains(&preferred) {
        return preferred;
    }
    for candidate in (preferred + 1)..=preferred.saturating_add(50) {
        if !occupied.contains(&candidate) {
            return candidate;
        }
    }
    preferred
}

/// Evaluates the active web server (`"web"`, `"nginx"`, or `"apache"`) and MySQL ports
/// against active listeners and suggests non-conflicting alternatives (`8080` / `3307`)
/// **without** modifying config or killing processes (OQ-5).
pub fn inspect_service_ports_for_web(
    web_service: &str,
    web_port: u16,
    mysql_port: u16,
) -> Vec<PortConflictReport> {
    let listeners = list_listening_tcp_ports();
    let occupied: BTreeSet<u16> = listeners.iter().map(|l| l.port).collect();

    vec![
        build_report(
            web_service,
            web_port,
            SUGGESTED_ALT_APACHE_PORT,
            &listeners,
            &occupied,
        ),
        build_report(
            "mysql",
            mysql_port,
            SUGGESTED_ALT_MYSQL_PORT,
            &listeners,
            &occupied,
        ),
    ]
}

/// Evaluates the default web server (`"web"`) and MySQL ports against active listeners and
/// suggests non-conflicting alternatives (`8080` / `3307`) **without** modifying config or
/// killing processes (OQ-5).
pub fn inspect_service_ports(web_port: u16, mysql_port: u16) -> Vec<PortConflictReport> {
    inspect_service_ports_for_web("web", web_port, mysql_port)
}

fn build_report(
    service: &str,
    configured_port: u16,
    preferred_alt: u16,
    listeners: &[ListeningPort],
    occupied: &BTreeSet<u16>,
) -> PortConflictReport {
    let matching: Vec<&ListeningPort> = listeners
        .iter()
        .filter(|l| l.port == configured_port)
        .collect();

    if matching.is_empty() {
        return PortConflictReport {
            service: service.into(),
            configured_port,
            in_use: false,
            owners: Vec::new(),
            suggested_port: None,
            explanation: None,
        };
    }

    let mut by_pid: std::collections::BTreeMap<u32, Vec<String>> =
        std::collections::BTreeMap::new();
    for entry in matching {
        by_pid
            .entry(entry.pid)
            .or_default()
            .push(entry.local_address.clone());
    }

    let owners: Vec<PortOwner> = by_pid
        .into_iter()
        .map(|(pid, mut addresses)| {
            addresses.sort();
            addresses.dedup();
            let (process_name, executable_path) = resolve_process_info(pid);
            PortOwner {
                pid,
                process_name,
                executable_path,
                addresses,
            }
        })
        .collect();

    let suggested = find_free_fallback(preferred_alt, occupied);
    let primary_owner = owners
        .first()
        .and_then(|o| o.process_name.as_deref())
        .unwrap_or("another process");

    let explanation = format!(
        "Port {configured_port} is currently in use by {primary_owner}. LocalDev Studio will not stop or modify it. You can switch {service} to port {suggested} after confirming."
    );

    PortConflictReport {
        service: service.into(),
        configured_port,
        in_use: true,
        owners,
        suggested_port: Some(suggested),
        explanation: Some(explanation),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn detects_real_bound_tcp_listener_as_conflict() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        let port = listener.local_addr().unwrap().port();
        let current_pid = std::process::id();

        let reports = inspect_service_ports(port, 0);
        let web = &reports[0];
        assert_eq!(web.service, "web");
        assert!(web.in_use, "expected bound port {port} to be detected");
        assert!(web.owners.iter().any(|o| o.pid == current_pid));
        assert!(web.suggested_port.is_some());
        assert!(web.explanation.is_some());

        let nginx_reports = inspect_service_ports_for_web("nginx", port, 0);
        assert_eq!(nginx_reports[0].service, "nginx");
    }

    #[test]
    fn fallback_skips_occupied_preferred_port() {
        let mut occupied = BTreeSet::new();
        occupied.insert(8080);
        occupied.insert(8081);
        assert_eq!(find_free_fallback(8080, &occupied), 8082);
    }

    #[test]
    fn pick_free_loopback_port_reports_auto_shift_accurately() {
        // Preferred free -> no shift
        assert_eq!(
            pick_free_loopback_port(3306, 3307, 10, |p| p == 3306),
            Some((3306, None))
        );
        // 3306 and 3307 occupied -> picks 3308 with shifted_from = Some(3306)
        assert_eq!(
            pick_free_loopback_port(3306, 3307, 10, |p| p >= 3308),
            Some((3308, Some(3306)))
        );
        // Apache 80 occupied -> jumps to 8080 (or 8081 if 8080 also busy)
        assert_eq!(
            pick_free_loopback_port(80, 8080, 10, |p| p == 8081),
            Some((8081, Some(80)))
        );
        // Exhausted range -> None
        assert_eq!(pick_free_loopback_port(1025, 1026, 5, |_| false), None);

        // Live loopback bind detection works with TcpListener
        let held = TcpListener::bind("127.0.0.1:0").unwrap();
        let busy = held.local_addr().unwrap().port();
        assert!(!is_loopback_port_available(busy));
        let (picked, shifted) = allocate_loopback_port(busy, busy.saturating_add(1), 20).unwrap();
        assert_ne!(picked, busy);
        assert_eq!(shifted, Some(busy));
    }
}
