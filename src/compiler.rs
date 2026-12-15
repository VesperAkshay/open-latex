use anyhow::{bail, Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use crate::project;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: String, // "error" | "warning" | "info"
    pub file: Option<String>,
    pub line: Option<u32>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompileResult {
    pub ok: bool,
    pub engine: String,
    pub main_tex: String,
    pub pdf_path: Option<String>,
    pub duration_ms: u128,
    pub timestamp: String,
    pub diagnostics: Vec<Diagnostic>,
    pub log_tail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorReport {
    pub tectonic_path: Option<String>,
    pub pdflatex_path: Option<String>,
    pub xelatex_path: Option<String>,
    pub lualatex_path: Option<String>,
    pub pdftoppm_path: Option<String>,
    pub pdftotext_path: Option<String>,
    pub ready: bool,
    pub hint: String,
}

pub fn open_latex_bin_dir() -> PathBuf {
    let home = env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".open-latex").join("bin")
}

pub fn find_binary(name: &str) -> Option<PathBuf> {
    let local = open_latex_bin_dir().join(name);
    if local.is_file() {
        return Some(local);
    }
    #[cfg(windows)]
    {
        let local_exe = open_latex_bin_dir().join(format!("{name}.exe"));
        if local_exe.is_file() {
            return Some(local_exe);
        }
    }
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let candidate_exe = dir.join(format!("{name}.exe"));
            if candidate_exe.is_file() {
                return Some(candidate_exe);
            }
        }
    }
    None
}

pub fn doctor() -> DoctorReport {
    let tectonic = find_binary("tectonic").map(|p| p.display().to_string());
    let pdflatex = find_binary("pdflatex").map(|p| p.display().to_string());
    let xelatex = find_binary("xelatex").map(|p| p.display().to_string());
    let lualatex = find_binary("lualatex").map(|p| p.display().to_string());
    let pdftoppm = find_binary("pdftoppm").map(|p| p.display().to_string());
    let pdftotext = find_binary("pdftotext").map(|p| p.display().to_string());
    let typst = find_binary("typst");

    let ready = tectonic.is_some() || pdflatex.is_some() || xelatex.is_some() || lualatex.is_some();
    let mut hints: Vec<String> = Vec::new();
    if !ready {
        hints.push(
            "No LaTeX engine found. Run `open-latex setup` to auto-install Tectonic (~20 MB)."
                .to_string(),
        );
    } else {
        hints.push("Ready to compile LaTeX documents.".to_string());
    }
    if typst.is_some() {
        hints.push("Typst engine available for `.typ` files.".to_string());
    } else {
        hints.push("Optional for `.typ` files: install `typst`.".to_string());
    }
    if pdftoppm.is_none() || pdftotext.is_none() {
        let poppler_cmd = if cfg!(target_os = "windows") {
            "winget install oschwartz10612.Poppler"
        } else if cfg!(target_os = "macos") {
            "brew install poppler"
        } else {
            "sudo apt install poppler-utils"
        };
        hints.push(format!(
            "Optional for PDF visual diff & page PNG rendering: `{poppler_cmd}`"
        ));
    }
    let hint = hints.join(" ");

    DoctorReport {
        tectonic_path: tectonic,
        pdflatex_path: pdflatex,
        xelatex_path: xelatex,
        lualatex_path: lualatex,
        pdftoppm_path: pdftoppm,
        pdftotext_path: pdftotext,
        ready,
        hint,
    }
}

pub fn select_engine(preferred: &str) -> Result<(String, PathBuf)> {
    if preferred != "auto" {
        if let Some(bin) = find_binary(preferred) {
            return Ok((preferred.to_string(), bin));
        }
        bail!("Requested engine '{preferred}' was not found. Run `open-latex setup` or install it on PATH.");
    }
    for candidate in ["tectonic", "pdflatex", "xelatex", "lualatex"] {
        if let Some(bin) = find_binary(candidate) {
            return Ok((candidate.to_string(), bin));
        }
    }
    bail!("No LaTeX engine found. Run `open-latex setup` to install Tectonic.")
}

pub fn setup_tectonic() -> Result<PathBuf> {
    if let Some(existing) = find_binary("tectonic") {
        return Ok(existing);
    }

    let bin_dir = open_latex_bin_dir();
    fs::create_dir_all(&bin_dir)?;

    let arch = env::consts::ARCH;
    let os = env::consts::OS;
    let version = "0.15.0";

    if os == "windows" && arch == "x86_64" {
        let target = "x86_64-pc-windows-msvc";
        let url = format!(
            "https://github.com/tectonic-typesetting/tectonic/releases/download/tectonic%40{version}/tectonic-{version}-{target}.zip"
        );
        let archive = bin_dir.join("tectonic.zip");

        println!("Downloading Tectonic {version} ({target})...");
        let status = Command::new("curl")
            .args(["-fsSL", &url, "-o"])
            .arg(&archive)
            .status()
            .context("Failed to run curl to download Tectonic")?;
        if !status.success() {
            bail!("Failed to download Tectonic from {url}");
        }

        let extract_cmd = format!(
            "Expand-Archive -Path '{}' -DestinationPath '{}' -Force",
            archive.display(),
            bin_dir.display()
        );
        let ps_status = Command::new("powershell")
            .args(["-NoProfile", "-Command", &extract_cmd])
            .status()
            .context("Failed to extract Tectonic zip with PowerShell")?;
        let _ = fs::remove_file(&archive);
        if !ps_status.success() {
            bail!("Failed to extract Tectonic zip archive");
        }

        let bin_path = bin_dir.join("tectonic.exe");
        if !bin_path.exists() {
            bail!("Expected tectonic.exe at {}", bin_path.display());
        }
        println!("Installed Tectonic to {}", bin_path.display());
        return Ok(bin_path);
    }

    let target = match (os, arch) {
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("linux", "aarch64") => "aarch64-unknown-linux-musl",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        _ => bail!("Automatic Tectonic install is not supported on {os}/{arch}. Please install Tectonic manually from https://tectonic-typesetting.github.io/"),
    };

    let url = format!(
        "https://github.com/tectonic-typesetting/tectonic/releases/download/tectonic%40{version}/tectonic-{version}-{target}.tar.gz"
    );
    let archive = bin_dir.join("tectonic.tar.gz");

    println!("Downloading Tectonic {version} ({target})...");
    let status = Command::new("curl")
        .args(["-fsSL", &url, "-o"])
        .arg(&archive)
        .status()
        .context("Failed to run curl to download Tectonic")?;
    if !status.success() {
        bail!("Failed to download Tectonic from {url}");
    }

    let tar_status = Command::new("tar")
        .args(["-xzf"])
        .arg(&archive)
        .args(["-C"])
        .arg(&bin_dir)
        .status()
        .context("Failed to extract Tectonic archive")?;
    let _ = fs::remove_file(&archive);
    if !tar_status.success() {
        bail!("Failed to extract Tectonic archive");
    }

    let bin_path = bin_dir.join("tectonic");
    if !bin_path.exists() {
        bail!("Expected tectonic binary at {}", bin_path.display());
    }

    println!("Installed Tectonic to {}", bin_path.display());
    Ok(bin_path)
}

pub fn compile_project(
    root: &Path,
    main_tex: Option<&str>,
    preferred_engine: &str,
) -> CompileResult {
    let start = Instant::now();
    let main = main_tex
        .map(|s| s.to_string())
        .unwrap_or_else(|| project::find_main_tex(root));
    let timestamp = Utc::now().to_rfc3339();

    if main.to_ascii_lowercase().ends_with(".typ") {
        return compile_typst(root, &main, start, timestamp);
    }

    let (engine_name, engine_bin) = match select_engine(preferred_engine) {
        Ok(pair) => pair,
        Err(e) => {
            return CompileResult {
                ok: false,
                engine: preferred_engine.to_string(),
                main_tex: main,
                pdf_path: None,
                duration_ms: start.elapsed().as_millis(),
                timestamp,
                diagnostics: vec![Diagnostic {
                    severity: "error".to_string(),
                    file: None,
                    line: None,
                    message: e.to_string(),
                }],
                log_tail: e.to_string(),
            };
        }
    };

    let build_dir = root.join("build");
    let _ = fs::create_dir_all(&build_dir);
    let main_path = root.join(&main);
    let pdf_path = project::output_pdf_path(root, &main);

    let output_res = if engine_name == "tectonic" {
        Command::new(&engine_bin)
            .current_dir(root)
            .args([
                "-X",
                "compile",
                &main,
                "--outdir",
                "build",
                "--keep-logs",
                "--synctex",
            ])
            .output()
    } else {
        Command::new(&engine_bin)
            .current_dir(root)
            .args([
                "-interaction=nonstopmode",
                "-file-line-error",
                "-synctex=1",
                "-output-directory=build",
            ])
            .arg(&main_path)
            .output()
    };

    let duration_ms = start.elapsed().as_millis();

    match output_res {
        Ok(out) => {
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let diagnostics = parse_diagnostics(&combined);
            let ok = out.status.success() && pdf_path.exists();
            let log_tail = tail_lines(&combined, 60);

            CompileResult {
                ok,
                engine: engine_name,
                main_tex: main,
                pdf_path: if ok {
                    Some(
                        pdf_path
                            .strip_prefix(root)
                            .unwrap_or(&pdf_path)
                            .to_string_lossy()
                            .replace('\\', "/"),
                    )
                } else {
                    None
                },
                duration_ms,
                timestamp,
                diagnostics,
                log_tail,
            }
        }
        Err(e) => CompileResult {
            ok: false,
            engine: engine_name,
            main_tex: main,
            pdf_path: None,
            duration_ms,
            timestamp,
            diagnostics: vec![Diagnostic {
                severity: "error".to_string(),
                file: None,
                line: None,
                message: format!("Failed to spawn compiler: {e}"),
            }],
            log_tail: e.to_string(),
        },
    }
}

pub fn render_pdf_page(pdf: &Path, page: u32, out_png: &Path) -> Result<PathBuf> {
    let pdftoppm = find_binary("pdftoppm")
        .context("pdftoppm not found. Install poppler-utils (e.g. `apt install poppler-utils` or `brew install poppler`) to render PDF pages to PNG.")?;

    if let Some(parent) = out_png.parent() {
        fs::create_dir_all(parent)?;
    }

    let prefix = out_png.with_extension("");
    let page_str = page.to_string();
    let status = Command::new(pdftoppm)
        .args([
            "-png",
            "-r",
            "180",
            "-singlefile",
            "-f",
            &page_str,
            "-l",
            &page_str,
        ])
        .arg(pdf)
        .arg(&prefix)
        .status()
        .context("Failed to execute pdftoppm")?;

    if !status.success() {
        bail!("pdftoppm failed with status {status}");
    }

    let expected = prefix.with_extension("png");
    if expected != out_png && expected.exists() {
        fs::rename(&expected, out_png)?;
    }
    Ok(out_png.to_path_buf())
}

fn compile_typst(root: &Path, main: &str, start: Instant, timestamp: String) -> CompileResult {
    let typst_bin = match find_binary("typst") {
        Some(bin) => bin,
        None => {
            let msg = "Typst compiler ('typst') was not found on PATH or in ~/.open-latex/bin. Install Typst to compile .typ files.".to_string();
            return CompileResult {
                ok: false,
                engine: "typst".to_string(),
                main_tex: main.to_string(),
                pdf_path: None,
                duration_ms: start.elapsed().as_millis(),
                timestamp,
                diagnostics: vec![Diagnostic {
                    severity: "error".to_string(),
                    file: Some(main.to_string()),
                    line: None,
                    message: msg.clone(),
                }],
                log_tail: msg,
            };
        }
    };

    let build_dir = root.join("build");
    let _ = fs::create_dir_all(&build_dir);
    let main_path = root.join(main);
    let pdf_path = project::output_pdf_path(root, main);
    if let Some(parent) = pdf_path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let output_res = Command::new(&typst_bin)
        .current_dir(root)
        .arg("compile")
        .arg(&main_path)
        .arg(&pdf_path)
        .output();

    let duration_ms = start.elapsed().as_millis();

    match output_res {
        Ok(out) => {
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let diagnostics = parse_typst_diagnostics(&combined);
            let ok = out.status.success() && pdf_path.exists();
            let log_tail = tail_lines(&combined, 60);

            CompileResult {
                ok,
                engine: "typst".to_string(),
                main_tex: main.to_string(),
                pdf_path: if ok {
                    Some(
                        pdf_path
                            .strip_prefix(root)
                            .unwrap_or(&pdf_path)
                            .to_string_lossy()
                            .replace('\\', "/"),
                    )
                } else {
                    None
                },
                duration_ms,
                timestamp,
                diagnostics,
                log_tail,
            }
        }
        Err(e) => CompileResult {
            ok: false,
            engine: "typst".to_string(),
            main_tex: main.to_string(),
            pdf_path: None,
            duration_ms,
            timestamp,
            diagnostics: vec![Diagnostic {
                severity: "error".to_string(),
                file: Some(main.to_string()),
                line: None,
                message: format!("Failed to spawn typst compiler: {e}"),
            }],
            log_tail: e.to_string(),
        },
    }
}

fn parse_typst_diagnostics(log: &str) -> Vec<Diagnostic> {
    let mut diags: Vec<Diagnostic> = Vec::new();
    for raw_line in log.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("error:") {
            let (file, ln, msg) = extract_file_line(rest.trim());
            diags.push(Diagnostic {
                severity: "error".to_string(),
                file,
                line: ln,
                message: msg,
            });
            continue;
        }
        if let Some(rest) = line.strip_prefix("warning:") {
            let (file, ln, msg) = extract_file_line(rest.trim());
            diags.push(Diagnostic {
                severity: "warning".to_string(),
                file,
                line: ln,
                message: msg,
            });
            continue;
        }
        // Attach Typst location lines (`┌─ main.typ:12:3` or `--> main.typ:12:3`)
        // to the preceding diagnostic when it does not yet have a line number.
        let loc_rest = line
            .strip_prefix("┌─")
            .or_else(|| line.strip_prefix("-->"))
            .map(str::trim);
        if let Some(loc) = loc_rest {
            if let Some(last) = diags.last_mut() {
                if last.line.is_none() {
                    let parts: Vec<&str> = loc.split(':').collect();
                    if parts.len() >= 2 {
                        if let Ok(line_num) = parts[1].trim().parse::<u32>() {
                            last.file = Some(parts[0].trim().to_string());
                            last.line = Some(line_num);
                        }
                    }
                }
            }
        }
    }
    diags
}

fn parse_diagnostics(log: &str) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for raw_line in log.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        // Tectonic / file-line-error style: `error: main.tex:12: Undefined control sequence`
        if let Some(rest) = line.strip_prefix("error:") {
            let (file, ln, msg) = extract_file_line(rest.trim());
            diags.push(Diagnostic {
                severity: "error".to_string(),
                file,
                line: ln,
                message: msg,
            });
            continue;
        }
        if let Some(rest) = line.strip_prefix("warning:") {
            let (file, ln, msg) = extract_file_line(rest.trim());
            diags.push(Diagnostic {
                severity: "warning".to_string(),
                file,
                line: ln,
                message: msg,
            });
            continue;
        }
        // TeX `! ...` error lines
        if let Some(msg) = line.strip_prefix('!') {
            diags.push(Diagnostic {
                severity: "error".to_string(),
                file: None,
                line: None,
                message: msg.trim().to_string(),
            });
            continue;
        }
        // file:line: message format from -file-line-error
        if line.contains(".tex:") {
            let (file, ln, msg) = extract_file_line(line);
            if ln.is_some() {
                diags.push(Diagnostic {
                    severity: "error".to_string(),
                    file,
                    line: ln,
                    message: msg,
                });
            }
        }
    }
    diags
}

fn extract_file_line(s: &str) -> (Option<String>, Option<u32>, String) {
    let parts: Vec<&str> = s.splitn(3, ':').collect();
    if parts.len() == 3 {
        if let Ok(line_num) = parts[1].trim().parse::<u32>() {
            return (
                Some(parts[0].trim().to_string()),
                Some(line_num),
                parts[2].trim().to_string(),
            );
        }
    }
    (None, None, s.to_string())
}

fn tail_lines(text: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

/// Pre-download and cache common LaTeX packages (resume, paper, math) into Tectonic's cache
/// so future compiles finish in ~0.5s with no downloading pauses.
pub fn warmup_common_packages() -> CompileResult {
    let tmp = std::env::temp_dir().join("open-latex-warmup");
    let _ = fs::create_dir_all(&tmp);
    let tex = r#"\documentclass[10pt]{article}
\usepackage[margin=0.7in]{geometry}
\usepackage{amsmath, amssymb, amsthm, mathtools}
\usepackage{booktabs, enumitem, titlesec, xcolor}
\usepackage[hidelinks]{hyperref}
\usepackage{graphicx}
\begin{document}
\section{Warmup}
\textbf{Bold} \textit{Italic} $E = mc^2$
\begin{itemize}\item ok\end{itemize}
\begin{tabular}{lc}\toprule A & B \\ \midrule 1 & 2 \\ \bottomrule\end{tabular}
\end{document}
"#;
    let _ = fs::write(tmp.join("main.tex"), tex);
    let res = compile_project(&tmp, Some("main.tex"), "tectonic");
    let _ = fs::remove_dir_all(&tmp);
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tectonic_and_tex_diagnostics() {
        let sample = "\
warning: main.tex:4: Overfull \\hbox in paragraph
error: main.tex:12: Undefined control sequence
! Missing $ inserted.
";
        let diags = parse_diagnostics(sample);
        assert_eq!(diags.len(), 3);
        assert_eq!(diags[0].severity, "warning");
        assert_eq!(diags[0].file.as_deref(), Some("main.tex"));
        assert_eq!(diags[0].line, Some(4));
        assert_eq!(diags[1].severity, "error");
        assert_eq!(diags[1].line, Some(12));
        assert_eq!(diags[2].severity, "error");
        assert_eq!(diags[2].message, "Missing $ inserted.");
    }

    #[test]
    fn parses_typst_diagnostics() {
        let sample = "\
error: unknown variable: foo
  ┌─ main.typ:12:3
  │
12 │ #foo
  │  ^^^
warning: unused import
  --> utils.typ:4:1
";
        let diags = parse_typst_diagnostics(sample);
        assert_eq!(diags.len(), 2);
        assert_eq!(diags[0].severity, "error");
        assert_eq!(diags[0].file.as_deref(), Some("main.typ"));
        assert_eq!(diags[0].line, Some(12));
        assert_eq!(diags[0].message, "unknown variable: foo");
        assert_eq!(diags[1].severity, "warning");
        assert_eq!(diags[1].file.as_deref(), Some("utils.typ"));
        assert_eq!(diags[1].line, Some(4));
        assert_eq!(diags[1].message, "unused import");
    }
}
