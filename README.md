<p align="center">
  <img src="docs/banner.svg" alt="Open-LaTeX — Local-First Pure-Rust LaTeX Studio" width="100%" />
</p>

<p align="center">
  <a href="https://github.com/VesperAkshay/open-latex/releases/tag/v0.6.0"><img src="https://img.shields.io/badge/release-v0.6.0-E85D3F?style=flat-square" alt="Release v0.6.0" /></a>
  <a href="https://github.com/VesperAkshay/open-latex/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/VesperAkshay/open-latex/ci.yml?branch=main&style=flat-square&label=CI" alt="CI Status" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-2EC486?style=flat-square" alt="MIT License" /></a>
  <img src="https://img.shields.io/badge/rust-pure%20core%20%2B%20GPUI-ECEEF2?style=flat-square&logo=rust&logoColor=0E0F12" alt="Pure Rust" />
</p>

<p align="center">
  <a href="https://vesperakshay.github.io/open-latex/"><strong>Website</strong></a> ·
  <a href="https://vesperakshay.github.io/open-latex/docs.html"><strong>Docs</strong></a> ·
  <a href="https://github.com/VesperAkshay/open-latex/releases/tag/v0.6.0"><strong>Downloads</strong></a> ·
  <a href="#architecture"><strong>Architecture</strong></a> ·
  <a href="#benchmarks"><strong>Benchmarks</strong></a> ·
  <a href="CHANGELOG.md"><strong>Changelog</strong></a> ·
  <a href="#license"><strong>License</strong></a>
</p>

---

**Open-LaTeX** is a fast, local-first typesetting studio built in **pure Rust** for resumes, research papers, and mathematics — with native control for any local AI coding agent (`agy`, `claude`, `codex`, `gemini`, `opencode`, `aider`).

Run it as either:
1. **`open-latex-gui`** — a pure-Rust native desktop app powered by **GPUI (`gpui-kit 1.0`)**, **`hayro`** inline PDF rendering, and **`alacritty_terminal`** (zero WebView, Electron, or Node.js).
2. **`open-latex`** — a single self-contained CLI binary with an **offline Web Studio** (PDF.js, KaTeX + all 20 `.woff2` fonts, xterm.js) and a **10-tool stdio MCP server**.

All surfaces (**Desktop**, **Web Studio**, and **Product Website**) share one unified brand (**Obsidian Ink** dark, **Vellum** warm paper light, **Vermilion Ink** `#E85D3F`) generated from [`design/tokens.json`](design/tokens.json).

---

## Live Studio

<p align="center">
  <img src="docs/app-screenshot.png" alt="Open-LaTeX Obsidian + Vermilion Web Studio" width="100%" />
</p>

---

## Complete Feature Matrix (v0.1 → Latest)

### Native Desktop App (`open-latex-gui`)
- **Pure-Rust GPUI Interface:** Custom frameless TitleBar, OS window controls, embedded Windows `.ico` taskbar icon (`build.rs`), and freely resizable split panes (`h_resizable` / `v_resizable`).
- **Editable LaTeX Buffer:** Full-file scrolling (no truncation), live syntax highlighting (`\commands`, `% comments`, `$math$`, `{}`/`[]`, `&`/`~`), click-to-position cursor, `Shift+Arrow` selection, and `Ctrl/Cmd+A/C/X/V`.
- **Undo / Redo:** `Ctrl/Cmd+Z`, `Ctrl/Cmd+Y`, and `Ctrl/Cmd+Shift+Z` (100-entry history stack).
- **Inline Find Bar:** `Ctrl/Cmd+F` with live match count, `Prev`/`Next`, `Enter`/`Shift+Enter`, and `Esc`.
- **Command Palette:** `Ctrl/Cmd+K` quick launcher (`Compile`, `Save File`, `Toggle Auto-Compile`, `Toggle Find`, `Fix Latest Error`, `Install MCP`, `Start Terminal`).
- **Live Auto-Save & Auto-Compile:** 650 ms debounced save + compile as you type with toolbar `Auto: On / Off` toggle.
- **Embedded `hayro` PDF Viewer:** Real scaled zoom (`-` / `+` / `%` reset / `Ctrl + Mouse Wheel`, `50%`–`350%`), scrollable viewport, page navigation, and **SyncTeX click-to-line** (32 mapped bands).
- **Real `alacritty_terminal` Pane:** Truecolor PTY / Windows ConPTY, alternate screen buffer, 5,000-line scrollback, dynamic resize, and `Pop Out` external terminal launcher.
- **Self-Healing Problems Tab:** Scrollable full diagnostics list with `ERR`/`WARN` badges, click-to-jump `file:line`, per-row **`Copy`**, **`Copy All`**, **`Copy Log`**, and one-click **`Fix`** / **`Fix Latest`** (drops error + ±10 lines of source context straight into the running agent terminal or clipboard).
- **Snapshots Tab:** Scrollable revision list (up to 20) with one-click **`Revert Latest`**.

### Core Engine, CLI & Offline Web Studio (`open-latex`)
- **Dual Compilation Pipeline:**
  - **Tectonic (~20 MB)** auto-installed via `open-latex setup`, with `warmup` package pre-caching (~0.5 s warm builds), plus fallback support for `pdflatex`, `xelatex`, and `lualatex`.
  - **Optional Typst Engine (`.typ`):** Automatically dispatches `.typ` entry files to `typst compile` with structured error/warning parsing (`src/compiler.rs`).
- **Pure-Rust BibTeX Parser (`src/bibtex.rs`):** Parses `.bib` entries (nested braces, quoted/bare values, multiline fields), extracts `\cite`/`\citep`/`\citet` keys, and flags undefined citations.
- **Native SyncTeX Parser (`src/synctex.rs`):** Pure-Rust `flate2` `.synctex.gz` reverse lookup with zero external CLI required.
- **PDF-to-LaTeX Clone Mode:** Side-by-side reference PDF upload/compare, visual similarity score, highlighted BMP pixel diff (`src/diff_pdf.rs`), and local CLI agent handoff (`src/clone_pdf.rs`).
- **Snapshots, LCS Diff & Git History (`src/snapshots.rs`):** Automatic timestamped backups (microsecond IDs), line-by-line LCS diff viewer, safe rollback, and Git branch/commit tab.
- **Live Multi-Project Switcher (`src/recent.rs`):** Switch between up to 15 recent projects without restarting the server.
- **`WorkspaceEngine` Event Bus (`src/engine.rs`):** Shared `tokio::sync::broadcast<WorkspaceEvent>` (`FileChanged`, `CompileStarted`, `CompileFinished`, `SnapshotCreated`, `ProjectSwitched`, `AgentStatus`) wired into the Axum server.
- **100% Offline Web Studio (`web/`):** PDF.js, KaTeX (all 20 `.woff2` glyph fonts), xterm.js, and local `Plus Jakarta Sans` + `JetBrains Mono` fonts — zero external CDNs, zero telemetry.
- **Release Security:** Per-artifact `.sha256` checksums generated in CI and automatically verified by `install.sh` and `install.ps1`.

---

## Architecture

<p align="center">
  <img src="docs/architecture.svg" alt="Open-LaTeX Animated System Architecture" width="100%" />
</p>

| Path | Responsibility |
| --- | --- |
| `design/tokens.json` + `design/generate.py` | Single token source emitting `web/tokens.css`, `website/tokens.css`, and `crates/open-latex-gui/src/theme.rs` |
| `src/engine.rs` | `WorkspaceEngine` & `WorkspaceEvent` broadcast bus |
| `src/compiler.rs` | Tectonic / LaTeX / optional Typst compilation & diagnostic parsing |
| `src/bibtex.rs` | Pure-Rust `.bib` parser & undefined citation checker |
| `src/synctex.rs` | Pure-Rust `.synctex.gz` reverse lookup |
| `src/snapshots.rs` | Microsecond snapshots, LCS diff, restore & Git history |
| `src/server/` | Modular Axum server (`mod.rs`, `assets.rs`, `files_api.rs`, `clone_api.rs`, `workspace_api.rs`) |
| `src/mcp.rs` & `src/mcp_install.rs` | 10-tool stdio MCP server & one-click config installer |
| `crates/open-latex-gui/src/` | Native GPUI desktop (`main.rs`, `editor.rs`, `pdf_pane.rs`, `agent_panel.rs`, `terminal_view.rs`, `syntax.rs`, `theme.rs`) |

---

## Benchmarks

<p align="center">
  <img src="docs/benchmarks.svg" alt="Open-LaTeX Animated Benchmarks" width="100%" />
</p>

| Operation | Cold | Warm | Engine |
| --- | ---: | ---: | --- |
| Single-page resume | ~1,840 ms | **~480 ms** | Tectonic |
| Multi-page paper (3 pp.) | ~2,420 ms | **~640 ms** | Tectonic |
| `hayro` PDF page rasterize (1.5×) | ~45 ms | **~22 ms** | Pure Rust (`hayro`) |
| Reverse SyncTeX lookup | ~12 ms | **~4 ms** | Pure Rust (`flate2`) |
| Snapshot LCS diff | ~8 ms | **~3 ms** | Pure Rust |

---

## Quick Install

### Windows (PowerShell)
```powershell
irm https://raw.githubusercontent.com/VesperAkshay/open-latex/main/install.ps1 | iex
open-latex init my-resume --template resume
cd my-resume
open-latex serve
```

### macOS / Linux
```sh
curl -fsSL https://raw.githubusercontent.com/VesperAkshay/open-latex/main/install.sh | sh
open-latex init my-paper --template paper
cd my-paper
open-latex serve
```

### Build from Source (CLI + Desktop GUI)
```bash
git clone https://github.com/VesperAkshay/open-latex.git
cd open-latex

# Install CLI + Web Studio
cargo install --path . --force

# Run pure-Rust GPUI desktop app
cargo run --release -p open-latex-gui -- path/to/your-project
```

> **Linux GUI dependencies (Ubuntu/Debian):**
> `sudo apt install pkg-config libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libxcb-shape0-dev libxcb-xfixes0-dev libfontconfig1-dev libfreetype-dev`

---

## CLI & MCP Reference

| Command | Description |
| --- | --- |
| `open-latex init <dir> --template <resume\|paper\|math>` | Scaffold a new project with `AGENTS.md` |
| `open-latex serve [dir] --port 8787` | Launch offline Web Studio + live file watcher |
| `open-latex build --json` | Compile and emit structured JSON diagnostics |
| `open-latex setup` / `open-latex warmup` / `open-latex doctor` | Install Tectonic, pre-cache `.sty` packages, check tools |
| `open-latex render --page 1 --out preview.png` | Render a PDF page via Poppler for visual inspection |
| `open-latex diff <ref.pdf> <out.pdf>` | Score visual similarity and write highlighted BMP diff |
| `open-latex import <reference.pdf>` | Stage a reference PDF for agent-assisted cloning |
| `open-latex mcp --project .` | Run stdio MCP server (10 tools for local agents) |
| `open-latex mcp-install --target all` | Auto-configure Claude Code, Cursor, Antigravity, etc. |

---

## Desktop Keyboard Shortcuts (`open-latex-gui`)

| Shortcut | Action |
| --- | --- |
| `Ctrl/Cmd + S` | Save file (auto-compiles if `Auto: On`) |
| `Ctrl/Cmd + Z` | Undo |
| `Ctrl/Cmd + Y` / `Ctrl/Cmd + Shift + Z` | Redo |
| `Ctrl/Cmd + F` | Toggle inline Find bar (`Enter` / `Shift+Enter` to jump) |
| `Ctrl/Cmd + K` | Open Command Palette |
| `Ctrl/Cmd + A / C / X / V` | Select All / Copy / Cut / Paste |
| `Shift + Arrows / Home / End` | Extend text selection |
| `Ctrl/Cmd + Mouse Wheel` | Zoom PDF (`50%`–`350%`) |

---

## Poster

<p align="center">
  <img src="docs/open-latex-poster.jpg" alt="Open-LaTeX Swiss Editorial Poster" width="420" />
</p>

---

## Changelog & Documentation

- Full release history: [CHANGELOG.md](CHANGELOG.md) (`v0.1.0` → `v0.6.0`+)
- Interactive product docs: [https://vesperakshay.github.io/open-latex/docs.html](https://vesperakshay.github.io/open-latex/docs.html)
- Website: [https://vesperakshay.github.io/open-latex/](https://vesperakshay.github.io/open-latex/)

---

## License

Released under the [MIT License](LICENSE) — Copyright (c) 2026 **VesperAkshay**.
