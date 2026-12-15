mod terminal_view;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::TaskExt as _;
use gpui_kit::{
    div, img, px, rgb, size, AppContext as _, ClipboardItem, Context, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, ScrollDelta,
    ScrollEvent, SharedString, StatefulInteractiveElement as _, Styled as _, Window, WindowBounds,
    WindowOptions,
};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{render as hayro_render, PixmapSettings, RenderCache, RenderSettings};

use open_latex::compiler::{self, CompileResult};
use open_latex::mcp_install::{self, AgentInfo};
use open_latex::project::{self, FileEntry};
use open_latex::recent;
use open_latex::snapshots::{self, GitHistory, SnapshotMeta};
use open_latex::synctex;
use terminal_view::AlacrittySession;

const APP_ICON_BYTES: &[u8] = include_bytes!("../assets/app-icon.jpg");

// Tiered dark elevation hierarchy (Antigravity-inspired, 4pt/8pt IDE grid)
const BG_CANVAS: u32 = 0x111319; // Level 0: deepest editor canvas
const BG_SURFACE: u32 = 0x161922; // Level 1: Explorer & Preview panels
const BG_CHROME: u32 = 0x1B1F2B; // Level 2: TitleBar, toolbar, bottom panel
const BG_ACTIVE: u32 = 0x242A3A; // Elevated pills & hover/active chips
const BORDER: u32 = 0x272C3A; // Subtle 1px hairline border
const ACCENT: u32 = 0x6C8CFF; // Calm blue-indigo accent
const ACCENT_SOFT: u32 = 0x1F2842; // Soft active selection fill
const SEL_BG: u32 = 0x2A3B66; // Editor text selection background
const TEXT_PRIMARY: u32 = 0xE1E4EC; // High-emphasis text (no harsh #FFFFFF)
const TEXT_MUTED: u32 = 0x9099AD; // Secondary UI labels
const TEXT_DIM: u32 = 0x5E6679; // Line numbers & subtle metadata
const OK_GREEN: u32 = 0x34D399;
const ERR_RED: u32 = 0xF87171;
const PAPER: u32 = 0xFFFFFF; // PDF page sheet only

// LaTeX syntax highlighting palette (dark IDE)
const SYN_COMMENT: u32 = 0x6B7385;
const SYN_CMD: u32 = 0x7AA2F7;
const SYN_MATH: u32 = 0x73DACA;
const SYN_BRACE: u32 = 0xBB9AF7;
const SYN_AMP: u32 = 0xE0AF68;

/// Tokenize a single LaTeX line into contiguous byte ranges `(start, end, rgb_hex)`.
fn tokenize_latex_line(line: &str) -> Vec<(usize, usize, u32)> {
    if line.is_empty() {
        return Vec::new();
    }
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut in_math = false;

    while i < len {
        let b = bytes[i];
        // Comment to end of line
        if b == b'%' {
            out.push((i, len, SYN_COMMENT));
            break;
        }
        // Control sequence / escaped char
        if b == b'\\' {
            let start = i;
            i += 1;
            if i < len {
                if bytes[i].is_ascii_alphabetic() {
                    while i < len && bytes[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    if i < len && bytes[i] == b'*' {
                        i += 1;
                    }
                } else {
                    let ch_len = line[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
                    i += ch_len;
                }
            }
            out.push((start, i, SYN_CMD));
            continue;
        }
        // Inline/display math delimiter
        if b == b'$' {
            let start = i;
            i += 1;
            if i < len && bytes[i] == b'$' {
                i += 1;
            }
            in_math = !in_math;
            out.push((start, i, SYN_MATH));
            continue;
        }
        // Braces and brackets
        if matches!(b, b'{' | b'}' | b'[' | b']') {
            out.push((i, i + 1, SYN_BRACE));
            i += 1;
            continue;
        }
        // Alignment tab / non-breaking space
        if matches!(b, b'&' | b'~') {
            out.push((i, i + 1, SYN_AMP));
            i += 1;
            continue;
        }
        // Plain text run (up to next special byte)
        let start = i;
        while i < len {
            let c = bytes[i];
            if matches!(
                c,
                b'%' | b'\\' | b'$' | b'{' | b'}' | b'[' | b']' | b'&' | b'~'
            ) {
                break;
            }
            let ch_len = line[i..]
                .chars()
                .next()
                .map(|ch| ch.len_utf8())
                .unwrap_or(1);
            i += ch_len;
        }
        let color = if in_math { SYN_MATH } else { TEXT_PRIMARY };
        out.push((start, i, color));
    }

    out
}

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
    cursor_pos: usize,
    sel_anchor: Option<usize>,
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
                if has_pty || (was_compiling && !app.compiling) {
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
            cursor_pos: 0,
            sel_anchor: None,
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

    fn install_mcp_all(&mut self) {
        match mcp_install::install_mcp_config(&self.root, "all") {
            Ok(paths) => {
                self.agent_status = format!("MCP installed ({} config files updated)", paths.len());
            }
            Err(e) => {
                self.agent_status = format!("MCP install error: {e}");
            }
        }
    }

    fn open_real_terminal(&mut self) {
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

    fn estimate_terminal_dims(&self) -> (u16, u16) {
        let est_bottom_h = (self.viewport_h * 0.35).clamp(96.0, 680.0);
        let term_w = (self.viewport_w - 56.0).max(0.0);
        let term_h = (est_bottom_h - 92.0).max(0.0);
        let cols = (term_w / 8.0).floor().max(40.0) as u16;
        let rows = (term_h / 16.0).floor().max(6.0) as u16;
        (cols, rows)
    }

    fn editor_visible_lines(&self) -> usize {
        let est_bottom_h = (self.viewport_h * 0.35).clamp(96.0, 680.0);
        let main_h = (self.viewport_h - 74.0 - est_bottom_h).max(160.0);
        ((main_h - 56.0) / 18.0).floor().max(6.0) as usize
    }

    fn sync_terminal_size(&mut self, window: &Window) {
        let vp = window.viewport_size();
        self.viewport_w = (vp.width / px(1.0)).max(0.0);
        self.viewport_h = (vp.height / px(1.0)).max(0.0);
        let (cols, rows) = self.estimate_terminal_dims();
        if let Some(term) = &mut self.terminal {
            term.resize(cols, rows);
        }
    }

    fn start_agent(&mut self) {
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

    fn write_pty_bytes(&self, bytes: &[u8]) {
        if let Some(session) = &self.terminal {
            session.write_bytes(bytes.to_vec());
        }
    }

    fn handle_terminal_key(&mut self, event: &KeyDownEvent) {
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

    fn stop_agent(&mut self) {
        if let Some(session) = self.terminal.take() {
            session.shutdown();
        }
        self.agent_status = "Stopped".to_string();
    }

    fn render_pdf_page(&mut self) {
        let pdf_path = project::output_pdf_path(&self.root, &self.main_tex);
        if !pdf_path.exists() {
            self.pdf_preview_png = None;
            self.pdf_total_pages = 0;
            self.pdf_error = None;
            return;
        }
        let bytes = match fs::read(&pdf_path) {
            Ok(b) => b,
            Err(e) => {
                self.pdf_error = Some(format!("Failed to read PDF: {e}"));
                return;
            }
        };
        let pdf = match Pdf::new(bytes) {
            Ok(p) => p,
            Err(_) => {
                self.pdf_error = Some("Failed to parse PDF bytes.".to_string());
                return;
            }
        };
        let pages = pdf.pages();
        self.pdf_total_pages = pages.len();
        if pages.is_empty() {
            self.pdf_preview_png = None;
            return;
        }
        if self.pdf_page >= pages.len() {
            self.pdf_page = pages.len() - 1;
        }

        let page_ref = &pages[self.pdf_page];
        let (pt_w, pt_h) = page_ref.render_dimensions();
        self.pdf_page_pt_w = f64::from(pt_w).max(1.0);
        self.pdf_page_pt_h = f64::from(pt_h).max(1.0);

        let cache = RenderCache::new();
        let interpreter_settings = InterpreterSettings::default();
        let render_settings = RenderSettings::default();
        let pixmap_settings = PixmapSettings {
            x_scale: self.pdf_scale,
            y_scale: self.pdf_scale,
            bg_color: WHITE,
        };
        let rendered = hayro_render(
            page_ref,
            &cache,
            &interpreter_settings,
            &render_settings,
            &pixmap_settings,
        );
        let png = match rendered.into_png() {
            Ok(p) => p,
            Err(e) => {
                self.pdf_error = Some(format!("PNG encode error: {e}"));
                return;
            }
        };

        let preview_dir = self.root.join(".open-latex").join("gui-preview");
        let _ = fs::create_dir_all(&preview_dir);
        if let Some(old) = self.pdf_preview_png.take() {
            let _ = fs::remove_file(old);
        }
        self.pdf_render_gen += 1;
        let out_png = preview_dir.join(format!(
            "page-{}-{}.png",
            self.pdf_page + 1,
            self.pdf_render_gen
        ));
        match fs::write(&out_png, png) {
            Ok(()) => {
                self.pdf_preview_png = Some(out_png);
                self.pdf_error = None;
            }
            Err(e) => {
                self.pdf_error = Some(format!("Failed to write preview PNG: {e}"));
            }
        }
    }

    fn open_file(&mut self, rel_path: String) {
        if let Ok(content) = project::read_text_file(&self.root, &rel_path) {
            self.active_file = Some(rel_path.clone());
            self.source_text = content;
            self.dirty = false;
            self.cursor_pos = 0;
            self.sel_anchor = None;
            self.editor_scroll_line = 0;
            self.status_text = format!("Opened {rel_path}");
        }
    }

    fn save_active_file(&mut self) {
        let Some(rel) = self.active_file.clone() else {
            self.status_text = "No active file to save".to_string();
            return;
        };
        match project::write_text_file(&self.root, &rel, &self.source_text) {
            Ok(()) => {
                self.dirty = false;
                self.status_text = format!("Saved {rel}");
                let is_tex_asset = rel.ends_with(".tex")
                    || rel.ends_with(".bib")
                    || rel.ends_with(".sty")
                    || rel.ends_with(".cls");
                if self.auto_compile && is_tex_asset {
                    self.start_compile();
                }
            }
            Err(e) => {
                self.status_text = format!("Save failed ({rel}): {e}");
            }
        }
    }

    fn selection_range(&self) -> Option<(usize, usize)> {
        let anchor = self.sel_anchor?;
        let a = anchor.min(self.source_text.len());
        let c = self.cursor_pos.min(self.source_text.len());
        if a == c {
            None
        } else if a < c {
            Some((a, c))
        } else {
            Some((c, a))
        }
    }

    fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection_range()?;
        Some(self.source_text[start..end].to_string())
    }

    fn delete_selection(&mut self) -> bool {
        let Some((start, end)) = self.selection_range() else {
            self.sel_anchor = None;
            return false;
        };
        self.source_text.drain(start..end);
        self.cursor_pos = start;
        self.sel_anchor = None;
        self.dirty = true;
        self.ensure_cursor_visible();
        true
    }

    fn jump_to_location(&mut self, rel_file: &str, target_line_1based: u32) {
        let normalized = rel_file.replace('\\', "/");
        if self.active_file.as_deref() != Some(normalized.as_str()) {
            if let Ok(content) = project::read_text_file(&self.root, &normalized) {
                self.active_file = Some(normalized.clone());
                self.source_text = content;
                self.dirty = false;
            } else {
                self.status_text = format!("SyncTeX target not found: {normalized}");
                return;
            }
        }
        let target_idx = target_line_1based.saturating_sub(1) as usize;
        let mut cur_line = 0usize;
        let mut byte_pos = 0usize;
        if target_idx > 0 {
            for (i, b) in self.source_text.bytes().enumerate() {
                if b == b'\n' {
                    cur_line += 1;
                    if cur_line == target_idx {
                        byte_pos = i + 1;
                        break;
                    }
                }
            }
            if cur_line < target_idx {
                byte_pos = self.source_text.len();
            }
        }
        self.cursor_pos = byte_pos;
        self.sel_anchor = None;
        self.clamp_cursor();
        self.ensure_cursor_visible();
        self.editor_focused = true;
        self.status_text = format!("SyncTeX → {normalized}:{target_line_1based}");
    }

    fn synctex_click_at(&mut self, y_ratio: f64) -> bool {
        let pdf_path = project::output_pdf_path(&self.root, &self.main_tex);
        let Some(synctex_path) = synctex::find_synctex_file(&pdf_path) else {
            self.status_text = "No .synctex.gz found — compile first".to_string();
            return false;
        };
        let x_pt = self.pdf_page_pt_w * 0.5;
        let y_pt = self.pdf_page_pt_h * y_ratio.clamp(0.0, 1.0);
        let page_1based = (self.pdf_page + 1) as u32;
        if let Some(hit) = synctex::lookup_edit(&synctex_path, &self.root, page_1based, x_pt, y_pt)
        {
            self.jump_to_location(&hit.file, hit.line);
            true
        } else {
            self.status_text = format!("SyncTeX: no source mapping on page {page_1based}");
            false
        }
    }

    fn clamp_cursor(&mut self) {
        let len = self.source_text.len();
        if self.cursor_pos > len {
            self.cursor_pos = len;
        }
        while self.cursor_pos > 0 && !self.source_text.is_char_boundary(self.cursor_pos) {
            self.cursor_pos -= 1;
        }
    }

    fn prev_char_boundary(text: &str, pos: usize) -> usize {
        let mut p = pos.min(text.len());
        if p == 0 {
            return 0;
        }
        p -= 1;
        while p > 0 && !text.is_char_boundary(p) {
            p -= 1;
        }
        p
    }

    fn next_char_boundary(text: &str, pos: usize) -> usize {
        let p = pos.min(text.len());
        if p >= text.len() {
            return text.len();
        }
        p + text[p..].chars().next().map(|c| c.len_utf8()).unwrap_or(0)
    }

    fn cursor_line_col(text: &str, pos: usize) -> (usize, usize, usize, usize) {
        let p = pos.min(text.len());
        let p = if text.is_char_boundary(p) {
            p
        } else {
            Self::prev_char_boundary(text, p)
        };
        let before = &text[..p];
        let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
        let line_end = text[line_start..]
            .find('\n')
            .map(|rel| line_start + rel)
            .unwrap_or(text.len());
        let line_idx = before.bytes().filter(|&b| b == b'\n').count();
        let col_chars = text[line_start..p].chars().count();
        (line_idx, col_chars, line_start, line_end)
    }

    fn byte_offset_for_char_col(line: &str, col: usize) -> usize {
        let line = line.strip_suffix('\r').unwrap_or(line);
        line.char_indices()
            .nth(col)
            .map(|(idx, _)| idx)
            .unwrap_or(line.len())
    }

    fn ensure_cursor_visible(&mut self) {
        let (line_idx, _, _, _) = Self::cursor_line_col(&self.source_text, self.cursor_pos);
        let visible_lines = self.editor_visible_lines().max(1);
        if line_idx < self.editor_scroll_line {
            self.editor_scroll_line = line_idx;
        } else if line_idx >= self.editor_scroll_line + visible_lines {
            self.editor_scroll_line = line_idx + 1 - visible_lines;
        }
    }

    fn insert_text(&mut self, text: &str) {
        self.delete_selection();
        self.clamp_cursor();
        self.source_text.insert_str(self.cursor_pos, text);
        self.cursor_pos += text.len();
        self.dirty = true;
        self.ensure_cursor_visible();
    }

    fn handle_editor_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        self.clamp_cursor();
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        let cmd = keystroke.modifiers.control || keystroke.modifiers.platform;
        let shift = keystroke.modifiers.shift;

        if cmd {
            if key.eq_ignore_ascii_case("s") {
                self.save_active_file();
            } else if key.eq_ignore_ascii_case("a") {
                self.sel_anchor = Some(0);
                self.cursor_pos = self.source_text.len();
            } else if key.eq_ignore_ascii_case("c") {
                if let Some(text) = self.selected_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.status_text = "Copied selection".to_string();
                }
            } else if key.eq_ignore_ascii_case("x") {
                if let Some(text) = self.selected_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.delete_selection();
                    self.status_text = "Cut selection".to_string();
                }
            } else if key.eq_ignore_ascii_case("v") {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    let normalized = text.replace("\r\n", "\n");
                    self.insert_text(&normalized);
                }
            }
            return;
        }

        if keystroke.modifiers.alt {
            return;
        }

        let (line_idx, col_chars, line_start, line_end) =
            Self::cursor_line_col(&self.source_text, self.cursor_pos);

        let update_sel = |this: &mut Self, extending: bool| {
            if extending {
                if this.sel_anchor.is_none() {
                    this.sel_anchor = Some(this.cursor_pos);
                }
            } else {
                this.sel_anchor = None;
            }
        };

        match key {
            "enter" => self.insert_text("\n"),
            "space" => self.insert_text(" "),
            "tab" => self.insert_text("  "),
            "backspace" => {
                if !self.delete_selection() && self.cursor_pos > 0 {
                    let prev = Self::prev_char_boundary(&self.source_text, self.cursor_pos);
                    self.source_text.drain(prev..self.cursor_pos);
                    self.cursor_pos = prev;
                    self.dirty = true;
                    self.ensure_cursor_visible();
                }
            }
            "delete" => {
                if !self.delete_selection() && self.cursor_pos < self.source_text.len() {
                    let next = Self::next_char_boundary(&self.source_text, self.cursor_pos);
                    self.source_text.drain(self.cursor_pos..next);
                    self.dirty = true;
                    self.ensure_cursor_visible();
                }
            }
            "left" => {
                update_sel(self, shift);
                self.cursor_pos = Self::prev_char_boundary(&self.source_text, self.cursor_pos);
                self.ensure_cursor_visible();
            }
            "right" => {
                update_sel(self, shift);
                self.cursor_pos = Self::next_char_boundary(&self.source_text, self.cursor_pos);
                self.ensure_cursor_visible();
            }
            "home" => {
                update_sel(self, shift);
                self.cursor_pos = line_start;
                self.ensure_cursor_visible();
            }
            "end" => {
                update_sel(self, shift);
                let eff_end = if line_end > line_start
                    && self.source_text.as_bytes()[line_end - 1] == b'\r'
                {
                    line_end - 1
                } else {
                    line_end
                };
                self.cursor_pos = eff_end;
                self.ensure_cursor_visible();
            }
            "up" => {
                update_sel(self, shift);
                if line_idx == 0 {
                    self.cursor_pos = 0;
                } else {
                    let prev_end = line_start.saturating_sub(1);
                    let prev_start = self.source_text[..prev_end]
                        .rfind('\n')
                        .map(|i| i + 1)
                        .unwrap_or(0);
                    let col_off = Self::byte_offset_for_char_col(
                        &self.source_text[prev_start..prev_end],
                        col_chars,
                    );
                    self.cursor_pos = prev_start + col_off;
                }
                self.ensure_cursor_visible();
            }
            "down" => {
                update_sel(self, shift);
                if line_end >= self.source_text.len() {
                    self.cursor_pos = self.source_text.len();
                } else {
                    let next_start = line_end + 1;
                    let next_end = self.source_text[next_start..]
                        .find('\n')
                        .map(|rel| next_start + rel)
                        .unwrap_or(self.source_text.len());
                    let col_off = Self::byte_offset_for_char_col(
                        &self.source_text[next_start..next_end],
                        col_chars,
                    );
                    self.cursor_pos = next_start + col_off;
                }
                self.ensure_cursor_visible();
            }
            _ => {
                if let Some(ch) = &keystroke.key_char {
                    if !ch.is_empty() && !ch.chars().any(|c| c.is_control()) {
                        self.insert_text(ch);
                    }
                } else if key.chars().count() == 1 && !key.chars().any(|c| c.is_control()) {
                    self.insert_text(key);
                }
            }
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
                self.render_pdf_page();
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

    fn render_editor(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self
            .active_file
            .clone()
            .unwrap_or_else(|| "No file selected".to_string());
        let editor_focus = self.editor_focus.clone();
        let is_dirty = self.dirty;
        let is_focused = self.editor_focused;
        let cursor_pos = self.cursor_pos.min(self.source_text.len());
        let sel_range = self.selection_range();

        // Collect all line byte ranges without truncation (preserving trailing empty lines)
        let mut line_ranges: Vec<(usize, usize, usize)> = Vec::new();
        let mut start = 0usize;
        let mut line_idx = 0usize;
        let bytes = self.source_text.as_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'\n' {
                line_ranges.push((line_idx, start, i));
                start = i + 1;
                line_idx += 1;
            }
        }
        line_ranges.push((line_idx, start, self.source_text.len()));
        let total_lines = line_ranges.len();
        let scroll_start = self.editor_scroll_line.min(total_lines.saturating_sub(1));

        // Precompute visible styled segments: (line_num, is_active, line_start, line_end, segments)
        // Each segment: (abs_start, text, fg_color, selected, caret_split_opt)
        #[allow(clippy::type_complexity)]
        let rendered_rows: Vec<(
            usize,
            bool,
            usize,
            usize,
            Vec<(usize, String, u32, bool, Option<(String, String)>)>,
        )> = line_ranges[scroll_start..]
            .iter()
            .map(|&(idx, ls, le)| {
                let raw = &self.source_text[ls..le];
                let display = raw.strip_suffix('\r').unwrap_or(raw);
                let eff_le = ls + display.len();
                let has_cursor = is_focused && cursor_pos >= ls && cursor_pos <= le;
                let clamped_cursor = cursor_pos.min(eff_le);
                let mut segs: Vec<(usize, String, u32, bool, Option<(String, String)>)> =
                    Vec::new();

                if display.is_empty() {
                    let caret = if has_cursor {
                        Some((String::new(), String::new()))
                    } else {
                        None
                    };
                    segs.push((ls, " ".to_string(), TEXT_PRIMARY, false, caret));
                } else {
                    for (ts, te, color) in tokenize_latex_line(display) {
                        let abs_s = ls + ts;
                        let abs_e = ls + te;
                        // Split token at selection boundaries so selection highlight is exact
                        let mut splits = vec![abs_s, abs_e];
                        if let Some((ss, se)) = sel_range {
                            if ss > abs_s && ss < abs_e {
                                splits.push(ss);
                            }
                            if se > abs_s && se < abs_e {
                                splits.push(se);
                            }
                        }
                        splits.sort_unstable();
                        splits.dedup();
                        for pair in splits.windows(2) {
                            let s0 = pair[0];
                            let s1 = pair[1];
                            let selected = sel_range
                                .map(|(ss, se)| s0 >= ss && s1 <= se)
                                .unwrap_or(false);
                            let rel0 = s0 - ls;
                            let rel1 = s1 - ls;
                            let slice = &display[rel0..rel1];
                            let has_caret = has_cursor
                                && clamped_cursor >= s0
                                && (clamped_cursor < s1 || (clamped_cursor == s1 && s1 == eff_le));
                            let caret_parts = if has_caret {
                                let mut sp = (clamped_cursor - s0).min(slice.len());
                                while sp > 0 && !slice.is_char_boundary(sp) {
                                    sp -= 1;
                                }
                                Some((slice[..sp].to_string(), slice[sp..].to_string()))
                            } else {
                                None
                            };
                            segs.push((s0, slice.to_string(), color, selected, caret_parts));
                        }
                    }
                }
                (idx + 1, has_cursor, ls, eff_le, segs)
            })
            .collect();

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG_CANVAS))
            .border_r_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .py_2()
                    .bg(rgb(BG_CHROME))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child(title),
                            )
                            .child(if is_dirty {
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(ACCENT))
                                    .child("•")
                                    .into_any_element()
                            } else {
                                div().into_any_element()
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_DIM))
                                    .child(format!("{total_lines} lines · UTF-8")),
                            )
                            .child(
                                Button::new("save-file-btn")
                                    .label(if is_dirty { "Save •" } else { "Save" })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.save_active_file();
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .id("latex-editor-surface")
                    .track_focus(&editor_focus)
                    .flex_1()
                    .flex()
                    .flex_col()
                    .p_3()
                    .gap_0p5()
                    .overflow_hidden()
                    .cursor_text()
                    .font_family("Consolas")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.editor_focused = true;
                        this.editor_focus.focus(window, cx);
                        cx.notify();
                    }))
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                        let lines = match ev.delta {
                            ScrollDelta::Lines(p) => p.y.round() as i32,
                            ScrollDelta::Pixels(p) => (p.y / px(16.0)).round() as i32,
                        };
                        if lines > 0 {
                            this.editor_scroll_line =
                                this.editor_scroll_line.saturating_sub(lines as usize);
                            cx.notify();
                        } else if lines < 0 {
                            let max_scroll = this.source_text.split('\n').count().saturating_sub(1);
                            this.editor_scroll_line = this
                                .editor_scroll_line
                                .saturating_add(lines.unsigned_abs() as usize)
                                .min(max_scroll);
                            cx.notify();
                        }
                    }))
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                        this.editor_focused = true;
                        this.handle_editor_key(ev, cx);
                        cx.notify();
                    }))
                    .children(rendered_rows.into_iter().map(
                        |(ln, is_active, _ls, eff_le, segs)| {
                            let row_bg = if is_active { BG_CHROME } else { BG_CANVAS };
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .text_xs()
                                .bg(rgb(row_bg))
                                .child(
                                    div()
                                        .w(px(30.0))
                                        .text_color(rgb(if is_active { ACCENT } else { TEXT_DIM }))
                                        .child(format!("{ln:>3}")),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .items_center()
                                        .whitespace_nowrap()
                                        .children(segs.into_iter().enumerate().map(
                                            |(si, (abs_s, text, fg, selected, caret_parts))| {
                                                let seg_bg = if selected { SEL_BG } else { row_bg };
                                                let base = div()
                                                    .id(("ed-tok", ln * 1000 + si))
                                                    .flex()
                                                    .items_center()
                                                    .whitespace_nowrap()
                                                    .text_color(rgb(fg))
                                                    .bg(rgb(seg_bg))
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.editor_focused = true;
                                                            this.cursor_pos = abs_s;
                                                            this.sel_anchor = None;
                                                            this.clamp_cursor();
                                                            this.editor_focus.focus(window, cx);
                                                            cx.notify();
                                                        },
                                                    ));
                                                if let Some((before, after)) = caret_parts {
                                                    base.child(before)
                                                        .child(
                                                            div()
                                                                .w(px(2.0))
                                                                .h(px(14.0))
                                                                .bg(rgb(ACCENT)),
                                                        )
                                                        .child(after)
                                                        .into_any_element()
                                                } else {
                                                    base.child(text).into_any_element()
                                                }
                                            },
                                        ))
                                        .child(
                                            div()
                                                .id(("editor-row-eol", ln))
                                                .flex_1()
                                                .min_w(px(12.0))
                                                .h(px(16.0))
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.editor_focused = true;
                                                        this.cursor_pos = eff_le;
                                                        this.sel_anchor = None;
                                                        this.clamp_cursor();
                                                        this.editor_focus.focus(window, cx);
                                                        cx.notify();
                                                    },
                                                )),
                                        ),
                                )
                        },
                    )),
            )
    }

    fn render_proof_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pdf = project::output_pdf_path(&self.root, &self.main_tex);
        let pdf_exists = pdf.exists();
        let has_synctex = synctex::find_synctex_file(&pdf).is_some();
        let compile_badge = match &self.last_compile {
            Some(c) if c.ok => format!("{} ms", c.duration_ms),
            Some(_) => "Error".to_string(),
            None if pdf_exists => {
                format!("{} / {}", self.pdf_page + 1, self.pdf_total_pages.max(1))
            }
            None => "Pending".to_string(),
        };
        let preview_path = self.pdf_preview_png.clone();
        let page_num = self.pdf_page;
        let total = self.pdf_total_pages;

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG_SURFACE))
            .p_3()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(TEXT_MUTED))
                                    .child("PREVIEW"),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(rgb(BG_ACTIVE))
                                    .border_1()
                                    .border_color(rgb(BORDER))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(if pdf_exists { OK_GREEN } else { ERR_RED }))
                                    .child(compile_badge),
                            )
                            .child(if has_synctex {
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(rgb(ACCENT_SOFT))
                                    .border_1()
                                    .border_color(rgb(ACCENT))
                                    .text_xs()
                                    .text_color(rgb(ACCENT))
                                    .child("SyncTeX")
                                    .into_any_element()
                            } else {
                                div().into_any_element()
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(Button::new("pdf-prev-btn").label("<").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if page_num > 0 {
                                        this.pdf_page -= 1;
                                        this.render_pdf_page();
                                        cx.notify();
                                    }
                                },
                            )))
                            .child(
                                div()
                                    .px_2()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(format!(
                                        "{}/{}",
                                        if total > 0 { page_num + 1 } else { 0 },
                                        total
                                    )),
                            )
                            .child(Button::new("pdf-next-btn").label(">").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if page_num + 1 < total {
                                        this.pdf_page += 1;
                                        this.render_pdf_page();
                                        cx.notify();
                                    }
                                },
                            )))
                            .child(Button::new("pdf-zoom-out-btn").label("-").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.pdf_scale = (this.pdf_scale - 0.25).max(0.75);
                                    this.render_pdf_page();
                                    cx.notify();
                                }),
                            ))
                            .child(Button::new("pdf-zoom-in-btn").label("+").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.pdf_scale = (this.pdf_scale + 0.25).min(3.0);
                                    this.render_pdf_page();
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_lg()
                    .overflow_hidden()
                    .bg(rgb(if preview_path.is_some() {
                        PAPER
                    } else {
                        BG_CANVAS
                    }))
                    .border_1()
                    .border_color(rgb(BORDER))
                    .child(if let Some(path) = preview_path {
                        let strips = 32usize;
                        div()
                            .relative()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .p_2()
                            .child(img(path).size_full())
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .right_0()
                                    .bottom_0()
                                    .flex()
                                    .flex_col()
                                    .children((0..strips).map(|i| {
                                        let y_ratio = (i as f64 + 0.5) / (strips as f64);
                                        div()
                                            .id(("synctex-strip", i))
                                            .flex_1()
                                            .w_full()
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                if this.synctex_click_at(y_ratio) {
                                                    this.editor_focus.focus(window, cx);
                                                }
                                                cx.notify();
                                            }))
                                    })),
                            )
                    } else if let Some(err) = &self.pdf_error {
                        div()
                            .p_4()
                            .text_xs()
                            .text_color(rgb(ERR_RED))
                            .child(err.clone())
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .p_5()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child(SharedString::from("No PDF Yet")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child("Click Compile to render right here."),
                            )
                    }),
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

impl Render for OpenLatexDesktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.poll_compile();
        self.sync_terminal_size(window);
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(BG_CANVAS))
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
