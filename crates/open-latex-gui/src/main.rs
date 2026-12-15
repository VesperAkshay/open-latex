use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;

use gpui_kit::TaskExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::{
    AppContext as _, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, WindowBounds, WindowOptions, div, px, rgb, size,
};

use open_latex::compiler::{self, CompileResult};
use open_latex::project::{self, ProjectFile};
use open_latex::recent;
use open_latex::snapshots::{self, GitHistory, SnapshotMeta};

// Roze Bunker palette (matching the open-latex web studio)
const YELLOW: u32 = 0xFEEF32;
const ROYAL: u32 = 0x324CDF;
const CORAL: u32 = 0xFF6641;
const SKY: u32 = 0x9CC6EA;
const INK: u32 = 0x000000;
const PAPER: u32 = 0xFFFFFF;
const MUTED: u32 = 0x475569;
const OK_GREEN: u32 = 0x18B838;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BottomTab {
    Diagnostics,
    Snapshots,
    Git,
}

struct OpenLatexDesktop {
    root: PathBuf,
    project_name: String,
    main_tex: String,
    engine: String,
    files: Vec<ProjectFile>,
    active_file: Option<String>,
    source_text: String,
    status_text: String,
    compiling: bool,
    last_compile: Option<CompileResult>,
    snapshots: Vec<SnapshotMeta>,
    git_history: GitHistory,
    bottom_tab: BottomTab,
    compile_rx: Option<mpsc::Receiver<CompileResult>>,
}

impl OpenLatexDesktop {
    fn new(root: PathBuf) -> Self {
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
        let engine_label = doctor
            .active_engine
            .clone()
            .unwrap_or_else(|| "no engine".to_string());

        Self {
            root,
            project_name,
            main_tex,
            engine: "auto".to_string(),
            files,
            active_file,
            source_text,
            status_text: format!("Ready ({engine_label})"),
            compiling: false,
            last_compile: None,
            snapshots: snaps,
            git_history,
            bottom_tab: BottomTab::Diagnostics,
            compile_rx: None,
        }
    }

    fn open_file(&mut self, rel_path: String) {
        if let Ok(content) = project::read_text_file(&self.root, &rel_path) {
            self.active_file = Some(rel_path.clone());
            self.source_text = content;
            self.status_text = format!("Opened {rel_path}");
        }
    }

    fn reload_project_meta(&mut self) {
        self.files = project::list_files(&self.root).unwrap_or_default();
        self.snapshots = snapshots::list_snapshots(&self.root).unwrap_or_default();
        self.git_history = snapshots::git_history(&self.root);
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
            }
        }
    }

    fn open_pdf_external(&self) {
        let pdf = project::output_pdf_path(&self.root, &self.main_tex);
        if !pdf.exists() {
            return;
        }
        #[cfg(target_os = "windows")]
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", &pdf.to_string_lossy()])
            .spawn();
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg(&pdf).spawn();
        #[cfg(target_os = "linux")]
        let _ = std::process::Command::new("xdg-open").arg(&pdf).spawn();
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            .py_2p5()
            .bg(rgb(PAPER))
            .border_b_2()
            .border_color(rgb(INK))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .px_2p5()
                            .py_1()
                            .rounded_full()
                            .bg(rgb(YELLOW))
                            .border_2()
                            .border_color(rgb(INK))
                            .text_sm()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_color(rgb(INK))
                            .child("TeX"),
                    )
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_color(rgb(INK))
                            .child("OPEN-LATEX"),
                    )
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .rounded_full()
                            .bg(rgb(SKY))
                            .border_2()
                            .border_color(rgb(INK))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(INK))
                            .child(self.project_name.to_uppercase()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .rounded_full()
                            .bg(rgb(if self.compiling { SKY } else { YELLOW }))
                            .border_2()
                            .border_color(rgb(INK))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(INK))
                            .child(if self.compiling {
                                "TYPESETTING"
                            } else {
                                "NATIVE GPUI"
                            }),
                    )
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
                            .label("Open PDF")
                            .on_click(cx.listener(|this, _, _, _| {
                                this.open_pdf_external();
                            })),
                    )
                    .child(
                        Button::new("compile-btn")
                            .primary()
                            .label(if self.compiling { "Compiling..." } else { "Compile" })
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
            .w(px(230.0))
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgb(PAPER))
            .border_r_2()
            .border_color(rgb(INK))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_color(rgb(INK))
                            .child("FILES"),
                    )
                    .child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .bg(rgb(ROYAL))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(PAPER))
                            .child(format!("{}", self.files.len())),
                    ),
            )
            .child(
                div().flex().flex_col().gap_1p5().children(
                    self.files.iter().enumerate().map(|(idx, f)| {
                        let is_active = active.as_deref() == Some(f.path.as_str());
                        let path = f.path.clone();
                        div()
                            .id(("file-row", idx))
                            .cursor_pointer()
                            .px_3()
                            .py_1p5()
                            .rounded_full()
                            .border_2()
                            .border_color(rgb(INK))
                            .bg(rgb(if is_active { YELLOW } else { PAPER }))
                            .text_xs()
                            .font_weight(if is_active {
                                FontWeight::EXTRA_BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(rgb(INK))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_file(path.clone());
                                cx.notify();
                            }))
                            .child(f.path.clone())
                    }),
                ),
            )
    }

    fn render_editor(&self) -> impl IntoElement {
        let title = self
            .active_file
            .clone()
            .unwrap_or_else(|| "No file selected".to_string());
        let preview_lines: Vec<(usize, String)> = self
            .source_text
            .lines()
            .take(40)
            .enumerate()
            .map(|(i, l)| (i + 1, l.to_string()))
            .collect();

        div()
            .flex_1()
            .flex()
            .flex_col()
            .bg(rgb(PAPER))
            .border_r_2()
            .border_color(rgb(INK))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .py_2()
                    .border_b_2()
                    .border_color(rgb(INK))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(INK))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(format!("{} lines", self.source_text.lines().count())),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .p_3()
                    .gap_0p5()
                    .overflow_hidden()
                    .children(preview_lines.into_iter().map(|(ln, text)| {
                        div()
                            .flex()
                            .gap_3()
                            .text_xs()
                            .child(
                                div()
                                    .w(px(28.0))
                                    .text_color(rgb(MUTED))
                                    .child(format!("{ln:>3}")),
                            )
                            .child(div().text_color(rgb(INK)).child(text))
                    })),
            )
    }

    fn render_proof_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pdf = project::output_pdf_path(&self.root, &self.main_tex);
        let pdf_exists = pdf.exists();
        let pdf_size = fs::metadata(&pdf).map(|m| m.len()).unwrap_or(0);
        let compile_badge = match &self.last_compile {
            Some(c) if c.ok => format!("{} ms", c.duration_ms),
            Some(_) => "ERROR".to_string(),
            None if pdf_exists => "CACHED".to_string(),
            None => "PENDING".to_string(),
        };

        div()
            .w(px(360.0))
            .flex()
            .flex_col()
            .bg(rgb(0xF8FAFC))
            .p_4()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_color(rgb(INK))
                            .child("PROOF"),
                    )
                    .child(
                        div()
                            .px_2p5()
                            .py_0p5()
                            .rounded_full()
                            .border_2()
                            .border_color(rgb(INK))
                            .bg(rgb(if pdf_exists { OK_GREEN } else { CORAL }))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(PAPER))
                            .child(compile_badge),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .p_5()
                    .rounded_xl()
                    .bg(rgb(PAPER))
                    .border_2()
                    .border_color(rgb(INK))
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_color(rgb(INK))
                            .child(if pdf_exists {
                                SharedString::from("Compiled PDF Ready")
                            } else {
                                SharedString::from("No PDF Yet")
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(if pdf_exists {
                                format!("build/{}.pdf · {:.1} KB", self.main_tex.trim_end_matches(".tex"), pdf_size as f64 / 1024.0)
                            } else {
                                "Click Compile to build with Tectonic.".to_string()
                            }),
                    )
                    .child(
                        Button::new("proof-open-btn")
                            .label("Open in PDF Viewer")
                            .on_click(cx.listener(|this, _, _, _| {
                                this.open_pdf_external();
                            })),
                    ),
            )
    }

    fn render_bottom_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
        };

        let tabs = [
            (BottomTab::Diagnostics, format!("Diagnostics ({diag_count})")),
            (
                BottomTab::Snapshots,
                format!("Snapshots ({})", self.snapshots.len()),
            ),
            (BottomTab::Git, "Git".to_string()),
        ];

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgb(PAPER))
            .border_t_2()
            .border_color(rgb(INK))
            .child(
                div().flex().items_center().gap_2().children(tabs.into_iter().enumerate().map(
                    |(idx, (tab, label))| {
                        let active = self.bottom_tab == tab;
                        div()
                            .id(("bottom-tab", idx))
                            .cursor_pointer()
                            .px_3()
                            .py_1()
                            .rounded_full()
                            .border_2()
                            .border_color(rgb(INK))
                            .bg(rgb(if active { YELLOW } else { PAPER }))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(INK))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.bottom_tab = tab;
                                cx.notify();
                            }))
                            .child(label)
                    },
                )),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(INK))
                    .child(body_text),
            )
    }
}

impl Render for OpenLatexDesktop {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.poll_compile();
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(INK))
            .p_2()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .rounded_xl()
                    .overflow_hidden()
                    .border_2()
                    .border_color(rgb(INK))
                    .bg(rgb(PAPER))
                    .child(self.render_header(cx))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .overflow_hidden()
                            .child(self.render_sidebar(cx))
                            .child(self.render_editor())
                            .child(self.render_proof_pane(cx)),
                    )
                    .child(self.render_bottom_panel(cx)),
            )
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
            let bounds = WindowBounds::Windowed(gpui_kit::Bounds::centered(
                None,
                size(px(1280.0), px(800.0)),
                cx,
            ));
            let options = WindowOptions {
                window_bounds: Some(bounds),
                ..Default::default()
            };
            let proj_root = root.clone();
            gpui_kit::open_window(options, cx, move |_, cx| {
                cx.new(|_| OpenLatexDesktop::new(proj_root))
            })
            .detach_and_log_err(cx);
        });
}
