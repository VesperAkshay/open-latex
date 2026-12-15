use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tokio::sync::broadcast;

const DEFAULT_EVENT_CAPACITY: usize = 128;

/// Events broadcast by [`WorkspaceEngine`] to UI, server, and agent consumers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkspaceEvent {
    FileChanged {
        path: String,
    },
    CompileStarted {
        main_tex: String,
    },
    CompileFinished {
        success: bool,
        duration_ms: u64,
        error_count: usize,
        warning_count: usize,
    },
    SnapshotCreated {
        id: String,
        message: String,
    },
    ProjectSwitched {
        root: PathBuf,
        main_tex: String,
    },
    AgentStatus {
        connected: bool,
        name: Option<String>,
        message: Option<String>,
    },
}

#[derive(Debug, Clone)]
struct WorkspaceState {
    root: PathBuf,
    main_tex: String,
}

/// Shared workspace state and broadcast event bus.
#[derive(Debug, Clone)]
pub struct WorkspaceEngine {
    state: Arc<RwLock<WorkspaceState>>,
    events_tx: broadcast::Sender<WorkspaceEvent>,
}

impl WorkspaceEngine {
    /// Create a new engine with the default event buffer capacity.
    pub fn new(root: impl Into<PathBuf>, main_tex: impl Into<String>) -> Self {
        Self::with_capacity(root, main_tex, DEFAULT_EVENT_CAPACITY)
    }

    /// Create a new engine with a custom broadcast channel capacity.
    pub fn with_capacity(
        root: impl Into<PathBuf>,
        main_tex: impl Into<String>,
        capacity: usize,
    ) -> Self {
        let (events_tx, _) = broadcast::channel(capacity.max(1));
        Self {
            state: Arc::new(RwLock::new(WorkspaceState {
                root: root.into(),
                main_tex: main_tex.into(),
            })),
            events_tx,
        }
    }

    /// Subscribe to future [`WorkspaceEvent`] notifications.
    pub fn subscribe(&self) -> broadcast::Receiver<WorkspaceEvent> {
        self.events_tx.subscribe()
    }

    /// Broadcast an event to all active subscribers.
    ///
    /// Returns the number of subscribers that received the event, or `0` if none are attached.
    pub fn emit(&self, event: WorkspaceEvent) -> usize {
        self.events_tx.send(event).unwrap_or(0)
    }

    /// Return the active project root directory.
    pub fn root(&self) -> PathBuf {
        let state = self.state.read().unwrap_or_else(|e| e.into_inner());
        state.root.clone()
    }

    /// Return the active entry-point `.tex` file path relative to the project root.
    pub fn main_tex(&self) -> String {
        let state = self.state.read().unwrap_or_else(|e| e.into_inner());
        state.main_tex.clone()
    }

    /// Switch the active project root and main `.tex` file, then emit
    /// [`WorkspaceEvent::ProjectSwitched`].
    pub fn switch_project(&self, root: impl Into<PathBuf>, main_tex: impl Into<String>) {
        let new_root = root.into();
        let new_main_tex = main_tex.into();
        {
            let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
            state.root = new_root.clone();
            state.main_tex = new_main_tex.clone();
        }
        self.emit(WorkspaceEvent::ProjectSwitched {
            root: new_root,
            main_tex: new_main_tex,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn broadcast_delivers_events_to_multiple_subscribers() {
        let engine = WorkspaceEngine::new("/tmp/project-a", "main.tex");
        let mut rx1 = engine.subscribe();
        let mut rx2 = engine.subscribe();

        let event = WorkspaceEvent::FileChanged {
            path: "sections/intro.tex".to_string(),
        };
        assert_eq!(engine.emit(event.clone()), 2);

        assert_eq!(rx1.recv().await.unwrap(), event);
        assert_eq!(rx2.recv().await.unwrap(), event);
    }

    #[test]
    fn emit_without_subscribers_returns_zero() {
        let engine = WorkspaceEngine::new("/tmp/project-a", "main.tex");
        let count = engine.emit(WorkspaceEvent::CompileStarted {
            main_tex: "main.tex".to_string(),
        });
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn switch_project_updates_state_and_emits_event() {
        let engine = WorkspaceEngine::new("/tmp/project-a", "main.tex");
        let clone = engine.clone();
        let mut rx = engine.subscribe();

        engine.switch_project("/tmp/project-b", "paper.tex");

        assert_eq!(engine.root(), PathBuf::from("/tmp/project-b"));
        assert_eq!(engine.main_tex(), "paper.tex");
        assert_eq!(clone.root(), PathBuf::from("/tmp/project-b"));
        assert_eq!(clone.main_tex(), "paper.tex");

        assert_eq!(
            rx.recv().await.unwrap(),
            WorkspaceEvent::ProjectSwitched {
                root: PathBuf::from("/tmp/project-b"),
                main_tex: "paper.tex".to_string(),
            }
        );
    }

    #[test]
    fn workspace_event_serializes_with_snake_case_tag() {
        let event = WorkspaceEvent::CompileFinished {
            success: true,
            duration_ms: 420,
            error_count: 0,
            warning_count: 2,
        };
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(json["type"], "compile_finished");
        assert_eq!(json["success"], true);
        assert_eq!(json["duration_ms"], 420);
        assert_eq!(json["error_count"], 0);
        assert_eq!(json["warning_count"], 2);
    }
}
