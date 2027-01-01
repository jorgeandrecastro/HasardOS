#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
TARGET=aarch64-unknown-linux-musl
INITRAMFS="$ROOT_DIR/build/initramfs-arm64"
OUTPUT="$ROOT_DIR/build/initramfs-arm64.cpio.gz"

cargo build \
    --manifest-path "$ROOT_DIR/Cargo.toml" \
    --release \
    --target "$TARGET" \
    --bins

mkdir -p "$INITRAMFS/bin" "$INITRAMFS/etc/hasardos/services" "$INITRAMFS/run/hasardos"
rm -f "$INITRAMFS/init" "$INITRAMFS/bin/service-test" "$INITRAMFS/bin/hasardos"
cp "$ROOT_DIR/target/$TARGET/release/init" "$INITRAMFS/init"
cp "$ROOT_DIR/target/$TARGET/release/service-test" "$INITRAMFS/bin/service-test"
cp "$ROOT_DIR/target/$TARGET/release/hasardos" "$INITRAMFS/bin/hasardos"
aarch64-linux-gnu-strip --strip-all \
    "$INITRAMFS/init" \
    "$INITRAMFS/bin/service-test" \
    "$INITRAMFS/bin/hasardos"
chmod 0755 "$INITRAMFS/init" "$INITRAMFS/bin/service-test" "$INITRAMFS/bin/hasardos"

rm -f "$INITRAMFS/etc/hasardos/services/"*.toml
cat > "$INITRAMFS/etc/hasardos/services/test.toml" <<'EOF'
[service]
name = "service-test"
command = "/bin/service-test"
args = ["hello", "hasardos-arm64"]
restart = "never"
backoff_ms = 250
EOF

cd "$INITRAMFS"
find . -print0 \
    | cpio --null --create --format=newc \
    | gzip -9 > "$OUTPUT"

printf 'ARM64 initramfs created: %s\n' "$OUTPUT"
