use std::path::{Path, PathBuf};
use std::process::Command;

use localdev_core::paths::{is_reparse_point, resolve_candidate_path};
use localdev_core::{ApiError, ErrorCode};
use serde::{Deserialize, Serialize};

pub const ALLOWED_EDITOR_IDS: &[&str] = &["vscode", "phpstorm", "cursor", "antigravity"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedEditor {
    pub id: String,
    pub name: String,
    pub executable_path: String,
}

pub fn validate_editor_id(editor_id: &str) -> Result<&'static str, ApiError> {
    let norm = editor_id.trim().to_ascii_lowercase();
    for &allowed in ALLOWED_EDITOR_IDS {
        if norm == allowed {
            return Ok(allowed);
        }
    }
    Err(ApiError::new(
        ErrorCode::ValidationFailed,
        format!(
            "Unsupported editor ID '{editor_id}'. Allowed: vscode, phpstorm, cursor, antigravity."
        ),
    ))
}

#[cfg(windows)]
fn query_app_paths_registry(exe_name: &str) -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };
    let subkey = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe_name}");
    let wide_subkey: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();

    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut hkey: HKEY = std::ptr::null_mut();
        // SAFETY: wide_subkey is null-terminated; hkey is a valid local output pointer.
        let open_rc = unsafe { RegOpenKeyExW(root, wide_subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
        if open_rc != 0 || hkey.is_null() {
            continue;
        }
        let mut buf = vec![0u16; 1024];
        let mut byte_len: u32 = (buf.len() * 2) as u32;
        let mut val_type: u32 = 0;
        // SAFETY: hkey is open; buf has byte_len capacity.
        let query_rc = unsafe {
            RegQueryValueExW(
                hkey,
                std::ptr::null(),
                std::ptr::null_mut(),
                &mut val_type,
                buf.as_mut_ptr() as *mut u8,
                &mut byte_len,
            )
        };
        // SAFETY: closing the successfully opened registry handle.
        unsafe { RegCloseKey(hkey) };
        if query_rc == 0 && (val_type == 1 || val_type == 2) {
            let u16_len = (byte_len as usize) / 2;
            let raw = String::from_utf16_lossy(&buf[..u16_len]);
            let trimmed = raw.trim_end_matches('\0').trim().trim_matches('"');
            let p = PathBuf::from(trimmed);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(not(windows))]
fn query_app_paths_registry(_exe_name: &str) -> Option<PathBuf> {
    None
}

fn first_existing(candidates: Vec<PathBuf>) -> Option<PathBuf> {
    candidates.into_iter().find(|p| p.is_file())
}

fn vscode_candidates(local: Option<&Path>, pf: Option<&Path>, pf86: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(l) = local {
        out.push(
            l.join("Programs")
                .join("Microsoft VS Code")
                .join("Code.exe"),
        );
    }
    if let Some(p) = pf {
        out.push(p.join("Microsoft VS Code").join("Code.exe"));
    }
    if let Some(p) = pf86 {
        out.push(p.join("Microsoft VS Code").join("Code.exe"));
    }
    out
}

fn cursor_candidates(local: Option<&Path>, pf: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(l) = local {
        out.push(l.join("Programs").join("cursor").join("Cursor.exe"));
        out.push(l.join("Programs").join("Cursor").join("Cursor.exe"));
    }
    if let Some(p) = pf {
        out.push(p.join("Cursor").join("Cursor.exe"));
    }
    out
}

fn detect_phpstorm_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for env_key in ["ProgramFiles", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(env_key) {
            let base_path = PathBuf::from(&base);
            let jb = base_path.join("JetBrains");
            if let Ok(entries) = std::fs::read_dir(&jb) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    if name.starts_with("phpstorm") {
                        out.push(entry.path().join("bin").join("phpstorm64.exe"));
                    }
                }
            }
            out.push(
                base_path
                    .join("Programs")
                    .join("PhpStorm")
                    .join("bin")
                    .join("phpstorm64.exe"),
            );
        }
    }
    out
}

/// Strictly read-only detection of supported code editors on Windows.
/// Never modifies `PATH` or registry.
pub fn detect_installed_editors() -> Vec<DetectedEditor> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let pf = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .or_else(|| {
            #[cfg(windows)]
            {
                Some(PathBuf::from(r"C:\Program Files"))
            }
            #[cfg(not(windows))]
            {
                None
            }
        });
    let pf86 = std::env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .or_else(|| {
            #[cfg(windows)]
            {
                Some(PathBuf::from(r"C:\Program Files (x86)"))
            }
            #[cfg(not(windows))]
            {
                None
            }
        });

    let mut editors = Vec::new();

    // VS Code
    let vscode_cands = vscode_candidates(local.as_deref(), pf.as_deref(), pf86.as_deref());
    if let Some(exe) = first_existing(vscode_cands).or_else(|| query_app_paths_registry("Code.exe"))
    {
        editors.push(DetectedEditor {
            id: "vscode".into(),
            name: "Visual Studio Code".into(),
            executable_path: exe.display().to_string(),
        });
    }

    // Cursor
    let cursor_cands = cursor_candidates(local.as_deref(), pf.as_deref());
    if let Some(exe) =
        first_existing(cursor_cands).or_else(|| query_app_paths_registry("Cursor.exe"))
    {
        editors.push(DetectedEditor {
            id: "cursor".into(),
            name: "Cursor".into(),
            executable_path: exe.display().to_string(),
        });
    }

    // PhpStorm
    if let Some(exe) = first_existing(detect_phpstorm_candidates())
        .or_else(|| query_app_paths_registry("phpstorm64.exe"))
    {
        editors.push(DetectedEditor {
            id: "phpstorm".into(),
            name: "PhpStorm".into(),
            executable_path: exe.display().to_string(),
        });
    }

    // Antigravity
    let mut agy_cands = Vec::new();
    if let Some(ref l) = local {
        agy_cands.push(
            l.join("Programs")
                .join("Antigravity")
                .join("Antigravity.exe"),
        );
    }
    if let Some(ref p) = pf {
        agy_cands.push(p.join("Antigravity").join("Antigravity.exe"));
    }
    if let Some(exe) =
        first_existing(agy_cands).or_else(|| query_app_paths_registry("Antigravity.exe"))
    {
        editors.push(DetectedEditor {
            id: "antigravity".into(),
            name: "Antigravity".into(),
            executable_path: exe.display().to_string(),
        });
    }

    editors
}

/// Validates target directory and builds a direct-argv launch plan (zero shell).
pub fn open_project_dir_with_editor(
    editor_exe: &Path,
    project_root: &Path,
) -> Result<(), ApiError> {
    if !editor_exe.is_file() {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("Editor executable not found: {}", editor_exe.display()),
        ));
    }
    if !project_root.is_dir() {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!(
                "Project directory does not exist: {}",
                project_root.display()
            ),
        ));
    }
    if is_reparse_point(project_root).map_err(ApiError::from)? {
        return Err(ApiError::new(
            ErrorCode::PathOutsideBoundary,
            "Refused to open a symlink or reparse-point project directory in an editor.",
        ));
    }
    let clean_root = resolve_candidate_path(project_root).map_err(ApiError::from)?;
    let root_arg = clean_root.display().to_string();
    let root_clean = root_arg.strip_prefix(r"\\?\").unwrap_or(&root_arg);

    Command::new(editor_exe)
        .arg(root_clean)
        .spawn()
        .map_err(|e| {
            ApiError::new(ErrorCode::IoError, "Failed to launch editor.").with_detail(e.to_string())
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_allowlisted_editor_ids() {
        assert_eq!(validate_editor_id("vscode").unwrap(), "vscode");
        assert_eq!(validate_editor_id("PHPSTORM").unwrap(), "phpstorm");
        assert_eq!(validate_editor_id("cursor").unwrap(), "cursor");
        assert_eq!(validate_editor_id("antigravity").unwrap(), "antigravity");
        assert!(validate_editor_id("cmd.exe").is_err());
        assert!(validate_editor_id("powershell").is_err());
        assert!(validate_editor_id("").is_err());
    }

    #[test]
    fn refuses_missing_editor_or_missing_project_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let fake_exe = tmp.path().join("nope.exe");
        assert!(open_project_dir_with_editor(&fake_exe, tmp.path()).is_err());
        let existing_file = tmp.path().join("editor.exe");
        std::fs::write(&existing_file, b"stub").unwrap();
        assert!(open_project_dir_with_editor(&existing_file, &tmp.path().join("missing")).is_err());
    }

    #[test]
    fn vscode_and_cursor_candidates_cover_standard_install_paths() {
        let local = Path::new(r"C:\Users\dev\AppData\Local");
        let pf = Path::new(r"C:\Program Files");
        let pf86 = Path::new(r"C:\Program Files (x86)");

        let vscode = vscode_candidates(Some(local), Some(pf), Some(pf86));
        assert_eq!(
            vscode,
            vec![
                local
                    .join("Programs")
                    .join("Microsoft VS Code")
                    .join("Code.exe"),
                pf.join("Microsoft VS Code").join("Code.exe"),
                pf86.join("Microsoft VS Code").join("Code.exe"),
            ]
        );

        let cursor = cursor_candidates(Some(local), Some(pf));
        assert!(cursor.contains(&local.join("Programs").join("cursor").join("Cursor.exe")));
        assert!(cursor.contains(&local.join("Programs").join("Cursor").join("Cursor.exe")));
        assert!(cursor.contains(&pf.join("Cursor").join("Cursor.exe")));
    }
}
