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

const MAX_RECENT: usize = 15;

fn upsert_recent(
    mut list: Vec<RecentProject>,
    name: String,
    path: String,
    last_opened: String,
) -> Vec<RecentProject> {
    list.retain(|item| item.path != path);
    list.insert(
        0,
        RecentProject {
            name,
            path,
            last_opened,
        },
    );
    list.truncate(MAX_RECENT);
    list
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

    let list = upsert_recent(load_recent(), name, norm, Utc::now().to_rfc3339());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_recent_dedupes_reorders_and_caps() {
        let mut list = Vec::new();
        for i in 0..18 {
            list = upsert_recent(
                list,
                format!("proj-{i}"),
                format!("/tmp/proj-{i}"),
                format!("t-{i}"),
            );
        }
        assert_eq!(list.len(), MAX_RECENT);
        assert_eq!(list[0].path, "/tmp/proj-17");
        assert_eq!(list[list.len() - 1].path, "/tmp/proj-3");

        // Re-opening an existing entry moves it to front without duplicating
        list = upsert_recent(
            list,
            "proj-5-renamed".to_string(),
            "/tmp/proj-5".to_string(),
            "t-new".to_string(),
        );
        assert_eq!(list.len(), MAX_RECENT);
        assert_eq!(list[0].path, "/tmp/proj-5");
        assert_eq!(list[0].name, "proj-5-renamed");
        assert_eq!(list[0].last_opened, "t-new");
        assert_eq!(list.iter().filter(|p| p.path == "/tmp/proj-5").count(), 1);
    }
}
