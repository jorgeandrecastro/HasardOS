#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
TARGET=aarch64-unknown-linux-musl

cargo build \
    --manifest-path "$ROOT_DIR/Cargo.toml" \
    --release \
    --target "$TARGET" \
    --bins

"$ROOT_DIR/scripts/build-initramfs-arm64.sh" >/dev/null

for binary in init service-test hasardos; do
    description=$(file "$ROOT_DIR/target/$TARGET/release/$binary")
    printf '%s: %s\n' "$binary" "$description"
    case "$description" in
        *"ARM aarch64"*) ;;
        *) printf 'Unexpected ARM64 binary type: %s\n' "$description" >&2; exit 1 ;;
    esac
    case "$description" in
        *"statically linked"*|*"static-pie"*) ;;
        *) printf 'Binary is not static: %s\n' "$description" >&2; exit 1 ;;
    esac
done
for binary in init bin/service-test bin/hasardos; do
    if aarch64-linux-gnu-readelf -S "$ROOT_DIR/build/initramfs-arm64/$binary" |
        grep -Eq '\\.(symtab|debug_)'
    then
        printf 'ARM64 initramfs %s still contains symbols or debug sections.\n' "$binary" >&2
        exit 1
    fi
done

KERNEL=${KERNEL:-"$ROOT_DIR/kernel/Image"}
if [ ! -f "$KERNEL" ]; then
    printf 'ARM64 kernel not found: %s\n' "$KERNEL" >&2
    exit 1
fi

log="$ROOT_DIR/build/qemu-arm64.log"
timeout --signal=TERM 30 qemu-system-aarch64 \
    -machine virt \
    -cpu cortex-a57 \
    -m 256M \
    -nographic \
    -no-reboot \
    -kernel "$KERNEL" \
    -initrd "$ROOT_DIR/build/initramfs-arm64.cpio.gz" \
    -append "console=ttyAMA0 rdinit=/init panic=-1" \
    >"$log" 2>&1 || status=$?

status=${status:-0}
if [ "$status" -ne 0 ] && [ "$status" -ne 124 ]; then
    printf 'ARM64 QEMU exited unexpectedly with status %s\n' "$status" >&2
    exit 1
fi

grep -Fq "Run /init as init process" "$log"
grep -Fq "HasardOS init: PID 1 started" "$log"
grep -Fq "args=[\"hello\", \"hasardos-arm64\"]" "$log"
grep -Fq "placed pid" "$log"

printf 'PASS arm64: static init and service boot in QEMU, with cgroup placement\n'
