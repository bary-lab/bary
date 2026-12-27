#!/usr/bin/env sh
# Package a 100% self-contained, relocatable `bary-pro` bundle (< 100 MB, Apache-2.0 OIDN 2.x).
# Layout:
#   <out_dir>/
#     bary-pro
#     lib/
#       libOpenImageDenoise.dylib -> libOpenImageDenoise.2.5.1.dylib
#       libOpenImageDenoise.2.dylib -> libOpenImageDenoise.2.5.1.dylib
#       libOpenImageDenoise.2.5.1.dylib
#       libOpenImageDenoise_core.2.5.1.dylib
#       libOpenImageDenoise_device_cpu.2.5.1.dylib
#       libtbb.12.dylib
#
# Usage:
#   ./scripts/package_pro.sh [out_dir]

set -eu

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
ROOT_DIR="$(dirname "$SCRIPT_DIR")"
OUT_DIR="${1:-${ROOT_DIR}/dist/bary-pro}"
BIN_SRC="${ROOT_DIR}/target/release-lite/bary-pro"

if [ ! -x "$BIN_SRC" ]; then
  echo "Building bary-pro (--profile release-lite --features pro)..."
  (cd "$ROOT_DIR" && cargo build --profile release-lite -p bary-mcp --no-default-features --features pro --bin bary-pro)
fi

rm -rf "$OUT_DIR"
mkdir -p "${OUT_DIR}/lib"
cp "$BIN_SRC" "${OUT_DIR}/bary-pro"
chmod +x "${OUT_DIR}/bary-pro"

OS="$(uname -s)"
if [ "$OS" = "Darwin" ]; then
  OIDN_PREFIX="${OIDN_PREFIX:-/opt/homebrew/opt/open-image-denoise}"
  TBB_PREFIX="${TBB_PREFIX:-/opt/homebrew/opt/tbb}"
  if [ ! -d "${OIDN_PREFIX}/lib" ]; then
    echo "error: OpenImageDenoise not found at ${OIDN_PREFIX}/lib (install via: brew install open-image-denoise)" >&2
    exit 1
  fi

  MAIN_LIB="$(ls "${OIDN_PREFIX}/lib"/libOpenImageDenoise.2.*.dylib | head -n 1)"
  CORE_LIB="$(ls "${OIDN_PREFIX}/lib"/libOpenImageDenoise_core.2.*.dylib | head -n 1)"
  CPU_LIB="$(ls "${OIDN_PREFIX}/lib"/libOpenImageDenoise_device_cpu.2.*.dylib | head -n 1)"
  METAL_LIB="$(ls "${OIDN_PREFIX}/lib"/libOpenImageDenoise_device_metal.2.*.dylib 2>/dev/null | head -n 1 || true)"
  MAIN_BASE="$(basename "$MAIN_LIB")"
  CORE_BASE="$(basename "$CORE_LIB")"
  CPU_BASE="$(basename "$CPU_LIB")"

  cp -L "$MAIN_LIB" "${OUT_DIR}/lib/${MAIN_BASE}"
  cp -L "$CORE_LIB" "${OUT_DIR}/lib/${CORE_BASE}"
  cp -L "$CPU_LIB" "${OUT_DIR}/lib/${CPU_BASE}"
  if [ -n "$METAL_LIB" ] && [ -f "$METAL_LIB" ]; then
    METAL_BASE="$(basename "$METAL_LIB")"
    cp -L "$METAL_LIB" "${OUT_DIR}/lib/${METAL_BASE}"
  else
    METAL_BASE=""
  fi
  chmod u+w "${OUT_DIR}/lib/"*.dylib

  ln -sf "$MAIN_BASE" "${OUT_DIR}/lib/libOpenImageDenoise.2.dylib"
  ln -sf "$MAIN_BASE" "${OUT_DIR}/lib/libOpenImageDenoise.dylib"

  # Bundle Apache-2.0 oneTBB if referenced by OIDN CPU device
  TBB_REF="$(otool -L "${OUT_DIR}/lib/${CPU_BASE}" | awk '/libtbb/{print $1}' | head -n 1 || true)"
  if [ -n "$TBB_REF" ]; then
    TBB_SRC="$TBB_REF"
    if [ ! -f "$TBB_SRC" ] && [ -f "${OIDN_PREFIX}/lib/libtbb.12.dylib" ]; then
      TBB_SRC="${OIDN_PREFIX}/lib/libtbb.12.dylib"
    elif [ ! -f "$TBB_SRC" ] && [ -f "${TBB_PREFIX}/lib/libtbb.12.dylib" ]; then
      TBB_SRC="${TBB_PREFIX}/lib/libtbb.12.dylib"
    fi
    if [ -f "$TBB_SRC" ]; then
      TBB_BASE="$(basename "$TBB_SRC")"
      cp -L "$TBB_SRC" "${OUT_DIR}/lib/${TBB_BASE}"
      chmod u+w "${OUT_DIR}/lib/${TBB_BASE}"
      install_name_tool -id "@loader_path/${TBB_BASE}" "${OUT_DIR}/lib/${TBB_BASE}"
      install_name_tool -change "$TBB_REF" "@loader_path/${TBB_BASE}" "${OUT_DIR}/lib/${CPU_BASE}"
    fi
  fi

  # Rewrite all OIDN install names to @loader_path so the bundle is 100% self-contained
  install_name_tool -id "@loader_path/${MAIN_BASE}" "${OUT_DIR}/lib/${MAIN_BASE}"
  install_name_tool -change "@rpath/${CORE_BASE}" "@loader_path/${CORE_BASE}" "${OUT_DIR}/lib/${MAIN_BASE}"
  install_name_tool -id "@loader_path/${CORE_BASE}" "${OUT_DIR}/lib/${CORE_BASE}"
  install_name_tool -id "@loader_path/${CPU_BASE}" "${OUT_DIR}/lib/${CPU_BASE}"
  install_name_tool -change "@rpath/${CORE_BASE}" "@loader_path/${CORE_BASE}" "${OUT_DIR}/lib/${CPU_BASE}"
  if [ -n "$METAL_BASE" ]; then
    install_name_tool -id "@loader_path/${METAL_BASE}" "${OUT_DIR}/lib/${METAL_BASE}"
    install_name_tool -change "@rpath/${CORE_BASE}" "@loader_path/${CORE_BASE}" "${OUT_DIR}/lib/${METAL_BASE}"
  fi

  # Ad-hoc sign modified dylibs for Apple Silicon arm64
  for f in "${OUT_DIR}/lib/"*.dylib; do
    if [ ! -L "$f" ]; then
      codesign --force --sign - "$f" >/dev/null 2>&1
    fi
  done
elif [ "$OS" = "Linux" ]; then
  OIDN_LIB_DIR="${OIDN_LIB_DIR:-/usr/local/lib}"
  for pat in "libOpenImageDenoise.so*" "libOpenImageDenoise_core.so*" "libOpenImageDenoise_device_cpu.so*" "libtbb.so*"; do
    for f in ${OIDN_LIB_DIR}/${pat}; do
      [ -e "$f" ] && cp -a "$f" "${OUT_DIR}/lib/"
    done
  done
  if [ -n "$(ls -A "${OUT_DIR}/lib" 2>/dev/null || true)" ] && command -v patchelf >/dev/null 2>&1; then
    for f in "${OUT_DIR}/lib/"*.so*; do
      if [ -f "$f" ] && [ ! -L "$f" ]; then
        patchelf --set-rpath '$ORIGIN' "$f" >/dev/null 2>&1 || true
      fi
    done
  fi
fi

TOTAL_KB="$(du -sk "$OUT_DIR" | awk '{print $1}')"
TOTAL_MB="$(awk "BEGIN { printf \"%.2f\", ${TOTAL_KB} / 1024.0 }")"
if [ "$OS" = "Darwin" ]; then
  MAX_KB="${BARY_PRO_MAX_KB:-102400}"
else
  MAX_KB="${BARY_PRO_MAX_KB:-131072}"
fi
MAX_MB="$(awk "BEGIN { printf \"%.0f\", ${MAX_KB} / 1024.0 }")"
echo "Packaged self-contained bary-pro bundle at: ${OUT_DIR}"
ls -lh "${OUT_DIR}/bary-pro" "${OUT_DIR}/lib/"
echo "Total footprint: ${TOTAL_MB} MiB (${TOTAL_KB} KiB) — budget < ${MAX_MB} MiB"
if [ "$TOTAL_KB" -ge "$MAX_KB" ]; then
  echo "ERROR: bary-pro bundle exceeded ${MAX_MB} MiB budget!" >&2
  exit 1
fi
