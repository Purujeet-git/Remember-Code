#!/usr/bin/env sh
set -eu

REPO="Purujeet-git/Remember-Code"
OS="$(uname -s)"
ARCH="$(uname -m)"

case "${OS}_${ARCH}" in
  Darwin_arm64)  ASSET="remember-code-macos-aarch64.tar.gz" ;;
  Linux_x86_64)  ASSET="remember-code-linux-x86_64.tar.gz" ;;
  Darwin_x86_64)
    echo "Prebuilt binaries for Intel macOS (x86_64) are unavailable (ONNX Runtime dropped Intel Mac prebuilts)." >&2
    exit 1
    ;;
  *)
    echo "Unsupported platform: ${OS} ${ARCH}" >&2
    exit 1
    ;;
esac

URL="https://github.com/${REPO}/releases/latest/download/${ASSET}"
INSTALL_DIR="${REMEMBER_CODE_INSTALL_DIR:-$HOME/.local/bin}"
BIN_PATH="${INSTALL_DIR}/remember-code"

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "Installing remember-code (${ASSET})..."
mkdir -p "$INSTALL_DIR"
curl -fsSL "$URL" -o "${TMP_DIR}/${ASSET}"
tar -xzf "${TMP_DIR}/${ASSET}" -C "$TMP_DIR"
mv "${TMP_DIR}/remember-code" "$BIN_PATH"
chmod +x "$BIN_PATH"

case ":${PATH}:" in
  *":${INSTALL_DIR}:"*) ;;
  *)
    echo ""
    echo "Note: ${INSTALL_DIR} is not in your PATH. Add this to your shell profile (~/.zshrc or ~/.bashrc):"
    echo "  export PATH=\"${INSTALL_DIR}:\$PATH\""
    ;;
esac

echo ""
echo "Auto-connecting detected MCP clients..."
"$BIN_PATH" connect

echo ""
echo "Done! Run 'remember-code --help' to get started."