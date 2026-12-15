use axum::extract::ws::{Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use serde::Deserialize;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tokio::sync::mpsc;

#[derive(Debug, Deserialize)]
struct ResizeMsg {
    #[serde(rename = "type")]
    kind: String,
    cols: u16,
    rows: u16,
}

/// Bridge an Axum WebSocket directly to a native PTY (ConPTY on Windows, forkpty on Unix)
/// running either a requested CLI coding agent or the default shell in `project_root`.
pub async fn handle_terminal_ws(
    socket: WebSocket,
    project_root: PathBuf,
    agent_id: Option<String>,
    initial_prompt: Option<String>,
    initial_cols: u16,
    initial_rows: u16,
) {
    let pty_system = native_pty_system();
    let cols = initial_cols.max(20);
    let rows = initial_rows.max(5);

    let pair = match pty_system.openpty(PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }) {
        Ok(p) => p,
        Err(e) => {
            let (mut tx, _) = socket.split();
            let _ = tx
                .send(Message::Text(
                    format!("\r\n[open-latex] Failed to open PTY: {e}\r\n").into(),
                ))
                .await;
            return;
        }
    };

    let cmd = build_command(&project_root, agent_id.as_deref());
    let mut child = match pair.slave.spawn_command(cmd) {
        Ok(c) => c,
        Err(e) => {
            let (mut tx, _) = socket.split();
            let _ = tx
                .send(Message::Text(
                    format!("\r\n[open-latex] Failed to spawn terminal: {e}\r\n").into(),
                ))
                .await;
            return;
        }
    };

    // Drop slave handle in parent so EOF propagates cleanly when child exits
    drop(pair.slave);

    let reader = match pair.master.try_clone_reader() {
        Ok(r) => r,
        Err(_) => return,
    };
    let writer = match pair.master.take_writer() {
        Ok(w) => w,
        Err(_) => return,
    };
    let master = pair.master;

    let (mut ws_sender, mut ws_receiver) = socket.split();
    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(128);

    // Blocking PTY reader thread -> Tokio mpsc channel
    std::thread::spawn(move || {
        let mut reader = reader;
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.blocking_send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    // Forward PTY bytes -> WebSocket binary frames
    let send_task = tokio::spawn(async move {
        while let Some(data) = rx.recv().await {
            if ws_sender.send(Message::Binary(data.into())).await.is_err() {
                break;
            }
        }
        let _ = ws_sender.close().await;
    });

    // If an initial prompt was requested (e.g. "Clone with Local Agent"), send it once
    // the PTY shell/agent has had a brief moment to initialize.
    let writer = std::sync::Arc::new(std::sync::Mutex::new(writer));
    if let Some(prompt) = initial_prompt.filter(|p| !p.trim().is_empty()) {
        let w = writer.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
            if let Ok(mut guard) = w.lock() {
                let _ = guard.write_all(prompt.as_bytes());
                let _ = guard.write_all(b"\r");
                let _ = guard.flush();
            }
        });
    }

    // Forward WebSocket input / resize JSON -> PTY writer / resize
    while let Some(Ok(msg)) = ws_receiver.next().await {
        match msg {
            Message::Binary(bytes) => {
                if let Ok(mut guard) = writer.lock() {
                    if guard.write_all(&bytes).is_err() {
                        break;
                    }
                    let _ = guard.flush();
                }
            }
            Message::Text(text) => {
                let s = text.as_str();
                if s.starts_with('{') {
                    if let Ok(r) = serde_json::from_str::<ResizeMsg>(s) {
                        if r.kind == "resize" && r.cols > 0 && r.rows > 0 {
                            let _ = master.resize(PtySize {
                                rows: r.rows,
                                cols: r.cols,
                                pixel_width: 0,
                                pixel_height: 0,
                            });
                            continue;
                        }
                    }
                }
                if let Ok(mut guard) = writer.lock() {
                    if guard.write_all(s.as_bytes()).is_err() {
                        break;
                    }
                    let _ = guard.flush();
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    // Clean up child process when WebSocket closes
    let _ = child.kill();
    send_task.abort();
}

fn build_command(project_root: &Path, agent_id: Option<&str>) -> CommandBuilder {
    let agent_bin = match agent_id {
        Some("agy") => Some("agy"),
        Some("claude") => Some("claude"),
        Some("codex") => Some("codex"),
        Some("gemini") => Some("gemini"),
        Some("opencode") => Some("opencode"),
        Some("aider") => Some("aider"),
        _ => None,
    };

    #[cfg(target_os = "windows")]
    {
        let mut cmd = CommandBuilder::new("powershell.exe");
        cmd.cwd(project_root);
        // Ensure UTF-8 output so box-drawing chars and spinners render cleanly in xterm.js
        let startup = if let Some(bin) = agent_bin {
            format!(
                "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; chcp 65001 >$null; {}",
                bin
            )
        } else {
            "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; chcp 65001 >$null"
                .to_string()
        };
        cmd.args(["-NoLogo", "-NoExit", "-Command", &startup]);
        cmd.env("TERM", "xterm-256color");
        cmd
    }

    #[cfg(not(target_os = "windows"))]
    {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string());
        let mut cmd = CommandBuilder::new(shell);
        cmd.cwd(project_root);
        if let Some(bin) = agent_bin {
            cmd.args(["-ic", &format!("{bin}; exec \"${{SHELL:-/bin/bash}}\"")]);
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd
    }
}
