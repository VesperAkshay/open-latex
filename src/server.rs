use anyhow::Result;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Multipart, Path as AxumPath, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use notify::{Event, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};

use crate::{
    clone_pdf, compiler, diff_pdf, mcp_install, project, recent, snapshots, synctex, templates,
    terminal,
};

const INDEX_HTML: &str = include_str!("../web/index.html");
const FONT_JAKARTA_500: &[u8] = include_bytes!("../web/fonts/plus-jakarta-500.woff2");
const FONT_JAKARTA_700: &[u8] = include_bytes!("../web/fonts/plus-jakarta-700.woff2");
const FONT_JB_MONO_400: &[u8] = include_bytes!("../web/fonts/jetbrains-mono-400.woff2");
const FONT_JB_MONO_600: &[u8] = include_bytes!("../web/fonts/jetbrains-mono-600.woff2");
const VENDOR_PDFJS_MAIN: &[u8] = include_bytes!("../web/vendor/pdfjs/pdf.min.mjs");
const VENDOR_PDFJS_WORKER: &[u8] = include_bytes!("../web/vendor/pdfjs/pdf.worker.min.mjs");
const VENDOR_KATEX_JS: &[u8] = include_bytes!("../web/vendor/katex/katex.min.js");
const VENDOR_KATEX_CSS: &[u8] = include_bytes!("../web/vendor/katex/katex.min.css");

fn katex_font_bytes(name: &str) -> Option<&'static [u8]> {
    match name {
        "KaTeX_AMS-Regular.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_AMS-Regular.woff2"
        )),
        "KaTeX_Caligraphic-Bold.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Caligraphic-Bold.woff2"
        )),
        "KaTeX_Caligraphic-Regular.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Caligraphic-Regular.woff2"
        )),
        "KaTeX_Fraktur-Bold.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Fraktur-Bold.woff2"
        )),
        "KaTeX_Fraktur-Regular.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Fraktur-Regular.woff2"
        )),
        "KaTeX_Main-Bold.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Main-Bold.woff2"
        )),
        "KaTeX_Main-BoldItalic.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Main-BoldItalic.woff2"
        )),
        "KaTeX_Main-Italic.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Main-Italic.woff2"
        )),
        "KaTeX_Main-Regular.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Main-Regular.woff2"
        )),
        "KaTeX_Math-BoldItalic.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Math-BoldItalic.woff2"
        )),
        "KaTeX_Math-Italic.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Math-Italic.woff2"
        )),
        "KaTeX_SansSerif-Bold.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_SansSerif-Bold.woff2"
        )),
        "KaTeX_SansSerif-Italic.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_SansSerif-Italic.woff2"
        )),
        "KaTeX_SansSerif-Regular.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_SansSerif-Regular.woff2"
        )),
        "KaTeX_Script-Regular.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Script-Regular.woff2"
        )),
        "KaTeX_Size1-Regular.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Size1-Regular.woff2"
        )),
        "KaTeX_Size2-Regular.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Size2-Regular.woff2"
        )),
        "KaTeX_Size3-Regular.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Size3-Regular.woff2"
        )),
        "KaTeX_Size4-Regular.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Size4-Regular.woff2"
        )),
        "KaTeX_Typewriter-Regular.woff2" => Some(include_bytes!(
            "../web/vendor/katex/fonts/KaTeX_Typewriter-Regular.woff2"
        )),
        _ => None,
    }
}

async fn serve_katex_font(AxumPath(name): AxumPath<String>) -> Response {
    match katex_font_bytes(&name) {
        Some(bytes) => serve_font(bytes).await.into_response(),
        None => (StatusCode::NOT_FOUND, "font not found").into_response(),
    }
}
const VENDOR_XTERM_JS: &[u8] = include_bytes!("../web/vendor/xterm/xterm.js");
const VENDOR_XTERM_CSS: &[u8] = include_bytes!("../web/vendor/xterm/xterm.css");
const VENDOR_XTERM_FIT_JS: &[u8] = include_bytes!("../web/vendor/xterm/addon-fit.js");

struct ActiveProject {
    root: PathBuf,
    main_tex: String,
    _watcher: Option<notify::RecommendedWatcher>,
}

#[derive(Clone)]
struct AppState {
    active: Arc<std::sync::RwLock<ActiveProject>>,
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

fn spawn_project_watcher(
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

#[derive(Debug, Deserialize)]
struct FileQuery {
    path: String,
}

#[derive(Debug, Deserialize)]
struct SaveFileRequest {
    path: String,
    content: String,
    #[serde(default)]
    compile: bool,
}

#[derive(Debug, Serialize)]
struct InfoResponse {
    project_name: String,
    root: String,
    main_tex: String,
    engine: String,
    doctor: compiler::DoctorReport,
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

    let state = AppState {
        active: Arc::new(std::sync::RwLock::new(ActiveProject {
            root: root.clone(),
            main_tex,
            _watcher: None,
        })),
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

async fn trigger_compile(state: AppState) -> compiler::CompileResult {
    let _guard = state.compile_lock.lock().await;
    let _ = state
        .tx
        .send(json!({ "type": "compile_started" }).to_string());

    let root = state.root().clone();
    let main_tex = state.main_tex().clone();
    let engine = state.engine.clone();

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

    let _ = state.tx.send(
        json!({
            "type": "compile_done",
            "result": result,
        })
        .to_string(),
    );

    result
}

async fn serve_index() -> Html<&'static str> {
    Html(INDEX_HTML)
}

async fn serve_font(bytes: &'static [u8]) -> impl IntoResponse {
    serve_static(bytes, "font/woff2").await
}

async fn serve_static(bytes: &'static [u8], content_type: &'static str) -> impl IntoResponse {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        bytes,
    )
}

async fn api_info(State(state): State<AppState>) -> Json<InfoResponse> {
    let project_name = state
        .root()
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("open-latex")
        .to_string();

    Json(InfoResponse {
        project_name,
        root: state.root().display().to_string(),
        main_tex: state.main_tex(),
        engine: state.engine,
        doctor: compiler::doctor(),
    })
}

async fn api_files(State(state): State<AppState>) -> Response {
    match project::list_files(&state.root()) {
        Ok(files) => Json(files).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn api_read_file(State(state): State<AppState>, Query(q): Query<FileQuery>) -> Response {
    match project::read_text_file(&state.root(), &q.path) {
        Ok(content) => Json(json!({ "path": q.path, "content": content })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

async fn api_save_file(
    State(state): State<AppState>,
    Json(req): Json<SaveFileRequest>,
) -> Response {
    let _ = snapshots::create_snapshot(&state.root(), &req.path, "user-save");
    if let Err(e) = project::write_text_file(&state.root(), &req.path, &req.content) {
        return (StatusCode::BAD_REQUEST, e.to_string()).into_response();
    }

    if req.compile {
        let res = trigger_compile(state).await;
        return Json(json!({ "saved": true, "compile": res })).into_response();
    }

    Json(json!({ "saved": true })).into_response()
}

#[derive(Debug, Deserialize)]
struct NewFileRequest {
    path: String,
    #[serde(default)]
    content: String,
}

#[derive(Debug, Deserialize)]
struct RenameFileRequest {
    from: String,
    to: String,
}

#[derive(Debug, Deserialize)]
struct ApplyTemplateRequest {
    template: String,
}

#[derive(Debug, Deserialize)]
struct SynctexQuery {
    page: u32,
    #[serde(default)]
    ratio_y: f64, // 0.0 (top) to 1.0 (bottom) fallback for proportional jump
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
}

async fn api_new_file(State(state): State<AppState>, Json(req): Json<NewFileRequest>) -> Response {
    let full = match project::resolve_safe_path(&state.root(), &req.path) {
        Ok(p) => p,
        Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    };
    if full.exists() {
        return (
            StatusCode::CONFLICT,
            format!("File already exists: {}", req.path),
        )
            .into_response();
    }
    let starter = if req.content.is_empty() && req.path.ends_with(".tex") {
        "% New section\n\\section{Untitled Section}\n\n".to_string()
    } else {
        req.content
    };
    match project::write_text_file(&state.root(), &req.path, &starter) {
        Ok(()) => {
            let _ = state
                .tx
                .send(json!({ "type": "file_changed", "files": [req.path] }).to_string());
            Json(json!({ "created": true, "path": req.path })).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

async fn api_delete_file(State(state): State<AppState>, Query(q): Query<FileQuery>) -> Response {
    let _ = snapshots::create_snapshot(&state.root(), &q.path, "before-delete");
    match project::delete_file(&state.root(), &q.path) {
        Ok(()) => {
            let _ = state
                .tx
                .send(json!({ "type": "file_changed", "files": [] }).to_string());
            Json(json!({ "deleted": true, "path": q.path })).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

async fn api_rename_file(
    State(state): State<AppState>,
    Json(req): Json<RenameFileRequest>,
) -> Response {
    match project::rename_file(&state.root(), &req.from, &req.to) {
        Ok(()) => {
            let _ = state
                .tx
                .send(json!({ "type": "file_changed", "files": [req.to] }).to_string());
            Json(json!({ "renamed": true, "from": req.from, "to": req.to })).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

async fn api_upload_asset(State(state): State<AppState>, mut multipart: Multipart) -> Response {
    let figures_dir = state.root().join("figures");
    if let Err(e) = fs::create_dir_all(&figures_dir) {
        return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
    }
    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name() == Some("file") {
            let raw_name = field
                .file_name()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "asset.png".to_string());
            let clean_name = std::path::Path::new(&raw_name)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("asset.png")
                .to_string();
            let bytes = match field.bytes().await {
                Ok(b) => b,
                Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
            };
            let dest = figures_dir.join(&clean_name);
            if let Err(e) = fs::write(&dest, &bytes) {
                return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
            }
            let rel = format!("figures/{clean_name}");
            let _ = state
                .tx
                .send(json!({ "type": "file_changed", "files": [rel] }).to_string());
            return Json(json!({
                "uploaded": true,
                "path": rel,
                "snippet": format!("\\includegraphics[width=0.8\\linewidth]{{{rel}}}")
            }))
            .into_response();
        }
    }
    (
        StatusCode::BAD_REQUEST,
        "No multipart field named 'file' found.",
    )
        .into_response()
}

async fn api_templates() -> Response {
    let list: Vec<_> = templates::TEMPLATES
        .iter()
        .map(|(name, desc)| json!({ "name": name, "description": desc }))
        .collect();
    Json(list).into_response()
}

async fn api_apply_template(
    State(state): State<AppState>,
    Json(req): Json<ApplyTemplateRequest>,
) -> Response {
    let Some(tex) = templates::template_main_tex(&req.template) else {
        return (
            StatusCode::BAD_REQUEST,
            format!("Unknown template: {}", req.template),
        )
            .into_response();
    };
    let _ = snapshots::create_snapshot(&state.root(), &state.main_tex(), "before-template");
    if let Err(e) = project::write_text_file(&state.root(), &state.main_tex(), tex) {
        return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
    }
    let compile = trigger_compile(state).await;
    Json(json!({ "applied": true, "template": req.template, "compile": compile })).into_response()
}

async fn api_synctex_edit(
    State(state): State<AppState>,
    Query(q): Query<SynctexQuery>,
) -> Response {
    let pdf = project::output_pdf_path(&state.root(), &state.main_tex());

    // 1. Prefer built-in pure-Rust `.synctex.gz` parser (zero external dependencies)
    if let Some(stx_path) = synctex::find_synctex_file(&pdf) {
        if let Some(hit) = synctex::lookup_edit(&stx_path, &state.root(), q.page, q.x, q.y) {
            return Json(json!({ "mode": "synctex", "file": hit.file, "line": hit.line }))
                .into_response();
        }
    }

    // 2. Fallback to external `synctex edit` CLI if installed on the system
    if let Some(synctex_bin) = compiler::find_binary("synctex") {
        if pdf.exists() {
            let input_spec = format!(
                "{}:{}:{}:{}",
                q.page,
                q.x.round() as i64,
                q.y.round() as i64,
                pdf.display()
            );
            if let Ok(out) = std::process::Command::new(synctex_bin)
                .args(["edit", "-o", &input_spec])
                .output()
            {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let mut file = None;
                let mut line = None;
                for l in stdout.lines() {
                    if let Some(rest) = l.strip_prefix("Input:") {
                        file = Some(rest.trim().to_string());
                    } else if let Some(rest) = l.strip_prefix("Line:") {
                        line = rest.trim().parse::<u32>().ok();
                    }
                }
                if let Some(ln) = line {
                    return Json(json!({ "mode": "synctex", "file": file, "line": ln }))
                        .into_response();
                }
            }
        }
    }

    // 3. Graceful proportional fallback (double-click on PDF maps to approx source line)
    let line = match project::read_text_file(&state.root(), &state.main_tex()) {
        Ok(text) => {
            let total = text.lines().count().max(1);
            let frac = q.ratio_y.clamp(0.0, 1.0);
            ((frac * (total.saturating_sub(1) as f64)).round() as u32) + 1
        }
        Err(_) => 1,
    };
    Json(json!({ "mode": "approx", "file": state.main_tex(), "line": line })).into_response()
}

async fn api_compile(State(state): State<AppState>) -> Json<compiler::CompileResult> {
    Json(trigger_compile(state).await)
}

async fn api_warmup(State(state): State<AppState>) -> Json<compiler::CompileResult> {
    let _guard = state.compile_lock.lock().await;
    let _ = state
        .tx
        .send(json!({ "type": "compile_started", "warmup": true }).to_string());
    let result = tokio::task::spawn_blocking(compiler::warmup_common_packages)
        .await
        .unwrap_or_else(|e| compiler::CompileResult {
            ok: false,
            engine: "tectonic".to_string(),
            main_tex: "warmup.tex".to_string(),
            pdf_path: None,
            duration_ms: 0,
            timestamp: chrono::Utc::now().to_rfc3339(),
            diagnostics: vec![compiler::Diagnostic {
                severity: "error".to_string(),
                file: None,
                line: None,
                message: format!("Warmup task panicked: {e}"),
            }],
            log_tail: e.to_string(),
        });
    let _ = state
        .tx
        .send(json!({ "type": "compile_done", "result": result, "warmup": true }).to_string());
    Json(result)
}

async fn api_status(State(state): State<AppState>) -> Response {
    let last = state.last_compile.lock().await;
    match &*last {
        Some(res) => Json(res).into_response(),
        None => Json(json!({ "ok": false, "status": "idle" })).into_response(),
    }
}

async fn api_pdf(State(state): State<AppState>) -> Response {
    let pdf_path = project::output_pdf_path(&state.root(), &state.main_tex());
    match fs::read(&pdf_path) {
        Ok(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/pdf"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "Compiled PDF not found yet.").into_response(),
    }
}

async fn api_reference_pdf(State(state): State<AppState>) -> Response {
    let ref_pdf = state
        .root()
        .join(".open-latex")
        .join("import")
        .join("reference.pdf");
    match fs::read(&ref_pdf) {
        Ok(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/pdf"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "No reference PDF imported.").into_response(),
    }
}

async fn api_import_pdf(State(state): State<AppState>, mut multipart: Multipart) -> Response {
    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name() == Some("file") {
            let file_name = field
                .file_name()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "uploaded.pdf".to_string());
            let bytes = match field.bytes().await {
                Ok(b) => b,
                Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
            };

            let temp_dir = state.root().join(".open-latex").join("tmp");
            let _ = fs::create_dir_all(&temp_dir);
            let temp_pdf = temp_dir.join(&file_name);
            if let Err(e) = fs::write(&temp_pdf, &bytes) {
                return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
            }

            let res = clone_pdf::import_pdf_for_handoff(&state.root(), &temp_pdf);
            let _ = fs::remove_file(&temp_pdf);

            return match res {
                Ok(manifest) => {
                    let _ = state
                        .tx
                        .send(json!({ "type": "pdf_imported", "manifest": manifest }).to_string());
                    Json(manifest).into_response()
                }
                Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
            };
        }
    }

    (
        StatusCode::BAD_REQUEST,
        "No multipart field named 'file' found.",
    )
        .into_response()
}

async fn api_remove_import_pdf(State(state): State<AppState>) -> Response {
    let import_dir = state.root().join(".open-latex").join("import");
    if import_dir.exists() {
        if let Err(e) = fs::remove_dir_all(&import_dir) {
            return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
        }
    }
    let _ = state.tx.send(json!({ "type": "pdf_removed" }).to_string());
    Json(json!({ "removed": true })).into_response()
}

async fn api_import_manifest(State(state): State<AppState>) -> Response {
    let manifest_path = state
        .root()
        .join(".open-latex")
        .join("import")
        .join("manifest.json");
    match fs::read_to_string(&manifest_path) {
        Ok(content) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            content,
        )
            .into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "No import manifest yet.").into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct DiffQuery {
    #[serde(default = "default_page")]
    page: u32,
}

fn default_page() -> u32 {
    1
}

#[derive(Debug, Deserialize)]
struct RestoreSnapshotRequest {
    id: String,
}

#[derive(Debug, Deserialize)]
struct CloneAiRequest {
    provider: String,
    #[serde(default)]
    api_key: Option<String>,
}

async fn api_diff(State(state): State<AppState>, Query(q): Query<DiffQuery>) -> Response {
    let ref_pdf = state
        .root()
        .join(".open-latex")
        .join("import")
        .join("reference.pdf");
    let cand_pdf = project::output_pdf_path(&state.root(), &state.main_tex());
    let out_bmp = state
        .root()
        .join(".open-latex")
        .join(format!("diff-page-{}.bmp", q.page));
    let res = tokio::task::spawn_blocking(move || {
        diff_pdf::diff_pdfs(&ref_pdf, &cand_pdf, q.page, Some(&out_bmp))
    })
    .await;
    match res {
        Ok(Ok(report)) => Json(report).into_response(),
        Ok(Err(e)) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn api_diff_image(State(state): State<AppState>, Query(q): Query<DiffQuery>) -> Response {
    let bmp_path = state
        .root()
        .join(".open-latex")
        .join(format!("diff-page-{}.bmp", q.page));
    match fs::read(&bmp_path) {
        Ok(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "image/bmp"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "Diff image not generated yet.").into_response(),
    }
}

async fn api_clone_ai(State(state): State<AppState>, Json(req): Json<CloneAiRequest>) -> Response {
    let root = state.root().clone();
    let provider = req.provider.clone();
    let key = req.api_key.clone();
    let res = tokio::task::spawn_blocking(move || {
        clone_pdf::clone_staged_pdf_with_vision(&root, &provider, key.as_deref())
    })
    .await;
    match res {
        Ok(Ok(result)) => {
            let _ = state.tx.send(
                json!({
                    "type": "file_changed",
                    "files": [result.output_file],
                })
                .to_string(),
            );
            let compile = trigger_compile(state).await;
            Json(json!({ "clone": result, "compile": compile })).into_response()
        }
        Ok(Err(e)) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn api_snapshots(State(state): State<AppState>) -> Response {
    match snapshots::list_snapshots(&state.root()) {
        Ok(items) => Json(items).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct SnapshotDiffQuery {
    id: String,
}

#[derive(Debug, Deserialize)]
struct OpenProjectRequest {
    path: String,
}

async fn api_snapshot_diff(
    State(state): State<AppState>,
    Query(q): Query<SnapshotDiffQuery>,
) -> Response {
    match snapshots::diff_snapshot(&state.root(), &q.id) {
        Ok(diff) => Json(diff).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

async fn api_git_history(State(state): State<AppState>) -> Response {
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

async fn api_projects(State(state): State<AppState>) -> Response {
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

async fn api_open_project(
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

async fn api_remove_recent_project(Query(q): Query<FileQuery>) -> Response {
    match recent::remove_recent(&q.path) {
        Ok(list) => Json(json!({ "recent": list })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn api_restore_snapshot(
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
struct McpInstallRequest {
    #[serde(default = "default_target")]
    target: String,
}

fn default_target() -> String {
    "all".to_string()
}

#[derive(Debug, Deserialize)]
struct LaunchAgentRequest {
    id: String,
}

async fn api_agents(State(state): State<AppState>) -> Response {
    let installed = mcp_install::detect_installed_agents();
    let snippet = mcp_install::print_snippet(&state.root(), "all").unwrap_or_default();
    Json(json!({
        "installed": installed,
        "snippet": snippet,
    }))
    .into_response()
}

async fn api_mcp_install(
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

async fn api_agents_launch(
    State(state): State<AppState>,
    Json(req): Json<LaunchAgentRequest>,
) -> Response {
    match mcp_install::launch_agent(&req.id, &state.root()) {
        Ok(message) => Json(json!({ "ok": true, "message": message })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct TerminalQuery {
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

async fn ws_terminal_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Query(q): Query<TerminalQuery>,
) -> Response {
    let root = state.root().clone();
    ws.on_upgrade(move |socket| {
        terminal::handle_terminal_ws(socket, root, q.agent, q.prompt, q.cols, q.rows)
    })
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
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
