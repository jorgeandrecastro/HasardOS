#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
KERNEL="$ROOT_DIR/kernel/bzImage"
INITRAMFS="$ROOT_DIR/build/initramfs.cpio.gz"
RAW="$ROOT_DIR/build/hasardos.img"
QCOW2="$ROOT_DIR/build/HasardOS-x86_64.qcow2"
BUNDLE="$ROOT_DIR/build/HasardOS-x86_64-test.tar.zst"
OUTPUT="${1:-$ROOT_DIR/build/measurements.txt}"

for artifact in "$KERNEL" "$INITRAMFS" "$RAW" "$QCOW2" "$BUNDLE"; do
    if [ ! -f "$artifact" ]; then
        printf 'Missing artifact: %s\n' "$artifact" >&2
        exit 1
    fi
done

kernel_bytes=$(stat -c %s "$KERNEL")
initramfs_bytes=$(stat -c %s "$INITRAMFS")
system_bytes=$((kernel_bytes + initramfs_bytes))
initramfs_uncompressed=$(gzip -l "$INITRAMFS" | awk 'NR == 2 {print $2}')
raw_allocated_bytes=$(du -B1 "$RAW" | awk '{print $1}')
qcow2_bytes=$(stat -c %s "$QCOW2")
qcow2_allocated_bytes=$(du -B1 "$QCOW2" | awk '{print $1}')
bundle_bytes=$(stat -c %s "$BUNDLE")

{
    printf 'timestamp=%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
    printf 'kernel_bytes=%s\n' "$kernel_bytes"
    printf 'initramfs_compressed_bytes=%s\n' "$initramfs_bytes"
    printf 'boot_system_bytes=%s\n' "$system_bytes"
    printf 'initramfs_uncompressed_bytes=%s\n' "$initramfs_uncompressed"
    printf 'raw_virtual_bytes=%s\n' "$(stat -c %s "$RAW")"
    printf 'raw_allocated_bytes=%s\n' "$raw_allocated_bytes"
    printf 'qcow2_file_bytes=%s\n' "$qcow2_bytes"
    printf 'qcow2_allocated_bytes=%s\n' "$qcow2_allocated_bytes"
    printf 'bundle_bytes=%s\n' "$bundle_bytes"
} | tee "$OUTPUT"

qemu-img info "$QCOW2"
