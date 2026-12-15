use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use alacritty_terminal::event::{Event, EventListener, Notify, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Msg, Notifier};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config as TermConfig, Term};
use alacritty_terminal::tty::{self, Options as PtyOptions, Shell};
use alacritty_terminal::vte::ansi::{Color, NamedColor};

pub const TERM_BG: u32 = 0x0F1117;
pub const TERM_FG: u32 = 0xE1E4EC;
pub const TERM_CURSOR_BG: u32 = 0x6C8CFF;
pub const TERM_CURSOR_FG: u32 = 0x0F1117;

/// Antigravity / Tokyo Night inspired 16-color ANSI palette
const ANSI_16: [u32; 16] = [
    0x1A1E29, // black
    0xF7768E, // red
    0x9ECE6A, // green
    0xE0AF68, // yellow
    0x7AA2F7, // blue
    0xBB9AF7, // magenta
    0x7DCFFF, // cyan
    0xC0CAF5, // white
    0x414868, // bright black
    0xFF7A93, // bright red
    0xB9F27C, // bright green
    0xFF9E64, // bright yellow
    0x82AAFF, // bright blue
    0xC099FF, // bright magenta
    0x86E1FC, // bright cyan
    0xE6EAF2, // bright white
];

#[derive(Clone, Copy)]
pub struct TermDims {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for TermDims {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

#[derive(Clone)]
pub struct WakeProxy {
    pub dirty: Arc<AtomicBool>,
    pub exited: Arc<AtomicBool>,
}

impl EventListener for WakeProxy {
    fn send_event(&self, event: Event) {
        match event {
            Event::Wakeup => {
                self.dirty.store(true, Ordering::SeqCst);
            }
            Event::Exit | Event::ChildExit(_) => {
                self.exited.store(true, Ordering::SeqCst);
                self.dirty.store(true, Ordering::SeqCst);
            }
            _ => {}
        }
    }
}

pub struct AlacrittySession {
    pub term: Arc<FairMutex<Term<WakeProxy>>>,
    notifier: Notifier,
    pub dirty: Arc<AtomicBool>,
    pub exited: Arc<AtomicBool>,
    pub cols: u16,
    pub rows: u16,
}

impl AlacrittySession {
    pub fn spawn(
        program: Option<String>,
        cwd: &Path,
        cols: u16,
        rows: u16,
        dirty: Arc<AtomicBool>,
    ) -> Result<Self, std::io::Error> {
        let exited = Arc::new(AtomicBool::new(false));
        let proxy = WakeProxy {
            dirty: dirty.clone(),
            exited: exited.clone(),
        };

        let dims = TermDims {
            cols: cols as usize,
            rows: rows as usize,
        };
        let mut config = TermConfig::default();
        config.scrolling_history = 5000;
        let term = Arc::new(FairMutex::new(Term::new(config, &dims, proxy.clone())));

        let mut env = HashMap::new();
        env.insert("TERM".to_string(), "xterm-256color".to_string());
        env.insert("COLORTERM".to_string(), "truecolor".to_string());

        let shell = program.map(|p| Shell::new(p, Vec::new()));
        let pty_opts = PtyOptions {
            shell,
            working_directory: Some(cwd.to_path_buf()),
            drain_on_exit: false,
            env,
            #[cfg(target_os = "windows")]
            escape_args: false,
        };

        let win_size = WindowSize {
            num_lines: rows,
            num_cols: cols,
            cell_width: 8,
            cell_height: 16,
        };

        let pty = tty::new(&pty_opts, win_size, 0)?;
        let event_loop = EventLoop::new(term.clone(), proxy, pty, false, false)?;
        let notifier = Notifier(event_loop.channel());
        let _io_thread = event_loop.spawn();

        Ok(Self {
            term,
            notifier,
            dirty,
            exited,
            cols,
            rows,
        })
    }

    pub fn write_bytes(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        self.notifier.notify(bytes.into());
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        let cols = cols.max(20);
        let rows = rows.max(4);
        if cols == self.cols && rows == self.rows {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        let dims = TermDims {
            cols: cols as usize,
            rows: rows as usize,
        };
        self.term.lock().resize(dims);
        let _ = self.notifier.0.send(Msg::Resize(WindowSize {
            num_lines: rows,
            num_cols: cols,
            cell_width: 8,
            cell_height: 16,
        }));
    }

    pub fn scroll(&self, delta_lines: i32) {
        self.term.lock().scroll_display(Scroll::Delta(delta_lines));
        self.dirty.store(true, Ordering::SeqCst);
    }

    pub fn shutdown(&self) {
        let _ = self.notifier.0.send(Msg::Shutdown);
    }

    pub fn snapshot_rows(&self, show_cursor: bool) -> Vec<Vec<StyledRun>> {
        let term = self.term.lock();
        let content = term.renderable_content();
        let cursor_point = content.cursor.point;
        let num_cols = term.columns();
        let num_lines = term.screen_lines();

        let mut rows: Vec<Vec<StyledRun>> = vec![Vec::new(); num_lines];

        for indexed in content.display_iter {
            let line_idx = indexed.point.line.0;
            // display_iter yields lines relative to the top of viewport (0..num_lines when offset==0)
            let display_row = (line_idx + content.display_offset as i32) as usize;
            if display_row >= num_lines {
                continue;
            }
            let cell = indexed.cell;
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }

            let mut fg = ansi_color_to_rgb(cell.fg, TERM_FG);
            let mut bg = ansi_color_to_rgb(cell.bg, TERM_BG);
            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if show_cursor && indexed.point == cursor_point {
                fg = TERM_CURSOR_FG;
                bg = TERM_CURSOR_BG;
            }
            let bold = cell.flags.contains(Flags::BOLD);
            let ch = cell.c;

            let row = &mut rows[display_row];
            if let Some(last) = row.last_mut() {
                if last.fg == fg && last.bg == bg && last.bold == bold {
                    last.text.push(ch);
                    continue;
                }
            }
            let mut text = String::with_capacity(1);
            text.push(ch);
            row.push(StyledRun { text, fg, bg, bold });
        }

        let _ = num_cols;
        for row in &mut rows {
            while let Some(last) = row.last_mut() {
                if last.bg == TERM_BG && last.text.trim_end().is_empty() {
                    row.pop();
                } else {
                    if last.bg == TERM_BG {
                        let len = last.text.trim_end().len();
                        last.text.truncate(len);
                    }
                    break;
                }
            }
        }
        rows
    }
}

impl Drop for AlacrittySession {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct StyledRun {
    pub text: String,
    pub fg: u32,
    pub bg: u32,
    pub bold: bool,
}

fn ansi_color_to_rgb(color: Color, default_rgb: u32) -> u32 {
    match color {
        Color::Spec(rgb) => ((rgb.r as u32) << 16) | ((rgb.g as u32) << 8) | (rgb.b as u32),
        Color::Indexed(idx) => {
            if idx < 16 {
                ANSI_16[idx as usize]
            } else if idx < 232 {
                let i = idx - 16;
                let r = i / 36;
                let g = (i % 36) / 6;
                let b = i % 6;
                let scale = |v: u8| if v == 0 { 0u32 } else { (55 + v * 40) as u32 };
                (scale(r) << 16) | (scale(g) << 8) | scale(b)
            } else {
                let g = (8 + (idx - 232) * 10) as u32;
                (g << 16) | (g << 8) | g
            }
        }
        Color::Named(named) => match named {
            NamedColor::Black => ANSI_16[0],
            NamedColor::Red => ANSI_16[1],
            NamedColor::Green => ANSI_16[2],
            NamedColor::Yellow => ANSI_16[3],
            NamedColor::Blue => ANSI_16[4],
            NamedColor::Magenta => ANSI_16[5],
            NamedColor::Cyan => ANSI_16[6],
            NamedColor::White => ANSI_16[7],
            NamedColor::BrightBlack => ANSI_16[8],
            NamedColor::BrightRed => ANSI_16[9],
            NamedColor::BrightGreen => ANSI_16[10],
            NamedColor::BrightYellow => ANSI_16[11],
            NamedColor::BrightBlue => ANSI_16[12],
            NamedColor::BrightMagenta => ANSI_16[13],
            NamedColor::BrightCyan => ANSI_16[14],
            NamedColor::BrightWhite => ANSI_16[15],
            NamedColor::Foreground | NamedColor::BrightForeground => TERM_FG,
            NamedColor::Background => TERM_BG,
            NamedColor::Cursor => TERM_CURSOR_BG,
            _ => default_rgb,
        },
    }
}
