#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
ARCH=${1:-x86_64}
VERSION=${2:-0.6.0}
RELEASE=${3:-1}

case "$ARCH" in
x86_64)
    KERNEL=${KERNEL:-"$ROOT_DIR/kernel/bzImage"}
    INITRAMFS=${INITRAMFS:-"$ROOT_DIR/build/initramfs.cpio.gz"}
    ;;
aarch64)
    KERNEL=${KERNEL:-"$ROOT_DIR/kernel/Image"}
    INITRAMFS=${INITRAMFS:-"$ROOT_DIR/build/initramfs-arm64.cpio.gz"}
    ;;
*)
    printf 'Unsupported update architecture: %s\n' "$ARCH" >&2
    exit 1
    ;;
esac

PRIVATE_KEY=${PRIVATE_KEY:-"$ROOT_DIR/keys/update-private.hex"}
OUTPUT=${OUTPUT:-"$ROOT_DIR/build/updates/hasardos-$VERSION-$ARCH.tar.zst"}

if [ ! -f "$KERNEL" ]; then
    printf 'Kernel not found: %s\n' "$KERNEL" >&2
    exit 1
fi
if [ ! -f "$INITRAMFS" ]; then
    printf 'Initramfs not found: %s\n' "$INITRAMFS" >&2
    exit 1
fi
if [ ! -f "$PRIVATE_KEY" ]; then
    printf 'Private key not found: %s\n' "$PRIVATE_KEY" >&2
    exit 1
fi

TARGET_DIR="$ROOT_DIR/build/updates/$VERSION-$ARCH"
mkdir -p "$TARGET_DIR" "$(dirname -- "$OUTPUT")"
rm -rf "$TARGET_DIR"
mkdir -p "$TARGET_DIR"

cp "$KERNEL" "$TARGET_DIR/kernel"
cp "$INITRAMFS" "$TARGET_DIR/initramfs.cpio.gz"
KERNEL_SHA=$(sha256sum "$TARGET_DIR/kernel" | awk '{print $1}')
INITRAMFS_SHA=$(sha256sum "$TARGET_DIR/initramfs.cpio.gz" | awk '{print $1}')

cat > "$TARGET_DIR/update.toml" <<EOF
[update]
format = 1
version = "$VERSION"
arch = "$ARCH"
release = $RELEASE

[files]
"kernel" = "$KERNEL_SHA"
"initramfs.cpio.gz" = "$INITRAMFS_SHA"
EOF

cargo build \
    --manifest-path "$ROOT_DIR/Cargo.toml" \
    --release \
    --target x86_64-unknown-linux-musl \
    --bin update-tool

HOST_TOOL="$ROOT_DIR/target/x86_64-unknown-linux-musl/release/update-tool"
"$HOST_TOOL" sign "$TARGET_DIR" "$PRIVATE_KEY"

tar --zstd \
    -C "$TARGET_DIR" \
    -cf "$OUTPUT" \
    update.toml update.sig kernel initramfs.cpio.gz

printf 'Update bundle created: %s\n' "$OUTPUT"
