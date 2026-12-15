<p align="center">
  <img src="docs/banner.svg" alt="OPEN-LATEX Banner" width="100%" />
</p>

<p align="center">
  A fast, local-first LaTeX studio built in <strong>Rust</strong> — available as a <strong>native pure-Rust Desktop App (GPUI)</strong>, a <strong>live local Web Studio</strong>, and a <strong>CLI + MCP server</strong> for any local coding agent.
</p>

<p align="center">
  <img src="docs/app-screenshot.png" alt="open-latex live studio screenshot showing syntax-highlighted LaTeX editor and PDF.js resume preview" width="100%" />
</p>

<p align="center">
  <sub>Real screenshot of <code>open-latex serve</code> running locally — <code>Typeset cleanly in 657 ms (tectonic)</code> with zero CDN requests.</sub>
</p>

<p align="center">
  <a href="https://vesperakshay.github.io/open-latex/"><strong>Website</strong></a> ·
  <a href="https://github.com/VesperAkshay/open-latex/releases/tag/v0.6.0"><strong>Download v0.6.0</strong></a> ·
  <a href="https://vesperakshay.github.io/open-latex/downloads.html"><strong>All Platforms</strong></a> ·
  <a href="https://vesperakshay.github.io/open-latex/terms.html"><strong>Terms &amp; Privacy</strong></a>
</p>

## Architecture

<p align="center">
  <img src="docs/workflow.svg" alt="open-latex architecture and agent workflow diagram" width="100%" />
</p>

## Two Ways to Run

- **Native Desktop App (`open-latex-gui`)** — 100% pure Rust (zero WebView/Electron/Node.js) powered by **GPUI (`0.3.0`) + `gpui-component` (`1.0.0`)**:
  - Custom frameless dark IDE TitleBar (app icon, title, description, project badge, OS minimize/maximize/close, taskbar tooltip & embedded Windows `.ico`).
  - **Tiered dark Antigravity-inspired design** on a strict 4pt/8pt spatial grid.
  - **Smoothly resizable** Explorer, Editor, Preview, and bottom panels (`h_resizable` / `v_resizable`).
  - **Built-in pure-Rust PDF viewer (`hayro`)** — page navigation, zoom, and auto-refresh on compile (no Poppler or external viewer needed).
  - **Real embedded terminal (`alacritty_terminal`)** — same pure-Rust terminal engine as Zed & Alacritty (16/256/TrueColor ANSI, bold, inverse video, alternate screen buffer, block cursor, scrollback) to run `agy`, `claude`, `codex`, `gemini`, `opencode`, `aider`, or your shell right inside the app, plus a **`Pop Out`** button for a separate OS window.
  - **One-click `Install MCP`** button right inside the Terminal tab.
- **CLI + Local Web Studio (`open-latex`)** — self-contained single Rust binary with offline vendored `PDF.js`, `KaTeX` (all 20 `.woff2` fonts), `xterm.js`, local fonts, native `.synctex.gz` parser, snapshot LCS diffing, Git history tab, live multi-project switcher, and 10 stdio MCP tools.

## Features

- **100% Offline Single Rust Binary** — `axum` + `tokio` + `notify` file watcher + embedded web UI with locally bundled `Plus Jakarta Sans`, `JetBrains Mono`, `pdfjs-dist`, `katex` (JS, CSS & all 20 `.woff2` glyph fonts), and `xterm.js` (zero external CDN requests, no Node.js or Python runtime required).
- **Fast local compilation via Tectonic** — `open-latex setup` auto-downloads Tectonic on **Windows, Linux, and macOS** (~20 MB instead of a 4+ GB TeX Live install). Run `open-latex warmup` (or click **`Cache .sty`**) once to pre-cache common packages for **~0.5 s** warm compiles. Also detects system `pdflatex` / `xelatex` / `lualatex`.
- **Full-width HiDPI PDF.js Proof Viewer + Native SyncTeX** — floating pill dock (page nav, zoom, **Fit**, download), **Expand** mode, scroll preservation across rebuilds, and **double-click any PDF page** to jump straight to the `.tex` line using the built-in pure-Rust `.synctex.gz` parser (`flate2`).
- **Authoring, File Management & Multi-Project Switcher** — syntax highlighting, `\` + dynamic `\ref`/`\cite` autocomplete, instant KaTeX math preview bar, **`+ New`**, **`↑ Img`** upload into `figures/`, safe delete with auto-snapshots, **Templates** picker (`resume`, `paper`, `math`, `minimal`), **Light / Dark** theme toggle, and a **Recent Projects** switcher (click the project badge in the top bar to switch folders live without restarting the server).
- **Snapshot Diffing & Git History Panel** — automatic snapshots on every save/delete/agent edit, a **Diff** modal showing line-by-line `+`/`-` changes before restoring, and a **Git** tab showing the current branch, uncommitted files, and recent commits.
- **PDF-to-LaTeX Cloning & Multi-Page Visual Diff** — upload any reference PDF, compare side-by-side or with an opacity overlay, remove cleanly with **`✕ Ref`**, run multi-page pixel diff (`open-latex diff` / **Diff** modal with red-highlighted BMP image), and clone using your **local CLI coding agent** (default, zero API keys!) or optional **BYO Vision API** (`gemini`, `anthropic`, `openai`).
- **First-Class Local Coding Agent Integration**:
  - **Embedded Terminal / Agent panel** (`portable-pty` + `xterm.js` — ConPTY on Windows, `forkpty` on macOS/Linux) to run `claude`, `agy`, `codex`, `gemini`, `opencode`, `aider`, or a default shell right inside the UI.
  - **One-click MCP setup** via the **Agents** modal or `open-latex mcp-install --target all|claude|cursor|antigravity`.
  - **10 built-in stdio MCP tools:** `list_files`, `read_file`, `write_file`, `compile_project`, `get_diagnostics`, `import_pdf`, `read_pdf_page_image`, `compare_with_reference_pdf`, `list_snapshots`, `restore_snapshot`.
  - Clean filtered file explorer (hides `.mcp.json`, dotfiles, `AGENTS.md`, and build noise) with live hot-reload badges.

## One-Command Install

### Windows (PowerShell)
```powershell
irm https://raw.githubusercontent.com/VesperAkshay/open-latex/main/install.ps1 | iex
```

### Linux / macOS
```bash
curl -fsSL https://raw.githubusercontent.com/VesperAkshay/open-latex/main/install.sh | sh
```

### Build from Source (Cargo)
```bash
cargo install --path . --force
open-latex setup
open-latex warmup
open-latex doctor
```

> **Optional (`poppler`):** Install `poppler` for PDF-to-PNG rendering, visual diff scoring, and the `read_pdf_page_image` MCP tool (`winget install oschwartz10612.Poppler` on Windows, `brew install poppler` on macOS, `sudo apt install poppler-utils` on Linux).

## Usage

```bash
# Create a new project from a template (resume, paper, math, minimal)
open-latex init my-resume --template resume
cd my-resume

# Launch the live local web studio (auto-opens browser)
open-latex serve

# Launch the pure-Rust native GPUI desktop app
cargo run -p open-latex-gui -- path/to/your-project

# Compile from CLI (JSON-friendly for coding agents)
open-latex build --json

# Stage a reference PDF to clone
open-latex import path/to/sample.pdf

# Compare compiled PDF against reference PDF (outputs similarity + BMP diff image)
open-latex diff .open-latex/import/reference.pdf build/main.pdf --page 1 --out diff.bmp --json

# Install MCP config for Claude Code, Cursor, and Antigravity
open-latex mcp-install --target all
```

## Website (GitHub Pages)

The self-contained static product site lives in [website/](website/) (Home, Downloads, Terms & Privacy, branded loading screen, poster, real app screenshot, and local fonts).

1. Go to **GitHub → Settings → Pages**.
2. Under **Build and deployment → Source**, select **GitHub Actions**.
3. Push to `main` — [.github/workflows/pages.yml](.github/workflows/pages.yml) deploys `website/` automatically to **`https://vesperakshay.github.io/open-latex/`**.

## Development

```bash
cargo test
cargo build --release
```

Tagging a release (`git tag v0.6.0 && git push origin v0.6.0`) triggers [.github/workflows/release.yml](.github/workflows/release.yml) to build and publish **both** `open-latex` (CLI + Web Studio) and `open-latex-gui` (direct Windows `.exe` + macOS/Linux `.tar.gz` archives).

## Poster

<p align="center">
  <img src="docs/open-latex-poster.jpg" alt="OPEN-LATEX Poster" width="360" />
</p>
