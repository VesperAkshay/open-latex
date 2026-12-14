# open-latex

A fast, local-first LaTeX editor built in **Rust** for resumes, papers, and mathematical equations — with **PDF-to-LaTeX visual cloning handoff** and **native integration for any local coding agent** (Antigravity CLI, Claude Code, Codex, Cursor, etc.).

## Features

- **Single fast Rust binary** with an embedded live web editor (`axum` + `notify` + WebSockets — zero Node.js or Python runtime required).
- **Fast compilation via Tectonic** (auto-downloaded into `~/.open-latex/bin/` with `open-latex setup`, ~20 MB instead of a 4+ GB TeX Live install). Also detects system `pdflatex` / `xelatex` / `lualatex` automatically.
- **Built-in templates**: `resume`, `paper`, `math`, `minimal`.
- **PDF-to-LaTeX cloning (Agent Handoff)**: upload or import any reference PDF into `.open-latex/import/`, automatically stage page PNGs & layout text (when `poppler-utils` is installed), compare side-by-side or with an opacity overlay slider, and let your local coding agent generate matching LaTeX.
- **First-class local coding agent support**:
  - Plain `.tex` files on disk with live hot-reload in the browser.
  - Auto-generated `AGENTS.md` in every project.
  - JSON-friendly CLI (`open-latex build --json`, `open-latex render`, `open-latex import --json`, `open-latex doctor --json`).
  - Built-in stdio **MCP server** (`open-latex mcp --project .`) exposing `list_files`, `read_file`, `write_file`, `compile_project`, `get_diagnostics`, and `import_pdf`.

## Quick Install

```bash
./install.sh
```

Or manually:

```bash
cargo install --path .
open-latex setup
open-latex doctor
```

## Usage

```bash
# Create a resume project
open-latex init my-resume --template resume
cd my-resume

# Launch the live local editor (auto-opens browser)
open-latex serve

# Compile from CLI (for scripts / local coding agents)
open-latex build --json

# Stage a reference PDF to clone
open-latex import path/to/sample.pdf

# Start the built-in MCP server for Claude Code / Antigravity / Cursor
open-latex mcp --project .
```
