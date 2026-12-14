pub const TEMPLATES: &[(&str, &str)] = &[
    ("resume", "ATS-friendly Software / Engineering Resume"),
    ("paper", "Academic Paper with Math, Theorems & Citations"),
    ("math", "Math Notes / Homework with Equations & Proofs"),
    ("minimal", "Minimal Clean Article"),
];

pub fn template_main_tex(name: &str) -> Option<&'static str> {
    match name {
        "resume" => Some(RESUME_TEX),
        "paper" => Some(PAPER_TEX),
        "math" => Some(MATH_TEX),
        "minimal" => Some(MINIMAL_TEX),
        _ => None,
    }
}

pub fn agents_md(project_name: &str, engine: &str) -> String {
    format!(
        r#"# AGENTS.md — {project_name}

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

- `main.tex` — entry point LaTeX document (default engine: `{engine}`)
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

- Keep `main.tex` self-contained or use `\input{{sections/...}}`.
- Always run `open-latex build --json` after edits and fix any reported errors.
- Avoid introducing unnecessary heavy packages unless needed.
"#
    )
}

pub const GITIGNORE: &str = r#"build/
.open-latex/
*.aux
*.log
*.out
*.toc
*.fls
*.fdb_latexmk
*.synctex.gz
*.bbl
*.blg
"#;

pub const REFERENCES_BIB: &str = r#"@article{vaswani2017attention,
  title={Attention Is All You Need},
  author={Vaswani, Ashish and Shazeer, Noam and Parmar, Niki and Uszkoreit, Jakob and Jones, Llion and Gomez, Aidan N. and Kaiser, {\L}ukasz and Polosukhin, Illia},
  journal={Advances in Neural Information Processing Systems},
  volume={30},
  year={2017}
}
"#;

const RESUME_TEX: &str = r#"\documentclass[10pt,letterpaper]{article}

\usepackage[margin=0.6in]{geometry}
\usepackage[hidelinks]{hyperref}
\usepackage{enumitem}
\usepackage{titlesec}
\usepackage{xcolor}

\pagestyle{empty}
\setlength{\parindent}{0pt}
\setlist[itemize]{leftmargin=1.2em, itemsep=1.5pt, topsep=2pt, parsep=0pt}

\titleformat{\section}{\large\bfseries\uppercase}{}{0em}{}[\titlerule]
\titlespacing*{\section}{0pt}{10pt}{5pt}

\newcommand{\role}[4]{%
  \textbf{#1} \hfill #2 \\
  \textit{#3} \hfill \textit{#4} \vspace{2pt}
}

\begin{document}

% ---------- Header ----------
\begin{center}
  {\LARGE \textbf{Your Name}} \\[4pt]
  San Francisco, CA \;|\;
  \href{mailto:you@example.com}{you@example.com} \;|\;
  \href{https://github.com/yourhandle}{github.com/yourhandle} \;|\;
  \href{https://linkedin.com/in/yourhandle}{linkedin.com/in/yourhandle}
\end{center}

% ---------- Summary ----------
\section{Summary}
Software engineer focused on fast developer tools, systems programming in Rust, and reliable distributed infrastructure.

% ---------- Experience ----------
\section{Experience}
\role{Senior Software Engineer}{2024 -- Present}{Acme Systems}{Remote}
\begin{itemize}
  \item Built a local-first CLI compiler pipeline reducing build latency by 65\% across 10k+ daily runs.
  \item Designed structured JSON diagnostics and MCP tooling enabling automated code-fix loops.
\end{itemize}

\vspace{4pt}
\role{Software Engineer}{2022 -- 2024}{Northstar Labs}{San Francisco, CA}
\begin{itemize}
  \item Developed high-throughput API services handling 50k req/s with sub-20ms p99 latency.
  \item Collaborated with researchers to deploy reproducible ML evaluation pipelines.
\end{itemize}

% ---------- Projects ----------
\section{Projects}
\textbf{Open LaTeX} \hfill \textit{Rust, Axum, Tectonic, MCP}
\begin{itemize}
  \item Local LaTeX editor with live PDF preview, PDF-to-LaTeX handoff cloning, and native coding-agent integration.
\end{itemize}

% ---------- Education ----------
\section{Education}
\textbf{B.S. in Computer Science} \hfill 2018 -- 2022 \\
\textit{University Name} \hfill GPA: 3.9 / 4.0

% ---------- Skills ----------
\section{Skills}
\textbf{Languages:} Rust, Python, TypeScript, C++, SQL, \LaTeX{} \\
\textbf{Systems:} Linux, Docker, Git, PostgreSQL, Redis, Kubernetes

\end{document}
"#;

const PAPER_TEX: &str = r#"\documentclass[11pt]{article}

\usepackage[margin=1in]{geometry}
\usepackage{amsmath, amssymb, amsthm, mathtools}
\usepackage[hidelinks]{hyperref}
\usepackage{booktabs}

\newtheorem{theorem}{Theorem}
\newtheorem{lemma}{Lemma}

\title{A Concise Title for Your Research Paper}
\author{Author Name \\ \small Institution Name \\ \small \texttt{author@example.edu}}
\date{\today}

\begin{document}
\maketitle

\begin{abstract}
Write a crisp 100--150 word summary of your problem, approach, key mathematical insight, and empirical results.
\end{abstract}

\section{Introduction}
Modern document workflows benefit from fast, local, and agent-accessible authoring tools. This template provides theorem environments, clean equation alignment, and booktabs tables out of the box.

\section{Problem Formulation}
Given observations $\{(x_i, y_i)\}_{i=1}^{n}$, we minimize the regularized empirical risk:
\begin{equation}
  \mathcal{L}(\theta) = \frac{1}{n} \sum_{i=1}^{n} \ell\bigl(f_\theta(x_i), y_i\bigr) + \frac{\lambda}{2} \|\theta\|_2^2.
  \label{eq:objective}
\end{equation}

\begin{theorem}[Stationarity]
If $\ell$ is convex and differentiable, any point $\theta^\star$ satisfying $\nabla \mathcal{L}(\theta^\star) = 0$ is a global minimizer of Equation~\eqref{eq:objective}.
\end{theorem}

\section{Experiments}
\begin{table}[h]
  \centering
  \caption{Example comparison table.}
  \begin{tabular}{lcc}
    \toprule
    Method & Latency (ms) & Accuracy (\%) \\
    \midrule
    Baseline & 42.3 & 91.4 \\
    Proposed & \textbf{12.1} & \textbf{94.8} \\
    \bottomrule
  \end{tabular}
\end{table}

\section{Conclusion}
Edit this file directly or ask your local coding agent (Antigravity CLI, Claude Code, etc.) to refine proofs, tables, and formatting.

\end{document}
"#;

const MATH_TEX: &str = r#"\documentclass[11pt]{article}

\usepackage[margin=0.9in]{geometry}
\usepackage{amsmath, amssymb, amsthm, mathtools}
\usepackage[hidelinks]{hyperref}

\newtheorem{definition}{Definition}
\newtheorem{theorem}{Theorem}

\title{Mathematics Notes}
\author{Your Name}
\date{\today}

\begin{document}
\maketitle

\section{Key Equations}
The Gaussian integral:
\[
  \int_{-\infty}^{\infty} e^{-x^2}\, dx = \sqrt{\pi}.
\]

Euler's identity and Taylor expansion:
\begin{align}
  e^{i\theta} &= \cos\theta + i\sin\theta, \\
  e^{i\pi} + 1 &= 0.
\end{align}

\section{Linear Algebra}
A $2 \times 2$ matrix and its determinant:
\[
  A = \begin{pmatrix} a & b \\ c & d \end{pmatrix}, \qquad \det(A) = ad - bc.
\]

\begin{definition}[Eigenvalue]
A scalar $\lambda \in \mathbb{C}$ is an eigenvalue of $A$ if there exists a nonzero vector $v$ such that $Av = \lambda v$.
\end{definition}

\begin{theorem}[Cauchy--Schwarz Inequality]
For any vectors $u, v$ in an inner product space,
\[
  |\langle u, v \rangle|^2 \le \langle u, u \rangle \langle v, v \rangle.
\]
\end{theorem}

\end{document}
"#;

const MINIMAL_TEX: &str = r#"\documentclass[11pt]{article}

\usepackage[margin=1in]{geometry}
\usepackage{amsmath, amssymb}
\usepackage[hidelinks]{hyperref}

\title{Untitled Document}
\author{Author}
\date{\today}

\begin{document}
\maketitle

Start writing here. Inline math like $E = mc^2$ and display equations render cleanly:
\[
  \sum_{k=1}^{n} k = \frac{n(n+1)}{2}.
\]

\end{document}
"#;
