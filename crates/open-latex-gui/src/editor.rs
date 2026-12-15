use std::time::{Duration, Instant};

use gpui_kit::component::button::Button;
use gpui_kit::{
    div, px, rgb, ClipboardItem, Context, FontWeight, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, ScrollDelta, ScrollEvent, StatefulInteractiveElement as _,
    Styled as _,
};

use open_latex::project;

use super::syntax::tokenize_latex_line;
use super::theme::{ACCENT, BG_CANVAS, BG_CHROME, BORDER, SEL_BG, TEXT_DIM, TEXT_PRIMARY};
use super::OpenLatexDesktop;

const MAX_UNDO: usize = 100;

impl OpenLatexDesktop {
    pub(super) fn editor_visible_lines(&self) -> usize {
        let est_bottom_h = (self.viewport_h * 0.35).clamp(96.0, 680.0);
        let main_h = (self.viewport_h - 74.0 - est_bottom_h).max(160.0);
        ((main_h - 56.0) / 18.0).floor().max(6.0) as usize
    }

    pub(super) fn open_file(&mut self, rel_path: String) {
        if let Ok(content) = project::read_text_file(&self.root, &rel_path) {
            self.active_file = Some(rel_path.clone());
            self.source_text = content;
            self.dirty = false;
            self.auto_compile_due = None;
            self.cursor_pos = 0;
            self.sel_anchor = None;
            self.editor_scroll_line = 0;
            self.undo_stack.clear();
            self.redo_stack.clear();
            self.find_match_idx = 0;
            self.status_text = format!("Opened {rel_path}");
        }
    }

    pub(super) fn mark_dirty(&mut self) {
        self.dirty = true;
        if self.auto_compile {
            self.auto_compile_due = Some(Instant::now() + Duration::from_millis(650));
        }
    }

    pub(super) fn save_active_file(&mut self) {
        let Some(rel) = self.active_file.clone() else {
            self.status_text = "No active file to save".to_string();
            return;
        };
        match project::write_text_file(&self.root, &rel, &self.source_text) {
            Ok(()) => {
                self.dirty = false;
                self.auto_compile_due = None;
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

    pub(super) fn selection_range(&self) -> Option<(usize, usize)> {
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

    pub(super) fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection_range()?;
        Some(self.source_text[start..end].to_string())
    }

    pub(super) fn delete_selection(&mut self) -> bool {
        let Some((start, end)) = self.selection_range() else {
            self.sel_anchor = None;
            return false;
        };
        self.source_text.drain(start..end);
        self.cursor_pos = start;
        self.sel_anchor = None;
        self.mark_dirty();
        self.ensure_cursor_visible();
        true
    }

    pub(super) fn clamp_cursor(&mut self) {
        let len = self.source_text.len();
        if self.cursor_pos > len {
            self.cursor_pos = len;
        }
        while self.cursor_pos > 0 && !self.source_text.is_char_boundary(self.cursor_pos) {
            self.cursor_pos -= 1;
        }
    }

    pub(super) fn prev_char_boundary(text: &str, pos: usize) -> usize {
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

    pub(super) fn next_char_boundary(text: &str, pos: usize) -> usize {
        let p = pos.min(text.len());
        if p >= text.len() {
            return text.len();
        }
        p + text[p..].chars().next().map(|c| c.len_utf8()).unwrap_or(0)
    }

    pub(super) fn cursor_line_col(text: &str, pos: usize) -> (usize, usize, usize, usize) {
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

    pub(super) fn byte_offset_for_char_col(line: &str, col: usize) -> usize {
        let line = line.strip_suffix('\r').unwrap_or(line);
        line.char_indices()
            .nth(col)
            .map(|(idx, _)| idx)
            .unwrap_or(line.len())
    }

    pub(super) fn ensure_cursor_visible(&mut self) {
        let (line_idx, _, _, _) = Self::cursor_line_col(&self.source_text, self.cursor_pos);
        let visible_lines = self.editor_visible_lines().max(1);
        if line_idx < self.editor_scroll_line {
            self.editor_scroll_line = line_idx;
        } else if line_idx >= self.editor_scroll_line + visible_lines {
            self.editor_scroll_line = line_idx + 1 - visible_lines;
        }
    }

    pub(super) fn push_undo(&mut self) {
        self.undo_stack
            .push((self.source_text.clone(), self.cursor_pos));
        if self.undo_stack.len() > MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub(super) fn undo(&mut self) {
        let Some((text, cursor)) = self.undo_stack.pop() else {
            self.status_text = "Nothing to undo".to_string();
            return;
        };
        self.redo_stack
            .push((self.source_text.clone(), self.cursor_pos));
        if self.redo_stack.len() > MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.source_text = text;
        self.cursor_pos = cursor;
        self.clamp_cursor();
        self.sel_anchor = None;
        self.mark_dirty();
        self.ensure_cursor_visible();
        self.status_text = "Undid edit".to_string();
    }

    pub(super) fn redo(&mut self) {
        let Some((text, cursor)) = self.redo_stack.pop() else {
            self.status_text = "Nothing to redo".to_string();
            return;
        };
        self.undo_stack
            .push((self.source_text.clone(), self.cursor_pos));
        if self.undo_stack.len() > MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.source_text = text;
        self.cursor_pos = cursor;
        self.clamp_cursor();
        self.sel_anchor = None;
        self.mark_dirty();
        self.ensure_cursor_visible();
        self.status_text = "Redid edit".to_string();
    }

    pub(super) fn find_matches(&self) -> Vec<(usize, usize)> {
        if self.find_query.is_empty() {
            return Vec::new();
        }
        let q = &self.find_query;
        if q.is_ascii() {
            let q_bytes = q.to_ascii_lowercase().into_bytes();
            let text_bytes = self.source_text.as_bytes();
            let q_len = q_bytes.len();
            if q_len > text_bytes.len() {
                return Vec::new();
            }
            let mut out = Vec::new();
            let mut i = 0;
            while i + q_len <= text_bytes.len() {
                if text_bytes[i..i + q_len]
                    .iter()
                    .zip(q_bytes.iter())
                    .all(|(a, b)| a.to_ascii_lowercase() == *b)
                {
                    out.push((i, i + q_len));
                    i += q_len;
                } else {
                    i += 1;
                }
            }
            out
        } else {
            self.source_text
                .match_indices(q.as_str())
                .map(|(s, m)| (s, s + m.len()))
                .collect()
        }
    }

    pub(super) fn jump_to_find_match(&mut self, idx: usize) {
        let matches = self.find_matches();
        if matches.is_empty() {
            self.find_match_idx = 0;
            return;
        }
        let clamped = idx % matches.len();
        self.find_match_idx = clamped;
        let (start, end) = matches[clamped];
        self.sel_anchor = Some(start);
        self.cursor_pos = end;
        self.clamp_cursor();
        self.ensure_cursor_visible();
    }

    pub(super) fn find_next(&mut self) {
        let count = self.find_matches().len();
        if count == 0 {
            self.find_match_idx = 0;
            return;
        }
        self.jump_to_find_match((self.find_match_idx + 1) % count);
    }

    pub(super) fn find_prev(&mut self) {
        let count = self.find_matches().len();
        if count == 0 {
            self.find_match_idx = 0;
            return;
        }
        self.jump_to_find_match((self.find_match_idx + count - 1) % count);
    }

    pub(super) fn toggle_find(&mut self) {
        self.find_open = !self.find_open;
        if self.find_open {
            if let Some(sel) = self.selected_text() {
                if !sel.contains('\n') && sel.len() <= 80 {
                    self.find_query = sel;
                }
            }
            self.jump_to_find_match(0);
        }
    }

    pub(super) fn insert_text(&mut self, text: &str) {
        self.push_undo();
        self.delete_selection();
        self.clamp_cursor();
        self.source_text.insert_str(self.cursor_pos, text);
        self.cursor_pos += text.len();
        self.mark_dirty();
        self.ensure_cursor_visible();
    }

    pub(super) fn handle_editor_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        self.clamp_cursor();
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        let cmd = keystroke.modifiers.control || keystroke.modifiers.platform;
        let shift = keystroke.modifiers.shift;

        if cmd {
            if key.eq_ignore_ascii_case("s") {
                self.save_active_file();
            } else if key.eq_ignore_ascii_case("f") {
                self.toggle_find();
            } else if key.eq_ignore_ascii_case("k") {
                self.palette_open = !self.palette_open;
            } else if key.eq_ignore_ascii_case("z") {
                if shift {
                    self.redo();
                } else {
                    self.undo();
                }
            } else if key.eq_ignore_ascii_case("y") {
                self.redo();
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
                    self.push_undo();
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

        if self.find_open {
            match key {
                "escape" => self.find_open = false,
                "enter" => {
                    if shift {
                        self.find_prev();
                    } else {
                        self.find_next();
                    }
                }
                "backspace" => {
                    self.find_query.pop();
                    self.jump_to_find_match(0);
                }
                "space" => {
                    self.find_query.push(' ');
                    self.jump_to_find_match(0);
                }
                _ => {
                    if let Some(ch) = &keystroke.key_char {
                        if !ch.is_empty() && !ch.chars().any(|c| c.is_control()) {
                            self.find_query.push_str(ch);
                            self.jump_to_find_match(0);
                        }
                    } else if key.chars().count() == 1 && !key.chars().any(|c| c.is_control()) {
                        self.find_query.push_str(key);
                        self.jump_to_find_match(0);
                    }
                }
            }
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
                if self.selection_range().is_some() || self.cursor_pos > 0 {
                    self.push_undo();
                    if !self.delete_selection() && self.cursor_pos > 0 {
                        let prev = Self::prev_char_boundary(&self.source_text, self.cursor_pos);
                        self.source_text.drain(prev..self.cursor_pos);
                        self.cursor_pos = prev;
                        self.mark_dirty();
                        self.ensure_cursor_visible();
                    }
                }
            }
            "delete" => {
                if self.selection_range().is_some() || self.cursor_pos < self.source_text.len() {
                    self.push_undo();
                    if !self.delete_selection() && self.cursor_pos < self.source_text.len() {
                        let next = Self::next_char_boundary(&self.source_text, self.cursor_pos);
                        self.source_text.drain(self.cursor_pos..next);
                        self.mark_dirty();
                        self.ensure_cursor_visible();
                    }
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

    pub(super) fn render_editor(&self, cx: &mut Context<Self>) -> impl IntoElement {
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

        let find_open = self.find_open;
        let find_query = self.find_query.clone();
        let find_total = if find_open {
            self.find_matches().len()
        } else {
            0
        };
        let find_label = if find_total == 0 {
            "0/0".to_string()
        } else {
            format!("{}/{}", (self.find_match_idx % find_total) + 1, find_total)
        };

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
            .child(if find_open {
                div()
                    .id("editor-find-bar")
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_4()
                    .py_1p5()
                    .bg(rgb(BG_CHROME))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(ACCENT))
                                    .child("Find"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_md()
                                    .bg(rgb(BG_CANVAS))
                                    .border_1()
                                    .border_color(rgb(ACCENT))
                                    .text_xs()
                                    .text_color(rgb(if find_query.is_empty() {
                                        TEXT_DIM
                                    } else {
                                        TEXT_PRIMARY
                                    }))
                                    .child(if find_query.is_empty() {
                                        "Type to find…".to_string()
                                    } else {
                                        find_query
                                    }),
                            )
                            .child(div().text_xs().text_color(rgb(TEXT_DIM)).child(find_label)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(Button::new("find-prev-btn").label("Prev").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.find_prev();
                                    cx.notify();
                                }),
                            ))
                            .child(Button::new("find-next-btn").label("Next").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.find_next();
                                    cx.notify();
                                }),
                            ))
                            .child(Button::new("find-close-btn").label("Close").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.find_open = false;
                                    cx.notify();
                                }),
                            )),
                    )
                    .into_any_element()
            } else {
                div().into_any_element()
            })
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
}
