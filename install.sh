#!/usr/bin/env sh
# One-line SHA-256 verified installer for Bary 3-tier product line (bary-lite, bary, bary-pro)
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier lite
#   curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier pro
#   curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --version v2.4.48

set -eu

REPO="bary-lab/bary"
TIER="bary"
VERSION="${BARY_VERSION:-}"
INSTALL_DIR="${BARY_INSTALL_DIR:-$HOME/.local/bin}"

usage() {
  cat <<'EOF'
Bary SHA-256 verified binary installer (macOS arm64 & Linux x86_64)

Usage:
  install.sh [--tier lite|standard|bary|pro|all] [--version vX.Y.Z] [--dir /path/to/bin]

Tiers:
  lite     Sub-1MB (~849 KiB) Zero-GPU CAD + Multi-Core CPU Path Tracer + STEP/STL/3MF/GLB/SVG + Slim MCP
  standard Standalone GPU Compute Path Tracer + ReSTIR DI + 5x5 SVGF + CAD + MCP (~3.67 MiB, default)
  pro      Cinema GPU Path Tracer + ReSTIR DI + Bundled Apache-2.0 Intel OIDN 2.5 (~53 MiB)
  all      Install bary-lite, bary, and bary-pro
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --tier)
      [ "$#" -ge 2 ] || { echo "error: --tier requires a value (lite|bary|pro|all)" >&2; exit 1; }
      TIER="$2"
      shift 2
      ;;
    --lite)
      TIER="lite"
      shift
      ;;
    --pro)
      TIER="pro"
      shift
      ;;
    --version)
      [ "$#" -ge 2 ] || { echo "error: --version requires a tag (e.g. v2.4.48)" >&2; exit 1; }
      VERSION="$2"
      shift 2
      ;;
    --dir)
      [ "$#" -ge 2 ] || { echo "error: --dir requires a path" >&2; exit 1; }
      INSTALL_DIR="$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown option '$1' (run with --help)" >&2
      exit 1
      ;;
  esac
done

need_cmd() {
  command -v "$1" >/dev/null 2>&1 || {
    echo "error: required command '$1' not found" >&2
    exit 1
  }
}

need_cmd curl
need_cmd tar

OS="$(uname -s)"
ARCH="$(uname -m)"

case "$OS:$ARCH" in
  Darwin:arm64|Darwin:aarch64)
    TARGET="macos-arm64"
    ;;
  Linux:x86_64|Linux:amd64)
    TARGET="linux-x86_64"
    ;;
  *)
    echo "error: unsupported platform ${OS}/${ARCH} (prebuilt binaries: macos-arm64, linux-x86_64)." >&2
    echo "Build from source: cargo build --profile release-lite -p bary-mcp --bin bary" >&2
    exit 1
    ;;
esac

if [ -z "$VERSION" ]; then
  EFFECTIVE_URL="$(curl -fsSLI --retry 3 --retry-delay 1 -o /dev/null -w '%{url_effective}' "https://github.com/${REPO}/releases/latest")"
  VERSION="${EFFECTIVE_URL##*/}"
  case "$VERSION" in
    v*) ;;
    *)
      echo "error: failed to resolve latest release tag from ${EFFECTIVE_URL}" >&2
      exit 1
      ;;
  esac
fi

BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"
TMP_ROOT="$(mktemp -d 2>/dev/null || mktemp -d -t bary-install)"
trap 'rm -rf "$TMP_ROOT"' EXIT INT TERM

SUMS_FILE="${TMP_ROOT}/SHA256SUMS.txt"
HAVE_SUMS=0
if curl -fsSL --retry 3 --retry-delay 1 "${BASE_URL}/SHA256SUMS.txt" -o "$SUMS_FILE" 2>/dev/null; then
  HAVE_SUMS=1
fi

verify_sha256() {
  FILE_PATH="$1"
  ASSET_NAME="$2"
  [ "$HAVE_SUMS" -eq 1 ] || return 0
  EXPECTED="$(awk -v f="$ASSET_NAME" '$2 == f || $2 == "*" f { print $1; exit }' "$SUMS_FILE")"
  if [ -z "$EXPECTED" ]; then
    echo "warning: checksum entry for ${ASSET_NAME} not found in SHA256SUMS.txt; skipping verification." >&2
    return 0
  fi
  if command -v sha256sum >/dev/null 2>&1; then
    ACTUAL="$(sha256sum "$FILE_PATH" | awk '{ print $1 }')"
  elif command -v shasum >/dev/null 2>&1; then
    ACTUAL="$(shasum -a 256 "$FILE_PATH" | awk '{ print $1 }')"
  else
    echo "warning: neither sha256sum nor shasum found; skipping SHA-256 verification." >&2
    return 0
  fi
  if [ "$ACTUAL" != "$EXPECTED" ]; then
    echo "error: SHA-256 mismatch for ${ASSET_NAME}" >&2
    echo "  expected: ${EXPECTED}" >&2
    echo "  actual:   ${ACTUAL}" >&2
    exit 1
  fi
  echo "SHA-256 verified: ${ACTUAL}"
}

mkdir -p "$INSTALL_DIR"

install_one() {
  BIN_NAME="$1"
  ASSET="${BIN_NAME}-${TARGET}.tar.gz"
  URL="${BASE_URL}/${ASSET}"
  WORK_DIR="${TMP_ROOT}/${BIN_NAME}"
  mkdir -p "$WORK_DIR"
  echo "Downloading ${BIN_NAME} ${VERSION} (${TARGET}) from ${URL}..."
  curl -fsSL --retry 3 --retry-delay 1 "$URL" -o "${WORK_DIR}/${ASSET}"
  verify_sha256 "${WORK_DIR}/${ASSET}" "$ASSET"
  tar -xzf "${WORK_DIR}/${ASSET}" -C "$WORK_DIR"
  cp "${WORK_DIR}/${BIN_NAME}" "${INSTALL_DIR}/${BIN_NAME}"
  chmod +x "${INSTALL_DIR}/${BIN_NAME}"
  echo "Installed ${BIN_NAME} -> ${INSTALL_DIR}/${BIN_NAME}"
  "${INSTALL_DIR}/${BIN_NAME}" --version || true
}

install_pro() {
  ASSET="bary-pro-${TARGET}.tar.gz"
  URL="${BASE_URL}/${ASSET}"
  WORK_DIR="${TMP_ROOT}/bary-pro"
  mkdir -p "$WORK_DIR"
  echo "Downloading bary-pro ${VERSION} (${TARGET}, self-contained bundle with Apache-2.0 OIDN)..."
  curl -fsSL --retry 3 --retry-delay 1 "$URL" -o "${WORK_DIR}/${ASSET}"
  verify_sha256 "${WORK_DIR}/${ASSET}" "$ASSET"
  tar -xzf "${WORK_DIR}/${ASSET}" -C "$WORK_DIR"
  cp "${WORK_DIR}/bary-pro" "${INSTALL_DIR}/bary-pro"
  chmod +x "${INSTALL_DIR}/bary-pro"
  if [ -d "${WORK_DIR}/lib" ]; then
    mkdir -p "${INSTALL_DIR}/lib"
    cp -a "${WORK_DIR}/lib/"* "${INSTALL_DIR}/lib/"
    echo "Installed bary-pro -> ${INSTALL_DIR}/bary-pro (OIDN libs in ${INSTALL_DIR}/lib/)"
  else
    echo "Installed bary-pro -> ${INSTALL_DIR}/bary-pro (install Intel OIDN 2.x or set BARY_OIDN_LIB to enable neural denoising)"
  fi
  "${INSTALL_DIR}/bary-pro" --version || true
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
    echo "error: unknown tier '$TIER' (expected lite, standard, bary, pro, or all)" >&2
    exit 1
    ;;
esac

case ":${PATH}:" in
  *":${INSTALL_DIR}:"*) ;;
  *)
    echo ""
    echo "Note: add ${INSTALL_DIR} to your PATH:"
    echo "  export PATH=\"${INSTALL_DIR}:\$PATH\""
    ;;
esac

echo ""
echo "Try Bary in 1 line:"
echo "  bary run 'clear(); \$p = bevel_box(2,0.25,2) | ground() | mat(\"nero_marble\"); gear(36,0.6,0.08) | place(on=\"\$p.top\") | mat(\"rose_gold\"); env(\"luxury_studio\"); cam(\"auto\"); export(\"gear.stl\"); export(\"gear.svg\"); render(\"hero.png\", w=1280, h=720, spp=64)'"
echo ""
echo "Claude Code MCP one-liner (< 720 tokens slim mode):"
echo "  claude mcp add bary -- ${INSTALL_DIR}/bary mcp"
