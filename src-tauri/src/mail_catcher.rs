use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use localdev_core::{ApiError, ErrorCode, SecretRedactor};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub const MAIL_CATCHER_BIND_HOST: &str = "127.0.0.1";
pub const MAIL_CATCHER_DEFAULT_PORT: u16 = 1025;
pub const MAIL_CATCHER_MAX_MESSAGES: usize = 100;
pub const MAIL_CATCHER_MAX_MESSAGE_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapturedEmail {
    pub id: String,
    pub from: String,
    pub to: Vec<String>,
    pub subject: String,
    pub received_at: String,
    pub size_bytes: usize,
    pub body_preview: String,
    pub raw_redacted: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailCatcherStatus {
    pub running: bool,
    pub bind_address: String,
    pub port: u16,
    #[serde(default)]
    pub auto_shifted_from: Option<u16>,
    pub message_count: usize,
    pub max_messages: usize,
    pub env_snippet: String,
}

struct MailCatcherInner {
    running: bool,
    port: u16,
    auto_shifted_from: Option<u16>,
    cancel: Option<CancellationToken>,
    messages: VecDeque<CapturedEmail>,
}

/// Lightweight loopback-only (`127.0.0.1:1025` with automatic conflict-free fallback) SMTP
/// capture inbox for local Laravel testing.
#[derive(Clone)]
pub struct MailCatcherState {
    inner: Arc<Mutex<MailCatcherInner>>,
    redactor: SecretRedactor,
}

impl MailCatcherState {
    pub fn new(redactor: SecretRedactor) -> Self {
        Self {
            inner: Arc::new(Mutex::new(MailCatcherInner {
                running: false,
                port: MAIL_CATCHER_DEFAULT_PORT,
                auto_shifted_from: None,
                cancel: None,
                messages: VecDeque::new(),
            })),
            redactor,
        }
    }

    pub fn env_snippet(port: u16) -> String {
        format!(
            "MAIL_MAILER=smtp\nMAIL_HOST={MAIL_CATCHER_BIND_HOST}\nMAIL_PORT={port}\nMAIL_USERNAME=null\nMAIL_PASSWORD=null\nMAIL_ENCRYPTION=null"
        )
    }

    pub fn status(&self) -> MailCatcherStatus {
        let g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        self.status_from_guard(&g)
    }

    pub fn list_messages(&self) -> Vec<CapturedEmail> {
        let g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        g.messages.iter().cloned().rev().collect()
    }

    pub fn clear_messages(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        g.messages.clear();
    }

    pub fn push_message(&self, from: String, to: Vec<String>, raw_data: &str) {
        let redacted = self.redactor.redact(raw_data);
        let subject = extract_subject(&redacted).unwrap_or_else(|| "(No subject)".into());
        let body = extract_body(&redacted);
        let preview: String = body.chars().take(1200).collect();
        let msg = CapturedEmail {
            id: Uuid::new_v4().to_string(),
            from: self.redactor.redact(&from),
            to: to.into_iter().map(|t| self.redactor.redact(&t)).collect(),
            subject,
            received_at: Utc::now().to_rfc3339(),
            size_bytes: raw_data.len(),
            body_preview: preview,
            raw_redacted: redacted,
        };
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        while g.messages.len() >= MAIL_CATCHER_MAX_MESSAGES {
            g.messages.pop_front();
        }
        g.messages.push_back(msg);
    }

    pub async fn start(&self, requested_port: Option<u16>) -> Result<MailCatcherStatus, ApiError> {
        let preferred = requested_port.unwrap_or(MAIL_CATCHER_DEFAULT_PORT);
        {
            let g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            if g.running {
                return Ok(self.status_from_guard(&g));
            }
        }
        let listener = if preferred == 0 {
            TcpListener::bind((MAIL_CATCHER_BIND_HOST, 0))
                .await
                .map_err(|e| {
                    ApiError::new(
                        ErrorCode::PortConflict,
                        format!("Could not bind local mail catcher to ephemeral port: {e}"),
                    )
                })?
        } else {
            let mut bound = None;
            let mut last_err = None;
            let max_port = preferred.saturating_add(50);
            for candidate in preferred..=max_port {
                if candidate == 0 {
                    continue;
                }
                if !localdev_win::is_loopback_port_available(candidate) {
                    continue;
                }
                match TcpListener::bind((MAIL_CATCHER_BIND_HOST, candidate)).await {
                    Ok(l) => {
                        bound = Some(l);
                        break;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                        last_err = Some(e);
                        continue;
                    }
                    Err(e) => {
                        return Err(ApiError::new(
                            ErrorCode::PortConflict,
                            format!(
                                "Could not bind local mail catcher to {MAIL_CATCHER_BIND_HOST}:{candidate}: {e}"
                            ),
                        ));
                    }
                }
            }
            bound.ok_or_else(|| {
                let detail = last_err
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| format!("ports {preferred}–{max_port} are all occupied"));
                ApiError::new(
                    ErrorCode::PortConflict,
                    format!(
                        "Could not find a free loopback port for Mail Catcher starting at {preferred} ({detail})."
                    ),
                )
                .with_remediation(
                    "Stop one of the processes holding ports near 1025 and retry starting Mail Catcher.",
                )
            })?
        };
        let bound_port = listener
            .local_addr()
            .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
            .port();
        let auto_shifted_from = (preferred != 0 && bound_port != preferred).then_some(preferred);
        let cancel = CancellationToken::new();
        {
            let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            g.running = true;
            g.port = bound_port;
            g.auto_shifted_from = auto_shifted_from;
            g.cancel = Some(cancel.clone());
        }
        let state_c = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    accept_res = listener.accept() => {
                        match accept_res {
                            Ok((stream, _peer)) => {
                                let sc = state_c.clone();
                                tokio::spawn(async move {
                                    let _ = handle_smtp_client(stream, sc).await;
                                });
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
            let mut g = state_c.inner.lock().unwrap_or_else(|p| p.into_inner());
            g.running = false;
            g.cancel = None;
        });
        Ok(self.status())
    }

    pub fn stop(&self) -> MailCatcherStatus {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(tok) = g.cancel.take() {
            tok.cancel();
        }
        g.running = false;
        self.status_from_guard(&g)
    }

    fn status_from_guard(&self, g: &MailCatcherInner) -> MailCatcherStatus {
        MailCatcherStatus {
            running: g.running,
            bind_address: MAIL_CATCHER_BIND_HOST.into(),
            port: g.port,
            auto_shifted_from: g.auto_shifted_from,
            message_count: g.messages.len(),
            max_messages: MAIL_CATCHER_MAX_MESSAGES,
            env_snippet: Self::env_snippet(g.port),
        }
    }
}

fn extract_subject(raw: &str) -> Option<String> {
    for line in raw.lines() {
        if line.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("subject")
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

fn extract_body(raw: &str) -> String {
    let mut in_body = false;
    let mut lines = Vec::new();
    for line in raw.lines() {
        if !in_body {
            if line.trim().is_empty() {
                in_body = true;
            }
            continue;
        }
        lines.push(line);
    }
    if lines.is_empty() {
        raw.to_string()
    } else {
        lines.join("\n")
    }
}

fn extract_angle_address(rest: &str) -> String {
    let trimmed = rest.trim();
    if let (Some(s), Some(e)) = (trimmed.find('<'), trimmed.find('>'))
        && e > s
    {
        return trimmed[s + 1..e].trim().to_string();
    }
    trimmed.to_string()
}

async fn handle_smtp_client(stream: TcpStream, state: MailCatcherState) -> std::io::Result<()> {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);
    write_half
        .write_all(b"220 127.0.0.1 LocalDev Studio Mail Catcher Ready\r\n")
        .await?;

    let mut line = String::new();
    let mut mail_from = String::new();
    let mut rcpt_to: Vec<String> = Vec::new();
    let mut in_data = false;
    let mut data_buf = String::new();

    loop {
        line.clear();
        let n = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            reader.read_line(&mut line),
        )
        .await
        .unwrap_or(Ok(0))?;
        if n == 0 {
            break;
        }

        if in_data {
            let trimmed_end = line.trim_end_matches(&['\r', '\n'][..]);
            if trimmed_end == "." {
                in_data = false;
                state.push_message(mail_from.clone(), rcpt_to.clone(), &data_buf);
                mail_from.clear();
                rcpt_to.clear();
                data_buf.clear();
                write_half
                    .write_all(b"250 OK: Message captured\r\n")
                    .await?;
            } else if data_buf.len() + line.len() <= MAIL_CATCHER_MAX_MESSAGE_BYTES {
                let unstuffed = trimmed_end.strip_prefix("..").unwrap_or(trimmed_end);
                data_buf.push_str(unstuffed);
                data_buf.push('\n');
            }
            continue;
        }

        let cmd = line.trim();
        let upper = cmd.to_ascii_uppercase();
        if upper.starts_with("EHLO") || upper.starts_with("HELO") {
            write_half
                .write_all(b"250-127.0.0.1\r\n250-SIZE 262144\r\n250 OK\r\n")
                .await?;
        } else if upper.starts_with("MAIL FROM:") {
            mail_from = extract_angle_address(&cmd[10..]);
            write_half.write_all(b"250 OK\r\n").await?;
        } else if upper.starts_with("RCPT TO:") {
            rcpt_to.push(extract_angle_address(&cmd[8..]));
            write_half.write_all(b"250 OK\r\n").await?;
        } else if upper == "DATA" {
            in_data = true;
            data_buf.clear();
            write_half
                .write_all(b"354 End data with <CR><LF>.<CR><LF>\r\n")
                .await?;
        } else if upper == "RSET" {
            mail_from.clear();
            rcpt_to.clear();
            data_buf.clear();
            write_half.write_all(b"250 OK\r\n").await?;
        } else if upper == "NOOP" {
            write_half.write_all(b"250 OK\r\n").await?;
        } else if upper == "QUIT" {
            write_half.write_all(b"221 Bye\r\n").await?;
            break;
        } else {
            write_half
                .write_all(b"500 Command not recognized\r\n")
                .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn captures_smtp_message_on_loopback_and_bounds_buffer() {
        let mc = MailCatcherState::new(SecretRedactor::new());
        let st = mc.start(Some(0)).await.unwrap();
        assert!(st.running);
        assert_eq!(st.bind_address, "127.0.0.1");

        let mut client = TcpStream::connect(("127.0.0.1", st.port)).await.unwrap();
        let (r, mut w) = client.split();
        let mut reader = BufReader::new(r);
        let mut resp = String::new();
        reader.read_line(&mut resp).await.unwrap();
        assert!(resp.starts_with("220"));

        w.write_all(b"EHLO localhost\r\n").await.unwrap();
        for _ in 0..3 {
            resp.clear();
            reader.read_line(&mut resp).await.unwrap();
        }
        w.write_all(b"MAIL FROM:<noreply@starter.test>\r\n")
            .await
            .unwrap();
        resp.clear();
        reader.read_line(&mut resp).await.unwrap();
        assert!(resp.starts_with("250"));

        w.write_all(b"RCPT TO:<dev@starter.test>\r\n")
            .await
            .unwrap();
        resp.clear();
        reader.read_line(&mut resp).await.unwrap();
        assert!(resp.starts_with("250"));

        w.write_all(b"DATA\r\n").await.unwrap();
        resp.clear();
        reader.read_line(&mut resp).await.unwrap();
        assert!(resp.starts_with("354"));

        w.write_all(b"Subject: Welcome Email\r\n\r\nHello from Laravel!\r\n.\r\n")
            .await
            .unwrap();
        resp.clear();
        reader.read_line(&mut resp).await.unwrap();
        assert!(resp.starts_with("250"));

        w.write_all(b"QUIT\r\n").await.unwrap();

        let msgs = mc.list_messages();
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].subject, "Welcome Email");
        assert_eq!(msgs[0].from, "noreply@starter.test");
        assert_eq!(msgs[0].to, vec!["dev@starter.test"]);
        assert!(msgs[0].body_preview.contains("Hello from Laravel!"));

        mc.stop();
        assert!(!mc.status().running);
    }

    #[test]
    fn redacts_secrets_and_prunes_oldest_messages() {
        let redactor = SecretRedactor::new();
        redactor.register_secret("super-secret-token");
        let mc = MailCatcherState::new(redactor);
        for i in 0..105 {
            mc.push_message(
                "a@b.test".into(),
                vec!["c@d.test".into()],
                &format!("Subject: Msg {i}\n\nToken super-secret-token"),
            );
        }
        let msgs = mc.list_messages();
        assert_eq!(msgs.len(), MAIL_CATCHER_MAX_MESSAGES);
        assert_eq!(msgs[0].subject, "Msg 104");
        assert!(!msgs[0].raw_redacted.contains("super-secret-token"));
        assert!(msgs[0].raw_redacted.contains("[REDACTED]"));
    }

    #[tokio::test]
    async fn auto_shifts_to_next_free_loopback_port_when_requested_port_is_busy() {
        let blocker = TcpListener::bind((MAIL_CATCHER_BIND_HOST, 0))
            .await
            .unwrap();
        let occupied = blocker.local_addr().unwrap().port();
        let mc = MailCatcherState::new(SecretRedactor::new());
        let st = mc.start(Some(occupied)).await.unwrap();
        assert!(st.running);
        assert_ne!(st.port, occupied);
        assert_eq!(st.auto_shifted_from, Some(occupied));
        assert!(st.env_snippet.contains(&format!("MAIL_PORT={}", st.port)));
        mc.stop();
        drop(blocker);
    }
}
