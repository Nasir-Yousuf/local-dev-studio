use std::time::{Duration, Instant};

use chrono::Utc;
use localdev_win::{ProcessIdentity, verify_process_identity};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::diagnostics::HealthSnapshot;

/// Supported reusable health-check probe types.
/// Kept strictly decoupled from the process lifecycle state machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HealthCheckKind {
    /// Verifies the exact owned process identity (PID + creation time + exe path) is alive.
    ProcessAlive,
    /// Opens a TCP connection to `host:port` to verify the listener accepts connections.
    TcpPort { host: String, port: u16 },
    /// Issues a lightweight HTTP/1.1 GET request and checks the status code.
    HttpGet {
        host: String,
        port: u16,
        path: String,
        expected_status: u16,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthCheckConfig {
    pub kind: HealthCheckKind,
    /// Grace period after process start during which failures are reported as `Pending`.
    pub startup_grace_ms: u64,
    /// Interval between consecutive probes.
    pub interval_ms: u64,
    /// Per-probe timeout.
    pub timeout_ms: u64,
    /// Consecutive failures needed to evaluate `Degraded`.
    pub failure_threshold: u32,
    /// Consecutive successes needed to evaluate `Healthy`.
    pub success_threshold: u32,
}

impl HealthCheckConfig {
    pub fn process_alive() -> Self {
        Self {
            kind: HealthCheckKind::ProcessAlive,
            startup_grace_ms: 0,
            interval_ms: 2_000,
            timeout_ms: 1_000,
            failure_threshold: 2,
            success_threshold: 1,
        }
    }

    pub fn tcp_port(host: impl Into<String>, port: u16) -> Self {
        Self {
            kind: HealthCheckKind::TcpPort {
                host: host.into(),
                port,
            },
            startup_grace_ms: 500,
            interval_ms: 2_000,
            timeout_ms: 1_500,
            failure_threshold: 3,
            success_threshold: 1,
        }
    }

    pub fn http_get(
        host: impl Into<String>,
        port: u16,
        path: impl Into<String>,
        expected_status: u16,
    ) -> Self {
        Self {
            kind: HealthCheckKind::HttpGet {
                host: host.into(),
                port,
                path: path.into(),
                expected_status,
            },
            startup_grace_ms: 500,
            interval_ms: 2_000,
            timeout_ms: 2_000,
            failure_threshold: 3,
            success_threshold: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthOutcome {
    Pending,
    Healthy,
    Degraded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthCheckResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub message: String,
    pub checked_at: String,
}

/// Pure stateful evaluator translating raw probe results into `Pending`, `Healthy`, or `Degraded`.
pub struct HealthEvaluator {
    config: HealthCheckConfig,
    started_at: Instant,
    consecutive_successes: u32,
    consecutive_failures: u32,
}

impl HealthEvaluator {
    pub fn new(config: HealthCheckConfig, started_at: Instant) -> Self {
        Self {
            config,
            started_at,
            consecutive_successes: 0,
            consecutive_failures: 0,
        }
    }

    pub fn record(&mut self, result: &HealthCheckResult) -> (HealthOutcome, HealthSnapshot) {
        if result.ok {
            self.consecutive_successes = self.consecutive_successes.saturating_add(1);
            self.consecutive_failures = 0;
        } else {
            self.consecutive_failures = self.consecutive_failures.saturating_add(1);
            self.consecutive_successes = 0;
        }

        let in_grace =
            self.started_at.elapsed() < Duration::from_millis(self.config.startup_grace_ms);

        let outcome =
            if result.ok && self.consecutive_successes >= self.config.success_threshold.max(1) {
                HealthOutcome::Healthy
            } else if !result.ok
                && !in_grace
                && self.consecutive_failures >= self.config.failure_threshold.max(1)
            {
                HealthOutcome::Degraded
            } else {
                HealthOutcome::Pending
            };

        let snapshot = HealthSnapshot {
            ok: result.ok,
            latency_ms: result.latency_ms,
            message: result.message.clone(),
            checked_at: result.checked_at.clone(),
            consecutive_successes: self.consecutive_successes,
            consecutive_failures: self.consecutive_failures,
        };

        (outcome, snapshot)
    }
}

/// Executes a single health probe with strict timeout bounding.
pub async fn run_health_probe(
    config: &HealthCheckConfig,
    identity: Option<&ProcessIdentity>,
) -> HealthCheckResult {
    let start = Instant::now();
    let timeout = Duration::from_millis(config.timeout_ms.max(100));

    let (ok, message) = match &config.kind {
        HealthCheckKind::ProcessAlive => match identity {
            Some(id) if verify_process_identity(id) => {
                (true, format!("Owned PID {} is alive.", id.pid))
            }
            Some(id) => (
                false,
                format!(
                    "Owned PID {} is no longer alive or identity changed.",
                    id.pid
                ),
            ),
            None => (false, "No active process identity recorded.".into()),
        },
        HealthCheckKind::TcpPort { host, port } => {
            let addr = format!("{host}:{port}");
            match tokio::time::timeout(timeout, TcpStream::connect(&addr)).await {
                Ok(Ok(_stream)) => (true, format!("TCP connection to {addr} succeeded.")),
                Ok(Err(e)) => (false, format!("TCP connection to {addr} failed: {e}")),
                Err(_) => (false, format!("TCP probe to {addr} timed out.")),
            }
        }
        HealthCheckKind::HttpGet {
            host,
            port,
            path,
            expected_status,
        } => probe_http_get(host, *port, path, *expected_status, timeout).await,
    };

    HealthCheckResult {
        ok,
        latency_ms: start.elapsed().as_millis() as u64,
        message,
        checked_at: Utc::now().to_rfc3339(),
    }
}

async fn probe_http_get(
    host: &str,
    port: u16,
    path: &str,
    expected_status: u16,
    timeout: Duration,
) -> (bool, String) {
    let normalized_path = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    };
    if normalized_path.contains('\r')
        || normalized_path.contains('\n')
        || host.contains('\r')
        || host.contains('\n')
    {
        return (
            false,
            "Invalid CRLF characters in HTTP health check target.".into(),
        );
    }

    let addr = format!("{host}:{port}");
    let request = format!(
        "GET {normalized_path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\nUser-Agent: LocalDevStudio-HealthCheck\r\n\r\n"
    );

    let fut = async {
        let mut stream = TcpStream::connect(&addr).await?;
        stream.write_all(request.as_bytes()).await?;
        let mut buf = [0u8; 256];
        let n = stream.read(&mut buf).await?;
        Ok::<_, std::io::Error>(String::from_utf8_lossy(&buf[..n]).into_owned())
    };

    match tokio::time::timeout(timeout, fut).await {
        Ok(Ok(head)) => match parse_http_status(&head) {
            Some(code) if code == expected_status => (
                true,
                format!("HTTP GET http://{addr}{normalized_path} returned {code}."),
            ),
            Some(code) => (
                false,
                format!(
                    "HTTP GET http://{addr}{normalized_path} returned {code} (expected {expected_status})."
                ),
            ),
            None => (false, format!("Invalid HTTP response from {addr}.")),
        },
        Ok(Err(e)) => (false, format!("HTTP probe to {addr} failed: {e}")),
        Err(_) => (false, format!("HTTP probe to {addr} timed out.")),
    }
}

fn parse_http_status(response: &str) -> Option<u16> {
    let first_line = response.lines().next()?;
    let mut parts = first_line.split_whitespace();
    let proto = parts.next()?;
    if !proto.starts_with("HTTP/1.") {
        return None;
    }
    parts.next()?.parse::<u16>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn parses_http_status_lines() {
        assert_eq!(parse_http_status("HTTP/1.1 200 OK\r\n"), Some(200));
        assert_eq!(
            parse_http_status("HTTP/1.0 503 Service Unavailable\r\n"),
            Some(503)
        );
        assert_eq!(parse_http_status("GARBAGE"), None);
    }

    #[test]
    fn evaluator_respects_thresholds_and_grace_period() {
        let cfg = HealthCheckConfig {
            kind: HealthCheckKind::ProcessAlive,
            startup_grace_ms: 0,
            interval_ms: 100,
            timeout_ms: 100,
            failure_threshold: 2,
            success_threshold: 2,
        };
        let mut ev = HealthEvaluator::new(cfg, Instant::now());
        let ok = HealthCheckResult {
            ok: true,
            latency_ms: 1,
            message: "ok".into(),
            checked_at: "t".into(),
        };
        let fail = HealthCheckResult {
            ok: false,
            latency_ms: 1,
            message: "fail".into(),
            checked_at: "t".into(),
        };

        assert_eq!(ev.record(&ok).0, HealthOutcome::Pending);
        assert_eq!(ev.record(&ok).0, HealthOutcome::Healthy);
        assert_eq!(ev.record(&fail).0, HealthOutcome::Pending);
        assert_eq!(ev.record(&fail).0, HealthOutcome::Degraded);
    }

    #[tokio::test]
    async fn tcp_and_http_probes_hit_real_loopback_listeners() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = tokio::spawn(async move {
            // First accept is consumed by the TCP probe; second serves the HTTP probe.
            for _ in 0..2 {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut req = [0u8; 512];
                    let n = sock.read(&mut req).await.unwrap_or(0);
                    if n > 0 {
                        let _ = sock
                            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                            .await;
                    }
                }
            }
        });

        let tcp_cfg = HealthCheckConfig::tcp_port("127.0.0.1", port);
        let tcp_res = run_health_probe(&tcp_cfg, None).await;
        assert!(tcp_res.ok, "{}", tcp_res.message);

        let http_cfg = HealthCheckConfig::http_get("127.0.0.1", port, "/health", 200);
        let http_res = run_health_probe(&http_cfg, None).await;
        assert!(http_res.ok, "{}", http_res.message);
        let _ = server.await;
    }
}
