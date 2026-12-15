use axum::extract::{Multipart, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::fs;

use super::{trigger_compile, AppState};
use crate::{clone_pdf, diff_pdf, project};

pub(super) async fn api_reference_pdf(State(state): State<AppState>) -> Response {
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

pub(super) async fn api_import_pdf(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Response {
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

pub(super) async fn api_remove_import_pdf(State(state): State<AppState>) -> Response {
    let import_dir = state.root().join(".open-latex").join("import");
    if import_dir.exists() {
        if let Err(e) = fs::remove_dir_all(&import_dir) {
            return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
        }
    }
    let _ = state.tx.send(json!({ "type": "pdf_removed" }).to_string());
    Json(json!({ "removed": true })).into_response()
}

pub(super) async fn api_import_manifest(State(state): State<AppState>) -> Response {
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
pub(super) struct DiffQuery {
    #[serde(default = "default_page")]
    page: u32,
}

fn default_page() -> u32 {
    1
}

#[derive(Debug, Deserialize)]

pub(super) struct CloneAiRequest {
    provider: String,
    #[serde(default)]
    api_key: Option<String>,
}

pub(super) async fn api_diff(
    State(state): State<AppState>,
    Query(q): Query<DiffQuery>,
) -> Response {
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

pub(super) async fn api_diff_image(
    State(state): State<AppState>,
    Query(q): Query<DiffQuery>,
) -> Response {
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

pub(super) async fn api_clone_ai(
    State(state): State<AppState>,
    Json(req): Json<CloneAiRequest>,
) -> Response {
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
