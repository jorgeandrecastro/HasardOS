#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
VM_RUNS=${VM_RUNS:-5}

if [ "$VM_RUNS" -lt 1 ]; then
    printf 'VM_RUNS must be at least 1\n' >&2
    exit 1
fi

i=1
while [ "$i" -le "$VM_RUNS" ]; do
    log="$ROOT_DIR/build/qemu-vm-stress-$i.log"
    status=0
    timeout --signal=TERM 12 "$ROOT_DIR/scripts/run-vm.sh" \
        >"$log" 2>&1 || status=$?
    if [ "$status" -ne 0 ] && [ "$status" -ne 124 ]; then
        printf 'VM stress run %s exited with status %s\n' "$i" "$status" >&2
        tail -n 20 "$log" >&2
        exit 1
    fi
    grep -Fq "HasardOS init: PID 1 started" "$log"
    grep -Fq "selected boot slot" "$log"
    printf 'PASS stress VM run %s/%s\n' "$i" "$VM_RUNS"
    i=$((i + 1))
done
