#!/usr/bin/env sh
set -eu

# open-latex one-command installer for Linux & macOS
# Usage: curl -fsSL https://raw.githubusercontent.com/VesperAkshay/open-latex/main/install.sh | sh

REPO="VesperAkshay/open-latex"
INSTALL_DIR="${HOME}/.open-latex/bin"
mkdir -p "$INSTALL_DIR"

OS="$(uname -s)"
ARCH="$(uname -m)"

case "${OS}/${ARCH}" in
  Linux/x86_64)  TARGET="x86_64-unknown-linux-gnu" ;;
  Darwin/arm64)  TARGET="aarch64-apple-darwin" ;;
  Darwin/x86_64) TARGET="x86_64-apple-darwin" ;;
  *)             TARGET="" ;;
esac

INSTALLED_PREBUILT=0
if [ -n "$TARGET" ] && command -v curl >/dev/null 2>&1; then
  URL="https://github.com/${REPO}/releases/latest/download/open-latex-${TARGET}.tar.gz"
  SHA_URL="${URL}.sha256"
  TMP_ARCHIVE="/tmp/open-latex-${TARGET}.tar.gz"
  TMP_SHA="${TMP_ARCHIVE}.sha256"
  echo "==> Downloading open-latex (${TARGET})..."
  if curl -fsSL "$URL" -o "$TMP_ARCHIVE" 2>/dev/null; then
    if curl -fsSL "$SHA_URL" -o "$TMP_SHA" 2>/dev/null; then
      EXPECTED_HASH="$(awk '{print $1}' "$TMP_SHA")"
      if command -v sha256sum >/dev/null 2>&1; then
        ACTUAL_HASH="$(sha256sum "$TMP_ARCHIVE" | awk '{print $1}')"
      elif command -v shasum >/dev/null 2>&1; then
        ACTUAL_HASH="$(shasum -a 256 "$TMP_ARCHIVE" | awk '{print $1}')"
      else
        echo "Warning: neither sha256sum nor shasum found; skipping checksum verification." >&2
        ACTUAL_HASH=""
      fi
      if [ -n "$ACTUAL_HASH" ] && [ "$ACTUAL_HASH" != "$EXPECTED_HASH" ]; then
        echo "Error: SHA-256 checksum mismatch for open-latex-${TARGET}.tar.gz" >&2
        echo "  Expected: ${EXPECTED_HASH}" >&2
        echo "  Actual:   ${ACTUAL_HASH}" >&2
        rm -f "$TMP_ARCHIVE" "$TMP_SHA"
        exit 1
      fi
      rm -f "$TMP_SHA"
    else
      echo "Warning: checksum file (${SHA_URL}) not available; continuing without verification." >&2
      rm -f "$TMP_SHA"
    fi
    tar -xzf "$TMP_ARCHIVE" -C "$INSTALL_DIR"
    chmod +x "${INSTALL_DIR}/open-latex"
    rm -f "$TMP_ARCHIVE"
    INSTALLED_PREBUILT=1
    BIN="${INSTALL_DIR}/open-latex"
  else
    echo "No prebuilt release found yet; falling back to cargo build..."
  fi
fi

if [ "$INSTALLED_PREBUILT" -eq 0 ]; then
  if ! command -v cargo >/dev/null 2>&1; then
    echo "Cargo (Rust) is required to build from source. Install from https://rustup.rs"
    exit 1
  fi
  if [ -f "./Cargo.toml" ]; then
    cargo install --path . --force
  else
    cargo install --git "https://github.com/${REPO}.git" --force
  fi
  BIN="open-latex"
fi

echo "==> Setting up Tectonic compiler..."
"$BIN" setup
echo "==> Pre-caching common LaTeX packages (happens once)..."
"$BIN" warmup
echo "==> Running health check..."
"$BIN" doctor
echo ""
echo "Done! Try:"
if [ "$INSTALLED_PREBUILT" -eq 1 ]; then
  echo "  export PATH=\"${INSTALL_DIR}:\$PATH\""
fi
echo "  open-latex init my-resume --template resume"
echo "  cd my-resume && open-latex serve"
