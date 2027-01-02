#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)

for requirement in cpio qemu-system-x86_64 qemu-system-aarch64 grub-install strip \
    aarch64-linux-gnu-strip zstd sha256sum
do
    if ! command -v "$requirement" >/dev/null 2>&1; then
        printf 'Missing release-check dependency: %s\n' "$requirement" >&2
        exit 1
    fi
done

[ -f "$ROOT_DIR/kernel/bzImage" ] || {
    printf 'Missing x86_64 kernel: kernel/bzImage\n' >&2
    exit 1
}
[ -f "$ROOT_DIR/kernel/Image" ] || {
    printf 'Missing arm64 kernel: kernel/Image\n' >&2
    exit 1
}

printf '[1/8] Rust formatting\n'
cargo fmt --manifest-path "$ROOT_DIR/Cargo.toml" --check

printf '[1b/8] Rust locked metadata\n'
cargo metadata --manifest-path "$ROOT_DIR/Cargo.toml" --locked --format-version 1 >/dev/null

printf '[1c/8] Rust Clippy strict\n'
cargo clippy \
    --manifest-path "$ROOT_DIR/Cargo.toml" \
    --target x86_64-unknown-linux-musl \
    --bins \
    -- -D warnings

printf '[2/8] Rust unit tests\n'
cargo test \
    --manifest-path "$ROOT_DIR/Cargo.toml" \
    --target x86_64-unknown-linux-musl \
    --bins

printf '[3/8] x86_64 initramfs\n'
"$ROOT_DIR/scripts/test-initramfs.sh"

printf '[3b/8] initramfs reproducibility\n'
"$ROOT_DIR/scripts/test-reproducibility.sh"

printf '[4/8] small VM smoke test\n'
"$ROOT_DIR/scripts/test-vm.sh"

printf '[4b/8] VM stress runs\n'
"$ROOT_DIR/scripts/test-stress.sh"

printf '[5/8] x86_64 QEMU scenarios\n'
"$ROOT_DIR/scripts/test-qemu.sh"

printf '[6/8] signed updates and A/B state\n'
"$ROOT_DIR/scripts/test-update.sh"
"$ROOT_DIR/scripts/test-secrets.sh"

printf '[7/8] ARM64 cross-build and QEMU\n'
"$ROOT_DIR/scripts/test-arm64.sh"

printf '[8/8] BIOS disk image\n'
"$ROOT_DIR/scripts/test-disk.sh"

printf '[extra] persistent ext4 storage\n'
"$ROOT_DIR/scripts/test-storage.sh"

printf '[extra] downloadable release bundle\n'
"$ROOT_DIR/scripts/test-release-vm.sh"

printf '[extra] QCOW2 release image\n'
"$ROOT_DIR/scripts/build-release-vm.sh" >/dev/null
timeout --signal=TERM 20 "$ROOT_DIR/scripts/run-release-vm.sh" \
    >"$ROOT_DIR/build/qemu-release-vm.log" 2>&1 || status=$?
status=${status:-0}
if [ "$status" -ne 0 ] && [ "$status" -ne 124 ]; then
    exit 1
fi
grep -Fq "HasardOS init: PID 1 started" "$ROOT_DIR/build/qemu-release-vm.log"
grep -Fq "selected boot slot a" "$ROOT_DIR/build/qemu-release-vm.log"

printf '[extra] release footprint measurements\n'
"$ROOT_DIR/scripts/measure-image.sh" >/dev/null

printf '[extra] corresponding-source bundle\n'
"$ROOT_DIR/scripts/test-source-bundle.sh"

printf 'PASS release: all HasardOS release checks completed\n'
