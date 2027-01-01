#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
KERNEL_VERSION=6.12.117
ARCH=arm64
DOWNLOAD_DIR="$ROOT_DIR/build/kernel"
SOURCE_DIR="$DOWNLOAD_DIR/linux-$KERNEL_VERSION-arm64"
ARCHIVE="$DOWNLOAD_DIR/linux-$KERNEL_VERSION.tar.xz"
URL="https://cdn.kernel.org/pub/linux/kernel/v6.x"
CROSS_COMPILE=aarch64-linux-gnu-

mkdir -p "$DOWNLOAD_DIR"

if [ ! -f "$ARCHIVE" ]; then
    curl --fail --location --retry 3 \
        "$URL/linux-$KERNEL_VERSION.tar.xz" \
        --output "$ARCHIVE"
fi

if [ ! -d "$SOURCE_DIR" ]; then
    mkdir -p "$SOURCE_DIR"
    tar -xf "$ARCHIVE" -C "$SOURCE_DIR" --strip-components=1
fi

cd "$SOURCE_DIR"
make ARCH="$ARCH" CROSS_COMPILE="$CROSS_COMPILE" defconfig
"$SOURCE_DIR/scripts/config" --file "$SOURCE_DIR/.config" \
    --enable BLK_DEV_INITRD \
    --enable RD_GZIP \
    --enable RD_XZ \
    --enable DEVTMPFS \
    --enable DEVTMPFS_MOUNT \
    --enable PROC_FS \
    --enable SYSFS \
    --enable SERIAL_AMBA_PL011 \
    --enable SERIAL_AMBA_PL011_CONSOLE \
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
make ARCH="$ARCH" CROSS_COMPILE="$CROSS_COMPILE" olddefconfig
make ARCH="$ARCH" CROSS_COMPILE="$CROSS_COMPILE" -j"$(nproc)" Image

mkdir -p "$ROOT_DIR/kernel"
cp "arch/arm64/boot/Image" "$ROOT_DIR/kernel/Image"
cp ".config" "$ROOT_DIR/kernel/config-arm64"
printf 'ARM64 kernel created: %s\n' "$ROOT_DIR/kernel/Image"
