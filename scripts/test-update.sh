#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
TARGET=x86_64-unknown-linux-musl
KEY_DIR="$ROOT_DIR/build/updates/test-keys"
PRIVATE="$KEY_DIR/update-private.hex"
PUBLIC="$KEY_DIR/update-public.hex"
OUTPUT="$ROOT_DIR/build/updates/test-update.tar.zst"
BUNDLE="$ROOT_DIR/build/updates/test-bundle"

mkdir -p "$KEY_DIR"
rm -rf "$BUNDLE"
mkdir -p "$BUNDLE"
printf 'hasardos test payload\n' > "$BUNDLE/payload.bin"

cat > "$BUNDLE/update.toml" <<EOF
[update]
format = 1
version = "0.6.0-test"
arch = "x86_64"
release = 1

[files]
"payload.bin" = "$(sha256sum "$BUNDLE/payload.bin" | awk '{print $1}')"
EOF

cargo build \
    --manifest-path "$ROOT_DIR/Cargo.toml" \
    --release \
    --target "$TARGET" \
    --bin update-tool

TOOL="$ROOT_DIR/target/$TARGET/release/update-tool"
"$TOOL" keygen "$PRIVATE" "$PUBLIC"
"$TOOL" sign "$BUNDLE" "$PRIVATE"
"$TOOL" verify "$BUNDLE" "$PUBLIC"

tar --zstd -C "$BUNDLE" -cf "$OUTPUT" update.toml update.sig payload.bin
rm -rf "$BUNDLE/payload.bin"
if "$TOOL" verify "$BUNDLE" "$PUBLIC" 2>/dev/null; then
    printf 'Tampered update unexpectedly passed verification\n' >&2
    exit 1
fi

rm -rf "$BUNDLE"
mkdir -p "$BUNDLE"
tar --zstd -C "$BUNDLE" -xf "$OUTPUT"
"$TOOL" verify "$BUNDLE" "$PUBLIC"

printf 'PASS update: signed bundle verifies and tampering is rejected\n'
