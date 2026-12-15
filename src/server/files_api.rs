use axum::extract::{Multipart, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;

use super::{trigger_compile, AppState};
use crate::{compiler, project, snapshots, synctex, templates};

#[derive(Debug, Deserialize)]
pub(super) struct FileQuery {
    pub(super) path: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct SaveFileRequest {
    path: String,
    content: String,
    #[serde(default)]
    compile: bool,
}

#[derive(Debug, Serialize)]
pub(super) struct InfoResponse {
    project_name: String,
    root: String,
    main_tex: String,
    engine: String,
    doctor: compiler::DoctorReport,
}

pub(super) async fn api_info(State(state): State<AppState>) -> Json<InfoResponse> {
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

pub(super) async fn api_files(State(state): State<AppState>) -> Response {
    match project::list_files(&state.root()) {
        Ok(files) => Json(files).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub(super) async fn api_read_file(
    State(state): State<AppState>,
    Query(q): Query<FileQuery>,
) -> Response {
    match project::read_text_file(&state.root(), &q.path) {
        Ok(content) => Json(json!({ "path": q.path, "content": content })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

pub(super) async fn api_save_file(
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
pub(super) struct NewFileRequest {
    path: String,
    #[serde(default)]
    content: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct RenameFileRequest {
    from: String,
    to: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct ApplyTemplateRequest {
    template: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct SynctexQuery {
    page: u32,
    #[serde(default)]
    ratio_y: f64, // 0.0 (top) to 1.0 (bottom) fallback for proportional jump
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
}

pub(super) async fn api_new_file(
    State(state): State<AppState>,
    Json(req): Json<NewFileRequest>,
) -> Response {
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

pub(super) async fn api_delete_file(
    State(state): State<AppState>,
    Query(q): Query<FileQuery>,
) -> Response {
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

pub(super) async fn api_rename_file(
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

pub(super) async fn api_upload_asset(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Response {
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

pub(super) async fn api_templates() -> Response {
    let list: Vec<_> = templates::TEMPLATES
        .iter()
        .map(|(name, desc)| json!({ "name": name, "description": desc }))
        .collect();
    Json(list).into_response()
}

pub(super) async fn api_apply_template(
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

pub(super) async fn api_synctex_edit(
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

pub(super) async fn api_compile(State(state): State<AppState>) -> Json<compiler::CompileResult> {
    Json(trigger_compile(state).await)
}

pub(super) async fn api_warmup(State(state): State<AppState>) -> Json<compiler::CompileResult> {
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

pub(super) async fn api_status(State(state): State<AppState>) -> Response {
    let last = state.last_compile.lock().await;
    match &*last {
        Some(res) => Json(res).into_response(),
        None => Json(json!({ "ok": false, "status": "idle" })).into_response(),
    }
}

pub(super) async fn api_pdf(State(state): State<AppState>) -> Response {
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
