#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
KERNEL=${KERNEL:-"$ROOT_DIR/kernel/Image"}
INITRAMFS="$ROOT_DIR/build/initramfs-arm64.cpio.gz"

if [ ! -f "$KERNEL" ]; then
    printf 'ARM64 kernel not found: %s\n' "$KERNEL" >&2
    exit 1
fi

"$ROOT_DIR/scripts/build-initramfs-arm64.sh"

qemu-system-aarch64 \
    -machine virt \
    -cpu cortex-a57 \
    -m 128M \
    -nographic \
    -no-reboot \
    -kernel "$KERNEL" \
    -initrd "$INITRAMFS" \
    -append "console=ttyAMA0 rdinit=/init panic=-1"
