# AGENTS.md — open-latex-project

This is an **open-latex** project. All `.tex` files are plain files on disk and auto-reload in the live browser editor whenever edited.

## Quick Commands

- Compile project (JSON output):
  ```bash
  open-latex build --json
  ```
- Inspect current errors or compile status:
  ```bash
  open-latex build --json
  ```
- Render a PDF page to PNG for visual inspection:
  ```bash
  open-latex render --page 1 --out .open-latex/preview-page-1.png
  ```
- Import a reference PDF for layout cloning (Agent Handoff mode):
  ```bash
  open-latex import <path/to/reference.pdf>
  ```
- Check compiler & environment health:
  ```bash
  open-latex doctor
  ```

## Project Layout

- `main.tex` — entry point LaTeX document (default engine: `auto`)
- `sections/` — optional modular sections
- `figures/` — images and extracted PDF figures
- `references.bib` — BibTeX bibliography
- `build/main.pdf` — compiled PDF output
- `.open-latex/import/` — staged reference PDF pages & layout metadata for PDF cloning

## MCP Server

Local coding agents supporting MCP (Claude Code, Antigravity, Cursor, etc.) can run:
```bash
open-latex mcp --project .
```
Tools exposed: `list_files`, `read_file`, `write_file`, `compile_project`, `get_diagnostics`, `import_pdf`.

## Editing Guidelines

- Keep `main.tex` self-contained or use `\input{sections/...}`.
- Always run `open-latex build --json` after edits and fix any reported errors.
- Avoid introducing unnecessary heavy packages unless needed.
