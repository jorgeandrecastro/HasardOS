#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
DATA_DISK="$ROOT_DIR/build/hasardos-data.img"
BOOT_DISK="$ROOT_DIR/build/hasardos.img"
WRITE_LOG="$ROOT_DIR/build/qemu-storage-write.log"
READ_LOG="$ROOT_DIR/build/qemu-storage-read.log"
LOG_WRITE="$ROOT_DIR/build/qemu-storage-log-write.log"
LOG_READ="$ROOT_DIR/build/qemu-storage-log-read.log"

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
mount_count=$(grep -Fc "HasardOS init: storage mounted for" "$WRITE_LOG")
if [ "$mount_count" -ne 1 ]; then
    printf 'Shared storage was mounted %s times\n' "$mount_count" >&2
    exit 1
fi
grep -Fq "storage unmounted /dev/vda from /data" "$WRITE_LOG"
grep -Fq "shutdown complete" "$WRITE_LOG"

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
grep -Fq "storage unmounted /dev/vda from /data" "$READ_LOG"
grep -Fq "shutdown complete" "$READ_LOG"

HASARDOS_SCENARIO=storage-log "$ROOT_DIR/scripts/build-initramfs.sh" >/dev/null
status=0
timeout --signal=TERM 12 qemu-system-x86_64 \
    -machine q35 -m 128M -nographic -no-reboot \
    -drive "file=$BOOT_DISK,format=raw,if=ide" \
    -drive "file=$DATA_DISK,format=raw,if=virtio" \
    -kernel "$ROOT_DIR/kernel/bzImage" \
    -initrd "$ROOT_DIR/build/initramfs.cpio.gz" \
    -append "console=ttyS0 rdinit=/init panic=-1" \
    >"$LOG_WRITE" 2>&1 || status=$?
status=${status:-0}
if [ "$status" -ne 0 ] && [ "$status" -ne 124 ]; then
    exit 1
fi
grep -Fq "shutdown complete" "$LOG_WRITE"
grep -Fq "storage unmounted /dev/vda from /data" "$LOG_WRITE"

HASARDOS_SCENARIO=storage-log-read "$ROOT_DIR/scripts/build-initramfs.sh" >/dev/null
status=0
timeout --signal=TERM 12 qemu-system-x86_64 \
    -machine q35 -m 128M -nographic -no-reboot \
    -drive "file=$BOOT_DISK,format=raw,if=ide" \
    -drive "file=$DATA_DISK,format=raw,if=virtio" \
    -kernel "$ROOT_DIR/kernel/bzImage" \
    -initrd "$ROOT_DIR/build/initramfs.cpio.gz" \
    -append "console=ttyS0 rdinit=/init panic=-1" \
    >"$LOG_READ" 2>&1 || status=$?
status=${status:-0}
if [ "$status" -ne 0 ] && [ "$status" -ne 124 ]; then
    exit 1
fi
grep -Fq "HasardOS service log read after reboot" "$LOG_READ"

printf 'PASS storage: clean shutdown persisted data across two QEMU boots\n'
