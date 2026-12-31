#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
INITRAMFS="$ROOT_DIR/build/initramfs.cpio.gz"
MEMORY=${QEMU_MEMORY:-128M}

if [ -n "${KERNEL:-}" ]; then
    KERNEL_PATH=$KERNEL
elif [ -f "$ROOT_DIR/kernel/bzImage" ]; then
    KERNEL_PATH="$ROOT_DIR/kernel/bzImage"
else
    KERNEL_PATH=""
    for candidate in /boot/vmlinuz-*; do
        [ -f "$candidate" ] || continue
        KERNEL_PATH=$candidate
        break
    done
fi

if [ -z "$KERNEL_PATH" ] || [ ! -f "$KERNEL_PATH" ]; then
    printf 'Kernel not found. Set KERNEL=/path/to/bzImage.\n' >&2
    exit 1
fi

"$ROOT_DIR/scripts/build-initramfs.sh"

qemu-system-x86_64 \
    -machine q35 \
    -m "$MEMORY" \
    -nographic \
    -no-reboot \
    -kernel "$KERNEL_PATH" \
    -initrd "$INITRAMFS" \
    -append "console=ttyS0 rdinit=/init panic=-1" \
    "$@"
