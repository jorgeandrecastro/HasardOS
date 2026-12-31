#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
LOG="$ROOT_DIR/build/qemu-vm.log"

timeout --signal=TERM 12 "$ROOT_DIR/scripts/run-vm.sh" \
    >"$LOG" 2>&1 || status=$?

status=${status:-0}
if [ "$status" -ne 0 ] && [ "$status" -ne 124 ]; then
    printf 'VM smoke test exited unexpectedly with status %s\n' "$status" >&2
    exit 1
fi

grep -Fq "HasardOS init: PID 1 started" "$LOG"
grep -Fq "selected boot slot" "$LOG"
printf 'PASS VM: 128 MiB QEMU profile boots HasardOS PID 1\n'
