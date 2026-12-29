use serde::{Deserialize, Serialize};

/// Explicit lifecycle states for every supervised process.
///
/// Key safety invariant: a freshly spawned process enters `Starting` -> `Running`.
/// It MUST NOT jump directly to `Healthy` — `Healthy` requires a passing health check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProcessState {
    NotStarted,
    Starting,
    Running,
    Healthy,
    Degraded,
    Stopping,
    Stopped,
    Crashed,
    Failed,
}

impl ProcessState {
    /// Returns `true` if the state represents an active/non-terminal process.
    pub fn is_active(self) -> bool {
        matches!(
            self,
            ProcessState::Starting
                | ProcessState::Running
                | ProcessState::Healthy
                | ProcessState::Degraded
                | ProcessState::Stopping
        )
    }

    /// Returns `true` if transitioning from `self` to `next` is explicitly permitted.
    pub fn can_transition_to(self, next: ProcessState) -> bool {
        use ProcessState::*;
        match (self, next) {
            // Allow starting from idle/stopped/crashed/failed states.
            (NotStarted | Stopped | Crashed | Failed, Starting) => true,

            // Spawn succeeded -> Running (NEVER directly to Healthy!).
            (Starting, Running) => true,
            // Startup failed or cancelled before process became ready.
            (Starting, Failed | Stopped | Crashed) => true,
            (Starting, Stopping) => true,

            // Health check outcomes after process is Running.
            (Running, Healthy | Degraded) => true,
            (Healthy, Degraded) => true,
            (Degraded, Healthy) => true,

            // Graceful stop requests, clean external exits (e.g. mysqladmin shutdown), and unexpected exits.
            (Running | Healthy | Degraded, Stopping | Stopped | Crashed | Failed) => true,

            // Stopping resolves to Stopped, Crashed, Failed, or Degraded (when a non-force-killable
            // or unkillable process remains alive after stop timeout and stays actively tracked).
            (Stopping, Stopped | Crashed | Failed | Degraded) => true,

            // Restart policy may move Crashed directly back into Starting.
            // (Already covered by the first arm.)

            // Allow clearing a Crashed/Failed state back to Stopped manually.
            (Crashed | Failed, Stopped) => true,

            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ProcessState::*;

    #[test]
    fn forbids_jumping_directly_from_starting_to_healthy() {
        assert!(!Starting.can_transition_to(Healthy));
        assert!(Starting.can_transition_to(Running));
        assert!(Running.can_transition_to(Healthy));
    }

    #[test]
    fn supports_full_healthy_degraded_stop_cycle() {
        assert!(NotStarted.can_transition_to(Starting));
        assert!(Starting.can_transition_to(Running));
        assert!(Running.can_transition_to(Healthy));
        assert!(Healthy.can_transition_to(Degraded));
        assert!(Degraded.can_transition_to(Healthy));
        assert!(Healthy.can_transition_to(Stopping));
        assert!(Healthy.can_transition_to(Stopped));
        assert!(Stopping.can_transition_to(Stopped));
        assert!(Stopping.can_transition_to(Degraded));
        assert!(Degraded.is_active());
        assert!(!Failed.is_active());
    }

    #[test]
    fn forbids_nonsensical_transitions() {
        assert!(!NotStarted.can_transition_to(Healthy));
        assert!(!NotStarted.can_transition_to(Running));
        assert!(!Stopped.can_transition_to(Healthy));
        assert!(!Stopped.can_transition_to(Stopping));
        assert!(!Crashed.can_transition_to(Healthy));
        assert!(!Stopping.can_transition_to(Healthy));
    }

    #[test]
    fn reports_active_states_accurately() {
        assert!(Starting.is_active());
        assert!(Running.is_active());
        assert!(Healthy.is_active());
        assert!(Degraded.is_active());
        assert!(Stopping.is_active());
        assert!(!NotStarted.is_active());
        assert!(!Stopped.is_active());
        assert!(!Crashed.is_active());
        assert!(!Failed.is_active());
    }
}
