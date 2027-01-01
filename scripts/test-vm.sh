#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
LOG="$ROOT_DIR/build/qemu-vm.log"

timeout --signal=TERM 20 "$ROOT_DIR/scripts/run-vm.sh" \
    >"$LOG" 2>&1 || status=$?

status=${status:-0}
if [ "$status" -ne 0 ] && [ "$status" -ne 124 ]; then
    printf 'VM smoke test exited unexpectedly with status %s\n' "$status" >&2
    exit 1
fi

grep -Fq "HasardOS init: PID 1 started" "$LOG"
grep -Fq "selected boot slot" "$LOG"
grep -Fq "=== HasardOS alpha demo ===" "$LOG"
grep -Fq "HasardOS init: started welcome" "$LOG"
grep -Fq "HasardOS init: timer wake started heartbeat" "$LOG"
grep -Fq "HasardOS demo: timer heartbeat" "$LOG"
grep -Fq "HasardOS boot slot: a" "$LOG"
grep -Fq "welcome" "$LOG"
grep -Fq "heartbeat" "$LOG"
grep -Eq "uptime_ms=[0-9]+ memory_kib=[0-9]+/[0-9]+ services_total=2" "$LOG"
grep -Fq "wake=timer wake_pending=" "$LOG"
grep -Eq "wake_events=[1-9][0-9]* last_wake_ms=[0-9]+" "$LOG"
if grep -Fq "intentional exit" "$LOG"; then
    printf 'Default VM unexpectedly runs a crash test\n' >&2
    exit 1
fi
printf 'PASS VM: 128 MiB QEMU profile boots HasardOS PID 1\n'
