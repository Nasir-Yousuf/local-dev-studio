use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use localdev_core::{ApiError, ErrorCode, SecretRedactor, TaskStatus};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

const DEFAULT_MAX_RETAINED_COMPLETED: usize = 100;
const MAX_TASK_LIST_LIMIT: usize = 200;

/// Public IPC snapshot of an active or recently finished managed task.
/// Every `progress_message` and `error_message` is passed through `SecretRedactor`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSnapshot {
    pub id: String,
    pub kind: String,
    pub project_id: Option<String>,
    pub status: TaskStatus,
    pub summary: String,
    pub progress: Option<u8>,
    pub progress_message: Option<String>,
    pub log_path: Option<String>,
    pub error_message: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub cancellable: bool,
}

#[derive(Debug)]
struct TaskEntry {
    snapshot: TaskSnapshot,
    cancel: Option<CancellationToken>,
}

struct TaskRegistryInner {
    tasks: HashMap<String, TaskEntry>,
    order: VecDeque<String>,
    project_locks: HashMap<String, Arc<Mutex<()>>>,
}

/// Validates a caller-supplied or generated task ID.
pub fn validate_task_id(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Invalid task_id. Use 1–64 ASCII letters, digits, '-' or '_'.",
        ));
    }
    Ok(trimmed.to_string())
}

fn utc_rfc3339_now() -> String {
    // Use std::time to avoid adding chrono as a direct dependency of src-tauri.
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = dur.as_secs() as i64;
    let millis = dur.subsec_millis();
    // Howard Hinnant civil-from-days algorithm for exact UTC ISO-8601 output.
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}.{millis:03}Z")
}

/// Concurrency-safe task registry owning cancellation tokens, progress, redacted errors,
/// and per-project async operation locks.
#[derive(Clone)]
pub struct TaskRegistry {
    inner: Arc<Mutex<TaskRegistryInner>>,
    seq: Arc<AtomicU64>,
    redactor: SecretRedactor,
    max_retained_completed: usize,
}

impl TaskRegistry {
    pub fn new(redactor: SecretRedactor) -> Self {
        Self::with_retention(redactor, DEFAULT_MAX_RETAINED_COMPLETED)
    }

    pub fn with_retention(redactor: SecretRedactor, max_retained_completed: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(TaskRegistryInner {
                tasks: HashMap::new(),
                order: VecDeque::new(),
                project_locks: HashMap::new(),
            })),
            seq: Arc::new(AtomicU64::new(0)),
            redactor,
            max_retained_completed: max_retained_completed.max(1),
        }
    }

    /// Generates a unique task ID scoped to `kind` (e.g. `composer-1`).
    pub fn next_task_id(&self, kind: &str) -> String {
        let safe_kind: String = kind
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(32)
            .collect();
        let prefix = if safe_kind.is_empty() {
            "task"
        } else {
            &safe_kind
        };
        let n = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        format!("{prefix}-{n}")
    }

    /// Returns a shared per-project async lock preventing concurrent mutations on the same project.
    pub async fn project_lock(&self, project_id: &str) -> Arc<Mutex<()>> {
        let mut inner = self.inner.lock().await;
        inner
            .project_locks
            .entry(project_id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    /// Registers a new running task and returns its handle (`task_id`, `CancellationToken`,
    /// and a RAII drop guard that guarantees abandoned tasks never stay stuck in `Running`).
    pub async fn start_task(
        &self,
        explicit_id: Option<&str>,
        kind: &str,
        project_id: Option<&str>,
        summary: &str,
        log_path: Option<&str>,
    ) -> Result<(TaskSnapshot, CancellationToken, RegisteredTaskGuard), ApiError> {
        let id = match explicit_id {
            Some(raw) => validate_task_id(raw)?,
            None => self.next_task_id(kind),
        };
        let cancel = CancellationToken::new();
        let snapshot = TaskSnapshot {
            id: id.clone(),
            kind: kind.to_string(),
            project_id: project_id.map(ToString::to_string),
            status: TaskStatus::Running,
            summary: self.redactor.redact(summary),
            progress: Some(0),
            progress_message: None,
            log_path: log_path.map(ToString::to_string),
            error_message: None,
            started_at: utc_rfc3339_now(),
            finished_at: None,
            cancellable: true,
        };

        let mut inner = self.inner.lock().await;
        if let Some(existing) = inner.tasks.get(&id)
            && existing.snapshot.status == TaskStatus::Running
        {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                format!("Task '{id}' is already running."),
            ));
        }

        inner.tasks.insert(
            id.clone(),
            TaskEntry {
                snapshot: snapshot.clone(),
                cancel: Some(cancel.clone()),
            },
        );
        inner.order.retain(|existing_id| existing_id != &id);
        inner.order.push_front(id.clone());
        self.prune_completed_locked(&mut inner);

        let guard = RegisteredTaskGuard {
            registry: self.clone(),
            task_id: id,
            finished: false,
        };
        Ok((snapshot, cancel, guard))
    }

    pub async fn update_progress(
        &self,
        task_id: &str,
        progress: Option<u8>,
        message: Option<&str>,
    ) {
        let mut inner = self.inner.lock().await;
        if let Some(entry) = inner.tasks.get_mut(task_id)
            && entry.snapshot.status == TaskStatus::Running
        {
            if let Some(pct) = progress {
                entry.snapshot.progress = Some(pct.min(100));
            }
            if let Some(msg) = message {
                entry.snapshot.progress_message = Some(self.redactor.redact(msg));
            }
        }
    }

    pub async fn finish_task(
        &self,
        task_id: &str,
        status: TaskStatus,
        error_message: Option<&str>,
        guard: Option<&mut RegisteredTaskGuard>,
    ) {
        if let Some(g) = guard {
            g.finished = true;
        }
        let mut inner = self.inner.lock().await;
        if let Some(entry) = inner.tasks.get_mut(task_id) {
            entry.snapshot.status = status;
            entry.snapshot.finished_at = Some(utc_rfc3339_now());
            entry.snapshot.cancellable = false;
            if status == TaskStatus::Succeeded {
                entry.snapshot.progress = Some(100);
            }
            entry.snapshot.error_message = error_message.map(|e| self.redactor.redact(e));
            // Drop owned CancellationToken once terminal so no stale token lingers.
            entry.cancel = None;
        }
        self.prune_completed_locked(&mut inner);
    }

    /// Signals cancellation for a running task. Returns `Ok(true)` if a running token was signalled,
    /// `Ok(false)` if the task does not exist or has already finished.
    pub async fn cancel_task(&self, task_id: &str) -> Result<bool, ApiError> {
        let clean = validate_task_id(task_id)?;
        let token = {
            let mut inner = self.inner.lock().await;
            let Some(entry) = inner.tasks.get_mut(&clean) else {
                return Ok(false);
            };
            if entry.snapshot.status != TaskStatus::Running {
                return Ok(false);
            }
            entry.snapshot.progress_message = Some("Cancellation requested...".into());
            entry.cancel.clone()
        };
        if let Some(cancel) = token {
            cancel.cancel();
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub async fn get_task(&self, task_id: &str) -> Option<TaskSnapshot> {
        let inner = self.inner.lock().await;
        inner.tasks.get(task_id).map(|e| e.snapshot.clone())
    }

    pub async fn list_tasks(&self, limit: Option<usize>) -> Vec<TaskSnapshot> {
        let cap = limit.unwrap_or(50).clamp(1, MAX_TASK_LIST_LIMIT);
        let inner = self.inner.lock().await;
        inner
            .order
            .iter()
            .filter_map(|id| inner.tasks.get(id).map(|e| e.snapshot.clone()))
            .take(cap)
            .collect()
    }

    /// Removes completed tasks beyond `max_retained_completed` while never pruning `Running` tasks.
    fn prune_completed_locked(&self, inner: &mut TaskRegistryInner) {
        let mut completed_seen = 0usize;
        let mut keep = VecDeque::with_capacity(inner.order.len());
        let mut to_remove = Vec::new();
        for id in inner.order.drain(..) {
            let is_running = inner
                .tasks
                .get(&id)
                .is_some_and(|e| e.snapshot.status == TaskStatus::Running);
            if is_running {
                keep.push_back(id);
            } else if completed_seen < self.max_retained_completed {
                completed_seen += 1;
                keep.push_back(id);
            } else {
                to_remove.push(id);
            }
        }
        inner.order = keep;
        for id in to_remove {
            inner.tasks.remove(&id);
        }
    }
}

/// RAII guard ensuring an abandoned or panicked task cancels its token and never stays `Running`.
pub struct RegisteredTaskGuard {
    registry: TaskRegistry,
    task_id: String,
    finished: bool,
}

impl Drop for RegisteredTaskGuard {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let reg = self.registry.clone();
        let id = self.task_id.clone();
        if let Ok(mut inner) = reg.inner.try_lock() {
            if let Some(entry) = inner.tasks.get_mut(&id)
                && entry.snapshot.status == TaskStatus::Running
            {
                if let Some(cancel) = entry.cancel.take() {
                    cancel.cancel();
                }
                entry.snapshot.status = TaskStatus::Failed;
                entry.snapshot.cancellable = false;
                entry.snapshot.finished_at = Some(utc_rfc3339_now());
                entry.snapshot.error_message =
                    Some("Task terminated unexpectedly before completion.".into());
            }
            reg.prune_completed_locked(&mut inner);
        } else {
            tauri::async_runtime::spawn(async move {
                reg.finish_task(
                    &id,
                    TaskStatus::Failed,
                    Some("Task terminated unexpectedly before completion."),
                    None,
                )
                .await;
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn task_lifecycle_progress_redaction_and_json_serialization() {
        let redactor = SecretRedactor::new();
        redactor.register_secret("CANARY_TASK_PW_123");
        let reg = TaskRegistry::new(redactor);

        let (snap, cancel, mut guard) = reg
            .start_task(
                None,
                "composer",
                Some("proj-1"),
                "Installing dependencies",
                None,
            )
            .await
            .unwrap();
        assert_eq!(snap.status, TaskStatus::Running);
        assert!(snap.cancellable);
        assert!(!cancel.is_cancelled());

        reg.update_progress(&snap.id, Some(150), Some("Using CANARY_TASK_PW_123"))
            .await;
        let mid = reg.get_task(&snap.id).await.unwrap();
        assert_eq!(mid.progress, Some(100));
        assert!(!mid.progress_message.unwrap().contains("CANARY_TASK_PW_123"));

        reg.finish_task(
            &snap.id,
            TaskStatus::Failed,
            Some("DB_PASSWORD=supersecret CANARY_TASK_PW_123"),
            Some(&mut guard),
        )
        .await;
        let done = reg.get_task(&snap.id).await.unwrap();
        assert_eq!(done.status, TaskStatus::Failed);
        assert!(!done.cancellable);
        assert!(done.finished_at.is_some());
        let err = done.error_message.clone().unwrap();
        assert!(!err.contains("supersecret"));
        assert!(!err.contains("CANARY_TASK_PW_123"));

        // Verify IPC JSON round-trip.
        let json = serde_json::to_string(&done).unwrap();
        let parsed: TaskSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, done);
    }

    #[tokio::test]
    async fn cancellation_duplicate_conflict_and_retention_pruning() {
        let reg = TaskRegistry::with_retention(SecretRedactor::new(), 2);

        let (running, token, mut g_run) = reg
            .start_task(Some("long-task"), "create", None, "Running", None)
            .await
            .unwrap();
        // Duplicate active task ID refused with Conflict.
        let dup = reg
            .start_task(Some("long-task"), "create", None, "Dup", None)
            .await;
        assert!(matches!(dup, Err(ref e) if e.code == ErrorCode::Conflict));

        assert!(reg.cancel_task("long-task").await.unwrap());
        assert!(token.is_cancelled());
        // Unknown task returns false cleanly.
        assert!(!reg.cancel_task("does-not-exist").await.unwrap());

        // Add 3 completed tasks; pruning keeps only 2 completed AND NEVER prunes `running`.
        for i in 1..=3 {
            let (s, _, mut g) = reg
                .start_task(Some(&format!("done-{i}")), "test", None, "Done", None)
                .await
                .unwrap();
            reg.finish_task(&s.id, TaskStatus::Succeeded, None, Some(&mut g))
                .await;
        }
        let listed = reg.list_tasks(Some(20)).await;
        assert!(listed.iter().any(|t| t.id == running.id));
        assert!(listed.iter().any(|t| t.id == "done-3"));
        assert!(listed.iter().any(|t| t.id == "done-2"));
        assert!(!listed.iter().any(|t| t.id == "done-1"));

        reg.finish_task(&running.id, TaskStatus::Cancelled, None, Some(&mut g_run))
            .await;
        assert!(!reg.cancel_task("long-task").await.unwrap());
    }

    #[tokio::test]
    async fn abandoned_task_guard_cancels_and_marks_failed() {
        let reg = TaskRegistry::new(SecretRedactor::new());
        let (snap, token, guard) = reg
            .start_task(Some("abandoned"), "test", None, "Oops", None)
            .await
            .unwrap();
        drop(guard);
        assert!(token.is_cancelled());
        let after = reg.get_task(&snap.id).await.unwrap();
        assert_eq!(after.status, TaskStatus::Failed);
        assert!(!after.cancellable);
    }

    #[tokio::test]
    async fn concurrent_task_registration_and_project_locks_are_safe() {
        let reg = TaskRegistry::new(SecretRedactor::new());
        let mut handles = Vec::new();
        for _ in 0..16 {
            let r = reg.clone();
            handles.push(tokio::spawn(async move {
                let (s, _, mut g) = r
                    .start_task(None, "conc", Some("proj-x"), "Concurrent", None)
                    .await
                    .unwrap();
                let lock = r.project_lock("proj-x").await;
                let _held = lock.lock().await;
                r.finish_task(&s.id, TaskStatus::Succeeded, None, Some(&mut g))
                    .await;
                s.id
            }));
        }
        let mut ids = std::collections::HashSet::new();
        for h in handles {
            assert!(ids.insert(h.await.unwrap()));
        }
        assert_eq!(ids.len(), 16);
    }
}
