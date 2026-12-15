use std::fs;

use gpui_kit::component::button::Button;
use gpui_kit::{
    div, img, px, rgb, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, ScrollDelta, ScrollEvent, SharedString, StatefulInteractiveElement as _,
    Styled as _,
};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{render as hayro_render, PixmapSettings, RenderCache, RenderSettings};

use open_latex::project;
use open_latex::synctex;

use super::theme::{
    ACCENT, ACCENT_SOFT, BG_ACTIVE, BG_CANVAS, BG_SURFACE, BORDER, ERR_RED, OK_GREEN, PAPER,
    TEXT_MUTED, TEXT_PRIMARY,
};
use super::OpenLatexDesktop;

impl OpenLatexDesktop {
    pub(super) fn render_pdf_page(&mut self) {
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

    pub(super) fn jump_to_location(&mut self, rel_file: &str, target_line_1based: u32) {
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

    pub(super) fn synctex_click_at(&mut self, y_ratio: f64) -> bool {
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

    pub(super) fn open_pdf_external(&self) {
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

    pub(super) fn render_proof_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
        let zoom_pct = (self.pdf_scale * 100.0).round() as u32;
        let sheet_w = (self.pdf_page_pt_w as f32 * self.pdf_scale * 0.72).max(160.0);
        let sheet_h = (self.pdf_page_pt_h as f32 * self.pdf_scale * 0.72).max(200.0);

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
                                    this.pdf_scale = (this.pdf_scale - 0.25).max(0.5);
                                    this.render_pdf_page();
                                    cx.notify();
                                }),
                            ))
                            .child(
                                div()
                                    .id("pdf-zoom-reset")
                                    .cursor_pointer()
                                    .px_1p5()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(TEXT_MUTED))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.pdf_scale = 1.0;
                                        this.render_pdf_page();
                                        cx.notify();
                                    }))
                                    .child(format!("{zoom_pct}%")),
                            )
                            .child(Button::new("pdf-zoom-in-btn").label("+").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.pdf_scale = (this.pdf_scale + 0.25).min(3.5);
                                    this.render_pdf_page();
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            .child(
                div()
                    .id("pdf-viewport")
                    .flex_1()
                    .overflow_scroll()
                    .rounded_lg()
                    .bg(rgb(BG_CANVAS))
                    .border_1()
                    .border_color(rgb(BORDER))
                    .p_4()
                    .flex()
                    .items_start()
                    .justify_center()
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                        if ev.modifiers.control || ev.modifiers.platform {
                            let delta = match ev.delta {
                                ScrollDelta::Lines(p) => p.y,
                                ScrollDelta::Pixels(p) => p.y / px(40.0),
                            };
                            if delta > 0.0 {
                                this.pdf_scale = (this.pdf_scale + 0.15).min(3.5);
                                this.render_pdf_page();
                                cx.notify();
                            } else if delta < 0.0 {
                                this.pdf_scale = (this.pdf_scale - 0.15).max(0.5);
                                this.render_pdf_page();
                                cx.notify();
                            }
                        }
                    }))
                    .child(if let Some(path) = preview_path {
                        let strips = 32usize;
                        div()
                            .relative()
                            .flex_shrink_0()
                            .w(px(sheet_w))
                            .h(px(sheet_h))
                            .bg(rgb(PAPER))
                            .border_1()
                            .border_color(rgb(BORDER))
                            .rounded_sm()
                            .overflow_hidden()
                            .child(img(path).w(px(sheet_w)).h(px(sheet_h)))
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
}
