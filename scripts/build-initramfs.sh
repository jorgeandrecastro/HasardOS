#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
TARGET=x86_64-unknown-linux-musl
INITRAMFS="$ROOT_DIR/build/initramfs"
OUTPUT="$ROOT_DIR/build/initramfs.cpio.gz"

cargo build \
    --manifest-path "$ROOT_DIR/Cargo.toml" \
    --release \
    --target "$TARGET" \
    --bins

mkdir -p "$INITRAMFS"
rm -f "$INITRAMFS/init"
cp "$ROOT_DIR/target/$TARGET/release/init" "$INITRAMFS/init"
chmod 0755 "$INITRAMFS/init"

mkdir -p "$INITRAMFS/bin" "$INITRAMFS/etc/hasardos/services"
cp "$ROOT_DIR/target/$TARGET/release/service-test" "$INITRAMFS/bin/service-test"
chmod 0755 "$INITRAMFS/bin/service-test"

cat > "$INITRAMFS/etc/hasardos/services/test.toml" <<'EOF'
[service]
name = "service-test"
command = "/bin/service-test"
args = ["hello", "hasardos"]
restart = "always"
backoff_ms = 250
EOF

cat > "$INITRAMFS/etc/hasardos/services/crash-test.toml" <<'EOF'
[service]
name = "crash-test"
command = "/bin/service-test"
args = ["--exit-after-ms", "500"]
restart = "on-failure"
backoff_ms = 250
EOF

cd "$INITRAMFS"
find . -print0 \
    | cpio --null --create --format=newc \
    | gzip -9 > "$OUTPUT"

printf 'Initramfs created: %s\n' "$OUTPUT"
