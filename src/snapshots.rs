use anyhow::{bail, Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

use crate::project;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotMeta {
    pub id: String,
    pub path: String,
    pub timestamp: String,
    pub reason: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiffLine {
    /// "ctx" (unchanged), "add" (present now, added since snapshot), or "del" (in snapshot, removed now)
    pub kind: &'static str,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SnapshotDiff {
    pub meta: SnapshotMeta,
    pub added: usize,
    pub removed: usize,
    pub lines: Vec<DiffLine>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitCommit {
    pub hash: String,
    pub author: String,
    pub date: String,
    pub subject: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitHistory {
    pub is_repo: bool,
    pub branch: Option<String>,
    pub commits: Vec<GitCommit>,
    pub dirty: Vec<String>,
}

fn snapshots_dir(root: &Path) -> std::path::PathBuf {
    root.join(".open-latex").join("snapshots")
}

pub fn create_snapshot(root: &Path, rel_path: &str, reason: &str) -> Result<Option<SnapshotMeta>> {
    let full = project::resolve_safe_path(root, rel_path)?;
    if !full.is_file() {
        return Ok(None);
    }
    let content = fs::read(&full)?;
    let dir = snapshots_dir(root);
    fs::create_dir_all(&dir)?;

    let now = Utc::now();
    let ts_slug = now.format("%Y%m%d-%H%M%S-%6f").to_string();
    let safe_name = rel_path.replace(['/', '\\'], "__");
    let id = format!("{ts_slug}__{safe_name}");
    let body_path = dir.join(format!("{id}.bak"));
    let meta_path = dir.join(format!("{id}.json"));

    fs::write(&body_path, &content)?;
    let meta = SnapshotMeta {
        id: id.clone(),
        path: rel_path.to_string(),
        timestamp: now.to_rfc3339(),
        reason: reason.to_string(),
        size: content.len() as u64,
    };
    fs::write(&meta_path, serde_json::to_string_pretty(&meta)?)?;

    // Keep at most 40 snapshots so disk usage stays tiny
    prune_snapshots(&dir, 40);
    Ok(Some(meta))
}

pub fn list_snapshots(root: &Path) -> Result<Vec<SnapshotMeta>> {
    let dir = snapshots_dir(root);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("json") {
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(meta) = serde_json::from_str::<SnapshotMeta>(&raw) {
                    items.push(meta);
                }
            }
        }
    }
    items.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    Ok(items)
}

pub fn restore_snapshot(root: &Path, id: &str) -> Result<SnapshotMeta> {
    if id.contains('/') || id.contains('\\') || id.contains("..") {
        bail!("Invalid snapshot id: {id}");
    }
    let dir = snapshots_dir(root);
    let meta_path = dir.join(format!("{id}.json"));
    let body_path = dir.join(format!("{id}.bak"));
    if !meta_path.exists() || !body_path.exists() {
        bail!("Snapshot not found: {id}");
    }
    let meta: SnapshotMeta = serde_json::from_str(&fs::read_to_string(&meta_path)?)?;
    // Read snapshot content BEFORE creating the reversible "before-restore" backup
    // so rapid consecutive snapshots can never overwrite the target snapshot.
    let content = fs::read(&body_path)
        .with_context(|| format!("Failed to read snapshot body {}", body_path.display()))?;
    let _ = create_snapshot(root, &meta.path, "before-restore");
    let target = project::resolve_safe_path(root, &meta.path)?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&target, content)?;
    Ok(meta)
}

pub fn diff_snapshot(root: &Path, id: &str) -> Result<SnapshotDiff> {
    if id.contains('/') || id.contains('\\') || id.contains("..") {
        bail!("Invalid snapshot id: {id}");
    }
    let dir = snapshots_dir(root);
    let meta_path = dir.join(format!("{id}.json"));
    let body_path = dir.join(format!("{id}.bak"));
    if !meta_path.exists() || !body_path.exists() {
        bail!("Snapshot not found: {id}");
    }
    let meta: SnapshotMeta = serde_json::from_str(&fs::read_to_string(&meta_path)?)?;
    let old_text = String::from_utf8_lossy(&fs::read(&body_path)?).into_owned();
    let target = project::resolve_safe_path(root, &meta.path)?;
    let new_text = if target.exists() {
        fs::read_to_string(&target).unwrap_or_default()
    } else {
        String::new()
    };

    let (lines, added, removed, truncated) = compute_line_diff(&old_text, &new_text);
    Ok(SnapshotDiff {
        meta,
        added,
        removed,
        lines,
        truncated,
    })
}

fn compute_line_diff(old_text: &str, new_text: &str) -> (Vec<DiffLine>, usize, usize, bool) {
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();

    // Guard against O(n*m) blowup on giant files
    let max_lines = 1200;
    let truncated = old_lines.len() > max_lines || new_lines.len() > max_lines;
    let a = &old_lines[..old_lines.len().min(max_lines)];
    let b = &new_lines[..new_lines.len().min(max_lines)];
    let n = a.len();
    let m = b.len();

    // LCS DP table
    let mut dp = vec![0u32; (n + 1) * (m + 1)];
    let stride = m + 1;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i * stride + j] = if a[i] == b[j] {
                dp[(i + 1) * stride + (j + 1)] + 1
            } else {
                dp[(i + 1) * stride + j].max(dp[i * stride + (j + 1)])
            };
        }
    }

    let mut out = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    let (mut added, mut removed) = (0usize, 0usize);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push(DiffLine {
                kind: "ctx",
                old_line: Some(i + 1),
                new_line: Some(j + 1),
                text: a[i].to_string(),
            });
            i += 1;
            j += 1;
        } else if dp[(i + 1) * stride + j] >= dp[i * stride + (j + 1)] {
            out.push(DiffLine {
                kind: "del",
                old_line: Some(i + 1),
                new_line: None,
                text: a[i].to_string(),
            });
            removed += 1;
            i += 1;
        } else {
            out.push(DiffLine {
                kind: "add",
                old_line: None,
                new_line: Some(j + 1),
                text: b[j].to_string(),
            });
            added += 1;
            j += 1;
        }
    }
    while i < n {
        out.push(DiffLine {
            kind: "del",
            old_line: Some(i + 1),
            new_line: None,
            text: a[i].to_string(),
        });
        removed += 1;
        i += 1;
    }
    while j < m {
        out.push(DiffLine {
            kind: "add",
            old_line: None,
            new_line: Some(j + 1),
            text: b[j].to_string(),
        });
        added += 1;
        j += 1;
    }

    (out, added, removed, truncated)
}

/// Inspect git branch, recent commits, and dirty files for the project directory.
pub fn git_history(root: &Path) -> GitHistory {
    let branch_out = std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(root)
        .output();

    let branch = match branch_out {
        Ok(o) if o.status.success() => Some(String::from_utf8_lossy(&o.stdout).trim().to_string()),
        _ => {
            return GitHistory {
                is_repo: false,
                branch: None,
                commits: Vec::new(),
                dirty: Vec::new(),
            };
        }
    };

    let mut commits = Vec::new();
    if let Ok(out) = std::process::Command::new("git")
        .args(["log", "-n", "20", "--pretty=format:%h%x1f%an%x1f%ar%x1f%s"])
        .current_dir(root)
        .output()
    {
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let mut parts = line.split('\x1f');
                if let (Some(hash), Some(author), Some(date), Some(subject)) =
                    (parts.next(), parts.next(), parts.next(), parts.next())
                {
                    commits.push(GitCommit {
                        hash: hash.to_string(),
                        author: author.to_string(),
                        date: date.to_string(),
                        subject: subject.to_string(),
                    });
                }
            }
        }
    }

    let mut dirty = Vec::new();
    if let Ok(out) = std::process::Command::new("git")
        .args(["status", "--short"])
        .current_dir(root)
        .output()
    {
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let t = line.trim();
                if !t.is_empty() {
                    dirty.push(t.to_string());
                }
            }
        }
    }

    GitHistory {
        is_repo: true,
        branch,
        commits,
        dirty,
    }
}

fn prune_snapshots(dir: &Path, keep: usize) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut ids: Vec<String> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("json") {
                p.file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_string())
            } else {
                None
            }
        })
        .collect();
    ids.sort();
    while ids.len() > keep {
        let old = ids.remove(0);
        let _ = fs::remove_file(dir.join(format!("{old}.json")));
        let _ = fs::remove_file(dir.join(format!("{old}.bak")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_create_list_and_restore() {
        let dir = std::env::temp_dir().join("open-latex-unit-snaps");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.tex");
        fs::write(&file, "version 1").unwrap();

        let snap = create_snapshot(&dir, "main.tex", "unit-test")
            .unwrap()
            .expect("expected snapshot meta");
        fs::write(&file, "version 2").unwrap();

        let listed = list_snapshots(&dir).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, snap.id);

        let diff = diff_snapshot(&dir, &snap.id).unwrap();
        assert_eq!(diff.added, 1);
        assert_eq!(diff.removed, 1);

        restore_snapshot(&dir, &snap.id).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "version 1");
        assert!(restore_snapshot(&dir, "../evil").is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn diff_snapshot_reports_added_removed_and_unchanged_lines() {
        let dir = std::env::temp_dir().join("open-latex-unit-snap-diff");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("doc.tex");
        fs::write(&file, "line1\nold\nline3\n").unwrap();

        let snap = create_snapshot(&dir, "doc.tex", "diff-test")
            .unwrap()
            .expect("expected snapshot meta");
        fs::write(&file, "line1\nnew\nline3\nextra\n").unwrap();

        let diff = diff_snapshot(&dir, &snap.id).unwrap();
        assert_eq!(diff.added, 2);
        assert_eq!(diff.removed, 1);

        let ctx: Vec<&str> = diff
            .lines
            .iter()
            .filter(|l| l.kind == "ctx")
            .map(|l| l.text.as_str())
            .collect();
        let dels: Vec<&str> = diff
            .lines
            .iter()
            .filter(|l| l.kind == "del")
            .map(|l| l.text.as_str())
            .collect();
        let adds: Vec<&str> = diff
            .lines
            .iter()
            .filter(|l| l.kind == "add")
            .map(|l| l.text.as_str())
            .collect();

        assert_eq!(ctx, vec!["line1", "line3"]);
        assert_eq!(dels, vec!["old"]);
        assert_eq!(adds, vec!["new", "extra"]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn diff_snapshot_errors_on_missing_or_invalid_id() {
        let dir = std::env::temp_dir().join("open-latex-unit-snap-missing");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let missing = diff_snapshot(&dir, "does-not-exist");
        assert!(missing.is_err());
        assert!(missing.unwrap_err().to_string().contains("not found"));

        let invalid = diff_snapshot(&dir, "../escape");
        assert!(invalid.is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
