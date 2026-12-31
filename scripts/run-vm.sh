#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)

QEMU_MEMORY=128M exec "$ROOT_DIR/scripts/run-qemu.sh" "$@"
