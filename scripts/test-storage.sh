#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
DATA_DISK="$ROOT_DIR/build/hasardos-data.img"
BOOT_DISK="$ROOT_DIR/build/hasardos.img"
WRITE_LOG="$ROOT_DIR/build/qemu-storage-write.log"
READ_LOG="$ROOT_DIR/build/qemu-storage-read.log"

truncate -s 64M "$DATA_DISK"
mkfs.ext4 -F -q "$DATA_DISK"

HASARDOS_SCENARIO=storage "$ROOT_DIR/scripts/build-initramfs.sh" >/dev/null
timeout --signal=TERM 12 qemu-system-x86_64 \
    -machine q35 -m 128M -nographic -no-reboot \
    -drive "file=$BOOT_DISK,format=raw,if=ide" \
    -drive "file=$DATA_DISK,format=raw,if=virtio" \
    -kernel "$ROOT_DIR/kernel/bzImage" \
    -initrd "$ROOT_DIR/build/initramfs.cpio.gz" \
    -append "console=ttyS0 rdinit=/init panic=-1" \
    >"$WRITE_LOG" 2>&1 || status=$?
status=${status:-0}
if [ "$status" -ne 0 ] && [ "$status" -ne 124 ]; then
    exit 1
fi
grep -Fq "storage marker written" "$WRITE_LOG"

HASARDOS_SCENARIO=storage-read "$ROOT_DIR/scripts/build-initramfs.sh" >/dev/null
timeout --signal=TERM 12 qemu-system-x86_64 \
    -machine q35 -m 128M -nographic -no-reboot \
    -drive "file=$BOOT_DISK,format=raw,if=ide" \
    -drive "file=$DATA_DISK,format=raw,if=virtio" \
    -kernel "$ROOT_DIR/kernel/bzImage" \
    -initrd "$ROOT_DIR/build/initramfs.cpio.gz" \
    -append "console=ttyS0 rdinit=/init panic=-1" \
    >"$READ_LOG" 2>&1 || status=$?
status=${status:-0}
if [ "$status" -ne 0 ] && [ "$status" -ne 124 ]; then
    exit 1
fi
grep -Fq "storage marker read HasardOS persistent storage" "$READ_LOG"

printf 'PASS storage: marker persisted across two QEMU boots\n'
