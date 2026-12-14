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
    let ts_slug = now.format("%Y%m%d-%H%M%S-%3f").to_string();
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
    // Backup current file before restoring so undo itself is reversible
    let _ = create_snapshot(root, &meta.path, "before-restore");
    let content = fs::read(&body_path)
        .with_context(|| format!("Failed to read snapshot body {}", body_path.display()))?;
    let target = project::resolve_safe_path(root, &meta.path)?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&target, content)?;
    Ok(meta)
}

fn prune_snapshots(dir: &Path, keep: usize) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut ids: Vec<String> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("json") {
                p.file_stem().and_then(|s| s.to_str()).map(|s| s.to_string())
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

        restore_snapshot(&dir, &snap.id).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "version 1");
        assert!(restore_snapshot(&dir, "../evil").is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
