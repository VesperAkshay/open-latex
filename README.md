# open-latex

A fast, local-first LaTeX studio built in **Rust** for resumes, papers, and mathematical equations — with **PDF-to-LaTeX visual cloning**, an **embedded coding-agent terminal**, and **built-in MCP support** for any local coding agent (Antigravity CLI, Claude Code, Codex, Cursor, etc.).

## Features

- **Single self-contained Rust binary** — `axum` + `tokio` + `notify` file watcher + embedded web UI + locally bundled `Plus Jakarta Sans` and `JetBrains Mono` fonts (no Node.js or Python runtime required).
- **Fast local compilation via Tectonic** — `open-latex setup` auto-downloads Tectonic on **Windows, Linux, and macOS** (~20 MB instead of a 4+ GB TeX Live install). Run `open-latex warmup` (or click **`Cache .sty`**) once to pre-cache common packages for **~0.5 s** warm compiles. Also detects system `pdflatex` / `xelatex` / `lualatex`.
- **Full-width HiDPI PDF.js Proof Viewer** — floating pill dock (page nav, zoom, **Fit**, download), **Expand** mode, scroll preservation across rebuilds, and **double-click any PDF page** to jump to the corresponding `.tex` line (`synctex` or proportional fallback).
- **Authoring & File Management** — syntax highlighting, `\` + dynamic `\ref`/`\cite` autocomplete, instant KaTeX math preview bar, **`+ New`**, **`↑ Img`** upload into `figures/`, safe delete with auto-snapshots, **Templates** picker (`resume`, `paper`, `math`, `minimal`), and **Light / Dark** theme toggle.
- **PDF-to-LaTeX Cloning & Multi-Page Visual Diff** — upload any reference PDF, compare side-by-side or with an opacity overlay, remove cleanly with **`✕ Ref`**, run multi-page pixel diff (`open-latex diff` / **Diff** modal with red-highlighted BMP image), and clone using your **local CLI coding agent** (default, zero API keys!) or optional **BYO Vision API** (`gemini`, `anthropic`, `openai`).
- **First-Class Local Coding Agent Integration**:
  - **Embedded Terminal / Agent panel** (`portable-pty` + `xterm.js` — ConPTY on Windows, `forkpty` on macOS/Linux) to run `claude`, `agy`, `codex`, `gemini`, `opencode`, `aider`, or a default shell right inside the UI.
  - **One-click MCP setup** via the **Agents** modal or `open-latex mcp-install --target all|claude|cursor|antigravity`.
  - **10 built-in stdio MCP tools:** `list_files`, `read_file`, `write_file`, `compile_project`, `get_diagnostics`, `import_pdf`, `read_pdf_page_image`, `compare_with_reference_pdf`, `list_snapshots`, `restore_snapshot`.
  - Clean filtered file explorer (hides `.mcp.json`, dotfiles, `AGENTS.md`, and build noise) with live hot-reload badges and automatic **Snapshots & Restore**.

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

# Launch the live local studio (auto-opens browser)
open-latex serve

# Compile from CLI (JSON-friendly for coding agents)
open-latex build --json

# Stage a reference PDF to clone
open-latex import path/to/sample.pdf

# Compare compiled PDF against reference PDF (outputs similarity + BMP diff image)
open-latex diff .open-latex/import/reference.pdf build/main.pdf --page 1 --out diff.bmp --json

# Install MCP config for Claude Code, Cursor, and Antigravity
open-latex mcp-install --target all
```

## Development

```bash
cargo test
cargo build --release
```

Tagging a release (`git tag v0.1.0 && git push origin v0.1.0`) triggers [.github/workflows/release.yml](.github/workflows/release.yml) to build and publish precompiled binaries for Windows (`x86_64`), Linux (`x86_64`), and macOS (`arm64` / `x86_64`).
