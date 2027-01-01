#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BUNDLE="$ROOT_DIR/build/HasardOS-x86_64-test.tar.zst"
CHECK_DIR="$ROOT_DIR/build/release-check"
LOG="$ROOT_DIR/build/qemu-release-bundle.log"

"$ROOT_DIR/scripts/build-release-vm.sh" >/dev/null
rm -rf "$CHECK_DIR"
mkdir -p "$CHECK_DIR"

tar --zstd -C "$CHECK_DIR" -xf "$BUNDLE"
(
    cd "$CHECK_DIR"
    sha256sum -c SHA256SUMS
    grep -Fq "GNU GENERAL PUBLIC LICENSE" LICENSE
    grep -Fq "Third-party notices" THIRD_PARTY_NOTICES.md
)

status=0
timeout --signal=TERM 20 "$CHECK_DIR/run-hasardos-vm.sh" >"$LOG" 2>&1 || status=$?
if [ "$status" -ne 0 ] && [ "$status" -ne 124 ]; then
    printf 'Extracted release launcher exited with status %s\n' "$status" >&2
    tail -n 30 "$LOG" >&2
    exit 1
fi

grep -Fq "HasardOS init: PID 1 started" "$LOG"
grep -Fq "selected boot slot a" "$LOG"
printf 'PASS release VM: checksums verified and extracted launcher booted PID 1\n'
