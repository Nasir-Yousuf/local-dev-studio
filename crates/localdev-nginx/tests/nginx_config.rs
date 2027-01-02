use std::path::PathBuf;

use localdev_core::StoragePaths;
use localdev_nginx::{
    NginxBuildInfo, NginxSiteSpec, build_nginx_process_spec, format_nginx_path,
    parse_nginx_version, render_managed_nginx_conf, render_nginx_site_conf, run_nginx_check,
    validate_site_domain, validate_site_slug, write_managed_nginx_conf, write_nginx_site,
};

fn sample_info(root: &std::path::Path) -> NginxBuildInfo {
    let install_dir = root.join("runtimes").join("nginx").join("nginx-1.30.9");
    NginxBuildInfo {
        runtime_id: Some("nginx-1.30.9".into()),
        install_dir: install_dir.display().to_string(),
        nginx_exe: install_dir.join("nginx.exe").display().to_string(),
        conf_dir: install_dir.join("conf").display().to_string(),
        version: "1.30.9".into(),
        valid: true,
        issues: Vec::new(),
    }
}

#[test]
fn parses_nginx_version_output() {
    assert_eq!(
        parse_nginx_version("nginx version: nginx/1.30.9\r\n"),
        Some("1.30.9".into())
    );
    assert_eq!(parse_nginx_version("not nginx output"), None);
}

#[test]
fn renders_loopback_forward_slash_nginx_conf_without_verbatim_prefix() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
    let info = sample_info(&tmp.path().join("data"));

    let conf = render_managed_nginx_conf(&paths, &info, 8080).unwrap();
    assert!(conf.contains("listen 127.0.0.1:8080 default_server;"));
    assert!(conf.contains("location = /__localdev_health"));
    assert!(conf.contains("return 200 \"ok\\n\";"));
    assert!(conf.contains("sites/*.conf"));
    assert!(!conf.contains(r"\\?\"));
    assert!(!conf.contains('\\') || conf.contains("\\n"));
    assert!(conf.contains("client_body_temp_path"));
    assert!(conf.contains("fastcgi_temp_path"));
}

#[test]
fn formats_verbatim_paths_cleanly_and_rejects_injection_chars() {
    let p = PathBuf::from(r"\\?\C:\LocalDev\config\nginx\nginx.conf");
    assert_eq!(
        format_nginx_path(&p).unwrap(),
        "C:/LocalDev/config/nginx/nginx.conf"
    );
    assert!(format_nginx_path(&PathBuf::from("C:\\bad;path")).is_err());
    assert!(format_nginx_path(&PathBuf::from("C:\\bad\"path")).is_err());
}

#[test]
fn renders_laravel_site_conf_with_fastcgi_and_optional_tls() {
    let tmp = tempfile::tempdir().unwrap();
    let cert = tmp.path().join("shop.test.crt");
    let key = tmp.path().join("shop.test.key");
    std::fs::write(&cert, "cert").unwrap();
    std::fs::write(&key, "key").unwrap();

    let spec = NginxSiteSpec {
        slug: "shop".into(),
        domain: "shop.test".into(),
        project_root: tmp.path().join("projects/shop").display().to_string(),
        document_root: tmp
            .path()
            .join("projects/shop/public")
            .display()
            .to_string(),
        port: 80,
        php_cgi_port: 9001,
        fastcgi_params_path: tmp.path().join("fastcgi_params").display().to_string(),
        tls_cert_path: Some(cert.display().to_string()),
        tls_key_path: Some(key.display().to_string()),
        https_port: Some(443),
    };

    let conf = render_nginx_site_conf(&spec).unwrap();
    assert!(conf.contains("listen 127.0.0.1:80;"));
    assert!(conf.contains("server_name shop.test;"));
    assert!(conf.contains("try_files $uri $uri/ /index.php?$query_string;"));
    assert!(conf.contains("fastcgi_pass 127.0.0.1:9001;"));
    assert!(conf.contains("fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;"));
    assert!(conf.contains("listen 127.0.0.1:443 ssl;"));
    assert!(!conf.contains(r"\\?\"));
}

#[test]
fn rejects_unsafe_slugs_and_domains() {
    assert!(validate_site_slug("../escape").is_err());
    assert!(validate_site_slug("bad/slug").is_err());
    assert!(validate_site_slug("shop;evil").is_err());
    assert!(validate_site_slug("my-app_1").is_ok());

    assert!(validate_site_domain("bad domain.test").is_err());
    assert!(validate_site_domain("a;b.test").is_err());
    assert!(validate_site_domain(".shop.test").is_err());
    assert!(validate_site_domain("shop.test").is_ok());
}

#[test]
fn process_spec_uses_windows_prefix_without_daemon_off() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
    let info = sample_info(&tmp.path().join("data"));
    let conf = paths.config_nginx_dir().join("nginx.conf");
    let (spec, _hc) =
        build_nginx_process_spec(&info, &paths.nginx_cache_dir(), &conf, 8080).unwrap();
    assert!(!spec.args.iter().any(|a| a.contains("daemon off")));
    assert!(spec.args.contains(&"-p".to_string()));
    assert!(spec.args.contains(&"-c".to_string()));
    assert!(spec.kill_on_job_close);
}

#[test]
fn validates_generated_config_with_real_staged_nginx_if_present() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let zip_path = manifest_dir
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("src-tauri")
        .join("bundled-runtimes")
        .join("nginx-1.30.9.zip");
    if !zip_path.is_file() {
        return;
    }

    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
    paths.ensure_layout().unwrap();
    let extract_dir = paths.runtime_nginx_dir().join("nginx-1.30.9");
    localdev_runtime::extract_zip_securely(
        &zip_path,
        &extract_dir,
        &localdev_runtime::ExtractionLimits::default(),
        &tokio_util::sync::CancellationToken::new(),
    )
    .unwrap();
    localdev_runtime::registry::unwrap_single_wrapper_dir(
        &extract_dir,
        std::path::Path::new("nginx.exe"),
        "Nginx",
    )
    .unwrap();

    let info = localdev_nginx::probe_nginx_installation(Some("nginx-1.30.9".into()), &extract_dir);
    assert!(info.valid, "issues: {:?}", info.issues);
    assert_eq!(info.version, "1.30.9");

    let conf = write_managed_nginx_conf(&paths, &info, 18080).unwrap();
    let site_spec = NginxSiteSpec {
        slug: "demo".into(),
        domain: "demo.test".into(),
        project_root: paths
            .default_projects_dir()
            .join("demo")
            .display()
            .to_string(),
        document_root: paths
            .default_projects_dir()
            .join("demo")
            .join("public")
            .display()
            .to_string(),
        port: 18080,
        php_cgi_port: 9012,
        fastcgi_params_path: localdev_nginx::nginx_fastcgi_params_path(&info)
            .display()
            .to_string(),
        tls_cert_path: None,
        tls_key_path: None,
        https_port: None,
    };
    write_nginx_site(&paths, &site_spec).unwrap();

    let (ok, output) = run_nginx_check(
        std::path::Path::new(&info.nginx_exe),
        &paths.nginx_cache_dir(),
        &conf,
    )
    .unwrap();
    assert!(ok, "nginx -t failed: {output}");
}
