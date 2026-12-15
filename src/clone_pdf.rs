use anyhow::{bail, Context, Result};
use base64::Engine as _;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::{compiler, project, snapshots};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportManifest {
    pub source_pdf: String,
    pub staged_pdf: String,
    pub imported_at: String,
    pub extracted_text_file: Option<String>,
    pub rendered_pages: Vec<String>,
    pub prompt_file: String,
    pub mode: String,
    pub note: String,
}

pub fn import_pdf_for_handoff(project_root: &Path, pdf_source: &Path) -> Result<ImportManifest> {
    let import_dir = project_root.join(".open-latex").join("import");
    let pages_dir = import_dir.join("pages");
    fs::create_dir_all(&pages_dir)?;

    let file_name = pdf_source
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("reference.pdf");
    let staged_pdf = import_dir.join("reference.pdf");
    fs::copy(pdf_source, &staged_pdf)
        .with_context(|| format!("Failed to copy PDF from {}", pdf_source.display()))?;

    // Extract text if pdftotext is installed
    let mut extracted_text_file = None;
    if let Some(pdftotext) = compiler::find_binary("pdftotext") {
        let text_out = import_dir.join("extracted.txt");
        let status = Command::new(pdftotext)
            .args(["-layout"])
            .arg(&staged_pdf)
            .arg(&text_out)
            .status();
        if let Ok(s) = status {
            if s.success() && text_out.exists() {
                extracted_text_file = Some(".open-latex/import/extracted.txt".to_string());
            }
        }
    }

    // Render pages to PNG if pdftoppm is installed
    let mut rendered_pages = Vec::new();
    if let Some(pdftoppm) = compiler::find_binary("pdftoppm") {
        let prefix = pages_dir.join("page");
        let status = Command::new(pdftoppm)
            .args(["-png", "-r", "180"])
            .arg(&staged_pdf)
            .arg(&prefix)
            .status();
        if let Ok(s) = status {
            if s.success() {
                if let Ok(rd) = fs::read_dir(&pages_dir) {
                    let mut paths: Vec<String> = rd
                        .filter_map(|e| e.ok())
                        .map(|e| e.path())
                        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("png"))
                        .map(|p| {
                            p.strip_prefix(project_root)
                                .unwrap_or(&p)
                                .to_string_lossy()
                                .replace('\\', "/")
                        })
                        .collect();
                    paths.sort();
                    rendered_pages = paths;
                }
            }
        }
    }

    let prompt_file = ".open-latex/import/CLONE_PROMPT.md".to_string();
    let pages_section = if rendered_pages.is_empty() {
        "- (Install `poppler-utils` for automatic page PNG rendering, or inspect `.open-latex/import/reference.pdf` directly.)".to_string()
    } else {
        rendered_pages
            .iter()
            .map(|p| format!("- `{p}`"))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let text_section = extracted_text_file
        .as_deref()
        .map(|p| format!("- Extracted text with layout: `{p}`"))
        .unwrap_or_else(|| "- (No `pdftotext` found; read the PDF directly.)".to_string());

    let prompt_content = format!(
        r#"# PDF-to-LaTeX Cloning Task (Agent Handoff)

Reference PDF imported from: `{file_name}`

## Staged Artifacts
- Reference PDF: `.open-latex/import/reference.pdf`
{text_section}
- Rendered page images:
{pages_section}

## Instructions for Local Coding Agent (Antigravity CLI, Claude Code, Codex, etc.)

1. Inspect the reference PDF / rendered page images and extracted text carefully.
2. Recreate the exact layout, typography, margins, spacing, headings, tables, and mathematical equations in `main.tex` (using `amsmath`, `amssymb`, `geometry`, `booktabs`, `titlesec`, etc.).
3. Run:
   ```bash
   open-latex build --json
   ```
4. If any compile errors appear, fix them until `ok: true`.
5. Visually compare your compiled `build/main.pdf` (or run `open-latex render --page 1 --out .open-latex/compare-1.png`) against the reference PDF pages and iterate on margins, font sizes, and spacing until closely matched.
"#
    );

    fs::write(project_root.join(&prompt_file), prompt_content)?;

    let note = if rendered_pages.is_empty() {
        "Reference PDF staged for agent handoff. Install poppler-utils (`pdftoppm` / `pdftotext`) for automatic PNG & layout-text extraction.".to_string()
    } else {
        format!(
            "Staged reference PDF with {} rendered page(s). Ask your local coding agent to follow `.open-latex/import/CLONE_PROMPT.md`.",
            rendered_pages.len()
        )
    };

    let manifest = ImportManifest {
        source_pdf: file_name.to_string(),
        staged_pdf: ".open-latex/import/reference.pdf".to_string(),
        imported_at: Utc::now().to_rfc3339(),
        extracted_text_file,
        rendered_pages,
        prompt_file,
        mode: "agent_handoff".to_string(),
        note,
    };

    fs::write(
        import_dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest)?,
    )?;

    Ok(manifest)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisionCloneResult {
    pub provider: String,
    pub model: String,
    pub output_file: String,
    pub chars: usize,
}

/// Optional BYO Vision API PDF-to-LaTeX cloning using `curl` (no extra Rust TLS deps).
/// Supports provider = "gemini" | "openai" | "anthropic".
pub fn clone_staged_pdf_with_vision(
    project_root: &Path,
    provider: &str,
    api_key_override: Option<&str>,
) -> Result<VisionCloneResult> {
    let ref_pdf = project_root
        .join(".open-latex")
        .join("import")
        .join("reference.pdf");
    if !ref_pdf.exists() {
        bail!("No staged reference PDF found. Upload or run `open-latex import <file.pdf>` first.");
    }

    let prompt = "Convert this PDF into clean, self-contained, compiling LaTeX code (starting with \\documentclass and ending with \\end{document}). Preserve layout, margins, headings, spacing, tables, and mathematical equations as closely as possible. Return ONLY raw LaTeX code with no markdown fences or commentary.";

    let (model, raw_text) = match provider {
        "gemini" => {
            let key = api_key_override
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .or_else(|| env::var("GEMINI_API_KEY").ok())
                .context("Missing GEMINI_API_KEY (pass api_key or set env var).")?;
            let model = "gemini-2.5-flash";
            let pdf_b64 = base64::engine::general_purpose::STANDARD.encode(fs::read(&ref_pdf)?);
            let body = json!({
                "contents": [{
                    "parts": [
                        { "text": prompt },
                        { "inline_data": { "mime_type": "application/pdf", "data": pdf_b64 } }
                    ]
                }]
            });
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={key}"
            );
            let resp = curl_json_post(&url, &[], &body)?;
            let text = resp["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .context("Unexpected Gemini API response format")?
                .to_string();
            (model.to_string(), text)
        }
        "anthropic" => {
            let key = api_key_override
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .or_else(|| env::var("ANTHROPIC_API_KEY").ok())
                .context("Missing ANTHROPIC_API_KEY (pass api_key or set env var).")?;
            let model = "claude-sonnet-4-20250514";
            let pdf_b64 = base64::engine::general_purpose::STANDARD.encode(fs::read(&ref_pdf)?);
            let body = json!({
                "model": model,
                "max_tokens": 8192,
                "messages": [{
                    "role": "user",
                    "content": [
                        {
                            "type": "document",
                            "source": { "type": "base64", "media_type": "application/pdf", "data": pdf_b64 }
                        },
                        { "type": "text", "text": prompt }
                    ]
                }]
            });
            let resp = curl_json_post(
                "https://api.anthropic.com/v1/messages",
                &[
                    ("x-api-key", key.as_str()),
                    ("anthropic-version", "2023-06-01"),
                ],
                &body,
            )?;
            let text = resp["content"][0]["text"]
                .as_str()
                .context("Unexpected Anthropic API response format")?
                .to_string();
            (model.to_string(), text)
        }
        "openai" => {
            let key = api_key_override
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .or_else(|| env::var("OPENAI_API_KEY").ok())
                .context("Missing OPENAI_API_KEY (pass api_key or set env var).")?;
            let model = "gpt-4.1";
            let pdf_b64 = base64::engine::general_purpose::STANDARD.encode(fs::read(&ref_pdf)?);
            let body = json!({
                "model": model,
                "input": [{
                    "role": "user",
                    "content": [
                        {
                            "type": "input_file",
                            "filename": "reference.pdf",
                            "file_data": format!("data:application/pdf;base64,{pdf_b64}")
                        },
                        { "type": "input_text", "text": prompt }
                    ]
                }]
            });
            let auth = format!("Bearer {key}");
            let resp = curl_json_post(
                "https://api.openai.com/v1/responses",
                &[("Authorization", auth.as_str())],
                &body,
            )?;
            let text = resp["output"][0]["content"][0]["text"]
                .as_str()
                .context("Unexpected OpenAI API response format")?
                .to_string();
            (model.to_string(), text)
        }
        other => bail!("Unsupported provider '{other}'. Use: gemini, anthropic, or openai"),
    };

    let cleaned = strip_markdown_fences(&raw_text);
    let _ = snapshots::create_snapshot(project_root, "main.tex", "before-ai-clone");
    project::write_text_file(project_root, "main.tex", &cleaned)?;

    Ok(VisionCloneResult {
        provider: provider.to_string(),
        model,
        output_file: "main.tex".to_string(),
        chars: cleaned.len(),
    })
}

fn curl_json_post(url: &str, headers: &[(&str, &str)], body: &Value) -> Result<Value> {
    let tmp_body = std::env::temp_dir().join("open-latex-vision-req.json");
    fs::write(&tmp_body, serde_json::to_string(body)?)?;

    let mut cmd = Command::new("curl");
    cmd.args([
        "-fsSL",
        "-X",
        "POST",
        url,
        "-H",
        "Content-Type: application/json",
    ]);
    for (k, v) in headers {
        cmd.arg("-H").arg(format!("{k}: {v}"));
    }
    cmd.arg("--data-binary")
        .arg(format!("@{}", tmp_body.display()));

    let out = cmd.output().context("Failed to execute curl")?;
    let _ = fs::remove_file(&tmp_body);

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        bail!("Vision API request failed: {stderr}");
    }
    let resp: Value = serde_json::from_slice(&out.stdout)
        .context("Failed to parse JSON response from Vision API")?;
    Ok(resp)
}

fn strip_markdown_fences(s: &str) -> String {
    let trimmed = s.trim();
    if let Some(rest) = trimmed.strip_prefix("```latex") {
        return rest
            .trim()
            .strip_suffix("```")
            .unwrap_or(rest)
            .trim()
            .to_string();
    }
    if let Some(rest) = trimmed.strip_prefix("```tex") {
        return rest
            .trim()
            .strip_suffix("```")
            .unwrap_or(rest)
            .trim()
            .to_string();
    }
    if let Some(rest) = trimmed.strip_prefix("```") {
        return rest
            .trim()
            .strip_suffix("```")
            .unwrap_or(rest)
            .trim()
            .to_string();
    }
    trimmed.to_string()
}
