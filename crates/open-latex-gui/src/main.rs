mod agent_panel;
mod editor;
mod pdf_pane;
mod syntax;
mod terminal_view;
mod theme;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::TaskExt as _;
use gpui_kit::{
    div, img, px, rgb, size, AppContext as _, ClipboardItem, Context, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, WindowBounds, WindowOptions,
};

use open_latex::compiler::{self, CompileResult};
use open_latex::mcp_install::{self, AgentInfo};
use open_latex::project::{self, FileEntry};
use open_latex::recent;
use open_latex::snapshots::{self, GitHistory, SnapshotMeta};
use terminal_view::AlacrittySession;
use theme::{
    ACCENT, ACCENT_SOFT, BG_ACTIVE, BG_CANVAS, BG_CHROME, BG_SURFACE, BORDER, OK_GREEN, TEXT_DIM,
    TEXT_MUTED, TEXT_PRIMARY,
};

const APP_ICON_BYTES: &[u8] = include_bytes!("../assets/app-icon.jpg");

#[derive(Clone, Copy, PartialEq, Eq)]
enum BottomTab {
    Diagnostics,
    Snapshots,
    Git,
    Agent,
}

struct OpenLatexDesktop {
    root: PathBuf,
    project_name: String,
    main_tex: String,
    engine: String,
    files: Vec<FileEntry>,
    active_file: Option<String>,
    source_text: String,
    dirty: bool,
    auto_compile_due: Option<Instant>,
    cursor_pos: usize,
    sel_anchor: Option<usize>,
    undo_stack: Vec<(String, usize)>,
    redo_stack: Vec<(String, usize)>,
    find_open: bool,
    find_query: String,
    find_match_idx: usize,
    palette_open: bool,
    auto_compile: bool,
    editor_scroll_line: usize,
    editor_focus: FocusHandle,
    editor_focused: bool,
    viewport_w: f32,
    viewport_h: f32,
    status_text: String,
    compiling: bool,
    last_compile: Option<CompileResult>,
    snapshots: Vec<SnapshotMeta>,
    git_history: GitHistory,
    bottom_tab: BottomTab,
    compile_rx: Option<mpsc::Receiver<CompileResult>>,
    // Pure-Rust embedded PDF preview (hayro)
    pdf_page: usize,
    pdf_total_pages: usize,
    pdf_scale: f32,
    pdf_page_pt_w: f64,
    pdf_page_pt_h: f64,
    pdf_preview_png: Option<PathBuf>,
    pdf_render_gen: u64,
    pdf_error: Option<String>,
    // Embedded Alacritty terminal (same engine as Zed & Alacritty)
    agents: Vec<AgentInfo>,
    selected_agent: String,
    agent_status: String,
    terminal: Option<AlacrittySession>,
    agent_dirty: Arc<AtomicBool>,
    terminal_focus: FocusHandle,
}

impl OpenLatexDesktop {
    fn new(root: PathBuf, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let root = fs::canonicalize(&root).unwrap_or(root);
        let _ = recent::record_recent(&root);
        let project_name = root
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| root.display().to_string());
        let main_tex = project::find_main_tex(&root);
        let files = project::list_files(&root).unwrap_or_default();
        let active_file = files
            .iter()
            .find(|f| f.path == main_tex)
            .or_else(|| files.first())
            .map(|f| f.path.clone());
        let source_text = active_file
            .as_deref()
            .and_then(|p| project::read_text_file(&root, p).ok())
            .unwrap_or_default();
        let snaps = snapshots::list_snapshots(&root).unwrap_or_default();
        let git_history = snapshots::git_history(&root);
        let doctor = compiler::doctor();
        let engine_label = if doctor.tectonic_path.is_some() {
            "tectonic".to_string()
        } else if doctor.pdflatex_path.is_some() {
            "pdflatex".to_string()
        } else if doctor.xelatex_path.is_some() {
            "xelatex".to_string()
        } else if doctor.lualatex_path.is_some() {
            "lualatex".to_string()
        } else {
            "no engine".to_string()
        };

        let agents: Vec<AgentInfo> = mcp_install::detect_installed_agents()
            .into_iter()
            .filter(|a| a.kind == "cli")
            .collect();
        let selected_agent = agents
            .first()
            .map(|a| a.id.clone())
            .unwrap_or_else(|| "shell".to_string());

        let editor_focus = cx.focus_handle();
        let terminal_focus = cx.focus_handle();

        // Live repaint loop: whenever the PTY reader or compiler produces output, refresh UI immediately
        let dirty_flag = Arc::new(AtomicBool::new(false));
        let poll_dirty = dirty_flag.clone();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let has_pty = poll_dirty.swap(false, Ordering::SeqCst);
            let ok = this.update(cx, |app, cx| {
                let was_compiling = app.compiling;
                app.poll_compile();
                let mut triggered_auto = false;
                if app.auto_compile && app.dirty && !app.compiling {
                    if let Some(due) = app.auto_compile_due {
                        if Instant::now() >= due {
                            app.auto_compile_due = None;
                            app.save_active_file();
                            triggered_auto = true;
                        }
                    }
                }
                if has_pty || triggered_auto || (was_compiling && !app.compiling) {
                    cx.notify();
                }
            });
            if ok.is_err() {
                break;
            }
        })
        .detach();

        let mut app = Self {
            root,
            project_name,
            main_tex,
            engine: "auto".to_string(),
            files,
            active_file,
            source_text,
            dirty: false,
            auto_compile_due: None,
            cursor_pos: 0,
            sel_anchor: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            find_open: false,
            find_query: String::new(),
            find_match_idx: 0,
            palette_open: false,
            auto_compile: true,
            editor_scroll_line: 0,
            editor_focus,
            editor_focused: false,
            viewport_w: 1360.0,
            viewport_h: 860.0,
            status_text: format!("Ready ({engine_label})"),
            compiling: false,
            last_compile: None,
            snapshots: snaps,
            git_history,
            bottom_tab: BottomTab::Diagnostics,
            compile_rx: None,
            pdf_page: 0,
            pdf_total_pages: 0,
            pdf_scale: 1.5,
            pdf_page_pt_w: 612.0,
            pdf_page_pt_h: 792.0,
            pdf_preview_png: None,
            pdf_render_gen: 0,
            pdf_error: None,
            agents,
            selected_agent,
            agent_status: "Stopped · Click Start Terminal to launch inside app".to_string(),
            terminal: None,
            agent_dirty: dirty_flag,
            terminal_focus,
        };
        app.render_pdf_page();
        app
    }

    fn reload_project_meta(&mut self) {
        self.files = project::list_files(&self.root).unwrap_or_default();
        self.snapshots = snapshots::list_snapshots(&self.root).unwrap_or_default();
        self.git_history = snapshots::git_history(&self.root);
    }

    pub(crate) fn send_error_to_agent(
        &mut self,
        formatted: String,
        file: Option<String>,
        line: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        let mut prompt = format!("Fix this LaTeX compile issue:\n{formatted}\n");
        if let (Some(rel), Some(ln)) = (file.as_deref(), line) {
            if let Ok(content) = project::read_text_file(&self.root, rel) {
                let lines: Vec<&str> = content.lines().collect();
                let target = (ln as usize).saturating_sub(1);
                let start = target.saturating_sub(10);
                let end = (target + 11).min(lines.len());
                if start < end {
                    prompt.push_str(&format!("\nContext ({rel}):\n"));
                    for (idx, text) in lines[start..end].iter().enumerate() {
                        prompt.push_str(&format!("{:>4}: {text}\n", start + idx + 1));
                    }
                }
            }
        }
        let term_running = self
            .terminal
            .as_ref()
            .map(|t| !t.exited.load(Ordering::SeqCst))
            .unwrap_or(false);
        if term_running {
            if let Some(term) = &self.terminal {
                let mut payload = prompt.into_bytes();
                payload.push(b'\r');
                term.write_bytes(payload);
            }
            self.bottom_tab = BottomTab::Agent;
            self.status_text = "Sent compile error to agent terminal".to_string();
        } else {
            cx.write_to_clipboard(ClipboardItem::new_string(prompt));
            self.status_text =
                "Copied fix prompt to clipboard (start terminal to send directly)".to_string();
        }
    }

    pub(crate) fn revert_latest_snapshot(&mut self) {
        let Some(latest_id) = self.snapshots.first().map(|s| s.id.clone()) else {
            self.status_text = "No snapshots available to revert".to_string();
            return;
        };
        match snapshots::restore_snapshot(&self.root, &latest_id) {
            Ok(restored) => {
                self.reload_project_meta();
                if self.active_file.as_deref() == Some(restored.path.as_str()) {
                    if let Ok(content) = project::read_text_file(&self.root, &restored.path) {
                        self.source_text = content;
                        self.dirty = false;
                        self.auto_compile_due = None;
                        self.clamp_cursor();
                    }
                }
                self.status_text = format!("Reverted {} to snapshot {}", restored.path, latest_id);
            }
            Err(e) => {
                self.status_text = format!("Snapshot revert failed: {e}");
            }
        }
    }

    fn render_command_palette(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .absolute()
            .top(px(82.0))
            .right(px(20.0))
            .w(px(260.0))
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .rounded_md()
            .bg(rgb(BG_CHROME))
            .border_1()
            .border_color(rgb(ACCENT))
            .child(
                div()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT_MUTED))
                    .child("COMMANDS (Ctrl+K)"),
            )
            .child(
                Button::new("cmd-compile")
                    .label("Compile")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.palette_open = false;
                        this.start_compile();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("cmd-save")
                    .label("Save File")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.palette_open = false;
                        this.save_active_file();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("cmd-toggle-auto")
                    .label("Toggle Auto-Compile")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.palette_open = false;
                        this.auto_compile = !this.auto_compile;
                        this.status_text = if this.auto_compile {
                            "Auto-compile on save enabled".to_string()
                        } else {
                            "Auto-compile on save disabled".to_string()
                        };
                        cx.notify();
                    })),
            )
            .child(
                Button::new("cmd-toggle-find")
                    .label("Toggle Find")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.palette_open = false;
                        this.toggle_find();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("cmd-fix-error")
                    .label("Fix Latest Error")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.palette_open = false;
                        let diag = this.last_compile.as_ref().and_then(|c| {
                            c.diagnostics
                                .iter()
                                .find(|d| d.severity == "error")
                                .or_else(|| c.diagnostics.first())
                                .cloned()
                        });
                        if let Some(d) = diag {
                            let loc = match (&d.file, d.line) {
                                (Some(f), Some(l)) => format!("{f}:{l}: "),
                                (Some(f), None) => format!("{f}: "),
                                _ => String::new(),
                            };
                            let formatted = format!("[{}] {loc}{}", d.severity, d.message);
                            this.send_error_to_agent(formatted, d.file, d.line, cx);
                        } else {
                            this.status_text = "No compile errors to fix".to_string();
                        }
                        cx.notify();
                    })),
            )
            .child(
                Button::new("cmd-install-mcp")
                    .label("Install MCP")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.palette_open = false;
                        this.install_mcp_all();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("cmd-start-term")
                    .label("Start Terminal")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.palette_open = false;
                        this.start_agent();
                        this.bottom_tab = BottomTab::Agent;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("cmd-close")
                    .label("Close")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.palette_open = false;
                        cx.notify();
                    })),
            )
    }

    fn start_compile(&mut self) {
        if self.compiling {
            return;
        }
        self.compiling = true;
        self.status_text = "Typesetting...".to_string();
        let (tx, rx) = mpsc::channel();
        self.compile_rx = Some(rx);
        let root = self.root.clone();
        let main_tex = self.main_tex.clone();
        let engine = self.engine.clone();
        std::thread::spawn(move || {
            let res = compiler::compile_project(&root, Some(&main_tex), &engine);
            let _ = tx.send(res);
        });
    }

    fn poll_compile(&mut self) {
        if let Some(rx) = &self.compile_rx {
            if let Ok(res) = rx.try_recv() {
                self.compiling = false;
                self.status_text = if res.ok {
                    format!("Typeset cleanly in {} ms ({})", res.duration_ms, res.engine)
                } else {
                    format!("Compile failed ({} diagnostics)", res.diagnostics.len())
                };
                self.last_compile = Some(res);
                self.compile_rx = None;
                self.reload_project_meta();
                self.render_pdf_page();
            }
        }
    }

    fn render_header(&self) -> impl IntoElement {
        // Dedicated slim 34px TitleBar: icon + app name + description + centered project pill + OS controls
        TitleBar::new()
            .bg(rgb(BG_CHROME))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pr_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            // App icon mark (uses generated PNG if staged)
                            .child(
                                div()
                                    .w(px(20.0))
                                    .h(px(20.0))
                                    .rounded_md()
                                    .overflow_hidden()
                                    .bg(rgb(ACCENT_SOFT))
                                    .border_1()
                                    .border_color(rgb(ACCENT))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(self.render_icon_mark()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child("Open-LaTeX"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_DIM))
                                    .child("Local LaTeX Studio & Agent IDE"),
                            ),
                    )
                    .child(
                        div()
                            .px_3()
                            .py_0p5()
                            .rounded_md()
                            .bg(rgb(BG_CANVAS))
                            .border_1()
                            .border_color(rgb(BORDER))
                            .text_xs()
                            .text_color(rgb(TEXT_MUTED))
                            .child(self.project_name.clone()),
                    ),
            )
    }

    fn render_icon_mark(&self) -> impl IntoElement {
        let icon_path = std::env::temp_dir().join("open-latex-app-icon.jpg");
        if !icon_path.exists() {
            let _ = fs::write(&icon_path, APP_ICON_BYTES);
        }
        img(icon_path).size_full().into_any_element()
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // Dedicated 40px action strip below TitleBar on a strict 4pt/8pt grid (no cramping near close button)
        div()
            .h(px(40.0))
            .px_4()
            .flex()
            .items_center()
            .justify_between()
            .bg(rgb(BG_SURFACE))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(8.0))
                            .h(px(8.0))
                            .rounded_full()
                            .bg(rgb(if self.compiling { ACCENT } else { OK_GREEN })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(TEXT_MUTED))
                            .child(if self.compiling {
                                "Typesetting with Tectonic..."
                            } else {
                                "Workspace Ready"
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("refresh-btn")
                            .label("Refresh")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.reload_project_meta();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("open-pdf-btn")
                            .label("External PDF")
                            .on_click(cx.listener(|this, _, _, _| {
                                this.open_pdf_external();
                            })),
                    )
                    .child(
                        Button::new("auto-compile-btn")
                            .label(if self.auto_compile {
                                "Auto: On"
                            } else {
                                "Auto: Off"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.auto_compile = !this.auto_compile;
                                this.status_text = if this.auto_compile {
                                    "Auto-compile on save enabled".to_string()
                                } else {
                                    "Auto-compile on save disabled".to_string()
                                };
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("compile-btn")
                            .primary()
                            .label(if self.compiling {
                                "Compiling..."
                            } else {
                                "Compile"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.start_compile();
                                cx.notify();
                            })),
                    ),
            )
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.active_file.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgb(BG_SURFACE))
            .border_r_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(TEXT_MUTED))
                            .child("EXPLORER"),
                    )
                    .child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_md()
                            .bg(rgb(BG_ACTIVE))
                            .text_xs()
                            .text_color(rgb(TEXT_DIM))
                            .child(format!("{}", self.files.len())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(self.files.iter().enumerate().map(|(idx, f)| {
                        let is_active = active.as_deref() == Some(f.path.as_str());
                        let path = f.path.clone();
                        div()
                            .id(("file-row", idx))
                            .cursor_pointer()
                            .px_2p5()
                            .py_1p5()
                            .rounded_md()
                            .bg(rgb(if is_active { ACCENT_SOFT } else { BG_SURFACE }))
                            .border_1()
                            .border_color(rgb(if is_active { ACCENT } else { BG_SURFACE }))
                            .text_xs()
                            .font_weight(if is_active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgb(if is_active { TEXT_PRIMARY } else { TEXT_MUTED }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_file(path.clone());
                                cx.notify();
                            }))
                            .child(f.path.clone())
                    })),
            )
    }
}

impl Render for OpenLatexDesktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.poll_compile();
        self.sync_terminal_size(window);
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(BG_CANVAS))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                let cmd = ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform;
                if cmd && ev.keystroke.key.eq_ignore_ascii_case("k") {
                    this.palette_open = !this.palette_open;
                    cx.notify();
                } else if this.palette_open && ev.keystroke.key == "escape" {
                    this.palette_open = false;
                    cx.notify();
                }
            }))
            .child(self.render_header())
            .child(self.render_toolbar(cx))
            .child(
                div().flex_1().overflow_hidden().child(
                    v_resizable("workspace-vsplit")
                        .child(
                            resizable_panel()
                                .size_range(px(220.0)..gpui_kit::Pixels::MAX)
                                .child(
                                    h_resizable("main-split")
                                        .child(
                                            resizable_panel()
                                                .size(px(220.0))
                                                .size_range(px(140.0)..px(420.0))
                                                .child(self.render_sidebar(cx)),
                                        )
                                        .child(
                                            resizable_panel()
                                                .size_range(px(260.0)..gpui_kit::Pixels::MAX)
                                                .child(self.render_editor(cx)),
                                        )
                                        .child(
                                            resizable_panel()
                                                .size(px(480.0))
                                                .size_range(px(260.0)..gpui_kit::Pixels::MAX)
                                                .child(self.render_proof_pane(cx)),
                                        ),
                                ),
                        )
                        .child(
                            resizable_panel()
                                .size(px(300.0))
                                .size_range(px(96.0)..px(680.0))
                                .child(self.render_bottom_panel(cx)),
                        ),
                ),
            )
            .child(if self.palette_open {
                self.render_command_palette(cx).into_any_element()
            } else {
                div().into_any_element()
            })
    }
}

fn main() {
    let root = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            let bounds = WindowBounds::Windowed(gpui_kit::Bounds::centered(
                None,
                size(px(1360.0), px(860.0)),
                cx,
            ));
            let mut titlebar = TitleBar::title_bar_options();
            titlebar.title = Some(SharedString::from("Open-LaTeX — Local LaTeX Studio"));
            let options = WindowOptions {
                window_bounds: Some(bounds),
                titlebar: Some(titlebar),
                app_owns_titlebar_drag: true,
                ..Default::default()
            };
            let proj_root = root.clone();
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| OpenLatexDesktop::new(proj_root, window, cx))
            })
            .detach_and_log_err(cx);
        });
}
