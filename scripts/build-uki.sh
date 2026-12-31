#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BUILD_DIR="$ROOT_DIR/build/uki"
KERNEL=${KERNEL:-"$ROOT_DIR/kernel/bzImage"}
INITRAMFS=${INITRAMFS:-"$ROOT_DIR/build/initramfs.cpio.gz"}
OUTPUT="$ROOT_DIR/build/HasardOS.efi"

"$ROOT_DIR/scripts/build-initramfs.sh" >/dev/null
mkdir -p "$BUILD_DIR"

mkdir -p "$ROOT_DIR/keys"
if [ ! -f "$ROOT_DIR/keys/uki-private.pem" ] || [ ! -f "$ROOT_DIR/keys/uki-certificate.pem" ]; then
    openssl req -new -x509 -newkey rsa:2048 -nodes \
        -keyout "$ROOT_DIR/keys/uki-private.pem" \
        -out "$ROOT_DIR/keys/uki-certificate.pem" \
        -days 365 \
        -subj "/CN=HasardOS Test Signing/" \
        -outform PEM >/dev/null 2>&1
    chmod 0600 "$ROOT_DIR/keys/uki-private.pem"
    chmod 0644 "$ROOT_DIR/keys/uki-certificate.pem"
fi

cat > "$BUILD_DIR/hasardos.cmdline" <<'EOF'
console=ttyS0 rdinit=/init panic=-1
EOF

ukify build \
    --linux="$KERNEL" \
    --initrd="$INITRAMFS" \
    --cmdline="console=ttyS0 rdinit=/init panic=-1" \
    --os-release="NAME=HasardOS" \
    --secureboot-private-key="$ROOT_DIR/keys/uki-private.pem" \
    --secureboot-certificate="$ROOT_DIR/keys/uki-certificate.pem" \
    --output="$OUTPUT"

printf 'UKI created: %s\n' "$OUTPUT"
