use std::fs;
use std::path::{Path, PathBuf};

use localdev_apache::{
    ApacheConfigSettings, apply_managed_apache_config, ensure_default_web_assets,
    probe_apache_installation,
};
use localdev_core::{ErrorCode, MetadataDb, RuntimeDbRow, StoragePaths, VirtualHostDbRow};
use localdev_domains::{DomainState, compute_bytes_sha256, system_hosts_path};
use localdev_studio_lib::projects_ipc::{
    ProjectRegisterRequest, ProjectSyncVhostRequest, ProjectUnregisterRequest,
    build_terminal_launch_plan, discover_project_impl, list_project_summaries_impl,
    project_detail_impl, register_project_impl, resolve_validated_project_folder,
    sync_project_vhost_impl, unregister_project_impl,
};

fn setup_env() -> (tempfile::TempDir, StoragePaths, MetadataDb) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data_root")).unwrap();
    paths.ensure_layout().unwrap();
    let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();
    (tmp, paths, db)
}

fn create_laravel_fixture(dir: &Path) {
    fs::create_dir_all(dir.join("public")).unwrap();
    fs::create_dir_all(dir.join("vendor")).unwrap();
    fs::create_dir_all(dir.join("storage").join("logs")).unwrap();
    fs::write(
        dir.join("composer.json"),
        r#"{"name":"acme/m4","require":{"php":"^8.2","laravel/framework":"^12.0"}}"#,
    )
    .unwrap();
    fs::write(dir.join("artisan"), "#!/usr/bin/env php\n<?php\n").unwrap();
    fs::write(dir.join("public").join("index.php"), "<?php\n").unwrap();
    fs::write(dir.join("vendor").join("autoload.php"), "<?php\n").unwrap();
    fs::write(
        dir.join(".env"),
        "APP_KEY=base64:CANARY_M4_KEY==\nDB_PASSWORD=CANARY_M4_DB_PW\n",
    )
    .unwrap();
}

fn find_host_apache_root() -> Option<PathBuf> {
    let laragon = Path::new(r"C:\laragon\bin\apache");
    if laragon.is_dir()
        && let Ok(entries) = fs::read_dir(laragon)
    {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.join("bin").join("httpd.exe").is_file() {
                return Some(p);
            }
        }
    }
    let xampp = PathBuf::from(r"C:\xampp\apache");
    xampp
        .join("bin")
        .join("httpd.exe")
        .is_file()
        .then_some(xampp)
}

#[test]
fn project_ipc_registration_detail_redaction_conflicts_and_safe_unregister() {
    let hosts_before = system_hosts_path()
        .ok()
        .and_then(|p| fs::read(p).ok())
        .map(|b| compute_bytes_sha256(&b));

    let (_tmp, paths, mut db) = setup_env();
    let app_dir = paths.default_projects_dir().join("m4-shop");
    create_laravel_fixture(&app_dir);

    // Reject unknown fields on strict IPC DTOs.
    assert!(
        serde_json::from_str::<ProjectRegisterRequest>(
            r#"{"name":"x","root_path":"C:\\a","unexpected":true}"#
        )
        .is_err()
    );

    // Read-only discovery does not leak secrets.
    let disc = discover_project_impl(&paths, &app_dir.display().to_string()).unwrap();
    assert!(disc.is_laravel_project);
    let disc_json = serde_json::to_string(&disc).unwrap();
    assert!(!disc_json.contains("CANARY_M4_KEY"));
    assert!(!disc_json.contains("CANARY_M4_DB_PW"));

    // Register project & reject duplicate casing.
    let registered = register_project_impl(
        &paths,
        &mut db,
        ProjectRegisterRequest {
            id: Some("proj-m4".into()),
            name: "M4 Shop".into(),
            root_path: app_dir.display().to_string(),
            php_runtime_id: None,
            composer_runtime_id: None,
        },
    )
    .unwrap();
    assert_eq!(registered.id, "proj-m4");

    let dup_err = register_project_impl(
        &paths,
        &mut db,
        ProjectRegisterRequest {
            id: Some("proj-m4-dup".into()),
            name: "M4 Dup".into(),
            root_path: app_dir.display().to_string().to_ascii_uppercase(),
            php_runtime_id: None,
            composer_runtime_id: None,
        },
    )
    .unwrap_err();
    assert_eq!(dup_err.code, ErrorCode::Conflict);

    // Detail view serializes cleanly and leaks zero secrets.
    let detail = project_detail_impl(&paths, &db, "proj-m4", None, 8080, None).unwrap();
    let detail_json = serde_json::to_string(&detail).unwrap();
    assert!(!detail_json.contains("CANARY_M4_KEY"));
    assert!(!detail_json.contains("CANARY_M4_DB_PW"));

    // Attach a VirtualHost row manually (no real hosts write!) and verify DomainState integration.
    db.upsert_virtual_host(&VirtualHostDbRow {
        id: "proj-proj-m4".into(),
        project_id: Some("proj-m4".into()),
        domain: "m4-shop.test".into(),
        document_root: app_dir.join("public").display().to_string(),
        php_runtime_id: None,
        enabled: true,
        config_path: r"C:\LocalDev\config\apache\vhosts\proj-proj-m4.conf".into(),
        hosts_synced: false,
    })
    .unwrap();

    let fake_hosts = b"127.0.0.1 localhost\r\n";
    let list = list_project_summaries_impl(&db, 8080, Some(fake_hosts)).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].domain.as_deref(), Some("m4-shop.test"));
    assert_eq!(
        list[0].effective_url.as_deref(),
        Some("http://m4-shop.test:8080/")
    );
    assert_eq!(list[0].domain_state, Some(DomainState::VhostOnly));

    // Conflict detection via external hosts entry.
    let conflict_hosts = b"127.0.0.1 m4-shop.test\r\n";
    let list_conflict = list_project_summaries_impl(&db, 8080, Some(conflict_hosts)).unwrap();
    assert_eq!(list_conflict[0].domain_state, Some(DomainState::Conflict));

    // Safe unregister leaves project files intact!
    let unreg = unregister_project_impl(
        &paths,
        &mut db,
        None,
        ProjectUnregisterRequest {
            project_id: "proj-m4".into(),
            remove_vhost: false,
            remove_credential: false,
        },
    )
    .unwrap();
    assert_eq!(unreg.project_id, "proj-m4");
    assert!(app_dir.join("artisan").is_file());
    assert!(db.list_projects().unwrap().is_empty());

    // Confirm real Windows hosts file was NEVER modified.
    if let Some(before) = hosts_before {
        let after = system_hosts_path()
            .ok()
            .and_then(|p| fs::read(p).ok())
            .map(|b| compute_bytes_sha256(&b))
            .unwrap();
        assert_eq!(
            before, after,
            "Real Windows hosts file must stay untouched!"
        );
    }
}

#[test]
fn vhost_sync_rejects_non_test_domain_duplicate_and_missing_fastcgi() {
    let Some(apache_root) = find_host_apache_root() else {
        eprintln!("No host Apache found; skipping M4 vhost sync check.");
        return;
    };
    let (_tmp, paths, mut db) = setup_env();
    let apache_info = probe_apache_installation(
        &apache_root,
        false,
        Some("m4-apache".into()),
        "host-readonly",
    )
    .unwrap();
    let doc_root = ensure_default_web_assets(&paths).unwrap();
    let mut cfg = ApacheConfigSettings::default_for_root(doc_root.display().to_string());
    cfg.port = 18089;
    cfg.fastcgi_enabled = false;
    apply_managed_apache_config(&paths, &apache_info, &cfg, None).unwrap();

    let app_a = paths.default_projects_dir().join("site-a");
    let app_b = paths.default_projects_dir().join("site-b");
    create_laravel_fixture(&app_a);
    create_laravel_fixture(&app_b);

    let now = chrono::Utc::now().to_rfc3339();
    db.upsert_runtime(&RuntimeDbRow {
        id: "php-missing-fastcgi".into(),
        kind: "php".into(),
        version: "8.4.0".into(),
        source: "managed".into(),
        install_path: r"C:\LocalDev\runtimes\php\missing".into(),
        sha256: None,
        verified_at: None,
        is_default: false,
        created_at: now,
        metadata_json: None,
        install_status: "installed".into(),
        verification_status: "verified".into(),
        arch: "x64".into(),
    })
    .unwrap();

    register_project_impl(
        &paths,
        &mut db,
        ProjectRegisterRequest {
            id: Some("proj-a".into()),
            name: "Site A".into(),
            root_path: app_a.display().to_string(),
            php_runtime_id: Some("php-missing-fastcgi".into()),
            composer_runtime_id: None,
        },
    )
    .unwrap();
    register_project_impl(
        &paths,
        &mut db,
        ProjectRegisterRequest {
            id: Some("proj-b".into()),
            name: "Site B".into(),
            root_path: app_b.display().to_string(),
            php_runtime_id: Some("php-missing-fastcgi".into()),
            composer_runtime_id: None,
        },
    )
    .unwrap();

    // Rejects non-.test domain.
    let bad_tld = sync_project_vhost_impl(
        &paths,
        &mut db,
        &apache_info,
        18089,
        ProjectSyncVhostRequest {
            project_id: "proj-a".into(),
            domain: "evil.com".into(),
            enabled: true,
        },
    )
    .unwrap_err();
    assert_eq!(bad_tld.code, ErrorCode::ValidationFailed);

    // Rejects duplicate domain across two projects.
    db.upsert_virtual_host(&VirtualHostDbRow {
        id: "proj-proj-a".into(),
        project_id: Some("proj-a".into()),
        domain: "shared.test".into(),
        document_root: app_a.join("public").display().to_string(),
        php_runtime_id: None,
        enabled: true,
        config_path: r"C:\LocalDev\config\apache\vhosts\proj-proj-a.conf".into(),
        hosts_synced: false,
    })
    .unwrap();
    let dup = sync_project_vhost_impl(
        &paths,
        &mut db,
        &apache_info,
        18089,
        ProjectSyncVhostRequest {
            project_id: "proj-b".into(),
            domain: "shared.test".into(),
            enabled: true,
        },
    )
    .unwrap_err();
    assert_eq!(dup.code, ErrorCode::Conflict);

    // Fails closed when selected PHP runtime / FastCGI is missing (never serves PHP plaintext!).
    let no_php = sync_project_vhost_impl(
        &paths,
        &mut db,
        &apache_info,
        18089,
        ProjectSyncVhostRequest {
            project_id: "proj-b".into(),
            domain: "unique-b.test".into(),
            enabled: true,
        },
    )
    .unwrap_err();
    assert_eq!(no_php.code, ErrorCode::NotFound);
}

#[test]
fn open_folder_and_terminal_plan_enforce_strict_paths_and_isolated_env() {
    let (tmp, paths, mut db) = setup_env();
    let app_dir = paths.default_projects_dir().join("term-app");
    create_laravel_fixture(&app_dir);

    register_project_impl(
        &paths,
        &mut db,
        ProjectRegisterRequest {
            id: Some("proj-term".into()),
            name: "Term App".into(),
            root_path: app_dir.display().to_string(),
            php_runtime_id: None,
            composer_runtime_id: None,
        },
    )
    .unwrap();

    // Unknown project ID rejected (never opens arbitrary path).
    assert_eq!(
        resolve_validated_project_folder(&db, "does-not-exist")
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );

    let resolved = resolve_validated_project_folder(&db, "proj-term").unwrap();
    assert!(resolved.ends_with(r"projects\term-app"));

    let fake_php = tmp.path().join("php-bin").join("php.exe");
    let fake_ini = tmp.path().join("php-cfg").join("php.ini");
    let fake_comp = tmp.path().join("comp-bin");
    let plan = build_terminal_launch_plan(
        &resolved,
        Some(&fake_php),
        Some(&fake_ini),
        Some(&fake_comp),
    )
    .unwrap();
    assert!(
        plan.executable
            .to_ascii_lowercase()
            .ends_with("powershell.exe")
    );
    assert_eq!(plan.args, vec!["-NoExit", "-NoProfile"]);
    assert_eq!(plan.working_dir, resolved.display().to_string());
    let path_env = plan.env.get("PATH").unwrap();
    assert!(path_env.starts_with(&fake_php.parent().unwrap().display().to_string()));
    assert!(path_env.contains(&fake_comp.display().to_string()));
    assert_eq!(
        plan.env.get("PHPRC").map(String::as_str),
        Some(fake_ini.parent().unwrap().display().to_string().as_str())
    );

    // Junction directory refused for terminal launch.
    #[cfg(windows)]
    {
        let outside = tmp.path().join("outside-term");
        fs::create_dir_all(&outside).unwrap();
        let junction = paths.default_projects_dir().join("junc-term");
        let st = std::process::Command::new("cmd.exe")
            .args([
                "/c",
                "mklink",
                "/J",
                &junction.display().to_string(),
                &outside.display().to_string(),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(st.success());
        assert!(build_terminal_launch_plan(&junction, None, None, None).is_err());
        let _ = fs::remove_dir(&junction);
    }
}
