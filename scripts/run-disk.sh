#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
DISK="$ROOT_DIR/build/hasardos.img"

if [ ! -f "$DISK" ]; then
    "$ROOT_DIR/scripts/build-disk.sh"
fi

qemu-system-x86_64 \
    -machine q35 \
    -m 128M \
    -nographic \
    -no-reboot \
    -drive "file=$DISK,format=raw,if=ide" \
    -boot c
