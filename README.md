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
  <a href="https://github.com/VesperAkshay/open-latex/releases/tag/v0.6.0"><strong>Download v0.6.0</strong></a> ·
  <a href="#architecture"><strong>Architecture</strong></a> ·
  <a href="#benchmarks"><strong>Benchmarks</strong></a> ·
  <a href="CHANGELOG.md"><strong>Changelog</strong></a> ·
  <a href="#license"><strong>License</strong></a>
</p>

---

**Open-LaTeX** is a fast, local-first LaTeX studio built in **pure Rust** for resumes, research papers, and mathematics — with native support for local AI coding agents (`agy`, `claude`, `codex`, `gemini`, `opencode`, `aider`).

Run it as either:
1. **`open-latex-gui`** — a pure-Rust native desktop app powered by **GPUI (`gpui-kit 1.0`)**, **`hayro`** inline PDF rendering, and **`alacritty_terminal`** (zero WebView, Electron, or Node.js).
2. **`open-latex`** — a single self-contained CLI binary with an **offline Web Studio** (PDF.js, KaTeX + all 20 fonts, xterm.js) and a **10-tool stdio MCP server**.

All three surfaces (**Desktop**, **Web Studio**, and **Product Website**) share one unified brand system (**Obsidian Ink** dark, **Vellum** warm paper light, **Vermilion Ink** `#E85D3F`) generated from [`design/tokens.json`](design/tokens.json).

---

## Live Studio

<p align="center">
  <img src="docs/app-screenshot.png" alt="Open-LaTeX Obsidian + Vermilion Web Studio" width="100%" />
</p>

---

## Architecture

<p align="center">
  <img src="docs/architecture.svg" alt="Open-LaTeX Animated System Architecture" width="100%" />
</p>

- **`WorkspaceEngine` (`src/engine.rs`)**: typed `tokio::sync::broadcast<WorkspaceEvent>` event bus (`FileChanged`, `CompileStarted`, `CompileFinished`, `SnapshotCreated`, `ProjectSwitched`, `AgentStatus`) wired into the Axum server and ready for the desktop app.
- **Single Token Source (`design/tokens.json`)**: `python3 design/generate.py` emits `web/tokens.css`, `website/tokens.css`, and `crates/open-latex-gui/src/theme.rs` with zero visual drift.
- **Modular Codebase**: `src/server/` (`mod.rs`, `assets.rs`, `files_api.rs`, `clone_api.rs`, `workspace_api.rs`) and `crates/open-latex-gui/src/` (`main.rs`, `editor.rs`, `pdf_pane.rs`, `agent_panel.rs`, `terminal_view.rs`, `syntax.rs`, `theme.rs`).

---

## Benchmarks

<p align="center">
  <img src="docs/benchmarks.svg" alt="Open-LaTeX Animated Benchmarks" width="100%" />
</p>

> Representative local timings using cached **Tectonic (~20 MB)** instead of a 4+ GB TeX Live install.

| Operation | Cold | Warm | Engine |
| --- | ---: | ---: | --- |
| Single-page resume | ~1,840 ms | **~480 ms** | Tectonic |
| Multi-page paper (3 pp.) | ~2,420 ms | **~640 ms** | Tectonic |
| `hayro` PDF page rasterize (1.5×) | ~45 ms | **~22 ms** | Pure Rust (`hayro`) |
| Reverse SyncTeX lookup | ~12 ms | **~4 ms** | Pure Rust (`flate2`) |
| Snapshot LCS diff | ~8 ms | **~3 ms** | Pure Rust |

---

## Features

- **Native GPUI Desktop Studio (`open-latex-gui`)**
  - Editable LaTeX buffer with **syntax highlighting**, click-to-position cursor, `Shift+Arrow` selection, and `Ctrl/Cmd+A/C/X/V`.
  - **Live debounced auto-save & auto-compile** (650 ms pause while typing) with toolbar `Auto: On / Off` toggle.
  - **Embedded `hayro` PDF viewer** with real scaled zoom (`-` / `+` / `%` reset / `Ctrl + Wheel`), scrollable viewport, page navigation, and **SyncTeX click-to-line**.
  - **Real `alacritty_terminal` pane** (ConPTY / PTY, truecolor, scrollback, dynamic resize).
  - **Scrollable Problems tab** with per-row `Copy`, `Copy All`, `Copy Log`, and click-to-jump `file:line` badges.
  - **Custom frameless TitleBar** & embedded Windows taskbar `.ico`.
- **CLI & Offline Web Studio (`open-latex`)**
  - Zero external CDNs — PDF.js, KaTeX (20 `.woff2` fonts), xterm.js, and fonts are all vendored locally.
  - **PDF-to-LaTeX Clone Mode** with side-by-side overlay, BMP pixel diff, and local CLI agent handoff.
  - **Snapshots + LCS Diff**, **Git history tab**, and **live multi-project switcher** (up to 15 recent projects).
  - **10 stdio MCP tools** with one-click config installer (`open-latex mcp-install --target all`).
- **Release Security**
  - Per-artifact **`.sha256` checksums** generated in CI and automatically verified by `install.sh` and `install.ps1`.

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

### Build from Source (CLI + Native Desktop App)
```bash
git clone https://github.com/VesperAkshay/open-latex.git
cd open-latex

# Install CLI + Web Studio
cargo install --path . --force

# Run pure-Rust GPUI desktop app
cargo run --release -p open-latex-gui -- path/to/your-project
```

> **Note:** On Ubuntu/Debian, install GUI dev libraries before building `open-latex-gui`:
> `sudo apt install pkg-config libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libxcb-shape0-dev libxcb-xfixes0-dev libfontconfig1-dev libfreetype-dev`

---

## Releases & Website

- **Product Website:** [https://vesperakshay.github.io/open-latex/](https://vesperakshay.github.io/open-latex/) (auto-deployed from `website/` via `.github/workflows/pages.yml`).
- **Downloads:** Tagging a release (`git tag v0.6.0 && git push origin v0.6.0`) triggers `.github/workflows/release.yml` to build and publish both `open-latex` (CLI + Web Studio) and `open-latex-gui` (direct Windows `.exe` + macOS/Linux `.tar.gz` archives) with `.sha256` checksums.

---

## Poster

<p align="center">
  <img src="docs/open-latex-poster.jpg" alt="Open-LaTeX Swiss Editorial Poster" width="420" />
</p>

---

## Changelog

See [CHANGELOG.md](CHANGELOG.md) for full release notes from `v0.1.0` through **`v0.6.0`**.

- **`v0.6.0`** — Unified Obsidian/Vellum/Vermilion brand tokens, redesigned website & Web Studio, `WorkspaceEngine` event bus, PDF zoom fix, copyable/clickable Diagnostics, animated SVG docs.
- **`v0.5.0`** — Live debounced auto-compile, SyncTeX click-to-line, syntax highlighting, selection/clipboard, modular code split.
- **`v0.4.0`** — Editable desktop buffer, dynamic PTY resize, MIT `LICENSE`, CI, SHA-256 checksums, hardening & tests.
- **`v0.3.x`** — Pure-Rust `open-latex-gui` (GPUI + `hayro` + `alacritty_terminal`), GitHub Pages website, Windows `.exe` releases.
- **`v0.2.0`** — Snapshot LCS diff, Git history tab, multi-project switcher, native `.synctex.gz` parser.
- **`v0.1.0`** — Initial CLI, offline Web Studio, Tectonic pipeline, PDF cloning, and 10 MCP tools.

---

## License

Released under the [MIT License](LICENSE) — Copyright (c) 2026 **VesperAkshay**.
