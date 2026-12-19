#!/bin/bash
set -eu
cd "$(dirname "$0")"

usage() {
  echo "Usage: $0 {release|debug} [--clean]"
  echo ""
  echo "  release    Build with optimizations (for production)"
  echo "  debug      Build without optimizations (for development)"
  echo "  --clean    Remove target/ after build (disables incremental compilation)"
  exit 1
}

if [ -z "${1:-}" ] || [ "$#" -gt 2 ]; then
  usage
fi

MODE="$1"

CLEAN=false
if [ "${2:-}" = "--clean" ]; then
  if [ -n "${CARGO_TARGET_DIR:-}" ]; then
    echo "Refusing to clean a custom CARGO_TARGET_DIR." >&2
    exit 1
  fi
  CLEAN=true
elif [ -n "${2:-}" ]; then
  usage
fi

case "$MODE" in
  release)
    cargo build --locked --release
    ;;
  debug)
    cargo build --locked
    ;;
  *)
    usage
    ;;
esac

cp "${CARGO_TARGET_DIR:-target}/$MODE/scanpress" .

if [ "$CLEAN" = true ]; then
  cargo clean --locked --target-dir target
fi
