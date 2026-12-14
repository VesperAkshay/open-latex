use anyhow::Result;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentProject {
    pub name: String,
    pub path: String,
    pub last_opened: String,
}

fn recent_file() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)?;
    Some(home.join(".open-latex").join("recent.json"))
}

pub fn load_recent() -> Vec<RecentProject> {
    let Some(path) = recent_file() else {
        return Vec::new();
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<RecentProject>>(&raw).unwrap_or_default()
}

pub fn record_recent(project_root: &Path) -> Result<()> {
    let Some(path) = recent_file() else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let canon = fs::canonicalize(project_root).unwrap_or_else(|_| project_root.to_path_buf());
    let norm = canon.to_string_lossy().to_string();
    let name = canon
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| norm.clone());

    let mut list = load_recent();
    list.retain(|item| item.path != norm);
    list.insert(
        0,
        RecentProject {
            name,
            path: norm,
            last_opened: Utc::now().to_rfc3339(),
        },
    );
    list.truncate(15);
    let _ = fs::write(path, serde_json::to_string_pretty(&list)?);
    Ok(())
}

pub fn remove_recent(target: &str) -> Result<Vec<RecentProject>> {
    let Some(path) = recent_file() else {
        return Ok(Vec::new());
    };
    let mut list = load_recent();
    list.retain(|item| item.path != target);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, serde_json::to_string_pretty(&list)?);
    Ok(list)
}
