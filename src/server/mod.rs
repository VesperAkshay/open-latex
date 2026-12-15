mod assets;
mod clone_api;
mod files_api;
mod workspace_api;

use anyhow::Result;
use axum::routing::{get, post};
use axum::Router;
use notify::{Event, RecursiveMode, Watcher};
use serde_json::json;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};

use assets::*;
use clone_api::*;
use files_api::*;
use workspace_api::*;

use crate::engine::{WorkspaceEngine, WorkspaceEvent};
use crate::{compiler, project, recent};

pub(super) struct ActiveProject {
    root: PathBuf,
    main_tex: String,
    _watcher: Option<notify::RecommendedWatcher>,
}

#[derive(Clone)]
pub(super) struct AppState {
    active: Arc<std::sync::RwLock<ActiveProject>>,
    pub(super) workspace: WorkspaceEngine,
    engine: String,
    last_compile: Arc<Mutex<Option<compiler::CompileResult>>>,
    compile_lock: Arc<Mutex<()>>,
    tx: broadcast::Sender<String>,
}

impl AppState {
    fn root(&self) -> PathBuf {
        self.active
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .root
            .clone()
    }
    fn main_tex(&self) -> String {
        self.active
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .main_tex
            .clone()
    }
}

pub(super) fn spawn_project_watcher(
    state: AppState,
    watch_root: PathBuf,
    rt_handle: tokio::runtime::Handle,
) -> Result<notify::RecommendedWatcher> {
    let watch_dir = watch_root.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        if let Ok(event) = res {
            let relevant: Vec<String> = event
                .paths
                .iter()
                .filter_map(|p| {
                    let rel = p.strip_prefix(&watch_dir).ok()?;
                    let s = rel.to_string_lossy().replace('\\', "/");
                    if s.starts_with("build/")
                        || s.starts_with(".open-latex/")
                        || s.starts_with(".git/")
                        || s.ends_with('~')
                        || s.ends_with(".swp")
                    {
                        return None;
                    }
                    let is_doc = s.ends_with(".tex")
                        || s.ends_with(".bib")
                        || s.ends_with(".cls")
                        || s.ends_with(".sty");
                    if is_doc {
                        Some(s)
                    } else {
                        None
                    }
                })
                .collect();

            if !relevant.is_empty() {
                let st = state.clone();
                rt_handle.spawn(async move {
                    for path in &relevant {
                        st.workspace
                            .emit(WorkspaceEvent::FileChanged { path: path.clone() });
                    }
                    let payload = json!({
                        "type": "file_changed",
                        "files": relevant,
                    })
                    .to_string();
                    let _ = st.tx.send(payload);
                    trigger_compile(st).await;
                });
            }
        }
    })?;
    watcher.watch(&watch_root, RecursiveMode::Recursive)?;
    Ok(watcher)
}

pub async fn run_server(
    root: PathBuf,
    host: &str,
    port: u16,
    engine: &str,
    open_browser: bool,
) -> Result<()> {
    let root = fs::canonicalize(&root).unwrap_or(root);
    let _ = recent::record_recent(&root);
    let main_tex = project::find_main_tex(&root);
    let (tx, _rx) = broadcast::channel::<String>(64);

    let workspace = WorkspaceEngine::new(root.clone(), main_tex.clone());
    let state = AppState {
        active: Arc::new(std::sync::RwLock::new(ActiveProject {
            root: root.clone(),
            main_tex,
            _watcher: None,
        })),
        workspace,
        engine: engine.to_string(),
        last_compile: Arc::new(Mutex::new(None)),
        compile_lock: Arc::new(Mutex::new(())),
        tx: tx.clone(),
    };

    // Start filesystem watcher so edits by local coding agents hot-reload immediately
    let rt_handle = tokio::runtime::Handle::current();
    let watcher = spawn_project_watcher(state.clone(), root.clone(), rt_handle)?;
    state
        .active
        .write()
        .unwrap_or_else(|e| e.into_inner())
        ._watcher = Some(watcher);

    // Perform an initial background compile if a LaTeX engine is ready
    if compiler::doctor().ready {
        let init_state = state.clone();
        tokio::spawn(async move {
            trigger_compile(init_state).await;
        });
    }

    let app = Router::new()
        .route("/", get(serve_index))
        .route(
            "/tokens.css",
            get(|| serve_static(VENDOR_TOKENS_CSS, "text/css; charset=utf-8")),
        )
        .route(
            "/fonts/plus-jakarta-500.woff2",
            get(|| serve_font(FONT_JAKARTA_500)),
        )
        .route(
            "/fonts/plus-jakarta-700.woff2",
            get(|| serve_font(FONT_JAKARTA_700)),
        )
        .route(
            "/fonts/jetbrains-mono-400.woff2",
            get(|| serve_font(FONT_JB_MONO_400)),
        )
        .route(
            "/fonts/jetbrains-mono-600.woff2",
            get(|| serve_font(FONT_JB_MONO_600)),
        )
        .route(
            "/vendor/pdfjs/pdf.min.mjs",
            get(|| serve_static(VENDOR_PDFJS_MAIN, "text/javascript; charset=utf-8")),
        )
        .route(
            "/vendor/pdfjs/pdf.worker.min.mjs",
            get(|| serve_static(VENDOR_PDFJS_WORKER, "text/javascript; charset=utf-8")),
        )
        .route(
            "/vendor/katex/katex.min.js",
            get(|| serve_static(VENDOR_KATEX_JS, "text/javascript; charset=utf-8")),
        )
        .route(
            "/vendor/katex/katex.min.css",
            get(|| serve_static(VENDOR_KATEX_CSS, "text/css; charset=utf-8")),
        )
        .route("/vendor/katex/fonts/{name}", get(serve_katex_font))
        .route(
            "/vendor/xterm/xterm.js",
            get(|| serve_static(VENDOR_XTERM_JS, "text/javascript; charset=utf-8")),
        )
        .route(
            "/vendor/xterm/xterm.css",
            get(|| serve_static(VENDOR_XTERM_CSS, "text/css; charset=utf-8")),
        )
        .route(
            "/vendor/xterm/addon-fit.js",
            get(|| serve_static(VENDOR_XTERM_FIT_JS, "text/javascript; charset=utf-8")),
        )
        .route("/api/info", get(api_info))
        .route("/api/files", get(api_files))
        .route(
            "/api/file",
            get(api_read_file)
                .put(api_save_file)
                .delete(api_delete_file),
        )
        .route("/api/file/new", post(api_new_file))
        .route("/api/file/rename", post(api_rename_file))
        .route("/api/upload-asset", post(api_upload_asset))
        .route("/api/templates", get(api_templates))
        .route("/api/apply-template", post(api_apply_template))
        .route("/api/synctex/edit", get(api_synctex_edit))
        .route("/api/compile", post(api_compile))
        .route("/api/warmup", post(api_warmup))
        .route("/api/status", get(api_status))
        .route("/api/pdf", get(api_pdf))
        .route("/api/reference-pdf", get(api_reference_pdf))
        .route(
            "/api/import-pdf",
            post(api_import_pdf).delete(api_remove_import_pdf),
        )
        .route("/api/import-manifest", get(api_import_manifest))
        .route("/api/diff", get(api_diff))
        .route("/api/diff-image", get(api_diff_image))
        .route("/api/clone-ai", post(api_clone_ai))
        .route("/api/snapshots", get(api_snapshots))
        .route("/api/snapshots/diff", get(api_snapshot_diff))
        .route("/api/snapshots/restore", post(api_restore_snapshot))
        .route("/api/git/history", get(api_git_history))
        .route("/api/projects", get(api_projects))
        .route("/api/projects/open", post(api_open_project))
        .route(
            "/api/projects/recent",
            axum::routing::delete(api_remove_recent_project),
        )
        .route("/api/agents", get(api_agents))
        .route("/api/mcp-install", post(api_mcp_install))
        .route("/api/agents/launch", post(api_agents_launch))
        .route("/ws", get(ws_handler))
        .route("/ws/terminal", get(ws_terminal_handler))
        .with_state(state);

    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    let url = format!("http://{addr}");
    println!("open-latex server running at {url}");
    println!("Project: {}", root.display());
    println!("Watching for edits from you and local coding agents (Ctrl+C to stop).");

    if open_browser {
        open_in_browser(&url);
    }

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

pub(super) async fn trigger_compile(state: AppState) -> compiler::CompileResult {
    let _guard = state.compile_lock.lock().await;
    let _ = state
        .tx
        .send(json!({ "type": "compile_started" }).to_string());

    let root = state.root().clone();
    let main_tex = state.main_tex().clone();
    let engine = state.engine.clone();
    state.workspace.emit(WorkspaceEvent::CompileStarted {
        main_tex: main_tex.clone(),
    });

    let result = tokio::task::spawn_blocking(move || {
        compiler::compile_project(&root, Some(&main_tex), &engine)
    })
    .await
    .unwrap_or_else(|e| compiler::CompileResult {
        ok: false,
        engine: state.engine.clone(),
        main_tex: state.main_tex().clone(),
        pdf_path: None,
        duration_ms: 0,
        timestamp: chrono::Utc::now().to_rfc3339(),
        diagnostics: vec![compiler::Diagnostic {
            severity: "error".to_string(),
            file: None,
            line: None,
            message: format!("Compile task panicked: {e}"),
        }],
        log_tail: e.to_string(),
    });

    {
        let mut last = state.last_compile.lock().await;
        *last = Some(result.clone());
    }

    let error_count = result
        .diagnostics
        .iter()
        .filter(|d| d.severity == "error")
        .count();
    let warning_count = result
        .diagnostics
        .iter()
        .filter(|d| d.severity == "warning")
        .count();
    state.workspace.emit(WorkspaceEvent::CompileFinished {
        success: result.ok,
        duration_ms: result.duration_ms as u64,
        error_count,
        warning_count,
    });

    let _ = state.tx.send(
        json!({
            "type": "compile_done",
            "result": result,
        })
        .to_string(),
    );

    result
}

fn open_in_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", url])
        .spawn();
}
