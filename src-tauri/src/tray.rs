use std::collections::HashMap;

use localdev_apache::APACHE_PROCESS_ID;
use localdev_core::ProjectDbRow;
use localdev_mysql::mysql_process_id;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::AppState;
use crate::commands::settings::select_active_mysql_row;
use crate::dev_server::validate_local_browser_url;
use crate::domains_ipc::format_effective_url;
use crate::orchestrator::active_managed_services;

pub const TRAY_ID: &str = "localdev-tray";
pub const TRAY_PROJECT_MENU_PREFIX: &str = "tray_project:";
pub const MAX_RECENT_TRAY_PROJECTS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayStackHealth {
    Running,
    Degraded,
    Stopped,
}

impl TrayStackHealth {
    pub fn as_label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Degraded => "Degraded",
            Self::Stopped => "Stopped",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayProjectMenuItem {
    pub menu_id: String,
    pub label: String,
    pub url: String,
}

fn is_service_up(state: &str) -> bool {
    matches!(
        state.to_ascii_lowercase().as_str(),
        "running" | "healthy" | "reattached"
    )
}

fn is_service_degraded(state: &str) -> bool {
    matches!(
        state.to_ascii_lowercase().as_str(),
        "failed" | "unhealthy" | "degraded" | "crashed" | "error"
    )
}

pub fn classify_tray_stack_health(apache_state: &str, mysql_state: &str) -> TrayStackHealth {
    if is_service_degraded(apache_state) || is_service_degraded(mysql_state) {
        TrayStackHealth::Degraded
    } else if is_service_up(apache_state) || is_service_up(mysql_state) {
        TrayStackHealth::Running
    } else {
        TrayStackHealth::Stopped
    }
}

pub fn format_tray_tooltip(apache_state: &str, mysql_state: &str) -> String {
    let health = classify_tray_stack_health(apache_state, mysql_state);
    format!(
        "LocalDev Studio — {} (Apache: {}, MySQL: {})",
        health.as_label(),
        apache_state,
        mysql_state
    )
}

pub fn parse_tray_project_menu_id(menu_id: &str) -> Option<&str> {
    menu_id
        .strip_prefix(TRAY_PROJECT_MENU_PREFIX)
        .filter(|id| !id.trim().is_empty())
}

pub fn resolve_project_tray_url(
    project: &ProjectDbRow,
    apache_port: u16,
    active_dev_ports: &HashMap<String, u16>,
) -> Option<String> {
    let raw = if let Some(port) = active_dev_ports.get(&project.id) {
        format!("http://127.0.0.1:{port}/")
    } else {
        let domain = project.domain.as_deref()?;
        format_effective_url(domain.trim(), apache_port)
    };
    validate_local_browser_url(&raw).ok()
}

/// Builds up to `MAX_RECENT_TRAY_PROJECTS` validated menu items ordered by `updated_at` desc.
pub fn build_recent_project_items(
    projects: &[ProjectDbRow],
    apache_port: u16,
    active_dev_ports: &HashMap<String, u16>,
) -> Vec<TrayProjectMenuItem> {
    let mut sorted: Vec<&ProjectDbRow> = projects.iter().collect();
    sorted.sort_by(|a, b| {
        b.updated_at.cmp(&a.updated_at).then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });

    let mut items = Vec::new();
    for p in sorted {
        if items.len() >= MAX_RECENT_TRAY_PROJECTS {
            break;
        }
        if let Some(url) = resolve_project_tray_url(p, apache_port, active_dev_ports) {
            let display_target = url
                .trim_start_matches("http://")
                .trim_end_matches('/')
                .to_string();
            items.push(TrayProjectMenuItem {
                menu_id: format!("{TRAY_PROJECT_MENU_PREFIX}{}", p.id),
                label: format!("{} ({})", p.name, display_target),
                url,
            });
        }
    }
    items
}

fn build_tray_menu<R: tauri::Runtime, M: Manager<R>>(
    manager: &M,
    apache_state: &str,
    mysql_state: &str,
    recent: &[TrayProjectMenuItem],
) -> Result<Menu<R>, tauri::Error> {
    let menu = Menu::new(manager)?;
    let health = classify_tray_stack_health(apache_state, mysql_state);
    let open_item = MenuItem::with_id(
        manager,
        "tray_open",
        "Open LocalDev Studio",
        true,
        None::<&str>,
    )?;
    let status_item = MenuItem::with_id(
        manager,
        "tray_status",
        format!("Stack: {}", health.as_label()),
        false,
        None::<&str>,
    )?;
    let sep1 = PredefinedMenuItem::separator(manager)?;

    let recent_sub = Submenu::with_id(manager, "tray_recent_projects", "Recent Projects", true)?;
    if recent.is_empty() {
        let empty = MenuItem::with_id(
            manager,
            "tray_recent_empty",
            "No local project URLs yet",
            false,
            None::<&str>,
        )?;
        recent_sub.append(&empty)?;
    } else {
        for item in recent {
            let entry = MenuItem::with_id(manager, &item.menu_id, &item.label, true, None::<&str>)?;
            recent_sub.append(&entry)?;
        }
    }

    let sep2 = PredefinedMenuItem::separator(manager)?;
    let start_all_item =
        MenuItem::with_id(manager, "tray_start_all", "Start Stack", true, None::<&str>)?;
    let stop_all_item =
        MenuItem::with_id(manager, "tray_stop_all", "Stop Stack", true, None::<&str>)?;
    let sep3 = PredefinedMenuItem::separator(manager)?;
    let quit_item = MenuItem::with_id(manager, "tray_quit", "Quit", true, None::<&str>)?;

    menu.append(&open_item)?;
    menu.append(&status_item)?;
    menu.append(&sep1)?;
    menu.append(&recent_sub)?;
    menu.append(&sep2)?;
    menu.append(&start_all_item)?;
    menu.append(&stop_all_item)?;
    menu.append(&sep3)?;
    menu.append(&quit_item)?;
    Ok(menu)
}

fn open_tray_project(app_handle: &AppHandle, project_id: &str) {
    let Some(state) = app_handle.try_state::<AppState>() else {
        return;
    };
    let active_ports = state.dev_server_registry.snapshot_ports();
    let url_opt = state.db.lock().ok().and_then(|db| {
        let settings = db.get_settings().ok()?;
        let project = db.get_project(project_id).ok().flatten()?;
        resolve_project_tray_url(&project, settings.apache_port, &active_ports)
    });
    if let Some(url) = url_opt {
        if let Err(err) = app_handle.opener().open_url(url, None::<&str>) {
            tracing::warn!(project_id, error = %err, "Failed to open project URL from tray");
        }
    } else {
        tracing::warn!(
            project_id,
            "Tray project has no valid local HTTP URL to open"
        );
    }
}

/// Rebuilds the tray menu (dynamic Recent Projects submenu) and live tooltip from current state.
/// Safe to invoke after any stack or project mutation; no-ops if tray/state is not initialized.
pub fn refresh_system_tray(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let Some(tray) = app.tray_by_id(TRAY_ID) else {
            return;
        };
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };

        let (apache_port, preferred_mysql, projects) = match state.db.lock() {
            Ok(db) => {
                let settings = db.get_settings().unwrap_or_default();
                let preferred = settings.active_mysql_instance_id.clone();
                let projects = db.list_projects().unwrap_or_default();
                let mysql_id = db.list_mysql_instances().ok().and_then(|rows| {
                    select_active_mysql_row(rows, preferred.as_deref()).map(|r| r.id)
                });
                (settings.apache_port, mysql_id, projects)
            }
            Err(_) => return,
        };

        let active_ports = state.dev_server_registry.snapshot_ports();
        let summaries = state.process_manager.list_summaries().await;

        let apache_state = summaries
            .iter()
            .find(|s| s.id == APACHE_PROCESS_ID)
            .map(|s| format!("{:?}", s.state))
            .unwrap_or_else(|| "Stopped".into());

        let mysql_state = preferred_mysql
            .as_deref()
            .map(mysql_process_id)
            .and_then(|pid| summaries.iter().find(|s| s.id == pid))
            .or_else(|| summaries.iter().find(|s| s.id.starts_with("mysql:")))
            .map(|s| format!("{:?}", s.state))
            .unwrap_or_else(|| "Stopped".into());

        let recent = build_recent_project_items(&projects, apache_port, &active_ports);
        let tooltip = format_tray_tooltip(&apache_state, &mysql_state);

        if let Ok(menu) = build_tray_menu(&app, &apache_state, &mysql_state, &recent) {
            let _ = tray.set_menu(Some(menu));
        }
        let _ = tray.set_tooltip(Some(tooltip));
    });
}

/// Builds the native Windows System Tray icon & quick menu (`F-07`).
/// Respects the graceful-shutdown exit guard (`stack_op_lock` + `allow_exit`).
pub fn init_system_tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let (apache_port, projects) = app
        .try_state::<AppState>()
        .and_then(|st| {
            st.db.lock().ok().map(|db| {
                let s = db.get_settings().unwrap_or_default();
                let p = db.list_projects().unwrap_or_default();
                (s.apache_port, p)
            })
        })
        .unwrap_or((80, Vec::new()));

    let recent = build_recent_project_items(&projects, apache_port, &HashMap::new());
    let menu = build_tray_menu(app, "Stopped", "Stopped", &recent)?;
    let tooltip = format_tray_tooltip("Stopped", "Stopped");

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip(tooltip)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
                && let Some(win) = tray.app_handle().get_webview_window("main")
            {
                let _ = win.show();
                let _ = win.set_focus();
            }
        })
        .on_menu_event(|app_handle, event| {
            let id = event.id.as_ref();
            if let Some(project_id) = parse_tray_project_menu_id(id) {
                open_tray_project(app_handle, project_id);
                return;
            }
            match id {
                "tray_open" => {
                    if let Some(win) = app_handle.get_webview_window("main") {
                        let _ = win.show();
                        let _ = win.set_focus();
                    }
                }
                "tray_start_all" => {
                    let _ = app_handle.emit("localdev://tray-action", "start_all");
                }
                "tray_stop_all" => {
                    let _ = app_handle.emit("localdev://tray-action", "stop_all");
                }
                "tray_quit" => {
                    let handle = app_handle.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = handle.state::<AppState>();
                        let _op_guard = state.stack_op_lock.lock().await;
                        let active = active_managed_services(&state.process_manager).await;
                        if active.is_empty() {
                            state
                                .allow_exit
                                .store(true, std::sync::atomic::Ordering::SeqCst);
                            drop(_op_guard);
                            handle.exit(0);
                        } else {
                            drop(_op_guard);
                            if let Some(win) = handle.get_webview_window("main") {
                                let _ = win.show();
                                let _ = win.set_focus();
                                let _ = win.emit("localdev://exit-requested", active);
                            }
                        }
                    });
                }
                _ => {}
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    let _tray = builder.build(app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use localdev_core::{ProjectHealthStatus, ProjectServeMode};

    fn mk_project(id: &str, name: &str, domain: Option<&str>, updated_at: &str) -> ProjectDbRow {
        ProjectDbRow {
            id: id.into(),
            name: name.into(),
            root_path: format!(r"C:\LocalDev\projects\{name}"),
            canonical_root_key: format!(r"c:\localdev\projects\{name}"),
            project_type: "laravel".into(),
            laravel_version: Some("12.0".into()),
            php_requirement: Some("^8.2".into()),
            php_runtime_id: Some("php-8.4.29-nts".into()),
            composer_runtime_id: None,
            domain: domain.map(ToString::to_string),
            serve_mode: ProjectServeMode::Apache,
            vhost_id: None,
            mysql_instance_id: None,
            db_name: None,
            db_user: None,
            db_credential_ref: None,
            health_status: ProjectHealthStatus::Healthy,
            last_health_check_at: None,
            last_error: None,
            created_at: "2026-12-01T00:00:00Z".into(),
            updated_at: updated_at.into(),
        }
    }

    #[test]
    fn formats_tooltip_and_classifies_stack_health() {
        assert_eq!(
            classify_tray_stack_health("Stopped", "Stopped"),
            TrayStackHealth::Stopped
        );
        assert_eq!(
            classify_tray_stack_health("Healthy", "Stopped"),
            TrayStackHealth::Running
        );
        assert_eq!(
            classify_tray_stack_health("Running", "Healthy"),
            TrayStackHealth::Running
        );
        assert_eq!(
            classify_tray_stack_health("Failed", "Healthy"),
            TrayStackHealth::Degraded
        );
        assert_eq!(
            classify_tray_stack_health("Stopped", "Unhealthy"),
            TrayStackHealth::Degraded
        );
        assert!(format_tray_tooltip("Healthy", "Healthy").contains("Running"));
        assert!(format_tray_tooltip("Failed", "Stopped").contains("Degraded"));
        assert!(format_tray_tooltip("Stopped", "Stopped").contains("Stopped"));
    }

    #[test]
    fn builds_validated_recent_project_items_capped_and_ordered() {
        let mut projects = Vec::new();
        for i in 0..10 {
            projects.push(mk_project(
                &format!("p-{i}"),
                &format!("app-{i}"),
                Some(&format!("app-{i}.test")),
                &format!("2026-12-{:02}T00:00:00Z", i + 1),
            ));
        }
        // Unsafe external domain and domainless project without dev server must be skipped.
        projects.push(mk_project(
            "p-evil",
            "evil",
            Some("localhost@evil.com"),
            "2026-12-25T00:00:00Z",
        ));
        projects.push(mk_project("p-none", "no-url", None, "2026-12-24T00:00:00Z"));
        // Domainless project WITH active loopback dev server port MUST appear first.
        projects.push(mk_project(
            "p-dev",
            "live-dev",
            None,
            "2026-12-30T00:00:00Z",
        ));

        let mut dev_ports = HashMap::new();
        dev_ports.insert("p-dev".into(), 8005);

        let items = build_recent_project_items(&projects, 80, &dev_ports);
        assert_eq!(items.len(), MAX_RECENT_TRAY_PROJECTS);
        assert_eq!(items[0].menu_id, "tray_project:p-dev");
        assert_eq!(items[0].url, "http://127.0.0.1:8005/");
        assert_eq!(items[1].menu_id, "tray_project:p-9");
        assert_eq!(items[1].url, "http://app-9.test/");
        assert!(items.iter().all(|i| !i.menu_id.contains("p-evil")));
        assert!(items.iter().all(|i| !i.menu_id.contains("p-none")));

        assert_eq!(
            parse_tray_project_menu_id("tray_project:abc-1"),
            Some("abc-1")
        );
        assert_eq!(parse_tray_project_menu_id("tray_project:"), None);
        assert_eq!(parse_tray_project_menu_id("tray_quit"), None);
    }
}
