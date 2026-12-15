use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

pub fn mcp_server_entry(project_root: &Path) -> Value {
    let exe = env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "open-latex".to_string());
    let abs_project = fs::canonicalize(project_root)
        .unwrap_or_else(|_| project_root.to_path_buf())
        .display()
        .to_string();

    json!({
        "command": exe,
        "args": ["mcp", "--project", abs_project]
    })
}

pub fn print_snippet(project_root: &Path, target: &str) -> Result<String> {
    let entry = mcp_server_entry(project_root);
    let snippet = json!({
        "mcpServers": {
            "open-latex": entry
        }
    });
    let pretty = serde_json::to_string_pretty(&snippet)?;

    let out = match target {
        "claude" => format!(
            "Claude Code MCP config (`~/.claude.json` or `.mcp.json`):\n{pretty}"
        ),
        "cursor" => format!(
            "Cursor MCP config (`.cursor/mcp.json`):\n{pretty}"
        ),
        "antigravity" => format!(
            "Antigravity MCP config (`mcp_config.json`):\n{pretty}"
        ),
        "all" => format!(
            "Add this entry to your agent's MCP config (`.mcp.json`, `.cursor/mcp.json`, or Antigravity `mcp_config.json`):\n{pretty}"
        ),
        _ => bail!("Unknown target '{target}'. Use: all, claude, cursor, antigravity"),
    };
    Ok(out)
}

pub fn install_mcp_config(project_root: &Path, target: &str) -> Result<Vec<PathBuf>> {
    let entry = mcp_server_entry(project_root);
    let mut written = Vec::new();

    let targets: Vec<&str> = match target {
        "all" => vec!["claude", "cursor", "antigravity"],
        other => vec![other],
    };

    for t in targets {
        let config_path = match t {
            "claude" => project_root.join(".mcp.json"),
            "cursor" => project_root.join(".cursor").join("mcp.json"),
            "antigravity" => {
                let home = env::var("HOME")
                    .or_else(|_| env::var("USERPROFILE"))
                    .context("Could not determine home directory")?;
                PathBuf::from(home)
                    .join(".gemini")
                    .join("antigravity")
                    .join("mcp_config.json")
            }
            _ => bail!("Unknown target '{t}'. Use: all, claude, cursor, antigravity"),
        };

        let root_obj = if config_path.exists() {
            let raw = fs::read_to_string(&config_path)?;
            serde_json::from_str::<Value>(&raw).unwrap_or_else(|_| json!({}))
        } else {
            json!({})
        };

        let root_obj = merge_mcp_config(root_obj, entry.clone())?;

        if let Some(parent) = config_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&config_path, serde_json::to_string_pretty(&root_obj)?)?;
        written.push(config_path);
    }

    Ok(written)
}

fn merge_mcp_config(mut root_obj: Value, entry: Value) -> Result<Value> {
    if !root_obj.is_object() {
        root_obj = json!({});
    }
    let map = root_obj
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("MCP config root is not a JSON object"))?;
    let servers = map
        .entry("mcpServers".to_string())
        .or_insert_with(|| json!({}));
    if !servers.is_object() {
        *servers = json!({});
    }
    servers
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("mcpServers is not a JSON object"))?
        .insert("open-latex".to_string(), entry);
    Ok(root_obj)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AgentInfo {
    pub id: String,
    pub name: String,
    pub binary: String,
    pub path: String,
    pub kind: String, // "cli" | "gui"
}

const KNOWN_AGENTS: &[(&str, &str, &str, &str)] = &[
    ("agy", "Antigravity CLI", "agy", "cli"),
    ("antigravity", "Antigravity", "antigravity", "gui"),
    ("claude", "Claude Code", "claude", "cli"),
    ("codex", "OpenAI Codex CLI", "codex", "cli"),
    ("gemini", "Gemini CLI", "gemini", "cli"),
    ("opencode", "OpenCode", "opencode", "cli"),
    ("aider", "Aider", "aider", "cli"),
    ("cursor", "Cursor", "cursor", "gui"),
    ("code", "VS Code", "code", "gui"),
];

pub fn detect_installed_agents() -> Vec<AgentInfo> {
    let mut found = Vec::new();
    for &(id, name, bin, kind) in KNOWN_AGENTS {
        if let Some(path) = crate::compiler::find_binary(bin) {
            found.push(AgentInfo {
                id: id.to_string(),
                name: name.to_string(),
                binary: bin.to_string(),
                path: path.display().to_string(),
                kind: kind.to_string(),
            });
        }
    }
    found
}

pub fn launch_agent(agent_id: &str, project_root: &Path) -> Result<String> {
    let &(_id, name, bin, kind) = KNOWN_AGENTS
        .iter()
        .find(|&&(id, _, _, _)| id == agent_id)
        .with_context(|| format!("Unknown agent id: {agent_id}"))?;

    let bin_path = crate::compiler::find_binary(bin)
        .with_context(|| format!("{name} ({bin}) is not installed or not on PATH."))?;

    let abs_project = fs::canonicalize(project_root).unwrap_or_else(|_| project_root.to_path_buf());

    if kind == "gui" {
        std::process::Command::new(&bin_path)
            .arg(&abs_project)
            .current_dir(&abs_project)
            .spawn()
            .with_context(|| format!("Failed to launch {name}"))?;
        return Ok(format!("Launched {name} in {}", abs_project.display()));
    }

    // CLI agent: open in a new terminal window inside the project directory
    #[cfg(target_os = "windows")]
    {
        let script = format!(
            "Set-Location '{}'; & '{}'",
            abs_project.display().to_string().replace('\'', "''"),
            bin_path.display().to_string().replace('\'', "''")
        );
        std::process::Command::new("cmd")
            .args([
                "/C",
                "start",
                name,
                "powershell",
                "-NoExit",
                "-Command",
                &script,
            ])
            .spawn()
            .with_context(|| format!("Failed to open PowerShell for {name}"))?;
    }

    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "tell application \"Terminal\" to do script \"cd '{}' && '{}'\"",
            abs_project.display(),
            bin_path.display()
        );
        std::process::Command::new("osascript")
            .args(["-e", &script])
            .spawn()
            .with_context(|| format!("Failed to open Terminal for {name}"))?;
    }

    #[cfg(target_os = "linux")]
    {
        let cmd_str = format!(
            "cd '{}' && '{}'; exec bash",
            abs_project.display(),
            bin_path.display()
        );
        let terminals: &[(&str, &[&str])] = &[
            ("x-terminal-emulator", &["-e", "bash", "-lc", &cmd_str]),
            ("gnome-terminal", &["--", "bash", "-lc", &cmd_str]),
            ("konsole", &["-e", "bash", "-lc", &cmd_str]),
            ("xfce4-terminal", &["-e", &cmd_str]),
            ("alacritty", &["-e", "bash", "-lc", &cmd_str]),
            ("kitty", &["bash", "-lc", &cmd_str]),
            ("xterm", &["-e", "bash", "-lc", &cmd_str]),
        ];
        let mut launched = false;
        for (term, args) in terminals {
            if crate::compiler::find_binary(term).is_some()
                && std::process::Command::new(term).args(*args).spawn().is_ok()
            {
                launched = true;
                break;
            }
        }
        if !launched {
            bail!(
                "Could not find a GUI terminal emulator to open {name}. Run `{bin}` inside `{}`.",
                abs_project.display()
            );
        }
    }

    Ok(format!("Launched {name} in {}", abs_project.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_mcp_config_preserves_existing_and_writes_open_latex() {
        let existing = json!({
            "theme": "dark",
            "mcpServers": {
                "other-server": {
                    "command": "other",
                    "args": ["--stdio"]
                }
            }
        });
        let entry = json!({
            "command": "open-latex",
            "args": ["mcp", "--project", "/tmp/proj"]
        });

        let merged = merge_mcp_config(existing, entry.clone()).expect("merge failed");
        assert_eq!(merged["theme"], "dark");
        assert_eq!(merged["mcpServers"]["other-server"]["command"], "other");
        assert_eq!(merged["mcpServers"]["open-latex"], entry);

        // Updating open-latex preserves other servers
        let updated_entry = json!({
            "command": "open-latex",
            "args": ["mcp", "--project", "/tmp/proj2"]
        });
        let updated = merge_mcp_config(merged, updated_entry.clone()).expect("update failed");
        assert_eq!(updated["mcpServers"]["other-server"]["command"], "other");
        assert_eq!(updated["mcpServers"]["open-latex"], updated_entry);
    }

    #[test]
    fn merge_mcp_config_recovers_from_non_object_values() {
        let entry = json!({ "command": "open-latex", "args": ["mcp"] });

        let from_array = merge_mcp_config(json!(["bad"]), entry.clone()).expect("merge array");
        assert_eq!(from_array["mcpServers"]["open-latex"], entry);

        let from_bad_servers = merge_mcp_config(json!({ "mcpServers": "bad" }), entry.clone())
            .expect("merge bad mcpServers");
        assert_eq!(from_bad_servers["mcpServers"]["open-latex"], entry);
    }
}
