#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
OUTPUT="$ROOT_DIR/build/initramfs.cpio.gz"
HASHES="$ROOT_DIR/build/initramfs.sha256"

rm -f "$HASHES"
"$ROOT_DIR/scripts/build-initramfs.sh" >/dev/null
sha256sum "$OUTPUT" >> "$HASHES"
"$ROOT_DIR/scripts/build-initramfs.sh" >/dev/null
sha256sum "$OUTPUT" >> "$HASHES"

FIRST=$(sed -n '1s/[[:space:]].*//p' "$HASHES")
SECOND=$(sed -n '2s/[[:space:]].*//p' "$HASHES")
if [ "$FIRST" != "$SECOND" ]; then
    printf 'Initramfs is not reproducible: %s != %s\n' "$FIRST" "$SECOND" >&2
    exit 1
fi

printf 'PASS reproducibility: initramfs SHA-256 %s\n' "$FIRST"
