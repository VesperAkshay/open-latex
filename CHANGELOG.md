# Changelog

All notable changes to **Open-LaTeX** are documented in this file.

## [0.7.1] — 2026-12-16
### Fixed
- Replaced invalid `pub(super)` visibility at crate root in `crates/open-latex-gui/src/main.rs` (`send_error_to_agent`, `revert_latest_snapshot`) with `pub(crate)`.

## [0.7.0] — 2026-12-15
### Added
- **Pure-Rust BibTeX Parser (`src/bibtex.rs`):** `parse_bib`, `extract_citations`, and `find_undefined_citations` with unit tests.
- **Optional Typst Engine (`src/compiler.rs`):** Auto-dispatches `.typ` entry files to `typst compile` with structured diagnostics.
- **Desktop Editor UX (`open-latex-gui`):** Undo/Redo (`Ctrl/Cmd+Z/Y/Shift+Z`), inline Find bar (`Ctrl/Cmd+F`), and `Ctrl/Cmd+K` Command Palette.
- **Self-Healing Agent Loop:** `Fix` / `Fix Latest` buttons in Problems tab sending error + ±10 lines of context straight to the active embedded terminal (or clipboard).
- **One-Click Snapshot Rollback:** Scrollable Snapshots tab with `Revert Latest` button.
- **Complete Docs & Website Polish:** Added `website/docs.html`, full feature-matrix `README.md`, updated `website/assets/architecture.svg`, `benchmarks.svg`, `og-card.svg`, and cache-busted tab favicon.

## [0.6.0] — 2026-12-15
### Added
- **Unified Brand & Design Token System:** Single source of truth in `design/tokens.json` + `design/generate.py` emitting `web/tokens.css`, `website/tokens.css`, and `crates/open-latex-gui/src/theme.rs` (**Obsidian Ink** dark, **Vellum** warm paper light, **Vermilion Ink** `#E85D3F`).
- **Flagship Website Redesign:** Obsidian Dark default with persistent Vellum Light toggle, hairline 1px borders, mobile-first zero-overflow layout, and stacked mobile download cards.
- **Brand-Matched Assets:** New Obsidian + Vermilion fountain-pen nib app icon, Swiss editorial fine-press poster, fresh live Web Studio screenshot, and animated `docs/architecture.svg` & `docs/benchmarks.svg`.
- **`WorkspaceEngine` Event Bus:** Added `src/engine.rs` (`FileChanged`, `CompileStarted`, `CompileFinished`, `SnapshotCreated`, `ProjectSwitched`, `AgentStatus`) and wired into `src/server/`.
- **Copyable & Clickable Diagnostics (`open-latex-gui`):** Scrollable **Problems** tab with per-row `Copy`, `Copy All`, `Copy Log`, and click-to-jump `file:line` badges.
- **Changelog & Animated Docs:** Added `CHANGELOG.md`, animated SVG architecture & benchmark graphics, and refreshed `README.md`.

### Fixed
- **PDF Zoom in `open-latex-gui`:** Fixed `-`/`+` zoom being visually locked by `.size_full()`/`.overflow_hidden()`; added real scaled sheet dimensions, clickable percentage reset badge, scrollable viewport, and `Ctrl + Mouse Wheel` zoom (`50%`–`350%`).
- **GitHub Pages Workflow:** Split `pages.yml` into `build` and `deploy` jobs to prevent intermittent `Found 0 artifact(s)` race conditions.

## [0.5.0] — 2026-12-15
### Added
- **Live Debounced Auto-Save & Auto-Compile** (650 ms) in `open-latex-gui`.
- **SyncTeX Click-to-Line** inside the `hayro` PDF viewer (32 click bands mapped to `.synctex.gz`).
- **Desktop Editor Polish:** LaTeX syntax highlighting, click-to-position cursor, `Shift+Arrow` selection, and `Ctrl/Cmd+A/C/X/V` clipboard support.
- **Modular Refactor:** Split `src/server.rs` → `src/server/` (5 files) and `crates/open-latex-gui/src/main.rs` → 7 cohesive modules.

### Fixed
- Restored `#[derive(Clone, Copy, PartialEq, Eq)]` on `BottomTab` after module extraction.

## [0.4.0] — 2026-12-15
### Added
- **Editable Desktop Buffer** (removed 55-line truncation, added cursor, scroll, dirty indicator, `Ctrl+S` save).
- **Dynamic PTY Resize** wired to `AlacrittySession::resize(cols, rows)`.
- **CI, License & Security:** Added MIT `LICENSE`, `.github/workflows/ci.yml`, Cargo metadata, `.sha256` release checksums, and checksum verification in `install.sh` / `install.ps1`.
- **Core Hardening & Tests:** Eliminated runtime `.unwrap()` calls across `src/server.rs`, `src/mcp.rs`, and `src/mcp_install.rs`; expanded test suite to 15+ unit tests.

## [0.3.1] — 2026-12-15
### Added
- Auto-deploy `website/` to GitHub Pages via `.github/workflows/pages.yml`.
- Direct raw `.exe` release artifact for Windows `open-latex-gui`.

### Fixed
- Replaced queued `macos-13` runner with `macos-latest` for both Apple Silicon and Intel release targets.

## [0.3.0] — 2026-12-15
### Added
- Pure-Rust native desktop app (`open-latex-gui`) powered by `gpui-kit 1.0`, `hayro` PDF viewer, `alacritty_terminal`, custom frameless TitleBar, and embedded Windows `.ico`.
- `build-gui` matrix job in `.github/workflows/release.yml`.

### Fixed
- Rapid consecutive snapshot ID collision (`%6f` microseconds) in `src/snapshots.rs`.

## [0.2.0] — 2026-12-14
### Added
- Snapshot LCS diff viewer, Git history tab, and live multi-project switcher (`~/.open-latex/recent.json`).
- Native pure-Rust `.synctex.gz` parser (`flate2`) and vendored KaTeX `.woff2` glyph fonts.

## [0.1.0] — 2026-12-14
### Added
- Initial release: Tectonic compilation, PDF.js preview, KaTeX, embedded xterm.js terminal, PDF-to-LaTeX visual cloning, and 10 stdio MCP tools.
