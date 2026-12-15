use open_latex::{clone_pdf, compiler, diff_pdf, mcp, mcp_install, project, server, templates};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "open-latex",
    version,
    about = "Fast local LaTeX editor with Tectonic compilation, PDF-to-LaTeX cloning handoff, and native local coding agent support (CLI + MCP)."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Initialize a new LaTeX project from a built-in template
    Init {
        /// Target directory for the project
        dir: PathBuf,
        /// Template name (resume, paper, math, minimal)
        #[arg(short, long, default_value = "resume")]
        template: String,
        /// Preferred LaTeX engine (auto, tectonic, pdflatex, xelatex, lualatex)
        #[arg(short, long, default_value = "auto")]
        engine: String,
    },
    /// Start the local web editor and live file watcher
    Serve {
        /// Project directory (defaults to current directory)
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Host to bind to
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Port to bind to
        #[arg(short, long, default_value_t = 7777)]
        port: u16,
        /// Preferred LaTeX engine (auto, tectonic, pdflatex, xelatex, lualatex)
        #[arg(short, long, default_value = "auto")]
        engine: String,
        /// Do not auto-open the browser
        #[arg(long)]
        no_open: bool,
    },
    /// Compile the LaTeX project and print diagnostics (JSON-friendly for agents)
    Build {
        /// Project directory (defaults to current directory)
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Main .tex file (auto-detected if omitted)
        #[arg(short, long)]
        main: Option<String>,
        /// Preferred LaTeX engine (auto, tectonic, pdflatex, xelatex, lualatex)
        #[arg(short, long, default_value = "auto")]
        engine: String,
        /// Emit structured JSON output
        #[arg(long)]
        json: bool,
    },
    /// Render a page of the compiled PDF to PNG (for agent visual inspection)
    Render {
        /// Project directory
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Page number (1-indexed)
        #[arg(short, long, default_value_t = 1)]
        page: u32,
        /// Output PNG path
        #[arg(short, long, default_value = ".open-latex/preview-page-1.png")]
        out: PathBuf,
    },
    /// Import a reference PDF for PDF-to-LaTeX cloning (Agent Handoff mode)
    Import {
        /// Path to the reference PDF to clone
        pdf: PathBuf,
        /// Project directory (defaults to current directory)
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Emit structured JSON output
        #[arg(long)]
        json: bool,
    },
    /// Run the built-in stdio MCP server for local coding agents (Antigravity, Claude Code, Cursor)
    Mcp {
        /// Project directory
        #[arg(short, long, default_value = ".")]
        project: PathBuf,
        /// Preferred LaTeX engine
        #[arg(short, long, default_value = "auto")]
        engine: String,
    },
    /// Visually compare two PDFs and compute similarity + diff image
    Diff {
        /// Reference PDF path
        reference: PathBuf,
        /// Candidate (compiled) PDF path
        candidate: PathBuf,
        /// Page number (1-indexed)
        #[arg(short, long, default_value_t = 1)]
        page: u32,
        /// Optional output path for red-highlighted diff PPM image
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Emit structured JSON output
        #[arg(long)]
        json: bool,
    },
    /// Print or install MCP config for Claude Code, Cursor, or Antigravity
    McpInstall {
        /// Target agent (all, claude, cursor, antigravity)
        #[arg(short, long, default_value = "all")]
        target: String,
        /// Project directory
        #[arg(short, long, default_value = ".")]
        project: PathBuf,
        /// Only print the JSON snippet without writing config files
        #[arg(long)]
        print: bool,
    },
    /// Download and install Tectonic into ~/.open-latex/bin/
    Setup,
    /// Pre-cache common LaTeX .sty packages once (for fast ~0.5s offline compiles)
    Warmup,
    /// Check available LaTeX engines and PDF utilities
    Doctor {
        /// Emit structured JSON output
        #[arg(long)]
        json: bool,
    },
    /// List built-in LaTeX templates
    Templates,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();

    let cli = Cli::parse();

    match cli.command {
        Some(Commands::Init {
            dir,
            template,
            engine,
        }) => {
            project::init_project(&dir, &template, &engine)?;
            println!(
                "Initialized open-latex project ({template}) in {}",
                dir.display()
            );
            println!("Next steps:");
            println!("  cd {}", dir.display());
            println!("  open-latex serve");
        }
        Some(Commands::Serve {
            dir,
            host,
            port,
            engine,
            no_open,
        }) => {
            if !dir.join("main.tex").exists() {
                // Ensure basic directories exist without overwriting existing files
                let _ = project::init_project(&dir, "minimal", &engine);
            }
            server::run_server(dir, &host, port, &engine, !no_open).await?;
        }
        None => {
            let dir = PathBuf::from(".");
            if !dir.join("main.tex").exists() {
                let _ = project::init_project(&dir, "minimal", "auto");
            }
            server::run_server(dir, "127.0.0.1", 7777, "auto", true).await?;
        }
        Some(Commands::Build {
            dir,
            main,
            engine,
            json,
        }) => {
            let result = compiler::compile_project(&dir, main.as_deref(), &engine);
            if json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if result.ok {
                println!(
                    "OK ({}, {} ms) -> {}",
                    result.engine,
                    result.duration_ms,
                    result.pdf_path.as_deref().unwrap_or("build/main.pdf")
                );
            } else {
                eprintln!("FAILED ({}, {} ms)", result.engine, result.duration_ms);
                for d in &result.diagnostics {
                    let loc = match (&d.file, d.line) {
                        (Some(f), Some(l)) => format!("{f}:{l}: "),
                        (Some(f), None) => format!("{f}: "),
                        _ => String::new(),
                    };
                    eprintln!("  [{}] {loc}{}", d.severity, d.message);
                }
                if result.diagnostics.is_empty() && !result.log_tail.is_empty() {
                    eprintln!("{}", result.log_tail);
                }
            }
            if !result.ok {
                std::process::exit(1);
            }
        }
        Some(Commands::Render { dir, page, out }) => {
            let main = project::find_main_tex(&dir);
            let pdf = project::output_pdf_path(&dir, &main);
            if !pdf.exists() {
                anyhow::bail!(
                    "Compiled PDF not found at {}. Run `open-latex build` first.",
                    pdf.display()
                );
            }
            let out_path = if out.is_absolute() {
                out
            } else {
                dir.join(out)
            };
            let saved = compiler::render_pdf_page(&pdf, page, &out_path)
                .context("Failed to render PDF page")?;
            println!("Rendered page {page} -> {}", saved.display());
        }
        Some(Commands::Import { pdf, dir, json }) => {
            let manifest = clone_pdf::import_pdf_for_handoff(&dir, &pdf)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&manifest)?);
            } else {
                println!("Imported reference PDF: {}", manifest.source_pdf);
                println!("Staged PDF:   {}", manifest.staged_pdf);
                println!("Agent prompt: {}", manifest.prompt_file);
                if !manifest.rendered_pages.is_empty() {
                    println!("Rendered pages: {}", manifest.rendered_pages.len());
                }
                println!("\n{}", manifest.note);
            }
        }
        Some(Commands::Mcp { project, engine }) => {
            mcp::run_stdio_mcp(&project, &engine)?;
        }
        Some(Commands::Diff {
            reference,
            candidate,
            page,
            out,
            json,
        }) => {
            let report = diff_pdf::diff_pdfs(&reference, &candidate, page, out.as_deref())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!("{}", report.summary);
                if let Some(img) = &report.diff_image {
                    println!("Diff image: {img}");
                }
            }
        }
        Some(Commands::McpInstall {
            target,
            project,
            print,
        }) => {
            if print {
                println!("{}", mcp_install::print_snippet(&project, &target)?);
            } else {
                let paths = mcp_install::install_mcp_config(&project, &target)?;
                println!("Installed open-latex MCP config:");
                for p in paths {
                    println!("  {}", p.display());
                }
                println!("\nFor Antigravity global config, run: open-latex mcp-install --target antigravity");
            }
        }
        Some(Commands::Setup) => {
            compiler::setup_tectonic()?;
            let report = compiler::doctor();
            println!("Setup complete. Ready: {}", report.ready);
        }
        Some(Commands::Warmup) => {
            println!("Caching common LaTeX packages (resume, paper, math) into Tectonic cache...");
            let res = compiler::warmup_common_packages();
            if res.ok {
                println!(
                    "Warmup complete in {} ms. Future compiles will be ~0.5s.",
                    res.duration_ms
                );
            } else {
                eprintln!("Warmup failed ({} ms): {}", res.duration_ms, res.log_tail);
                std::process::exit(1);
            }
        }
        Some(Commands::Doctor { json }) => {
            let report = compiler::doctor();
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!("open-latex doctor");
                println!(
                    "  tectonic:  {}",
                    report.tectonic_path.as_deref().unwrap_or("not installed")
                );
                println!(
                    "  pdflatex:  {}",
                    report.pdflatex_path.as_deref().unwrap_or("not found")
                );
                println!(
                    "  xelatex:   {}",
                    report.xelatex_path.as_deref().unwrap_or("not found")
                );
                println!(
                    "  lualatex:  {}",
                    report.lualatex_path.as_deref().unwrap_or("not found")
                );
                println!(
                    "  pdftoppm:  {}",
                    report
                        .pdftoppm_path
                        .as_deref()
                        .unwrap_or("not found (optional, for PDF rendering)")
                );
                println!(
                    "  pdftotext: {}",
                    report
                        .pdftotext_path
                        .as_deref()
                        .unwrap_or("not found (optional, for PDF cloning)")
                );
                println!("\n{}", report.hint);
            }
        }
        Some(Commands::Templates) => {
            println!("Available templates:");
            for (name, desc) in templates::TEMPLATES {
                println!("  {name:<10} {desc}");
            }
        }
    }

    Ok(())
}
