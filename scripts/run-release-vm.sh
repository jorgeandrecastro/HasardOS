#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
IMAGE="$ROOT_DIR/build/HasardOS-x86_64.qcow2"

if [ ! -f "$IMAGE" ]; then
    "$ROOT_DIR/scripts/build-release-vm.sh"
fi

qemu-system-x86_64 \
    -machine q35 \
    -m 128M \
    -nographic \
    -no-reboot \
    -drive "file=$IMAGE,format=qcow2,if=ide" \
    -boot c
