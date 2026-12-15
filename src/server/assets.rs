use axum::extract::Path as AxumPath;
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};

const INDEX_HTML: &str = include_str!("../../web/index.html");
pub(super) const FONT_JAKARTA_500: &[u8] = include_bytes!("../../web/fonts/plus-jakarta-500.woff2");
pub(super) const FONT_JAKARTA_700: &[u8] = include_bytes!("../../web/fonts/plus-jakarta-700.woff2");
pub(super) const FONT_JB_MONO_400: &[u8] =
    include_bytes!("../../web/fonts/jetbrains-mono-400.woff2");
pub(super) const FONT_JB_MONO_600: &[u8] =
    include_bytes!("../../web/fonts/jetbrains-mono-600.woff2");
pub(super) const VENDOR_PDFJS_MAIN: &[u8] = include_bytes!("../../web/vendor/pdfjs/pdf.min.mjs");
pub(super) const VENDOR_PDFJS_WORKER: &[u8] =
    include_bytes!("../../web/vendor/pdfjs/pdf.worker.min.mjs");
pub(super) const VENDOR_KATEX_JS: &[u8] = include_bytes!("../../web/vendor/katex/katex.min.js");
pub(super) const VENDOR_KATEX_CSS: &[u8] = include_bytes!("../../web/vendor/katex/katex.min.css");

pub(super) fn katex_font_bytes(name: &str) -> Option<&'static [u8]> {
    match name {
        "KaTeX_AMS-Regular.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_AMS-Regular.woff2"
        )),
        "KaTeX_Caligraphic-Bold.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Caligraphic-Bold.woff2"
        )),
        "KaTeX_Caligraphic-Regular.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Caligraphic-Regular.woff2"
        )),
        "KaTeX_Fraktur-Bold.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Fraktur-Bold.woff2"
        )),
        "KaTeX_Fraktur-Regular.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Fraktur-Regular.woff2"
        )),
        "KaTeX_Main-Bold.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Main-Bold.woff2"
        )),
        "KaTeX_Main-BoldItalic.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Main-BoldItalic.woff2"
        )),
        "KaTeX_Main-Italic.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Main-Italic.woff2"
        )),
        "KaTeX_Main-Regular.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Main-Regular.woff2"
        )),
        "KaTeX_Math-BoldItalic.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Math-BoldItalic.woff2"
        )),
        "KaTeX_Math-Italic.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Math-Italic.woff2"
        )),
        "KaTeX_SansSerif-Bold.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_SansSerif-Bold.woff2"
        )),
        "KaTeX_SansSerif-Italic.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_SansSerif-Italic.woff2"
        )),
        "KaTeX_SansSerif-Regular.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_SansSerif-Regular.woff2"
        )),
        "KaTeX_Script-Regular.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Script-Regular.woff2"
        )),
        "KaTeX_Size1-Regular.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Size1-Regular.woff2"
        )),
        "KaTeX_Size2-Regular.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Size2-Regular.woff2"
        )),
        "KaTeX_Size3-Regular.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Size3-Regular.woff2"
        )),
        "KaTeX_Size4-Regular.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Size4-Regular.woff2"
        )),
        "KaTeX_Typewriter-Regular.woff2" => Some(include_bytes!(
            "../../web/vendor/katex/fonts/KaTeX_Typewriter-Regular.woff2"
        )),
        _ => None,
    }
}

pub(super) async fn serve_katex_font(AxumPath(name): AxumPath<String>) -> Response {
    match katex_font_bytes(&name) {
        Some(bytes) => serve_font(bytes).await.into_response(),
        None => (StatusCode::NOT_FOUND, "font not found").into_response(),
    }
}
pub(super) const VENDOR_XTERM_JS: &[u8] = include_bytes!("../../web/vendor/xterm/xterm.js");
pub(super) const VENDOR_XTERM_CSS: &[u8] = include_bytes!("../../web/vendor/xterm/xterm.css");
pub(super) const VENDOR_XTERM_FIT_JS: &[u8] = include_bytes!("../../web/vendor/xterm/addon-fit.js");
pub(super) const VENDOR_TOKENS_CSS: &[u8] = include_bytes!("../../web/tokens.css");

pub(super) async fn serve_index() -> Html<&'static str> {
    Html(INDEX_HTML)
}

pub(super) async fn serve_font(bytes: &'static [u8]) -> impl IntoResponse {
    serve_static(bytes, "font/woff2").await
}

pub(super) async fn serve_static(
    bytes: &'static [u8],
    content_type: &'static str,
) -> impl IntoResponse {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        bytes,
    )
}
