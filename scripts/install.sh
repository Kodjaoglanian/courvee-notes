#!/bin/bash
# Courvee Notes installer - downloads the latest binary release from GitHub
set -euo pipefail

REPO="Kodjaoglanian/courvee-notes"
INSTALL_DIR="${HOME}/.local/bin"
BINARY_NAME="courvee-notes"

echo ""
echo "  Courvee Notes — Local-first AI Memory, Hybrid Search & Encrypted Vault"
echo ""

# Detect OS and architecture
OS=$(uname -s | tr '[:upper:]' '[:lower:]')
ARCH=$(uname -m)

case "$OS" in
  linux*)  OS="linux" ;;
  darwin*) OS="darwin" ;;
  *) echo "  Unsupported OS: $OS"; exit 1 ;;
esac

case "$ARCH" in
  x86_64|amd64) ARCH="x64" ;;
  arm64|aarch64) ARCH="arm64" ;;
  *) echo "  Unsupported architecture: $ARCH"; exit 1 ;;
esac

ASSET_NAME="courvee-notes-${OS}-${ARCH}"
BASE_URL="https://github.com/${REPO}/releases/latest/download"
DOWNLOAD_URL="${BASE_URL}/${ASSET_NAME}"
SUMS_URL="${BASE_URL}/SHA256SUMS"

TMP_DIR=$(mktemp -d)
TMP_BINARY="${TMP_DIR}/${ASSET_NAME}"
TMP_SUMS="${TMP_DIR}/SHA256SUMS"
trap 'rm -rf "$TMP_DIR"' EXIT

download() {
  local url="$1"
  local dest="$2"
  if command -v curl &> /dev/null; then
    curl -fsSL "$url" -o "$dest"
  elif command -v wget &> /dev/null; then
    wget -q "$url" -O "$dest"
  else
    echo "  Error: curl or wget is required."
    return 1
  fi
}

sha256_of() {
  if command -v sha256sum &> /dev/null; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum &> /dev/null; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    echo "  Error: sha256sum or shasum is required for checksum verification." >&2
    return 1
  fi
}

mkdir -p "$INSTALL_DIR"

if [ -f "${INSTALL_DIR}/${BINARY_NAME}" ]; then
  echo "  Existing Courvee installation found. Updating..."
fi

echo "  Downloading Courvee for ${OS}/${ARCH}..."
if ! download "$DOWNLOAD_URL" "$TMP_BINARY"; then
  echo "  Error: failed to download ${ASSET_NAME}."
  exit 1
fi
if ! download "$SUMS_URL" "$TMP_SUMS"; then
  echo "  Error: failed to download SHA256SUMS; refusing to install an unverified binary."
  exit 1
fi

echo "  Verifying SHA-256 checksum..."
EXPECTED=$(awk -v asset="$ASSET_NAME" '
  {
    name=$2
    sub(/^\*/, "", name)
    if (name == asset) {
      print tolower($1)
      exit
    }
  }
' "$TMP_SUMS")

if [ -z "$EXPECTED" ]; then
  echo "  Error: SHA256SUMS does not contain an entry for ${ASSET_NAME}."
  exit 1
fi

ACTUAL=$(sha256_of "$TMP_BINARY" | tr '[:upper:]' '[:lower:]')
if [ "$ACTUAL" != "$EXPECTED" ]; then
  echo "  Error: checksum mismatch for ${ASSET_NAME}."
  echo "    expected: ${EXPECTED}"
  echo "    actual:   ${ACTUAL}"
  echo "  The downloaded file was not installed."
  exit 1
fi

mv "$TMP_BINARY" "${INSTALL_DIR}/${BINARY_NAME}"
chmod +x "${INSTALL_DIR}/${BINARY_NAME}"

echo ""
echo "  Installed to: ${INSTALL_DIR}/${BINARY_NAME}"
echo ""

case ":$PATH:" in
  *":${INSTALL_DIR}:"*)
    echo "  Courvee Notes is ready. Run: courvee-notes --vault /path/to/your/notes"
    ;;
  *)
    echo "  Add ${INSTALL_DIR} to your PATH:"
    echo ""
    echo "    export PATH=\"${INSTALL_DIR}:\$PATH\""
    echo ""
    echo "  Add it permanently by appending that line to your ~/.bashrc or ~/.zshrc"
    ;;
esac

echo ""
echo "  To update later, run: courvee-notes update"
echo ""
