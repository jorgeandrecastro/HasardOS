#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
DISK="$ROOT_DIR/build/hasardos.img"

"$ROOT_DIR/scripts/build-disk.sh"

file "$DISK"
fdisk -l "$DISK" | grep -F 'Linux'

log="$ROOT_DIR/build/qemu-disk.log"
timeout --signal=TERM 20 "$ROOT_DIR/scripts/run-disk.sh" >"$log" 2>&1 || status=$?
status=${status:-0}
if [ "$status" -ne 0 ] && [ "$status" -ne 124 ]; then
    printf 'Disk QEMU exited unexpectedly with status %s\n' "$status" >&2
    exit 1
fi

grep -Fq "HasardOS init: PID 1 started" "$log"
grep -Fq "selected boot slot a" "$log"
printf 'PASS disk: GRUB boots HasardOS PID 1 from the A/B disk layout\n'
