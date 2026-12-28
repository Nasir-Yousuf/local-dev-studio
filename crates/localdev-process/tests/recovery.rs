use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

use localdev_process::{
    PersistedProcessRecord, RecoveryStatus, verify_mysql_recovery_server, verify_persisted_identity,
};
use localdev_win::{CREATE_NO_WINDOW, capture_process_identity};

#[test]
fn valid_process_identity_reattaches_and_missing_pid_is_stopped() {
    let mut child = Command::new("ping.exe")
        .args(["-n", "20", "127.0.0.1"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let live = capture_process_identity(child.id()).unwrap();

    let rec = PersistedProcessRecord {
        service_name: "apache".into(),
        runtime_id: Some("apache-2.4".into()),
        pid: Some(live.pid),
        creation_time_100ns: Some(live.creation_time_100ns),
        exe_path: Some(live.executable_path.to_ascii_uppercase().replace('\\', "/")),
        config_path: Some(r"C:\LocalDev\config\apache\httpd.conf".into()),
        data_dir: None,
    };
    let ok = verify_persisted_identity(&rec);
    assert_eq!(ok.status, RecoveryStatus::Reattached);

    // Creation timestamp mismatch simulates PID reuse -> MUST refuse!
    let mut reused = rec.clone();
    reused.creation_time_100ns = Some(live.creation_time_100ns + 1);
    assert_eq!(
        verify_persisted_identity(&reused).status,
        RecoveryStatus::IdentityMismatch
    );

    // Executable mismatch -> MUST refuse!
    let mut wrong_exe = rec.clone();
    wrong_exe.exe_path = Some(r"C:\laragon\bin\apache\httpd.exe".into());
    assert_eq!(
        verify_persisted_identity(&wrong_exe).status,
        RecoveryStatus::IdentityMismatch
    );

    // Missing runtime ID -> MUST refuse (OrphanedUnknown)!
    let mut missing_rt = rec.clone();
    missing_rt.runtime_id = None;
    assert_eq!(
        verify_persisted_identity(&missing_rt).status,
        RecoveryStatus::OrphanedUnknown
    );

    // Clean up child and verify stale PID detection.
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(
        verify_persisted_identity(&rec).status,
        RecoveryStatus::StalePid
    );

    // No PID recorded -> Stopped.
    let stopped = PersistedProcessRecord { pid: None, ..rec };
    assert_eq!(
        verify_persisted_identity(&stopped).status,
        RecoveryStatus::Stopped
    );
}

#[test]
fn mysql_recovery_verifies_datadir_and_rejects_mariadb_or_mismatch() {
    assert!(
        verify_mysql_recovery_server(
            r"C:\LocalDev\data\mysql\default-84",
            r"\\?\c:/localdev/data/mysql/default-84\",
            "8.4.3",
        )
        .is_ok()
    );
    assert!(
        verify_mysql_recovery_server(
            r"C:\LocalDev\data\mysql\default-84",
            r"C:\laragon\data\mysql-8",
            "8.4.3",
        )
        .is_err()
    );
    assert!(
        verify_mysql_recovery_server(
            r"C:\LocalDev\data\mysql\default-84",
            r"C:\LocalDev\data\mysql\default-84",
            "10.4.32-MariaDB",
        )
        .is_err()
    );
}
