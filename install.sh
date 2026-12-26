#!/usr/bin/env sh
# One-line zero-friction installer for Bary 3-tier product line (bary-lite, bary, bary-pro)
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier lite
#   curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier pro

set -eu

REPO="bary-lab/bary"
TIER="bary"
INSTALL_DIR="${BARY_INSTALL_DIR:-$HOME/.local/bin}"

while [ $# -gt 0 ]; do
  case "$1" in
    --tier)
      TIER="$2"
      shift 2
      ;;
    --dir)
      INSTALL_DIR="$2"
      shift 2
      ;;
    -h|--help)
      echo "Usage: install.sh [--tier lite|standard|bary|pro|all] [--dir /path/to/bin]"
      echo "  lite     : Sub-1MB (~898 KiB) Zero-GPU CAD + Multi-Core CPU Path Tracer + STEP/STL/3MF/GLB/SVG + Slim MCP"
      echo "  standard : Headless GPU Compute Path Tracer + ReSTIR DI + 5x5 SVGF + CAD + MCP (~3.82 MiB, default)"
      echo "  pro      : Cinema GPU Path Tracer + ReSTIR DI + Bundled Apache-2.0 Intel OIDN 2.5 (~53 MiB, < 100 MB)"
      echo "  all      : Install bary-lite, bary, and bary-pro"
      exit 0
      ;;
    *)
      shift
      ;;
  esac
done

OS="$(uname -s)"
ARCH="$(uname -m)"

case "$OS" in
  Darwin) OS_TAG="macos" ;;
  Linux)  OS_TAG="linux" ;;
  *)
    echo "Unsupported OS: $OS (build from source with: cargo build --profile release-lite -p bary-mcp --no-default-features --features gpu --bin bary)"
    exit 1
    ;;
esac

case "$ARCH" in
  arm64|aarch64) ARCH_TAG="arm64" ;;
  x86_64|amd64)  ARCH_TAG="x86_64" ;;
  *)
    echo "Unsupported architecture: $ARCH"
    exit 1
    ;;
esac

TARGET="${OS_TAG}-${ARCH_TAG}"
mkdir -p "$INSTALL_DIR"

install_one() {
  BIN_NAME="$1"
  ASSET="${BIN_NAME}-${TARGET}.tar.gz"
  URL="https://github.com/${REPO}/releases/latest/download/${ASSET}"
  TMP_DIR="$(mktemp -d)"
  echo "Downloading ${BIN_NAME} (${TARGET}) from ${URL}..."
  if curl -fsSL "$URL" -o "${TMP_DIR}/${ASSET}"; then
    tar -xzf "${TMP_DIR}/${ASSET}" -C "$TMP_DIR"
    mv "${TMP_DIR}/${BIN_NAME}" "${INSTALL_DIR}/${BIN_NAME}"
    chmod +x "${INSTALL_DIR}/${BIN_NAME}"
    rm -rf "$TMP_DIR"
    echo "Installed ${BIN_NAME} -> ${INSTALL_DIR}/${BIN_NAME}"
  else
    rm -rf "$TMP_DIR"
    echo "Failed to download ${URL}. Check https://github.com/${REPO}/releases"
    return 1
  fi
}

install_pro() {
  ASSET="bary-pro-${TARGET}.tar.gz"
  URL="https://github.com/${REPO}/releases/latest/download/${ASSET}"
  TMP_DIR="$(mktemp -d)"
  echo "Downloading bary-pro bundle (${TARGET}, ~53 MiB with Apache-2.0 OIDN) from ${URL}..."
  if curl -fsSL "$URL" -o "${TMP_DIR}/${ASSET}"; then
    tar -xzf "${TMP_DIR}/${ASSET}" -C "$TMP_DIR"
    mv "${TMP_DIR}/bary-pro" "${INSTALL_DIR}/bary-pro"
    chmod +x "${INSTALL_DIR}/bary-pro"
    if [ -d "${TMP_DIR}/lib" ]; then
      mkdir -p "${INSTALL_DIR}/lib"
      cp -a "${TMP_DIR}/lib/"* "${INSTALL_DIR}/lib/"
    fi
    rm -rf "$TMP_DIR"
    echo "Installed bary-pro -> ${INSTALL_DIR}/bary-pro (OIDN libs in ${INSTALL_DIR}/lib/)"
  else
    rm -rf "$TMP_DIR"
    echo "Failed to download ${URL}. Check https://github.com/${REPO}/releases"
    return 1
  fi
}

case "$TIER" in
  lite)              install_one "bary-lite" ;;
  bary|standard|mcp) install_one "bary" ;;
  pro)               install_pro ;;
  all)
    install_one "bary-lite"
    install_one "bary"
    install_pro
    ;;
  *)
    echo "Unknown tier: $TIER (expected lite, standard, bary, pro, or all)"
    exit 1
    ;;
esac

echo ""
echo "Ready! Ensure ${INSTALL_DIR} is in your PATH."
echo "Try Bary in 1 line:"
echo "  bary run 'clear(); \$p = bevel_box(2,0.25,2) | ground() | mat(\"nero_marble\"); gear(36,0.6,0.08) | place(on=\"\$p.top\") | mat(\"rose_gold\"); env(\"luxury_studio\"); cam(\"auto\"); export(\"gear.stl\"); export(\"gear.svg\"); render(\"hero.png\", w=1280, h=720, spp=64)'"
echo ""
echo "Claude Code MCP one-liner (< 1,000 token slim mode):"
echo "  claude mcp add bary -- ${INSTALL_DIR}/bary mcp"
