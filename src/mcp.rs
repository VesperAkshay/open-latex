use anyhow::Result;
use base64::Engine as _;
use serde_json::{json, Value};
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;

use crate::{clone_pdf, compiler, diff_pdf, project, snapshots};

pub fn run_stdio_mcp(project_root: &Path, engine: &str) -> Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    let mut last_diagnostics: Vec<compiler::Diagnostic> = Vec::new();

    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32700, "message": format!("Parse error: {e}") }
                });
                writeln!(out, "{err}")?;
                out.flush()?;
                continue;
            }
        };

        if let Some(response) =
            handle_rpc_request(project_root, engine, &req, &mut last_diagnostics)
        {
            writeln!(out, "{response}")?;
            out.flush()?;
        }
    }

    Ok(())
}

fn handle_rpc_request(
    project_root: &Path,
    engine: &str,
    req: &Value,
    last_diagnostics: &mut Vec<compiler::Diagnostic>,
) -> Option<Value> {
    // Notifications have no id and expect no response.
    let id = req.get("id").cloned()?;
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    let response = match method {
        "initialize" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": "open-latex",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        }),
        "ping" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        }),
        "tools/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "tools": tool_definitions()
            }
        }),
        "tools/call" => {
            let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let result = handle_tool_call(project_root, engine, name, &args, last_diagnostics);
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": result
            })
        }
        _ => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32601,
                "message": format!("Method not found: {method}")
            }
        }),
    };

    Some(response)
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "list_files",
            "description": "List all project files in the open-latex workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        },
        {
            "name": "read_file",
            "description": "Read a text file (.tex, .bib, .md, etc.) from the open-latex project.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Relative path inside the project (e.g. main.tex)" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "write_file",
            "description": "Write or overwrite a text file in the open-latex project. The browser editor hot-reloads automatically.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Relative path inside the project (e.g. main.tex)" },
                    "content": { "type": "string", "description": "Full text content to write" }
                },
                "required": ["path", "content"]
            }
        },
        {
            "name": "compile_project",
            "description": "Compile the LaTeX project into a PDF and return structured status, duration, and diagnostics.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "main_tex": { "type": "string", "description": "Optional entry .tex file (defaults to main.tex)" }
                }
            }
        },
        {
            "name": "get_diagnostics",
            "description": "Return diagnostics (errors/warnings) from the most recent compilation.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        },
        {
            "name": "import_pdf",
            "description": "Stage a reference PDF into .open-latex/import/ for PDF-to-LaTeX visual cloning handoff.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "pdf_path": { "type": "string", "description": "Path to the source PDF file to clone" }
                },
                "required": ["pdf_path"]
            }
        },
        {
            "name": "read_pdf_page_image",
            "description": "Render a page of the compiled PDF (or reference PDF) as a base64 PNG image so vision-capable coding agents can visually inspect layout, math, and spacing.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "page": { "type": "integer", "description": "1-indexed page number (default: 1)" },
                    "source": { "type": "string", "description": "'compiled' (default) or 'reference'" }
                }
            }
        },
        {
            "name": "compare_with_reference_pdf",
            "description": "Visually compare a page of the compiled PDF against the staged reference PDF (.open-latex/import/reference.pdf) and return similarity score + diff image path.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "page": { "type": "integer", "description": "1-indexed page number (default: 1)" }
                }
            }
        },
        {
            "name": "list_snapshots",
            "description": "List saved file snapshots for safe undo/revert of edits.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        },
        {
            "name": "restore_snapshot",
            "description": "Restore a previously saved snapshot by its ID.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Snapshot ID from list_snapshots" }
                },
                "required": ["id"]
            }
        }
    ])
}

fn handle_tool_call(
    project_root: &Path,
    engine: &str,
    name: &str,
    args: &Value,
    last_diagnostics: &mut Vec<compiler::Diagnostic>,
) -> Value {
    let text_ok = |payload: String| {
        json!({
            "content": [{ "type": "text", "text": payload }],
            "isError": false
        })
    };
    let text_err = |msg: String| {
        json!({
            "content": [{ "type": "text", "text": msg }],
            "isError": true
        })
    };

    match name {
        "list_files" => match project::list_files(project_root) {
            Ok(files) => text_ok(serde_json::to_string_pretty(&files).unwrap_or_default()),
            Err(e) => text_err(e.to_string()),
        },
        "read_file" => {
            let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
                return text_err("Missing required argument: path".to_string());
            };
            match project::read_text_file(project_root, path) {
                Ok(content) => text_ok(content),
                Err(e) => text_err(e.to_string()),
            }
        }
        "write_file" => {
            let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
                return text_err("Missing required argument: path".to_string());
            };
            let Some(content) = args.get("content").and_then(|v| v.as_str()) else {
                return text_err("Missing required argument: content".to_string());
            };
            let _ = snapshots::create_snapshot(project_root, path, "agent-write");
            match project::write_text_file(project_root, path, content) {
                Ok(()) => text_ok(format!("Wrote {path} ({} bytes)", content.len())),
                Err(e) => text_err(e.to_string()),
            }
        }
        "compile_project" => {
            let main = args.get("main_tex").and_then(|v| v.as_str());
            let result = compiler::compile_project(project_root, main, engine);
            *last_diagnostics = result.diagnostics.clone();
            text_ok(serde_json::to_string_pretty(&result).unwrap_or_default())
        }
        "get_diagnostics" => {
            text_ok(serde_json::to_string_pretty(last_diagnostics).unwrap_or_default())
        }
        "import_pdf" => {
            let Some(pdf_path) = args.get("pdf_path").and_then(|v| v.as_str()) else {
                return text_err("Missing required argument: pdf_path".to_string());
            };
            match clone_pdf::import_pdf_for_handoff(project_root, Path::new(pdf_path)) {
                Ok(manifest) => {
                    text_ok(serde_json::to_string_pretty(&manifest).unwrap_or_default())
                }
                Err(e) => text_err(e.to_string()),
            }
        }
        "read_pdf_page_image" => {
            let page = args.get("page").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
            let source = args
                .get("source")
                .and_then(|v| v.as_str())
                .unwrap_or("compiled");
            let pdf = if source == "reference" {
                project_root
                    .join(".open-latex")
                    .join("import")
                    .join("reference.pdf")
            } else {
                let main = project::find_main_tex(project_root);
                project::output_pdf_path(project_root, &main)
            };
            if !pdf.exists() {
                return text_err(format!("PDF not found at {}", pdf.display()));
            }
            let out_png = project_root
                .join(".open-latex")
                .join(format!("mcp-{source}-page-{page}.png"));
            match compiler::render_pdf_page(&pdf, page, &out_png).and_then(|p| Ok(fs::read(p)?)) {
                Ok(bytes) => {
                    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                    json!({
                        "content": [
                            { "type": "image", "data": b64, "mimeType": "image/png" },
                            { "type": "text", "text": format!("Rendered {source} PDF page {page} ({} bytes)", bytes.len()) }
                        ],
                        "isError": false
                    })
                }
                Err(e) => text_err(e.to_string()),
            }
        }
        "compare_with_reference_pdf" => {
            let page = args.get("page").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
            let ref_pdf = project_root
                .join(".open-latex")
                .join("import")
                .join("reference.pdf");
            let main = project::find_main_tex(project_root);
            let cand_pdf = project::output_pdf_path(project_root, &main);
            let diff_out = project_root
                .join(".open-latex")
                .join(format!("diff-page-{page}.ppm"));
            match diff_pdf::diff_pdfs(&ref_pdf, &cand_pdf, page, Some(&diff_out)) {
                Ok(report) => text_ok(serde_json::to_string_pretty(&report).unwrap_or_default()),
                Err(e) => text_err(e.to_string()),
            }
        }
        "list_snapshots" => match snapshots::list_snapshots(project_root) {
            Ok(list) => text_ok(serde_json::to_string_pretty(&list).unwrap_or_default()),
            Err(e) => text_err(e.to_string()),
        },
        "restore_snapshot" => {
            let Some(id) = args.get("id").and_then(|v| v.as_str()) else {
                return text_err("Missing required argument: id".to_string());
            };
            match snapshots::restore_snapshot(project_root, id) {
                Ok(meta) => text_ok(serde_json::to_string_pretty(&meta).unwrap_or_default()),
                Err(e) => text_err(e.to_string()),
            }
        }
        _ => text_err(format!("Unknown tool: {name}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rpc_initialize_returns_server_info() {
        let mut diags = Vec::new();
        let req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {}
        });
        let resp = handle_rpc_request(Path::new("."), "auto", &req, &mut diags)
            .expect("expected response");
        assert_eq!(resp["id"], 1);
        assert_eq!(resp["result"]["serverInfo"]["name"], "open-latex");
        assert!(resp["result"]["capabilities"]["tools"].is_object());
    }

    #[test]
    fn rpc_tools_list_returns_tools() {
        let mut diags = Vec::new();
        let req = json!({
            "jsonrpc": "2.0",
            "id": "abc",
            "method": "tools/list"
        });
        let resp = handle_rpc_request(Path::new("."), "auto", &req, &mut diags)
            .expect("expected response");
        assert_eq!(resp["id"], "abc");
        let tools = resp["result"]["tools"].as_array().expect("tools array");
        assert!(!tools.is_empty());
        assert!(tools.iter().any(|t| t["name"] == "list_files"));
        assert!(tools.iter().any(|t| t["name"] == "compile_project"));
    }

    #[test]
    fn rpc_unknown_method_returns_error() {
        let mut diags = Vec::new();
        let req = json!({
            "jsonrpc": "2.0",
            "id": 42,
            "method": "nonexistent/method"
        });
        let resp = handle_rpc_request(Path::new("."), "auto", &req, &mut diags)
            .expect("expected response");
        assert_eq!(resp["id"], 42);
        assert_eq!(resp["error"]["code"], -32601);
        assert!(resp["error"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("nonexistent/method"));
    }

    #[test]
    fn rpc_notification_without_id_returns_none() {
        let mut diags = Vec::new();
        let req = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });
        assert!(handle_rpc_request(Path::new("."), "auto", &req, &mut diags).is_none());
    }
}
