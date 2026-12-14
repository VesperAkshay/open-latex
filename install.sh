#!/usr/bin/env sh
set -eu

# open-latex one-command installer
# Builds/installs the Rust binary and downloads Tectonic for fast local compilation.

REPO_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"

echo "==> Installing open-latex..."
if ! command -v cargo >/dev/null 2>&1; then
  echo "Cargo (Rust) is required to build from source. Install from https://rustup.rs"
  exit 1
fi

cargo install --path "$REPO_DIR" --force
echo "==> Setting up Tectonic compiler..."
open-latex setup
echo "==> Pre-caching common LaTeX packages (happens once)..."
open-latex warmup
echo "==> Running health check..."
open-latex doctor
echo ""
echo "Done! Try:"
echo "  open-latex init my-resume --template resume"
echo "  cd my-resume && open-latex serve"
