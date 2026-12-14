use anyhow::{Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::compiler;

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
