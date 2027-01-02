#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BUNDLE="$ROOT_DIR/build/HasardOS-sources.tar.zst"
CHECK_DIR="$ROOT_DIR/build/source-bundle-check"

"$ROOT_DIR/scripts/build-source-bundle.sh" >/dev/null
rm -rf "$CHECK_DIR"
mkdir -p "$CHECK_DIR"
tar --zstd -C "$CHECK_DIR" -xf "$BUNDLE"

(
    cd "$CHECK_DIR/source-bundle"
    sha256sum -c SHA256SUMS
    grep -Fq "commit=$(git -C "$ROOT_DIR" rev-parse HEAD)" SOURCE_MANIFEST.txt
    test -f hasardos/LICENSE
    test -f hasardos/Cargo.lock
    test -f hasardos/THIRD_PARTY_NOTICES.md
    test ! -e hasardos/kernel/bzImage-rt
    test ! -e hasardos/kernel/Image
    test -f kernel/linux-6.12.117.tar.xz
    test -f kernel/patch-6.12.117-rt23.patch.xz
    test -f kernel/config-x86_64
    test -f kernel/config-arm64
)

printf 'PASS sources: corresponding-source bundle and checksums verified\n'
