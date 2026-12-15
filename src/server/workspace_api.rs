use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;
use std::fs;
use std::path::PathBuf;

use super::files_api::FileQuery;
use super::{spawn_project_watcher, trigger_compile, AppState};
use crate::{compiler, mcp_install, project, recent, snapshots, terminal};

#[derive(Debug, Deserialize)]
pub(super) struct RestoreSnapshotRequest {
    id: String,
}

pub(super) async fn api_snapshots(State(state): State<AppState>) -> Response {
    match snapshots::list_snapshots(&state.root()) {
        Ok(items) => Json(items).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct SnapshotDiffQuery {
    id: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct OpenProjectRequest {
    path: String,
}

pub(super) async fn api_snapshot_diff(
    State(state): State<AppState>,
    Query(q): Query<SnapshotDiffQuery>,
) -> Response {
    match snapshots::diff_snapshot(&state.root(), &q.id) {
        Ok(diff) => Json(diff).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

pub(super) async fn api_git_history(State(state): State<AppState>) -> Response {
    let root = state.root();
    let hist = tokio::task::spawn_blocking(move || snapshots::git_history(&root))
        .await
        .unwrap_or(snapshots::GitHistory {
            is_repo: false,
            branch: None,
            commits: Vec::new(),
            dirty: Vec::new(),
        });
    Json(hist).into_response()
}

pub(super) async fn api_projects(State(state): State<AppState>) -> Response {
    let root = state.root();
    let name = root
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| root.display().to_string());
    let recent = recent::load_recent();
    Json(json!({
        "current": { "name": name, "path": root.display().to_string() },
        "recent": recent,
    }))
    .into_response()
}

pub(super) async fn api_open_project(
    State(state): State<AppState>,
    Json(req): Json<OpenProjectRequest>,
) -> Response {
    let target = PathBuf::from(req.path.trim());
    if !target.exists() || !target.is_dir() {
        return (StatusCode::BAD_REQUEST, "Directory does not exist").into_response();
    }
    let new_root = fs::canonicalize(&target).unwrap_or(target);
    let new_main = project::find_main_tex(&new_root);
    let _ = recent::record_recent(&new_root);

    let rt_handle = tokio::runtime::Handle::current();
    let watcher = spawn_project_watcher(state.clone(), new_root.clone(), rt_handle).ok();
    {
        let mut guard = state.active.write().unwrap_or_else(|e| e.into_inner());
        guard.root = new_root.clone();
        guard.main_tex = new_main.clone();
        guard._watcher = watcher;
    }
    *state.last_compile.lock().await = None;
    state
        .workspace
        .switch_project(new_root.clone(), new_main.clone());

    let _ = state.tx.send(
        json!({ "type": "project_switched", "root": new_root.display().to_string() }).to_string(),
    );

    if compiler::doctor().ready {
        let st = state.clone();
        tokio::spawn(async move {
            trigger_compile(st).await;
        });
    }

    let name = new_root
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| new_root.display().to_string());
    Json(json!({
        "switched": true,
        "name": name,
        "root": new_root.display().to_string(),
        "main_tex": new_main,
    }))
    .into_response()
}

pub(super) async fn api_remove_recent_project(Query(q): Query<FileQuery>) -> Response {
    match recent::remove_recent(&q.path) {
        Ok(list) => Json(json!({ "recent": list })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub(super) async fn api_restore_snapshot(
    State(state): State<AppState>,
    Json(req): Json<RestoreSnapshotRequest>,
) -> Response {
    match snapshots::restore_snapshot(&state.root(), &req.id) {
        Ok(meta) => {
            let _ = state.tx.send(
                json!({
                    "type": "file_changed",
                    "files": [meta.path],
                })
                .to_string(),
            );
            let compile = trigger_compile(state).await;
            Json(json!({ "restored": meta, "compile": compile })).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct McpInstallRequest {
    #[serde(default = "default_target")]
    target: String,
}

fn default_target() -> String {
    "all".to_string()
}

#[derive(Debug, Deserialize)]
pub(super) struct LaunchAgentRequest {
    id: String,
}

pub(super) async fn api_agents(State(state): State<AppState>) -> Response {
    let installed = mcp_install::detect_installed_agents();
    let snippet = mcp_install::print_snippet(&state.root(), "all").unwrap_or_default();
    Json(json!({
        "installed": installed,
        "snippet": snippet,
    }))
    .into_response()
}

pub(super) async fn api_mcp_install(
    State(state): State<AppState>,
    Json(req): Json<McpInstallRequest>,
) -> Response {
    match mcp_install::install_mcp_config(&state.root(), &req.target) {
        Ok(paths) => {
            let list: Vec<String> = paths.into_iter().map(|p| p.display().to_string()).collect();
            Json(json!({
                "ok": true,
                "target": req.target,
                "written": list,
            }))
            .into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

pub(super) async fn api_agents_launch(
    State(state): State<AppState>,
    Json(req): Json<LaunchAgentRequest>,
) -> Response {
    match mcp_install::launch_agent(&req.id, &state.root()) {
        Ok(message) => Json(json!({ "ok": true, "message": message })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct TerminalQuery {
    agent: Option<String>,
    prompt: Option<String>,
    #[serde(default = "default_cols")]
    cols: u16,
    #[serde(default = "default_rows")]
    rows: u16,
}

fn default_cols() -> u16 {
    100
}

fn default_rows() -> u16 {
    24
}

pub(super) async fn ws_terminal_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Query(q): Query<TerminalQuery>,
) -> Response {
    let root = state.root().clone();
    ws.on_upgrade(move |socket| {
        terminal::handle_terminal_ws(socket, root, q.agent, q.prompt, q.cols, q.rows)
    })
}

pub(super) async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    ws.on_upgrade(move |socket| handle_ws(socket, state))
}

async fn handle_ws(socket: WebSocket, state: AppState) {
    let (mut sender, mut receiver) = socket.split();
    let mut rx = state.tx.subscribe();

    let send_task = tokio::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            if sender.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(_)) = receiver.next().await {}
    send_task.abort();
}
