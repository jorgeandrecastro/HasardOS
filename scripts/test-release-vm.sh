#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BUNDLE="$ROOT_DIR/build/HasardOS-x86_64-test.tar.zst"
CHECK_DIR="$ROOT_DIR/build/release-check"

"$ROOT_DIR/scripts/build-release-vm.sh" >/dev/null
rm -rf "$CHECK_DIR"
mkdir -p "$CHECK_DIR"

tar --zstd -C "$CHECK_DIR" -xf "$BUNDLE"
(
    cd "$CHECK_DIR"
    sha256sum -c SHA256SUMS
)

printf 'PASS release VM: bundle and checksums verified\n'
