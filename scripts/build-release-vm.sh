#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BUILD_DIR="$ROOT_DIR/build"
RAW="$BUILD_DIR/hasardos.img"
QCOW2="$BUILD_DIR/HasardOS-x86_64.qcow2"
BUNDLE="$BUILD_DIR/HasardOS-x86_64-test.tar.zst"

"$ROOT_DIR/scripts/build-disk.sh"

qemu-img convert -f raw -O qcow2 "$RAW" "$QCOW2"
qemu-img resize "$QCOW2" 512M >/dev/null

cat > "$BUILD_DIR/run-hasardos-vm.sh" <<'EOF'
#!/usr/bin/env sh
set -eu

IMAGE_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
IMAGE="$IMAGE_DIR/HasardOS-x86_64.qcow2"

exec qemu-system-x86_64 \
    -machine q35 \
    -m 128M \
    -nographic \
    -no-reboot \
    -drive "file=$IMAGE,format=qcow2,if=ide" \
    -boot c
EOF
chmod 0755 "$BUILD_DIR/run-hasardos-vm.sh"

cp "$ROOT_DIR/LICENSE" "$BUILD_DIR/LICENSE"
cp "$ROOT_DIR/THIRD_PARTY_NOTICES.md" "$BUILD_DIR/THIRD_PARTY_NOTICES.md"

sha256sum "$RAW" "$QCOW2" \
    > "$BUILD_DIR/HasardOS-SHA256.txt"
(
    cd "$BUILD_DIR"
    sha256sum HasardOS-x86_64.qcow2 run-hasardos-vm.sh \
        LICENSE THIRD_PARTY_NOTICES.md \
        > SHA256SUMS
)

tar --zstd \
    -C "$BUILD_DIR" \
    -cf "$BUNDLE" \
    HasardOS-x86_64.qcow2 \
    run-hasardos-vm.sh \
    SHA256SUMS \
    LICENSE \
    THIRD_PARTY_NOTICES.md

printf 'Raw disk: %s\n' "$RAW"
printf 'QCOW2: %s\n' "$QCOW2"
printf 'Test bundle: %s\n' "$BUNDLE"
