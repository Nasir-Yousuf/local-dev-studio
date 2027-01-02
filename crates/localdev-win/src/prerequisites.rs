use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    RegCloseKey, RegGetValueW, RegOpenKeyExW,
};

pub const OFFICIAL_MSVC_BUILD_TOOLS_URL: &str =
    "https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio";
pub const OFFICIAL_VC_REDIST_URL: &str =
    "https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist";

const WEBVIEW2_CLIENT_KEY: &str =
    r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
const WEBVIEW2_CLIENT_KEY_HKCU: &str =
    r"Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
const VC_REDIST_X64_KEY: &str = r"SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PrerequisiteState {
    Ready,
    Warning,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrerequisiteCheck {
    pub id: String,
    pub label: String,
    pub state: PrerequisiteState,
    pub detected_version: Option<String>,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub official_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildToolsReport {
    pub rust_msvc_installed: bool,
    pub rust_msvc_is_default: bool,
    pub vswhere_found: bool,
    pub cl_or_link_found: bool,
    pub windows_sdk_libs_found: bool,
    pub ready_for_msvc_build: bool,
    pub instructions: Vec<String>,
    pub official_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskSpaceReport {
    pub path: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
}

fn to_wide_null(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn reg_read_string(root: HKEY, subkey: &str, value_name: &str) -> Option<String> {
    let wide_key = to_wide_null(subkey);
    let wide_val = to_wide_null(value_name);
    let mut hkey: HKEY = std::ptr::null_mut();

    // SAFETY: Valid null-terminated UTF-16 subkey; handle is closed before returning.
    let status = unsafe { RegOpenKeyExW(root, wide_key.as_ptr(), 0, KEY_READ, &mut hkey) };
    if status != ERROR_SUCCESS {
        return None;
    }

    let mut size: u32 = 0;
    let query_size = unsafe {
        RegGetValueW(
            hkey,
            std::ptr::null(),
            wide_val.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if query_size != ERROR_SUCCESS || size == 0 {
        unsafe { RegCloseKey(hkey) };
        return None;
    }

    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let status = unsafe {
        RegGetValueW(
            hkey,
            std::ptr::null(),
            wide_val.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    unsafe { RegCloseKey(hkey) };
    if status != ERROR_SUCCESS {
        return None;
    }

    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(
        OsString::from_wide(&buf[..len])
            .to_string_lossy()
            .into_owned(),
    )
}

fn reg_read_dword(root: HKEY, subkey: &str, value_name: &str) -> Option<u32> {
    let wide_key = to_wide_null(subkey);
    let wide_val = to_wide_null(value_name);
    let mut hkey: HKEY = std::ptr::null_mut();

    let status = unsafe { RegOpenKeyExW(root, wide_key.as_ptr(), 0, KEY_READ, &mut hkey) };
    if status != ERROR_SUCCESS {
        return None;
    }

    let mut data: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            hkey,
            std::ptr::null(),
            wide_val.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut data as *mut u32).cast(),
            &mut size,
        )
    };
    unsafe { RegCloseKey(hkey) };
    if status == ERROR_SUCCESS {
        Some(data)
    } else {
        None
    }
}

/// Checks whether Microsoft Edge WebView2 Runtime is installed.
pub fn check_webview2() -> PrerequisiteCheck {
    let version = reg_read_string(HKEY_LOCAL_MACHINE, WEBVIEW2_CLIENT_KEY, "pv")
        .or_else(|| reg_read_string(HKEY_CURRENT_USER, WEBVIEW2_CLIENT_KEY_HKCU, "pv"))
        .filter(|v| !v.is_empty() && v != "0.0.0.0");

    match version {
        Some(ver) => PrerequisiteCheck {
            id: "webview2".into(),
            label: "Microsoft Edge WebView2 Runtime".into(),
            state: PrerequisiteState::Ready,
            detected_version: Some(ver),
            detail: "WebView2 Runtime is installed.".into(),
            instructions: None,
            official_url: None,
        },
        None => PrerequisiteCheck {
            id: "webview2".into(),
            label: "Microsoft Edge WebView2 Runtime".into(),
            state: PrerequisiteState::Missing,
            detected_version: None,
            detail: "WebView2 Runtime was not detected in standard registry locations.".into(),
            instructions: Some(
                "Install the Evergreen Microsoft Edge WebView2 Runtime to run LocalDev Studio."
                    .into(),
            ),
            official_url: Some(
                "https://developer.microsoft.com/en-us/microsoft-edge/webview2/".into(),
            ),
        },
    }
}

/// Checks Microsoft Visual C++ Redistributable (x64) required by PHP, Apache, and MySQL.
pub fn check_vc_redist_x64() -> PrerequisiteCheck {
    let installed = reg_read_dword(HKEY_LOCAL_MACHINE, VC_REDIST_X64_KEY, "Installed").unwrap_or(0);
    let version = reg_read_string(HKEY_LOCAL_MACHINE, VC_REDIST_X64_KEY, "Version");
    let major = reg_read_dword(HKEY_LOCAL_MACHINE, VC_REDIST_X64_KEY, "Major");
    let minor = reg_read_dword(HKEY_LOCAL_MACHINE, VC_REDIST_X64_KEY, "Minor");

    if installed == 1 && major.unwrap_or(0) >= 14 {
        let minor_num = minor.unwrap_or(0);
        let state = if minor_num >= 40 {
            PrerequisiteState::Ready
        } else {
            PrerequisiteState::Warning
        };
        let detail = if minor_num >= 50 {
            "Compatible with VS16, VS17, and VS18 runtime builds (PHP 8.2–8.6, Apache, MySQL)."
        } else if minor_num >= 40 {
            "Compatible with VS16 and VS17 runtime builds. Update if installing VS18 builds."
        } else {
            "Older VC++ 14.x runtime detected. Updating to the latest x64 redistributable is recommended."
        };
        PrerequisiteCheck {
            id: "vc_redist_x64".into(),
            label: "Visual C++ Redistributable (x64)".into(),
            state,
            detected_version: version,
            detail: detail.into(),
            instructions: (state != PrerequisiteState::Ready).then(|| {
                "Download and install the latest x64 VC++ Redistributable from Microsoft.".into()
            }),
            official_url: (state != PrerequisiteState::Ready)
                .then(|| OFFICIAL_VC_REDIST_URL.into()),
        }
    } else {
        PrerequisiteCheck {
            id: "vc_redist_x64".into(),
            label: "Visual C++ Redistributable (x64)".into(),
            state: PrerequisiteState::Missing,
            detected_version: version,
            detail: "Required x64 C++ runtime libraries were not found.".into(),
            instructions: Some(
                "Install the Microsoft Visual C++ Redistributable (x64) before running PHP, Apache, or MySQL.".into(),
            ),
            official_url: Some(OFFICIAL_VC_REDIST_URL.into()),
        }
    }
}

/// Checks whether Rust MSVC toolchain and Visual Studio C++ Build Tools are available (OQ-8).
/// Does NOT install or modify anything on the system.
pub fn check_build_tools() -> BuildToolsReport {
    let rustup_out = Command::new("rustup")
        .args(["toolchain", "list"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();

    let rust_msvc_installed = rustup_out.contains("x86_64-pc-windows-msvc");
    let rust_msvc_is_default = rustup_out
        .lines()
        .any(|line| line.contains("x86_64-pc-windows-msvc") && line.contains("default"));

    let vswhere_path =
        PathBuf::from(r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe");
    let vswhere_found = vswhere_path.exists();

    let cl_or_link_found = has_msvc_linker(&vswhere_path);
    let windows_sdk_libs_found = has_windows_sdk_libs();

    let ready_for_msvc_build = rust_msvc_installed && cl_or_link_found && windows_sdk_libs_found;

    let mut instructions = Vec::new();
    if !cl_or_link_found || !windows_sdk_libs_found {
        instructions.push(
            "Download 'Build Tools for Visual Studio 2022' from the official Microsoft page."
                .into(),
        );
        instructions.push(
            "In the Visual Studio Installer, enable the 'Desktop development with C++' workload (includes MSVC v143 build tools and Windows 10/11 SDK)."
                .into(),
        );
    }
    if !rust_msvc_installed {
        instructions.push("Run: rustup toolchain install stable-x86_64-pc-windows-msvc".into());
    } else if !rust_msvc_is_default {
        instructions.push("Run: rustup default stable-x86_64-pc-windows-msvc".into());
    }

    BuildToolsReport {
        rust_msvc_installed,
        rust_msvc_is_default,
        vswhere_found,
        cl_or_link_found,
        windows_sdk_libs_found,
        ready_for_msvc_build,
        instructions,
        official_url: OFFICIAL_MSVC_BUILD_TOOLS_URL.into(),
    }
}

fn has_msvc_linker(vswhere_path: &Path) -> bool {
    if which_in_path("cl.exe").is_some() && which_in_path("link.exe").is_some() {
        return true;
    }

    if !vswhere_path.exists() {
        return false;
    }

    let out = Command::new(vswhere_path)
        .args([
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
        ])
        .output();

    matches!(out, Ok(o) if o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty())
}

fn has_windows_sdk_libs() -> bool {
    let lib_dir = Path::new(r"C:\Program Files (x86)\Windows Kits\10\Lib");
    std::fs::read_dir(lib_dir)
        .map(|entries| entries.flatten().any(|e| e.path().is_dir()))
        .unwrap_or(false)
}

fn which_in_path(exe_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    std::env::split_paths(&path_var)
        .map(|dir| dir.join(exe_name))
        .find(|candidate| candidate.is_file())
}

/// Checks free and total disk space for the volume containing `path`.
pub fn check_disk_space(path: &Path) -> Option<DiskSpaceReport> {
    let mut probe = path;
    while !probe.exists() {
        probe = probe.parent()?;
    }

    let wide = to_wide_null(&probe.to_string_lossy());
    let mut free_available: u64 = 0;
    let mut total_bytes: u64 = 0;
    let mut total_free: u64 = 0;

    // SAFETY: Valid null-terminated path and valid output pointers.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_available,
            &mut total_bytes,
            &mut total_free,
        )
    };
    if ok == 0 {
        return None;
    }

    Some(DiskSpaceReport {
        path: probe.display().to_string(),
        free_bytes: free_available,
        total_bytes,
    })
}

/// Tests whether `path` (or its nearest existing ancestor) is writable by the current user.
///
/// When `path` does not exist yet and the nearest existing ancestor is a Windows drive root
/// (e.g. `C:\`, where standard users can create subdirectories like `C:\LocalDev` even though
/// `FILE_ADD_FILE` returns `os error 5`), probes by creating and immediately removing a
/// uniquely named temporary directory instead of a file.
pub fn check_dir_writable(path: &Path) -> Result<(), String> {
    let mut probe = path;
    let walked_up = !probe.exists();
    while !probe.exists() {
        probe = probe
            .parent()
            .ok_or_else(|| format!("No existing parent directory found for {}", path.display()))?;
    }

    let is_root = probe.parent().is_none();
    if walked_up && is_root {
        return probe_dir_creation(probe);
    }

    let marker = probe.join(format!(".localdev-write-probe-{}", uuid::Uuid::new_v4()));
    match std::fs::write(&marker, b"ok") {
        Ok(()) => {
            let _ = std::fs::remove_file(&marker);
            Ok(())
        }
        Err(file_err) => {
            if walked_up {
                probe_dir_creation(probe)
            } else {
                Err(format!(
                    "Directory {} is not writable: {file_err}",
                    probe.display()
                ))
            }
        }
    }
}

fn probe_dir_creation(parent: &Path) -> Result<(), String> {
    let probe_dir = parent.join(format!(".localdev-write-probe-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&probe_dir)
        .map_err(|e| format!("Directory {} is not writable: {e}", parent.display()))?;
    let _ = std::fs::remove_dir(&probe_dir);
    Ok(())
}

/// Runs the core Phase 1 prerequisite checks (never modifies the host).
pub fn run_prerequisite_checks(data_root: &Path) -> Vec<PrerequisiteCheck> {
    let mut checks = vec![check_webview2(), check_vc_redist_x64()];

    let bt = check_build_tools();
    checks.push(PrerequisiteCheck {
        id: "msvc_build_tools".into(),
        label: "Rust MSVC & VS C++ Build Tools (source builds)".into(),
        state: if bt.ready_for_msvc_build {
            PrerequisiteState::Ready
        } else {
            PrerequisiteState::Warning
        },
        detected_version: Some(format!(
            "rust-msvc={}, linker={}, sdk={}",
            bt.rust_msvc_installed, bt.cl_or_link_found, bt.windows_sdk_libs_found
        )),
        detail: if bt.ready_for_msvc_build {
            "MSVC toolchain and Windows SDK are ready for building Tauri 2 on Windows.".into()
        } else {
            "Visual Studio C++ Build Tools / Windows SDK are incomplete or missing.".into()
        },
        instructions: (!bt.instructions.is_empty()).then(|| bt.instructions.join(" ")),
        official_url: (!bt.ready_for_msvc_build).then_some(bt.official_url),
    });

    if let Some(space) = check_disk_space(data_root) {
        let free_gb = space.free_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let state = if free_gb >= 5.0 {
            PrerequisiteState::Ready
        } else if free_gb >= 2.0 {
            PrerequisiteState::Warning
        } else {
            PrerequisiteState::Missing
        };
        checks.push(PrerequisiteCheck {
            id: "disk_space".into(),
            label: "Available Disk Space".into(),
            state,
            detected_version: Some(format!("{free_gb:.1} GB free")),
            detail: format!("Checked volume hosting {}.", space.path),
            instructions: (state != PrerequisiteState::Ready).then(|| {
                "Free at least 5 GB before installing runtimes and creating databases.".into()
            }),
            official_url: None,
        });
    }

    match check_dir_writable(data_root) {
        Ok(()) => checks.push(PrerequisiteCheck {
            id: "data_root_writable".into(),
            label: "Data Root Write Access".into(),
            state: PrerequisiteState::Ready,
            detected_version: None,
            detail: format!("{} is writable by the current user.", data_root.display()),
            instructions: None,
            official_url: None,
        }),
        Err(msg) => checks.push(PrerequisiteCheck {
            id: "data_root_writable".into(),
            label: "Data Root Write Access".into(),
            state: PrerequisiteState::Missing,
            detected_version: None,
            detail: msg,
            instructions: Some(
                "Choose a user-writable Data Root (e.g., C:\\LocalDev or D:\\LocalDev) outside Program Files."
                    .into(),
            ),
            official_url: None,
        }),
    }

    checks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_writable_temp_dir_and_disk_space() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(check_dir_writable(tmp.path()).is_ok());

        let nested_missing = tmp.path().join("nonexistent").join("LocalDev");
        assert!(check_dir_writable(&nested_missing).is_ok());
        assert!(probe_dir_creation(tmp.path()).is_ok());
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);

        let drive_root = Path::new(r"C:\");
        assert!(drive_root.parent().is_none());
        assert!(Path::new(r"C:\LocalDev").parent().is_some());

        let space = check_disk_space(tmp.path()).expect("disk space should be readable");
        assert!(space.total_bytes > 0);
        assert!(space.free_bytes > 0);
    }

    #[test]
    fn build_tools_check_returns_official_url() {
        let report = check_build_tools();
        assert_eq!(report.official_url, OFFICIAL_MSVC_BUILD_TOOLS_URL);
    }

    #[test]
    fn prerequisite_checks_return_expected_ids() {
        let tmp = tempfile::tempdir().unwrap();
        let checks = run_prerequisite_checks(tmp.path());
        let ids: Vec<&str> = checks.iter().map(|c| c.id.as_str()).collect();
        assert!(ids.contains(&"webview2"));
        assert!(ids.contains(&"vc_redist_x64"));
        assert!(ids.contains(&"msvc_build_tools"));
        assert!(ids.contains(&"disk_space"));
        assert!(ids.contains(&"data_root_writable"));
    }
}
