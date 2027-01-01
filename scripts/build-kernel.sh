#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
KERNEL_VERSION=6.12.117
ARCH=x86_64
DOWNLOAD_DIR="$ROOT_DIR/build/kernel"
SOURCE_DIR="$DOWNLOAD_DIR/linux-$KERNEL_VERSION"
ARCHIVE="$DOWNLOAD_DIR/linux-$KERNEL_VERSION.tar.xz"
CHECKSUMS="$DOWNLOAD_DIR/sha256sums.asc"
URL="https://cdn.kernel.org/pub/linux/kernel/v6.x"

mkdir -p "$DOWNLOAD_DIR"

if [ ! -f "$ARCHIVE" ]; then
    curl --fail --location --retry 3 \
        "$URL/linux-$KERNEL_VERSION.tar.xz" \
        --output "$ARCHIVE"
fi

curl --fail --location --retry 3 \
    "$URL/sha256sums.asc" \
    --output "$CHECKSUMS"

EXPECTED=$(grep "linux-$KERNEL_VERSION.tar.xz$" "$CHECKSUMS" | awk '{print $1}')
if [ -z "$EXPECTED" ]; then
    printf 'Checksum for Linux %s was not found.\n' "$KERNEL_VERSION" >&2
    exit 1
fi
ACTUAL=$(sha256sum "$ARCHIVE" | awk '{print $1}')
if [ "$ACTUAL" != "$EXPECTED" ]; then
    printf 'Linux archive checksum mismatch: expected %s, got %s.\n' "$EXPECTED" "$ACTUAL" >&2
    exit 1
fi

if [ ! -d "$SOURCE_DIR" ]; then
    tar -C "$DOWNLOAD_DIR" -xf "$ARCHIVE"
fi

cd "$SOURCE_DIR"
make ARCH="$ARCH" defconfig
"$SOURCE_DIR/scripts/config" --file "$SOURCE_DIR/.config" \
    --enable BLK_DEV_INITRD \
    --enable RD_GZIP \
    --enable RD_XZ \
    --enable DEVTMPFS \
    --enable DEVTMPFS_MOUNT \
    --enable PROC_FS \
    --enable SYSFS \
    --enable SERIAL_8250 \
    --enable SERIAL_8250_CONSOLE \
    --enable PCI \
    --enable ACPI \
    --enable VIRTIO_PCI \
    --enable VIRTIO_BLK \
    --enable BRIDGE \
    --enable VETH \
    --enable SOFT_WATCHDOG \
    --enable CGROUPS \
    --enable CGROUP_PIDS \
    --enable CGROUP_SCHED \
    --enable FAIR_GROUP_SCHED \
    --enable CFS_BANDWIDTH \
    --enable MEMCG \
    --disable MODULES
make ARCH="$ARCH" olddefconfig
make ARCH="$ARCH" -j"$(nproc)" bzImage

mkdir -p "$ROOT_DIR/kernel"
cp "arch/x86/boot/bzImage" "$ROOT_DIR/kernel/bzImage"
cp ".config" "$ROOT_DIR/kernel/config-x86_64"
printf 'Kernel created: %s\n' "$ROOT_DIR/kernel/bzImage"
