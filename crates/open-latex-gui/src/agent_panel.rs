use std::fs;
use std::sync::atomic::Ordering;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::{
    div, px, rgb, ClipboardItem, Context, FontWeight, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, ScrollDelta, ScrollEvent, StatefulInteractiveElement as _,
    Styled as _, Window,
};

use open_latex::mcp_install;

use super::terminal_view::{self, AlacrittySession};
use super::theme::{
    ACCENT, ACCENT_SOFT, BG_CANVAS, BG_CHROME, BG_SURFACE, BORDER, ERR_RED, OK_GREEN, TEXT_DIM,
    TEXT_MUTED, TEXT_PRIMARY,
};
use super::{BottomTab, OpenLatexDesktop};

impl OpenLatexDesktop {
    pub(super) fn install_mcp_all(&mut self) {
        match mcp_install::install_mcp_config(&self.root, "all") {
            Ok(paths) => {
                self.agent_status = format!("MCP installed ({} config files updated)", paths.len());
            }
            Err(e) => {
                self.agent_status = format!("MCP install error: {e}");
            }
        }
    }

    pub(super) fn open_real_terminal(&mut self) {
        if self.selected_agent == "shell" {
            let abs = fs::canonicalize(&self.root).unwrap_or_else(|_| self.root.clone());
            #[cfg(target_os = "windows")]
            {
                let script = format!(
                    "Set-Location '{}'",
                    abs.display().to_string().replace('\'', "''")
                );
                let _ = std::process::Command::new("cmd")
                    .args([
                        "/C",
                        "start",
                        "Open-LaTeX Shell",
                        "powershell",
                        "-NoExit",
                        "-Command",
                        &script,
                    ])
                    .spawn();
            }
            #[cfg(target_os = "macos")]
            {
                let script = format!(
                    "tell application \"Terminal\" to do script \"cd '{}'\"",
                    abs.display()
                );
                let _ = std::process::Command::new("osascript")
                    .args(["-e", &script])
                    .spawn();
            }
            #[cfg(target_os = "linux")]
            {
                let _ = std::process::Command::new("x-terminal-emulator")
                    .current_dir(&abs)
                    .spawn();
            }
            self.agent_status = format!("Opened real terminal in {}", abs.display());
            return;
        }
        match mcp_install::launch_agent(&self.selected_agent, &self.root) {
            Ok(msg) => self.agent_status = msg,
            Err(e) => self.agent_status = format!("Launch error: {e}"),
        }
    }

    pub(super) fn estimate_terminal_dims(&self) -> (u16, u16) {
        let est_bottom_h = (self.viewport_h * 0.35).clamp(96.0, 680.0);
        let term_w = (self.viewport_w - 56.0).max(0.0);
        let term_h = (est_bottom_h - 92.0).max(0.0);
        let cols = (term_w / 8.0).floor().max(40.0) as u16;
        let rows = (term_h / 16.0).floor().max(6.0) as u16;
        (cols, rows)
    }

    pub(super) fn sync_terminal_size(&mut self, window: &Window) {
        let vp = window.viewport_size();
        self.viewport_w = (vp.width / px(1.0)).max(0.0);
        self.viewport_h = (vp.height / px(1.0)).max(0.0);
        let (cols, rows) = self.estimate_terminal_dims();
        if let Some(term) = &mut self.terminal {
            term.resize(cols, rows);
        }
    }

    pub(super) fn start_agent(&mut self) {
        self.stop_agent();
        let program = if self.selected_agent == "shell" {
            None
        } else {
            Some(
                self.agents
                    .iter()
                    .find(|a| a.id == self.selected_agent)
                    .map(|a| a.path.clone())
                    .unwrap_or_else(|| self.selected_agent.clone()),
            )
        };
        let (cols, rows) = self.estimate_terminal_dims();
        match AlacrittySession::spawn(program, &self.root, cols, rows, self.agent_dirty.clone()) {
            Ok(session) => {
                self.terminal = Some(session);
                self.agent_status = format!(
                    "Running: {} (Alacritty ConPTY · click & type directly)",
                    self.selected_agent
                );
            }
            Err(e) => {
                self.agent_status = format!("Failed to start '{}': {e}", self.selected_agent);
            }
        }
    }

    pub(super) fn write_pty_bytes(&self, bytes: &[u8]) {
        if let Some(session) = &self.terminal {
            session.write_bytes(bytes.to_vec());
        }
    }

    pub(super) fn handle_terminal_key(&mut self, event: &KeyDownEvent) {
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        if keystroke.modifiers.control && key.len() == 1 {
            let ch = key.as_bytes()[0].to_ascii_lowercase();
            if ch.is_ascii_lowercase() {
                let ctrl = [ch - b'a' + 1];
                self.write_pty_bytes(&ctrl);
                return;
            }
        }
        let bytes: Option<&[u8]> = match key {
            "enter" => Some(b"\r"),
            "backspace" => Some(b"\x7f"),
            "tab" => Some(b"\t"),
            "escape" => Some(b"\x1b"),
            "up" => Some(b"\x1b[A"),
            "down" => Some(b"\x1b[B"),
            "right" => Some(b"\x1b[C"),
            "left" => Some(b"\x1b[D"),
            "home" => Some(b"\x1b[H"),
            "end" => Some(b"\x1b[F"),
            "delete" => Some(b"\x1b[3~"),
            "pageup" => Some(b"\x1b[5~"),
            "pagedown" => Some(b"\x1b[6~"),
            "space" => Some(b" "),
            _ => None,
        };
        if let Some(b) = bytes {
            self.write_pty_bytes(b);
        } else if let Some(ch) = &keystroke.key_char {
            self.write_pty_bytes(ch.as_bytes());
        } else if key.len() == 1 {
            self.write_pty_bytes(key.as_bytes());
        }
    }

    pub(super) fn stop_agent(&mut self) {
        if let Some(session) = self.terminal.take() {
            session.shutdown();
        }
        self.agent_status = "Stopped".to_string();
    }

    pub(super) fn render_bottom_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let diag_count = self
            .last_compile
            .as_ref()
            .map(|c| c.diagnostics.len())
            .unwrap_or(0);

        let body_text = match self.bottom_tab {
            BottomTab::Diagnostics => {
                if let Some(c) = &self.last_compile {
                    if c.diagnostics.is_empty() {
                        format!("Typeset cleanly in {} ms ({}).", c.duration_ms, c.engine)
                    } else {
                        c.diagnostics
                            .iter()
                            .take(4)
                            .map(|d| format!("[{}] {}", d.severity, d.message))
                            .collect::<Vec<_>>()
                            .join("  |  ")
                    }
                } else {
                    self.status_text.clone()
                }
            }
            BottomTab::Snapshots => {
                if self.snapshots.is_empty() {
                    "No snapshots yet.".to_string()
                } else {
                    self.snapshots
                        .iter()
                        .take(4)
                        .map(|s| format!("{} ({})", s.path, s.reason))
                        .collect::<Vec<_>>()
                        .join("  ·  ")
                }
            }
            BottomTab::Git => {
                if !self.git_history.is_repo {
                    "Not a git repository.".to_string()
                } else {
                    let branch = self
                        .git_history
                        .branch
                        .clone()
                        .unwrap_or_else(|| "HEAD".to_string());
                    let latest = self
                        .git_history
                        .commits
                        .first()
                        .map(|c| format!("{} {}", c.hash, c.subject))
                        .unwrap_or_else(|| "no commits".to_string());
                    format!("branch {branch} · {latest}")
                }
            }
            BottomTab::Agent => String::new(),
        };

        let term_running = self
            .terminal
            .as_ref()
            .map(|t| !t.exited.load(Ordering::SeqCst))
            .unwrap_or(false);

        let tabs = [
            (BottomTab::Diagnostics, format!("Problems ({diag_count})")),
            (
                BottomTab::Snapshots,
                format!("Snapshots ({})", self.snapshots.len()),
            ),
            (BottomTab::Git, "Git".to_string()),
            (
                BottomTab::Agent,
                if term_running {
                    "Terminal ●".to_string()
                } else {
                    "Terminal".to_string()
                },
            ),
        ];

        let panel_body = if self.bottom_tab == BottomTab::Agent {
            let mut choices: Vec<(String, String)> = self
                .agents
                .iter()
                .map(|a| (a.id.clone(), a.id.clone()))
                .collect();
            choices.push(("shell".to_string(), "Shell".to_string()));
            let styled_rows = self
                .terminal
                .as_ref()
                .map(|t| t.snapshot_rows(term_running))
                .unwrap_or_default();
            let term_focus = self.terminal_focus.clone();
            let status_fallback = self.agent_status.clone();
            let has_content = !styled_rows.is_empty() && styled_rows.iter().any(|r| !r.is_empty());

            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap_2()
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(div().flex().items_center().gap_1p5().children(
                            choices.into_iter().enumerate().map(|(idx, (id, label))| {
                                let is_sel = self.selected_agent == id;
                                div()
                                    .id(("agent-choice", idx))
                                    .cursor_pointer()
                                    .px_2p5()
                                    .py_0p5()
                                    .rounded_md()
                                    .bg(rgb(if is_sel { ACCENT_SOFT } else { BG_SURFACE }))
                                    .border_1()
                                    .border_color(rgb(if is_sel { ACCENT } else { BORDER }))
                                    .text_xs()
                                    .text_color(rgb(if is_sel { TEXT_PRIMARY } else { TEXT_MUTED }))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.selected_agent = id.clone();
                                        cx.notify();
                                    }))
                                    .child(label)
                            }),
                        ))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(Button::new("agent-mcp-btn").label("Install MCP").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.install_mcp_all();
                                        cx.notify();
                                    }),
                                ))
                                .child(
                                    Button::new("agent-start-btn")
                                        .primary()
                                        .label(if term_running {
                                            "Restart"
                                        } else {
                                            "Start Terminal"
                                        })
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.editor_focused = false;
                                            this.start_agent();
                                            this.terminal_focus.focus(window, cx);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("agent-real-term-btn")
                                        .label("Pop Out")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.open_real_terminal();
                                            cx.notify();
                                        })),
                                )
                                .child(Button::new("agent-stop-btn").label("Stop").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.stop_agent();
                                        cx.notify();
                                    }),
                                )),
                        ),
                )
                .child(
                    div()
                        .id("agent-terminal-surface")
                        .track_focus(&term_focus)
                        .flex_1()
                        .flex()
                        .flex_col()
                        .p_3()
                        .rounded_md()
                        .bg(rgb(terminal_view::TERM_BG))
                        .border_1()
                        .border_color(rgb(if term_running { ACCENT } else { BORDER }))
                        .overflow_hidden()
                        .cursor_text()
                        .font_family("Consolas")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.editor_focused = false;
                            this.terminal_focus.focus(window, cx);
                            cx.notify();
                        }))
                        .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                            if let Some(t) = &this.terminal {
                                let lines = match ev.delta {
                                    ScrollDelta::Lines(p) => p.y.round() as i32,
                                    ScrollDelta::Pixels(p) => (p.y / px(16.0)).round() as i32,
                                };
                                if lines != 0 {
                                    t.scroll(lines);
                                    cx.notify();
                                }
                            }
                        }))
                        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                            if this.terminal.is_some() {
                                this.handle_terminal_key(ev);
                                cx.notify();
                            }
                        }))
                        .child(if !has_content {
                            div()
                                .text_xs()
                                .text_color(rgb(TEXT_MUTED))
                                .child(status_fallback)
                                .into_any_element()
                        } else {
                            let (_, term_rows) = self.estimate_terminal_dims();
                            let max_rows = term_rows as usize;
                            let start = styled_rows.len().saturating_sub(max_rows);
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .justify_end()
                                .children(styled_rows[start..].iter().map(|runs| {
                                    if runs.is_empty() {
                                        div().h(px(16.0)).text_xs().child(" ").into_any_element()
                                    } else {
                                        div()
                                            .flex()
                                            .h(px(16.0))
                                            .items_center()
                                            .whitespace_nowrap()
                                            .children(runs.iter().map(|run| {
                                                let mut el = div()
                                                    .text_xs()
                                                    .text_color(rgb(run.fg))
                                                    .whitespace_nowrap();
                                                if run.bg != terminal_view::TERM_BG {
                                                    el = el.bg(rgb(run.bg));
                                                }
                                                if run.bold {
                                                    el = el.font_weight(FontWeight::BOLD);
                                                }
                                                el.child(run.text.clone())
                                            }))
                                            .into_any_element()
                                    }
                                }))
                                .into_any_element()
                        }),
                )
                .into_any_element()
        } else if self.bottom_tab == BottomTab::Diagnostics {
            if let Some(c) = &self.last_compile {
                if c.diagnostics.is_empty() {
                    div()
                        .text_xs()
                        .text_color(rgb(OK_GREEN))
                        .child(format!(
                            "Typeset cleanly in {} ms ({}).",
                            c.duration_ms, c.engine
                        ))
                        .into_any_element()
                } else {
                    let all_text = c
                        .diagnostics
                        .iter()
                        .map(|d| match (&d.file, d.line) {
                            (Some(f), Some(l)) => {
                                format!("[{}] {f}:{l}: {}", d.severity, d.message)
                            }
                            (Some(f), None) => format!("[{}] {f}: {}", d.severity, d.message),
                            _ => format!("[{}] {}", d.severity, d.message),
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    let log_tail = c.log_tail.clone();
                    let diag_count_copy = c.diagnostics.len();
                    let fmt_diag =
                        |sev: &str, file: &Option<String>, line: Option<u32>, msg: &str| match (
                            file, line,
                        ) {
                            (Some(f), Some(l)) => format!("[{sev}] {f}:{l}: {msg}"),
                            (Some(f), None) => format!("[{sev}] {f}: {msg}"),
                            _ => format!("[{sev}] {msg}"),
                        };
                    let latest_diag = c
                        .diagnostics
                        .iter()
                        .find(|d| d.severity.eq_ignore_ascii_case("error"))
                        .or_else(|| c.diagnostics.first());
                    let latest_fix = latest_diag.map(|d| {
                        (
                            fmt_diag(&d.severity, &d.file, d.line, &d.message),
                            d.file.clone(),
                            d.line,
                        )
                    });
                    let rows: Vec<(String, String, Option<String>, Option<u32>, String)> = c
                        .diagnostics
                        .iter()
                        .map(|d| {
                            let formatted = fmt_diag(&d.severity, &d.file, d.line, &d.message);
                            (
                                d.severity.clone(),
                                d.message.clone(),
                                d.file.clone(),
                                d.line,
                                formatted,
                            )
                        })
                        .collect();

                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .overflow_hidden()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(TEXT_DIM))
                                        .child(format!(
                                            "{diag_count_copy} problem(s) — click location to jump, or copy"
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(if let Some((fmt, file_opt, line_opt)) = latest_fix {
                                            Button::new("diag-fix-latest-btn")
                                                .primary()
                                                .label("Fix Latest")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.send_error_to_agent(
                                                        fmt.clone(),
                                                        file_opt.clone(),
                                                        line_opt,
                                                        cx,
                                                    );
                                                    cx.notify();
                                                }))
                                                .into_any_element()
                                        } else {
                                            div().into_any_element()
                                        })
                                        .child(
                                            Button::new("diag-copy-all-btn")
                                                .label("Copy All")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.write_to_clipboard(
                                                        ClipboardItem::new_string(all_text.clone()),
                                                    );
                                                    this.status_text = format!(
                                                        "Copied {diag_count_copy} diagnostic(s)"
                                                    );
                                                    cx.notify();
                                                })),
                                        )
                                        .child(if !log_tail.trim().is_empty() {
                                            Button::new("diag-copy-log-btn")
                                                .label("Copy Log")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.write_to_clipboard(
                                                        ClipboardItem::new_string(log_tail.clone()),
                                                    );
                                                    this.status_text =
                                                        "Copied compile log".to_string();
                                                    cx.notify();
                                                }))
                                                .into_any_element()
                                        } else {
                                            div().into_any_element()
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .id("diagnostics-list")
                                .flex_1()
                                .overflow_scroll()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .children(rows.into_iter().enumerate().map(
                                    |(idx, (sev, msg, file_opt, line_opt, formatted))| {
                                        let is_err = sev.eq_ignore_ascii_case("error");
                                        let sev_color = if is_err { ERR_RED } else { ACCENT };
                                        let file_opt_fix = file_opt.clone();
                                        let formatted_copy = formatted.clone();
                                        let loc_el = if let (Some(file), Some(line)) =
                                            (file_opt, line_opt)
                                        {
                                            let label = format!("{file}:{line}");
                                            div()
                                                .id(("diag-loc", idx))
                                                .cursor_pointer()
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded_sm()
                                                .bg(rgb(ACCENT_SOFT))
                                                .text_xs()
                                                .text_color(rgb(ACCENT))
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.jump_to_location(&file, line);
                                                        this.editor_focus.focus(window, cx);
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(label)
                                                .into_any_element()
                                        } else {
                                            div().into_any_element()
                                        };
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .px_2p5()
                                            .py_1p5()
                                            .rounded_md()
                                            .bg(rgb(BG_CANVAS))
                                            .border_1()
                                            .border_color(rgb(BORDER))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .overflow_hidden()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(rgb(sev_color))
                                                            .child(if is_err {
                                                                "ERR"
                                                            } else {
                                                                "WARN"
                                                            }),
                                                    )
                                                    .child(loc_el)
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .text_xs()
                                                            .text_color(rgb(TEXT_PRIMARY))
                                                            .child(msg),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .child(
                                                        Button::new(("diag-fix-row", idx))
                                                            .primary()
                                                            .label("Fix")
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.send_error_to_agent(
                                                                        formatted.clone(),
                                                                        file_opt_fix.clone(),
                                                                        line_opt,
                                                                        cx,
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        Button::new(("diag-copy-row", idx))
                                                            .label("Copy")
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    cx.write_to_clipboard(
                                                                        ClipboardItem::new_string(
                                                                            formatted_copy.clone(),
                                                                        ),
                                                                    );
                                                                    this.status_text =
                                                                        "Copied error to clipboard"
                                                                            .to_string();
                                                                    cx.notify();
                                                                },
                                                            )),
                                                    ),
                                            )
                                    },
                                )),
                        )
                        .into_any_element()
                }
            } else {
                div()
                    .text_xs()
                    .text_color(rgb(TEXT_MUTED))
                    .child(self.status_text.clone())
                    .into_any_element()
            }
        } else if self.bottom_tab == BottomTab::Snapshots {
            let snap_count = self.snapshots.len();
            let latest_summary = self
                .snapshots
                .first()
                .map(|s| format!("latest: {} ({}) · {}", s.path, s.reason, s.timestamp))
                .unwrap_or_else(|| "no snapshots yet".to_string());
            let snap_rows: Vec<(String, String, String, u64)> = self
                .snapshots
                .iter()
                .take(20)
                .map(|s| {
                    (
                        s.path.clone(),
                        s.reason.clone(),
                        s.timestamp.clone(),
                        s.size,
                    )
                })
                .collect();

            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap_1p5()
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(TEXT_DIM))
                                .child(format!("{snap_count} snapshot(s) — {latest_summary}")),
                        )
                        .child(if snap_count > 0 {
                            Button::new("snap-revert-latest-btn")
                                .label("Revert Latest")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.revert_latest_snapshot();
                                    cx.notify();
                                }))
                                .into_any_element()
                        } else {
                            div().into_any_element()
                        }),
                )
                .child(if snap_rows.is_empty() {
                    div()
                        .text_xs()
                        .text_color(rgb(TEXT_MUTED))
                        .child("No snapshots yet.")
                        .into_any_element()
                } else {
                    div()
                        .id("snapshots-list")
                        .flex_1()
                        .overflow_scroll()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(snap_rows.into_iter().map(|(path, reason, ts, size)| {
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .px_2p5()
                                .py_1p5()
                                .rounded_md()
                                .bg(rgb(BG_CANVAS))
                                .border_1()
                                .border_color(rgb(BORDER))
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(TEXT_PRIMARY))
                                                .child(path),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(TEXT_MUTED))
                                                .child(reason),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(TEXT_DIM))
                                        .child(format!("{ts} · {size} B")),
                                )
                        }))
                        .into_any_element()
                })
                .into_any_element()
        } else {
            div()
                .text_xs()
                .text_color(rgb(TEXT_MUTED))
                .child(body_text)
                .into_any_element()
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .px_4()
            .py_2()
            .bg(rgb(BG_CHROME))
            .border_t_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().flex().items_center().gap_2().children(
                        tabs.into_iter().enumerate().map(|(idx, (tab, label))| {
                            let active = self.bottom_tab == tab;
                            div()
                                .id(("bottom-tab", idx))
                                .cursor_pointer()
                                .px_2p5()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(if active { ACCENT_SOFT } else { BG_CHROME }))
                                .border_1()
                                .border_color(rgb(if active { ACCENT } else { BG_CHROME }))
                                .text_xs()
                                .font_weight(if active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(rgb(if active { TEXT_PRIMARY } else { TEXT_MUTED }))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.bottom_tab = tab;
                                    cx.notify();
                                }))
                                .child(label)
                        }),
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(TEXT_DIM))
                            .child(self.agent_status.clone()),
                    ),
            )
            .child(panel_body)
    }
}
