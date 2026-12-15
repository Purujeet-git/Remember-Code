#!/usr/bin/env bash
set -euo pipefail

REPO="Purujeet-git/Remember-Code"
INSTALL_DIR="${HOME}/.local/bin"

OS="$(uname -s)"
ARCH="$(uname -m)"

case "${OS}_${ARCH}" in
    Darwin_arm64) ASSET="remember-code-macos-aarch64.tar.gz" ;;
    Darwin_x86_64) ASSET="remember-code-macos-x86_64.tar.gz" ;;
    Linux_x86_64) ASSET="remember-code-linux-x86_64.tar.gz" ;;
    *)
      echo "Unsupported platform: ${OS} ${ARCH}" >&2
      exit 1
      ;;
esac

URL="https://github.com/${REPO}/releases/latest/download/${ASSET}"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "Downloading ${ASSET}..."
curl -fsSL "$URL" -o "${TMP_DIR}/${ASSET}"

mkdir -p "$INSTALL_DIR"
tar -xzf "${TMP_DIR}/${ASSET}" -C "$INSTALL_DIR"
chmod +x "${INSTALL_DIR}/remember-code"

if [[ ":$PATH:" != *":${INSTALL_DIR}:"* ]]; then
  echo "Add this to your shell profile (~/.zshrc or ~/.bashrc):"
  echo "    export PATH=\"\$HOME/.local/bin:\$PATH\""
fi

echo ""
echo "Auto-connecting detected MCP clients..."
"${INSTALL_DIR}/remember-code" connect

echo ""
echo "Installed to ${INSTALL_DIR}/remember-code"