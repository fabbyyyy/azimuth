use std::sync::Arc;

use azimuth_engine::{JobManager, WorkspaceManager};

/// Shared state managed by Tauri.
pub struct AppState {
    pub workspace: Arc<WorkspaceManager>,
    pub jobs: JobManager,
}
