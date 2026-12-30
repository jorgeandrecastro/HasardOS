#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)

run_latency() {
    name=$1
    kernel=$2
    log="$ROOT_DIR/build/qemu-$name-latency.log"

    HASARDOS_SCENARIO=rtlatency "$ROOT_DIR/scripts/build-initramfs.sh" >/dev/null
    timeout --signal=TERM 12 qemu-system-x86_64 \
        -machine q35 \
        -m 128M \
        -nographic \
        -no-reboot \
        -kernel "$kernel" \
        -initrd "$ROOT_DIR/build/initramfs.cpio.gz" \
        -append "console=ttyS0 rdinit=/init panic=-1" \
        >"$log" 2>&1 || status=$?

    status=${status:-0}
    if [ "$status" -ne 0 ] && [ "$status" -ne 124 ]; then
        printf 'Latency scenario %s failed with status %s\n' "$name" "$status" >&2
        exit 1
    fi

    result=$(grep "latency count=1000 period_ms=1" "$log" | tail -n 1)
    if [ -z "$result" ]; then
        printf 'Latency measurement missing for %s\n' "$name" >&2
        exit 1
    fi
    printf '%s: %s\n' "$name" "$result"
}

run_latency standard "$ROOT_DIR/kernel/bzImage"
run_latency rt "$ROOT_DIR/kernel/bzImage-rt"
