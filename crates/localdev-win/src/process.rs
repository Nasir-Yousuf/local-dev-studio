use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::Path;

use localdev_core::CoreError;
use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, FILETIME, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    EVENT_MODIFY_STATE, GetProcessTimes, OpenEventW, OpenProcess,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW,
    SYNCHRONIZATION_SYNCHRONIZE, SetEvent, TerminateProcess, WaitForSingleObject,
};

/// Prevents spawned background processes from flashing a visible console window.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Strong identity snapshot used to prevent acting on a recycled Windows PID.
/// We never signal or terminate a process solely by its numeric PID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessIdentity {
    pub pid: u32,
    /// Process creation timestamp (100-nanosecond intervals since 1601-01-01 UTC).
    pub creation_time_100ns: u64,
    /// Full executable image path resolved by the OS.
    pub executable_path: String,
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn normalize_win_path(path: &str) -> String {
    let trimmed = path.strip_prefix(r"\\?\").unwrap_or(path);
    trimmed.replace('/', "\\").to_ascii_lowercase()
}

/// Captures `(pid, creation_time_100ns, executable_path)` for a live process.
pub fn capture_process_identity(pid: u32) -> Result<ProcessIdentity, CoreError> {
    if pid == 0 {
        return Err(CoreError::Validation(
            "Cannot capture identity for System Idle Process (PID 0).".into(),
        ));
    }

    // SAFETY: Standard Win32 handle lifecycle; handle closed before returning.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return Err(CoreError::Io {
            path: format!("PID {pid}"),
            source: std::io::Error::last_os_error(),
        });
    }

    let result = read_identity_from_handle(handle, pid);
    unsafe { CloseHandle(handle) };
    result
}

fn read_identity_from_handle(handle: HANDLE, pid: u32) -> Result<ProcessIdentity, CoreError> {
    let mut creation = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut exit = creation;
    let mut kernel = creation;
    let mut user = creation;

    let ok_times =
        unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) };
    if ok_times == 0 {
        return Err(CoreError::Io {
            path: format!("PID {pid} (GetProcessTimes)"),
            source: std::io::Error::last_os_error(),
        });
    }

    // Dynamic growable buffer so long Unicode executable paths (> 1024 UTF-16 chars) succeed.
    let mut cap: usize = 1024;
    let executable_path = loop {
        let mut buf = vec![0u16; cap];
        let mut len: u32 = buf.len() as u32;
        let ok_path = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) };
        if ok_path != 0 && len > 0 {
            break OsString::from_wide(&buf[..len as usize])
                .to_string_lossy()
                .into_owned();
        }
        let err = std::io::Error::last_os_error();
        // ERROR_INSUFFICIENT_BUFFER (122) -> double capacity up to 32768.
        if err.raw_os_error() == Some(122) && cap < 32_768 {
            cap = (cap * 2).min(32_768);
            continue;
        }
        return Err(CoreError::Io {
            path: format!("PID {pid} (QueryFullProcessImageNameW)"),
            source: err,
        });
    };

    Ok(ProcessIdentity {
        pid,
        creation_time_100ns: filetime_to_u64(creation),
        executable_path,
    })
}

/// Checks whether a numeric PID is still running (has not exited).
/// Treats `ERROR_ACCESS_DENIED` (5) as **alive** because Windows denies `OpenProcess`
/// only when an existing process (e.g., elevated) occupies that PID.
/// Note: prefer `verify_process_identity` whenever ownership matters.
pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let handle = unsafe { OpenProcess(SYNCHRONIZATION_SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        let err = std::io::Error::last_os_error();
        // ERROR_ACCESS_DENIED (5) means the PID exists under a higher-integrity/other token.
        return err.raw_os_error() == Some(5);
    }
    let wait = unsafe { WaitForSingleObject(handle, 0) };
    unsafe { CloseHandle(handle) };
    wait == WAIT_TIMEOUT
}

/// Returns `true` only if `expected.pid` is alive AND matches both the recorded
/// creation timestamp and normalized executable path.
pub fn verify_process_identity(expected: &ProcessIdentity) -> bool {
    let Ok(actual) = capture_process_identity(expected.pid) else {
        return false;
    };
    if actual.creation_time_100ns != expected.creation_time_100ns {
        return false;
    }
    if normalize_win_path(&actual.executable_path) != normalize_win_path(&expected.executable_path)
    {
        return false;
    }
    is_pid_alive(expected.pid)
}

/// Safely terminates a process **only after** re-verifying its full `ProcessIdentity`.
/// Never terminates unrelated processes or recycled PIDs.
pub fn terminate_verified_process(
    expected: &ProcessIdentity,
    exit_code: u32,
) -> Result<(), CoreError> {
    if !is_pid_alive(expected.pid) {
        return Ok(());
    }

    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | SYNCHRONIZATION_SYNCHRONIZE,
            0,
            expected.pid,
        )
    };
    if handle.is_null() {
        return Err(CoreError::Io {
            path: format!("PID {}", expected.pid),
            source: std::io::Error::last_os_error(),
        });
    }

    let identity_result = read_identity_from_handle(handle, expected.pid);
    let wait = unsafe { WaitForSingleObject(handle, 0) };
    if wait == WAIT_OBJECT_0 {
        unsafe { CloseHandle(handle) };
        return Ok(());
    }

    let actual = match identity_result {
        Ok(id) => id,
        Err(e) => {
            unsafe { CloseHandle(handle) };
            return Err(e);
        }
    };

    if actual.creation_time_100ns != expected.creation_time_100ns
        || normalize_win_path(&actual.executable_path)
            != normalize_win_path(&expected.executable_path)
    {
        unsafe { CloseHandle(handle) };
        return Err(CoreError::Validation(format!(
            "Refused to terminate PID {}: process identity mismatch (possible PID reuse).",
            expected.pid
        )));
    }

    let ok = unsafe { TerminateProcess(handle, exit_code) };
    let err = if ok == 0 {
        Some(std::io::Error::last_os_error())
    } else {
        None
    };
    unsafe { CloseHandle(handle) };

    if let Some(source) = err {
        return Err(CoreError::Io {
            path: format!("PID {}", expected.pid),
            source,
        });
    }
    Ok(())
}

/// Signals an existing Win32 named event (used for graceful Apache `ap<pid>_shutdown`
/// and cooperative worker shutdown without force-kill).
/// Returns `Ok(false)` if the named event does not exist.
pub fn signal_named_event(event_name: &str) -> Result<bool, CoreError> {
    if event_name.trim().is_empty() {
        return Err(CoreError::Validation(
            "Named event name cannot be empty.".into(),
        ));
    }
    let wide = to_wide_null(event_name);
    let handle = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, wide.as_ptr()) };
    if handle.is_null() {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) {
            return Ok(false);
        }
        return Err(CoreError::Io {
            path: format!("event:{event_name}"),
            source: err,
        });
    }

    let ok = unsafe { SetEvent(handle) };
    let err = if ok == 0 {
        Some(std::io::Error::last_os_error())
    } else {
        None
    };
    unsafe { CloseHandle(handle) };

    if let Some(source) = err {
        return Err(CoreError::Io {
            path: format!("event:{event_name}"),
            source,
        });
    }
    Ok(true)
}

/// RAII wrapper around a Windows Job Object used to track and optionally clean up
/// an entire child process tree (preventing orphaned subprocesses).
pub struct JobObject {
    handle: HANDLE,
    kill_on_close: bool,
}

// SAFETY: Win32 Job Object handles are kernel objects safe to send/share across threads.
unsafe impl Send for JobObject {}
unsafe impl Sync for JobObject {}

impl JobObject {
    /// Creates an anonymous Job Object.
    ///
    /// - Set `kill_on_close = true` for web servers/CLI workers so closing the job cleans
    ///   up the entire subprocess tree if the supervisor exits unexpectedly.
    /// - Set `kill_on_close = false` for data-critical engines like MySQL so a supervisor
    ///   crash never abruptly kills an active database server.
    pub fn new(kill_on_close: bool) -> Result<Self, CoreError> {
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(CoreError::Io {
                path: "CreateJobObjectW".into(),
                source: std::io::Error::last_os_error(),
            });
        }

        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        if kill_on_close {
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        }

        let ok = unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            let source = std::io::Error::last_os_error();
            unsafe { CloseHandle(handle) };
            return Err(CoreError::Io {
                path: "SetInformationJobObject".into(),
                source,
            });
        }

        Ok(Self {
            handle,
            kill_on_close,
        })
    }

    pub fn kill_on_close(&self) -> bool {
        self.kill_on_close
    }

    /// Assigns a running process (verified via `ProcessIdentity`) to this Job Object.
    pub fn assign_process(&self, identity: &ProcessIdentity) -> Result<(), CoreError> {
        // PROCESS_SET_QUOTA | PROCESS_TERMINATE are required by AssignProcessToJobObject.
        const PROCESS_SET_QUOTA: u32 = 0x0100;
        let proc_handle = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA | PROCESS_TERMINATE,
                0,
                identity.pid,
            )
        };
        if proc_handle.is_null() {
            return Err(CoreError::Io {
                path: format!("OpenProcess(PID {})", identity.pid),
                source: std::io::Error::last_os_error(),
            });
        }

        let actual = read_identity_from_handle(proc_handle, identity.pid);
        let matches = matches!(
            actual,
            Ok(ref a)
                if a.creation_time_100ns == identity.creation_time_100ns
                    && normalize_win_path(&a.executable_path)
                        == normalize_win_path(&identity.executable_path)
        );
        if !matches {
            unsafe { CloseHandle(proc_handle) };
            return Err(CoreError::Validation(format!(
                "Refused to assign PID {} to Job Object: identity mismatch.",
                identity.pid
            )));
        }

        let ok = unsafe { AssignProcessToJobObject(self.handle, proc_handle) };
        let err = if ok == 0 {
            Some(std::io::Error::last_os_error())
        } else {
            None
        };
        unsafe { CloseHandle(proc_handle) };

        if let Some(source) = err {
            return Err(CoreError::Io {
                path: format!("AssignProcessToJobObject(PID {})", identity.pid),
                source,
            });
        }
        Ok(())
    }

    /// Returns the number of currently active processes inside this Job Object.
    pub fn active_process_count(&self) -> Result<u32, CoreError> {
        let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        let ok = unsafe {
            QueryInformationJobObject(
                self.handle,
                JobObjectBasicAccountingInformation,
                (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(CoreError::Io {
                path: "QueryInformationJobObject".into(),
                source: std::io::Error::last_os_error(),
            });
        }
        Ok(info.ActiveProcesses)
    }

    /// Terminates every process assigned to this Job Object.
    /// Callers must only invoke this for owned jobs after graceful shutdown has timed out.
    pub fn terminate(&self, exit_code: u32) -> Result<(), CoreError> {
        let ok = unsafe { TerminateJobObject(self.handle, exit_code) };
        if ok == 0 {
            return Err(CoreError::Io {
                path: "TerminateJobObject".into(),
                source: std::io::Error::last_os_error(),
            });
        }
        Ok(())
    }

    /// Convenience helper checking whether an executable path exists and is a regular file.
    pub fn is_valid_executable(path: &Path) -> bool {
        path.is_file()
    }
}

impl Drop for JobObject {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { CloseHandle(self.handle) };
            self.handle = std::ptr::null_mut();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    #[test]
    fn captures_and_verifies_current_process_identity() {
        let pid = std::process::id();
        assert!(is_pid_alive(pid));
        assert!(!is_pid_alive(0));
        assert!(!is_pid_alive(u32::MAX - 1));
        let id = capture_process_identity(pid).expect("capture self identity");
        assert_eq!(id.pid, pid);
        assert!(id.creation_time_100ns > 0);
        assert!(!id.executable_path.is_empty());
        assert!(verify_process_identity(&id));

        let mut wrong_time = id.clone();
        wrong_time.creation_time_100ns += 1;
        assert!(!verify_process_identity(&wrong_time));

        let mut wrong_path = id;
        wrong_path.executable_path = r"C:\Windows\System32\notepad.exe".into();
        assert!(!verify_process_identity(&wrong_path));
    }

    #[test]
    fn refuses_to_terminate_mismatched_identity() {
        let pid = std::process::id();
        let mut fake = capture_process_identity(pid).unwrap();
        fake.creation_time_100ns = fake.creation_time_100ns.wrapping_add(42);
        let err = terminate_verified_process(&fake, 1).unwrap_err();
        assert!(matches!(err, CoreError::Validation(_)));
    }

    #[test]
    fn job_object_tracks_and_cleans_up_real_child_process() {
        let job = JobObject::new(true).expect("create job");
        assert!(job.kill_on_close());
        assert_eq!(job.active_process_count().unwrap(), 0);

        let mut child = Command::new("ping.exe")
            .args(["-n", "30", "127.0.0.1"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn ping");

        let identity = capture_process_identity(child.id()).expect("capture child identity");
        job.assign_process(&identity).expect("assign to job");
        assert_eq!(job.active_process_count().unwrap(), 1);

        drop(job);
        let status = child.wait().expect("wait child after job close");
        assert!(!status.success() || status.code().is_some());
        assert!(!is_pid_alive(identity.pid));
    }

    #[test]
    fn signal_missing_named_event_returns_false() {
        let name = format!("Local\\LocalDevMissingEvent-{}", uuid::Uuid::new_v4());
        assert!(!signal_named_event(&name).unwrap());
    }
}
