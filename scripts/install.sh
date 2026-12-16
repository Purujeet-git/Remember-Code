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