use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::templates;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub size: u64,
    pub is_tex: bool,
    pub is_binary: bool,
}

pub fn resolve_safe_path(root: &Path, rel: &str) -> Result<PathBuf> {
    let rel_path = Path::new(rel);
    if rel_path.is_absolute() {
        bail!("Absolute paths are not allowed: {rel}");
    }
    for comp in rel_path.components() {
        match comp {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("Path traversal is not allowed: {rel}");
            }
        }
    }
    let full = root.join(rel_path);
    Ok(full)
}

pub fn init_project(dir: &Path, template: &str, engine: &str) -> Result<()> {
    let tex = templates::template_main_tex(template).with_context(|| {
        let names: Vec<&str> = templates::TEMPLATES.iter().map(|(n, _)| *n).collect();
        format!(
            "Unknown template '{template}'. Available templates: {}",
            names.join(", ")
        )
    })?;

    fs::create_dir_all(dir.join("sections"))?;
    fs::create_dir_all(dir.join("figures"))?;
    fs::create_dir_all(dir.join("build"))?;
    fs::create_dir_all(dir.join(".open-latex"))?;

    let main_path = dir.join("main.tex");
    if !main_path.exists() {
        fs::write(&main_path, tex)?;
    }

    let bib_path = dir.join("references.bib");
    if !bib_path.exists() {
        fs::write(&bib_path, templates::REFERENCES_BIB)?;
    }

    let gitignore_path = dir.join(".gitignore");
    if !gitignore_path.exists() {
        fs::write(&gitignore_path, templates::GITIGNORE)?;
    }

    let project_name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("open-latex-project");

    let agents_path = dir.join("AGENTS.md");
    if !agents_path.exists() {
        fs::write(&agents_path, templates::agents_md(project_name, engine))?;
    }

    Ok(())
}

pub fn list_files(root: &Path) -> Result<Vec<FileEntry>> {
    let mut entries = Vec::new();
    collect_files(root, root, &mut entries)?;
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(entries)
}

fn collect_files(root: &Path, current: &Path, out: &mut Vec<FileEntry>) -> Result<()> {
    if !current.exists() {
        return Ok(());
    }
    for item in fs::read_dir(current)? {
        let item = item?;
        let path = item.path();
        let name = item.file_name().to_string_lossy().to_string();

        // Skip internal, hidden, build, and editor-tooling directories
        if path.is_dir() {
            if name.starts_with('.') || matches!(name.as_str(), "build" | "target" | "node_modules")
            {
                continue;
            }
            collect_files(root, &path, out)?;
        } else if path.is_file() {
            // Hide agent/config/build noise from the LaTeX file explorer
            if name.starts_with('.')
                || matches!(
                    name.as_str(),
                    "AGENTS.md"
                        | "CLAUDE.md"
                        | "Cargo.toml"
                        | "Cargo.lock"
                        | "install.sh"
                        | "README.md"
                )
            {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            if matches!(
                ext.as_str(),
                "aux"
                    | "log"
                    | "out"
                    | "toc"
                    | "fls"
                    | "fdb_latexmk"
                    | "gz"
                    | "bbl"
                    | "blg"
                    | "bak"
                    | "rs"
                    | "sh"
                    | "lock"
            ) {
                continue;
            }
            let rel = path
                .strip_prefix(root)?
                .to_string_lossy()
                .replace('\\', "/");
            let meta = item.metadata()?;
            let is_tex = matches!(ext.as_str(), "tex" | "sty" | "cls" | "bib" | "bst");
            let is_binary = matches!(
                ext.as_str(),
                "pdf" | "png" | "jpg" | "jpeg" | "gif" | "webp" | "eps" | "ttf" | "otf"
            );
            out.push(FileEntry {
                path: rel,
                size: meta.len(),
                is_tex,
                is_binary,
            });
        }
    }
    Ok(())
}

pub fn read_text_file(root: &Path, rel: &str) -> Result<String> {
    let full = resolve_safe_path(root, rel)?;
    let content = fs::read_to_string(&full)
        .with_context(|| format!("Failed to read file: {}", full.display()))?;
    Ok(content)
}

pub fn write_text_file(root: &Path, rel: &str, content: &str) -> Result<()> {
    let full = resolve_safe_path(root, rel)?;
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&full, content)
        .with_context(|| format!("Failed to write file: {}", full.display()))?;
    Ok(())
}

pub fn find_main_tex(root: &Path) -> String {
    if root.join("main.tex").exists() {
        return "main.tex".to_string();
    }
    if let Ok(files) = list_files(root) {
        if let Some(f) = files.into_iter().find(|f| f.path.ends_with(".tex")) {
            return f.path;
        }
    }
    "main.tex".to_string()
}

pub fn output_pdf_path(root: &Path, main_tex: &str) -> PathBuf {
    let stem = Path::new(main_tex)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("main");
    root.join("build").join(format!("{stem}.pdf"))
}

pub fn delete_file(root: &Path, rel: &str) -> Result<()> {
    let full = resolve_safe_path(root, rel)?;
    if !full.is_file() {
        bail!("File not found: {rel}");
    }
    fs::remove_file(&full).with_context(|| format!("Failed to delete file: {}", full.display()))?;
    Ok(())
}

pub fn rename_file(root: &Path, from: &str, to: &str) -> Result<()> {
    let src = resolve_safe_path(root, from)?;
    let dst = resolve_safe_path(root, to)?;
    if !src.is_file() {
        bail!("Source file not found: {from}");
    }
    if dst.exists() {
        bail!("Destination already exists: {to}");
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(&src, &dst)
        .with_context(|| format!("Failed to rename {} to {}", src.display(), dst.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_safe_path_blocks_traversal_and_absolute() {
        let root = Path::new("/tmp/open-latex-safe-test");
        assert!(resolve_safe_path(root, "main.tex").is_ok());
        assert!(resolve_safe_path(root, "sections/intro.tex").is_ok());
        assert!(resolve_safe_path(root, "../etc/passwd").is_err());
        assert!(resolve_safe_path(root, "sections/../../secret.tex").is_err());
        assert!(resolve_safe_path(root, "/etc/passwd").is_err());
    }

    #[test]
    fn init_and_list_hides_internal_files() {
        let dir = std::env::temp_dir().join("open-latex-unit-project");
        let _ = fs::remove_dir_all(&dir);
        init_project(&dir, "math", "auto").unwrap();
        write_text_file(&dir, ".mcp.json", "{}").unwrap();
        write_text_file(&dir, "sections/part1.tex", "\\section{One}").unwrap();

        let files = list_files(&dir).unwrap();
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        assert!(paths.contains(&"main.tex"));
        assert!(paths.contains(&"references.bib"));
        assert!(paths.contains(&"sections/part1.tex"));
        assert!(!paths.contains(&".mcp.json"));
        assert!(!paths.contains(&"AGENTS.md"));
        assert!(!paths.contains(&".gitignore"));

        let _ = fs::remove_dir_all(&dir);
    }
}
