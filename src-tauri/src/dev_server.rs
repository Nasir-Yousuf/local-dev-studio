use std::collections::HashMap;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use localdev_core::{ApiError, ErrorCode, MetadataDb, StoragePaths};
use localdev_laravel::build_artisan_env;
use localdev_php::resolve_and_verify_cli_php;
use localdev_process::{
    HealthCheckConfig, OutputCaptureConfig, ProcessManager, ProcessSpec, ProcessState,
    ProcessSummary, RestartPolicy, ShutdownStrategy,
};
use serde::{Deserialize, Serialize};

pub const DEV_SERVER_PORT_START: u16 = 8000;
pub const DEV_SERVER_PORT_END: u16 = 8099;
pub const DEV_SERVER_BIND_HOST: &str = "127.0.0.1";
pub const DEV_SERVER_ID_PREFIX: &str = "laravel-serve-";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectServerStatus {
    pub project_id: String,
    pub mode: String, // "artisan_serve"
    pub running: bool,
    pub state: ProcessState,
    pub port: Option<u16>,
    pub url: Option<String>,
    pub pid: Option<u32>,
    pub last_error: Option<String>,
}

/// Tracks active loopback ports assigned to per-project `php artisan serve` fallback processes.
#[derive(Default)]
pub struct DevServerRegistry {
    ports: Mutex<HashMap<String, u16>>,
}

impl DevServerRegistry {
    pub fn set_port(&self, project_id: &str, port: u16) {
        if let Ok(mut map) = self.ports.lock() {
            map.insert(project_id.to_string(), port);
        }
    }

    pub fn get_port(&self, project_id: &str) -> Option<u16> {
        self.ports
            .lock()
            .ok()
            .and_then(|m| m.get(project_id).copied())
    }

    pub fn clear_port(&self, project_id: &str) {
        if let Ok(mut map) = self.ports.lock() {
            map.remove(project_id);
        }
    }

    pub fn snapshot_ports(&self) -> HashMap<String, u16> {
        self.ports.lock().map(|m| m.clone()).unwrap_or_default()
    }
}

pub fn dev_server_process_id(project_id: &str) -> String {
    let sanitized: String = project_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if sanitized.is_empty() {
        format!("{DEV_SERVER_ID_PREFIX}project")
    } else {
        format!("{DEV_SERVER_ID_PREFIX}{sanitized}")
    }
}

/// Finds a free loopback TCP port strictly on `127.0.0.1` in `8000..=8099` (falling back to OS
/// ephemeral port if the range is fully occupied).
pub fn find_free_loopback_port(avoid: &[u16]) -> Result<u16, ApiError> {
    for port in DEV_SERVER_PORT_START..=DEV_SERVER_PORT_END {
        if avoid.contains(&port) {
            continue;
        }
        if let Ok(listener) = TcpListener::bind((DEV_SERVER_BIND_HOST, port)) {
            drop(listener);
            return Ok(port);
        }
    }
    let listener = TcpListener::bind((DEV_SERVER_BIND_HOST, 0)).map_err(|e| {
        ApiError::new(
            ErrorCode::PortConflict,
            format!("Could not allocate a free loopback port: {e}"),
        )
    })?;
    let port = listener
        .local_addr()
        .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
        .port();
    drop(listener);
    Ok(port)
}

/// Validates that a URL opened via `project_open_in_browser` is strictly `http://` targeting
/// loopback (`127.0.0.1`, `localhost`) or an RFC 2606 `.test` domain with no embedded credentials.
pub fn validate_local_browser_url(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('\r')
        || trimmed.contains('\n')
        || trimmed.contains('\0')
    {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Project URL is empty or contains invalid control characters.",
        ));
    }
    let parsed = url::Url::parse(trimmed).map_err(|e| {
        ApiError::new(
            ErrorCode::ValidationFailed,
            format!("Invalid local project URL: {e}"),
        )
    })?;
    if parsed.scheme() != "http" {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Only local http:// project URLs may be opened from this action.",
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Refused to open URL containing embedded credentials.",
        ));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::ValidationFailed,
                "Project URL is missing a host.",
            )
        })?
        .to_ascii_lowercase();
    let is_valid_test_domain = host.ends_with(".test")
        && host.len() > ".test".len()
        && host.strip_suffix(".test").is_some_and(|prefix| {
            !prefix.is_empty()
                && !prefix.starts_with('.')
                && !prefix.ends_with('.')
                && prefix.split('.').all(|label| {
                    !label.is_empty()
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
        });
    let allowed = host == "127.0.0.1" || host == "localhost" || is_valid_test_domain;
    if !allowed {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            format!("Refused to open non-local host '{host}'."),
        ));
    }
    Ok(parsed.to_string())
}

fn clean_path_str(p: &Path) -> String {
    let raw = p.display().to_string();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

pub async fn start_project_dev_server(
    manager: &ProcessManager,
    registry: &DevServerRegistry,
    paths: &StoragePaths,
    db_path: &Path,
    project_id: &str,
) -> Result<ProjectServerStatus, ApiError> {
    let db_p = db_path.to_path_buf();
    let paths_c = paths.clone();
    let pid_c = project_id.to_string();
    let (row, php) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_p).map_err(ApiError::from)?;
        let row = db
            .get_project(&pid_c)
            .map_err(ApiError::from)?
            .ok_or_else(|| {
                ApiError::new(ErrorCode::NotFound, format!("Project '{pid_c}' not found."))
            })?;
        let project_root = PathBuf::from(&row.root_path);
        let artisan = project_root.join("artisan");
        if !artisan.is_file() {
            return Err(ApiError::new(
                ErrorCode::ValidationFailed,
                format!("No 'artisan' file found in {}.", project_root.display()),
            ));
        }
        let php_id = row.php_runtime_id.as_deref().ok_or_else(|| {
            ApiError::new(
                ErrorCode::PrerequisiteMissing,
                "Assign a PHP runtime to this project before starting the dev server.",
            )
        })?;
        let _ = crate::bundled::ensure_default_laravel_extensions(&paths_c, &db, php_id);
        let _ = crate::commands::runtime::try_wire_ca_into_php(&paths_c, &db, php_id);
        let php = resolve_and_verify_cli_php(&paths_c, &db, php_id).map_err(ApiError::from)?;
        Ok::<_, ApiError>((row, php))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let project_root = PathBuf::from(&row.root_path);
    let artisan = project_root.join("artisan");
    let php_exe = PathBuf::from(&php.php_exe);
    let php_ini = php.php_ini.as_deref().map(PathBuf::from);

    let proc_id = dev_server_process_id(project_id);
    // Avoid spawning duplicates if already running.
    if let Ok(diag) = manager.diagnostics(&proc_id).await
        && matches!(
            diag.summary.state,
            ProcessState::Starting
                | ProcessState::Running
                | ProcessState::Healthy
                | ProcessState::Degraded
        )
    {
        return Ok(summary_to_status(
            project_id,
            &diag.summary,
            registry.get_port(project_id),
        ));
    }

    let mut avoid: Vec<u16> = registry.snapshot_ports().into_values().collect();
    for s in manager.list_summaries().await {
        if let Some(p) = s.expected_port
            && matches!(
                s.state,
                ProcessState::Starting
                    | ProcessState::Running
                    | ProcessState::Healthy
                    | ProcessState::Degraded
            )
            && !avoid.contains(&p)
        {
            avoid.push(p);
        }
    }
    let port = find_free_loopback_port(&avoid)?;
    let mut args = Vec::new();
    // Always pass `-n` before `-c <ini>` so Windows registry, C:\Windows\php.ini,
    // and PHP_INI_SCAN_DIR are never loaded.
    args.push("-n".into());
    if let Some(ref ini) = php_ini
        && ini.is_file()
    {
        args.push("-c".into());
        args.push(clean_path_str(ini));
    }
    args.push(clean_path_str(&artisan));
    args.push("serve".into());
    args.push(format!("--host={DEV_SERVER_BIND_HOST}"));
    args.push(format!("--port={port}"));
    args.push("--no-reload".into());

    let env = build_artisan_env(&php_exe, php_ini.as_deref());
    let spec = ProcessSpec {
        id: proc_id.clone(),
        display_name: format!("Laravel Dev Server ({})", row.name),
        executable: PathBuf::from(clean_path_str(&php_exe)),
        args,
        working_dir: Some(PathBuf::from(clean_path_str(&project_root))),
        env,
        expected_port: Some(port),
        startup_timeout_ms: 10_000,
        shutdown_timeout_ms: 5_000,
        restart_policy: RestartPolicy::default(),
        shutdown_strategy: ShutdownStrategy::StandardClose,
        kill_on_job_close: true,
        allow_force_kill_on_timeout: true,
        output: OutputCaptureConfig::default(),
    };

    registry.set_port(project_id, port);
    let _ = manager.unregister(&proc_id).await;
    if let Err(e) = manager
        .register(
            spec,
            Some(HealthCheckConfig::tcp_port(DEV_SERVER_BIND_HOST, port)),
        )
        .await
    {
        registry.clear_port(project_id);
        return Err(ApiError::from(e));
    }
    let summary = match manager.start(&proc_id).await {
        Ok(s) => s,
        Err(e) => {
            registry.clear_port(project_id);
            return Err(ApiError::from(e));
        }
    };
    Ok(summary_to_status(project_id, &summary, Some(port)))
}

pub async fn stop_project_dev_server(
    manager: &ProcessManager,
    registry: &DevServerRegistry,
    project_id: &str,
) -> Result<ProjectServerStatus, ApiError> {
    let proc_id = dev_server_process_id(project_id);
    let port = registry.get_port(project_id);
    let summary = manager.stop(&proc_id).await.map_err(ApiError::from)?;
    registry.clear_port(project_id);
    Ok(summary_to_status(project_id, &summary, port))
}

pub async fn get_project_dev_server_status(
    manager: &ProcessManager,
    registry: &DevServerRegistry,
    project_id: &str,
) -> ProjectServerStatus {
    let proc_id = dev_server_process_id(project_id);
    let port = registry.get_port(project_id);
    match manager.diagnostics(&proc_id).await {
        Ok(diag) => summary_to_status(project_id, &diag.summary, port),
        Err(_) => ProjectServerStatus {
            project_id: project_id.to_string(),
            mode: "artisan_serve".into(),
            running: false,
            state: ProcessState::NotStarted,
            port: None,
            url: None,
            pid: None,
            last_error: None,
        },
    }
}

pub async fn list_all_project_dev_servers(
    manager: &ProcessManager,
    registry: &DevServerRegistry,
) -> Vec<ProjectServerStatus> {
    let summaries = manager.list_summaries().await;
    let mut out = Vec::new();
    for s in summaries {
        if let Some(pid_key) = s.id.strip_prefix(DEV_SERVER_ID_PREFIX) {
            out.push(summary_to_status(
                pid_key,
                &s,
                registry.get_port(pid_key).or(s.expected_port),
            ));
        }
    }
    out
}

fn summary_to_status(
    project_id: &str,
    summary: &ProcessSummary,
    port: Option<u16>,
) -> ProjectServerStatus {
    let running = matches!(
        summary.state,
        ProcessState::Starting
            | ProcessState::Running
            | ProcessState::Healthy
            | ProcessState::Degraded
    );
    let effective_port = port.or(summary.expected_port);
    let url = if running {
        effective_port.map(|p| format!("http://{DEV_SERVER_BIND_HOST}:{p}/"))
    } else {
        None
    };
    ProjectServerStatus {
        project_id: project_id.to_string(),
        mode: "artisan_serve".into(),
        running,
        state: summary.state,
        port: effective_port,
        url,
        pid: summary.identity.as_ref().map(|i| i.pid),
        last_error: summary.last_failure_reason.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_local_browser_urls_strictly() {
        assert!(validate_local_browser_url("http://127.0.0.1:8000/").is_ok());
        assert!(validate_local_browser_url("http://localhost:8080/home").is_ok());
        assert!(validate_local_browser_url("http://shop.test/").is_ok());
        assert!(validate_local_browser_url("http://shop.test:8080/").is_ok());
        assert!(validate_local_browser_url("http://sub.shop.test/login").is_ok());

        for bad in [
            "https://evil.example/",
            "http://evil.example/",
            "http://localhost@evil.com/",
            "http://127.0.0.1:80@evil.com/",
            "http://user:pass@localhost:8000/",
            "http://evil.com?x=.test",
            "http://evil.com#.test",
            "http://evil.com/.test",
            "http://.test/",
            "http://..test/",
            "http://127.0.0.1.evil.com/",
            "http://0.0.0.0:8000/",
            "http:///path",
            "http://",
            "file:///C:/Windows/System32/cmd.exe",
            "javascript:alert(1)",
            "http://localhost:8000/\r\nX-Injected: 1",
        ] {
            assert!(
                validate_local_browser_url(bad).is_err(),
                "expected rejection for {bad}"
            );
        }
    }

    #[test]
    fn allocates_free_loopback_port_and_avoids_conflicts() {
        let p1 = find_free_loopback_port(&[]).unwrap();
        let p2 = find_free_loopback_port(&[p1]).unwrap();
        assert_ne!(p1, p2);

        let registry = DevServerRegistry::default();
        registry.set_port("proj-a", p1);
        let avoid: Vec<u16> = registry.snapshot_ports().into_values().collect();
        let p3 = find_free_loopback_port(&avoid).unwrap();
        assert_ne!(p3, p1);
        registry.set_port("proj-b", p3);
        assert_ne!(registry.get_port("proj-a"), registry.get_port("proj-b"));
    }

    #[test]
    fn dev_server_process_id_is_valid_and_sanitizes_disallowed_chars() {
        let exe = std::env::current_exe().unwrap();
        for raw_id in [
            "550e8400-e29b-41d4-a716-446655440000",
            "starter_blog",
            "proj:1/foo bar",
            "café@2026",
            "",
        ] {
            let proc_id = dev_server_process_id(raw_id);
            assert!(proc_id.starts_with(DEV_SERVER_ID_PREFIX));
            assert!(!proc_id.contains(':'));
            assert!(
                proc_id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
                "invalid chars in {proc_id}"
            );
            let spec = ProcessSpec::new(proc_id, "Laravel Dev Server (Test)", exe.clone());
            assert!(spec.validate().is_ok(), "failed validate for raw={raw_id}");
        }
    }

    #[tokio::test]
    async fn dev_server_process_id_registers_in_process_manager() {
        let exe = std::env::current_exe().unwrap();
        let project_id = "demo-proj-123";
        let proc_id = dev_server_process_id(project_id);
        let spec = ProcessSpec::new(proc_id, "Laravel Dev Server (Demo)", exe);
        spec.validate().unwrap();

        let manager = ProcessManager::new(localdev_core::SecretRedactor::new());
        let registry = DevServerRegistry::default();
        registry.set_port(project_id, 8012);
        manager
            .register(
                spec,
                Some(HealthCheckConfig::tcp_port(DEV_SERVER_BIND_HOST, 8012)),
            )
            .await
            .unwrap();

        let listed = list_all_project_dev_servers(&manager, &registry).await;
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].project_id, project_id);
        assert_eq!(listed[0].port, Some(8012));

        // Verify collecting active ports from both registry and process manager avoids collisions.
        let mut avoid: Vec<u16> = registry.snapshot_ports().into_values().collect();
        for s in manager.list_summaries().await {
            if let Some(p) = s.expected_port
                && !avoid.contains(&p)
            {
                avoid.push(p);
            }
        }
        assert!(avoid.contains(&8012));
        let next = find_free_loopback_port(&avoid).unwrap();
        assert_ne!(next, 8012);
    }
}
