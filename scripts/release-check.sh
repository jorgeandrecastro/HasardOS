#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)

printf '[1/8] Rust formatting\n'
cargo fmt --manifest-path "$ROOT_DIR/Cargo.toml" --check

printf '[2/8] Rust unit tests\n'
cargo test \
    --manifest-path "$ROOT_DIR/Cargo.toml" \
    --target x86_64-unknown-linux-musl \
    --bins

printf '[3/8] x86_64 initramfs\n'
"$ROOT_DIR/scripts/test-initramfs.sh"

printf '[4/8] small VM smoke test\n'
"$ROOT_DIR/scripts/test-vm.sh"

printf '[5/8] x86_64 QEMU scenarios\n'
"$ROOT_DIR/scripts/test-qemu.sh"

printf '[6/8] signed updates and A/B state\n'
"$ROOT_DIR/scripts/test-update.sh"

printf '[7/8] ARM64 cross-build and QEMU\n'
"$ROOT_DIR/scripts/test-arm64.sh"

printf '[8/8] BIOS disk image\n'
"$ROOT_DIR/scripts/test-disk.sh"

printf 'PASS release: all HasardOS release checks completed\n'
