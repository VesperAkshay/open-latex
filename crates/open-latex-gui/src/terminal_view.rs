use vt100::{Color, Screen};

pub const TERM_BG: u32 = 0x0F1117;
pub const TERM_FG: u32 = 0xE1E4EC;
pub const TERM_CURSOR_BG: u32 = 0x6C8CFF;
pub const TERM_CURSOR_FG: u32 = 0x0F1117;

/// Standard 16-color ANSI palette tuned for a calm dark IDE (Antigravity / Tokyo Night inspired)
const ANSI_16: [u32; 16] = [
    0x1A1E29, // 0 black
    0xF7768E, // 1 red
    0x9ECE6A, // 2 green
    0xE0AF68, // 3 yellow
    0x7AA2F7, // 4 blue
    0xBB9AF7, // 5 magenta
    0x7DCFFF, // 6 cyan
    0xC0CAF5, // 7 white
    0x414868, // 8 bright black
    0xFF7A93, // 9 bright red
    0xB9F27C, // 10 bright green
    0xFF9E64, // 11 bright yellow
    0x82AAFF, // 12 bright blue
    0xC099FF, // 13 bright magenta
    0x86E1FC, // 14 bright cyan
    0xE6EAF2, // 15 bright white
];

#[derive(Clone, PartialEq, Eq)]
pub struct StyledRun {
    pub text: String,
    pub fg: u32,
    pub bg: u32,
    pub bold: bool,
}

pub fn color_to_rgb(color: Color, default_rgb: u32) -> u32 {
    match color {
        Color::Default => default_rgb,
        Color::Rgb(r, g, b) => ((r as u32) << 16) | ((g as u32) << 8) | (b as u32),
        Color::Idx(idx) => {
            if idx < 16 {
                ANSI_16[idx as usize]
            } else if idx < 232 {
                // 6x6x6 color cube
                let i = idx - 16;
                let r = i / 36;
                let g = (i % 36) / 6;
                let b = i % 6;
                let scale = |v: u8| if v == 0 { 0u32 } else { (55 + v * 40) as u32 };
                (scale(r) << 16) | (scale(g) << 8) | scale(b)
            } else {
                // Grayscale ramp 232..=255
                let g = (8 + (idx - 232) * 10) as u32;
                (g << 16) | (g << 8) | g
            }
        }
    }
}

/// Convert the visible rows of a `vt100::Screen` into merged styled runs (zero allocation churn
/// per character; merges adjacent cells sharing `(fg, bg, bold)`).
pub fn snapshot_rows(screen: &Screen, show_cursor: bool) -> Vec<Vec<StyledRun>> {
    let (rows, cols) = screen.size();
    let (cur_r, cur_c) = screen.cursor_position();
    let mut out = Vec::with_capacity(rows as usize);

    for r in 0..rows {
        let mut runs: Vec<StyledRun> = Vec::new();
        for c in 0..cols {
            let Some(cell) = screen.cell(r, c) else {
                continue;
            };
            if cell.is_wide_continuation() {
                continue;
            }
            let ch = cell.contents();
            let glyph = if ch.is_empty() { " " } else { ch };

            let mut fg = color_to_rgb(cell.fgcolor(), TERM_FG);
            let mut bg = color_to_rgb(cell.bgcolor(), TERM_BG);
            if cell.inverse() {
                std::mem::swap(&mut fg, &mut bg);
            }
            let is_cursor = show_cursor && r == cur_r && c == cur_c;
            if is_cursor {
                fg = TERM_CURSOR_FG;
                bg = TERM_CURSOR_BG;
            }
            let bold = cell.bold();

            if let Some(last) = runs.last_mut() {
                if last.fg == fg && last.bg == bg && last.bold == bold {
                    last.text.push_str(glyph);
                    continue;
                }
            }
            runs.push(StyledRun {
                text: glyph.to_string(),
                fg,
                bg,
                bold,
            });
        }
        // Trim trailing default-bg spaces to keep layout fast
        while let Some(last) = runs.last_mut() {
            if last.bg == TERM_BG && last.text.trim_end().is_empty() {
                runs.pop();
            } else {
                if last.bg == TERM_BG {
                    let trimmed_len = last.text.trim_end().len();
                    last.text.truncate(trimmed_len);
                }
                break;
            }
        }
        out.push(runs);
    }

    // Trim trailing completely empty rows below the cursor
    while out.len() > (cur_r as usize + 1) && out.last().map(|r| r.is_empty()).unwrap_or(false) {
        out.pop();
    }
    out
}
