#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
KERNEL_VERSION=6.12.117
RT_VERSION=23
ARCH=x86_64
DOWNLOAD_DIR="$ROOT_DIR/build/kernel"
SOURCE_DIR="$DOWNLOAD_DIR/linux-$KERNEL_VERSION-rt"
ARCHIVE="$DOWNLOAD_DIR/linux-$KERNEL_VERSION.tar.xz"
PATCH_XZ="$DOWNLOAD_DIR/patch-$KERNEL_VERSION-rt$RT_VERSION.patch.xz"
PATCH="$DOWNLOAD_DIR/patch-$KERNEL_VERSION-rt$RT_VERSION.patch"
URL="https://cdn.kernel.org/pub/linux/kernel/v6.x"
RT_URL="https://cdn.kernel.org/pub/linux/kernel/projects/rt/6.12/older"

mkdir -p "$DOWNLOAD_DIR"

if [ ! -f "$ARCHIVE" ]; then
    curl --fail --location --retry 3 \
        "$URL/linux-$KERNEL_VERSION.tar.xz" \
        --output "$ARCHIVE"
fi

if [ ! -f "$PATCH_XZ" ]; then
    curl --fail --location --retry 3 \
        "$RT_URL/patch-$KERNEL_VERSION-rt$RT_VERSION.patch.xz" \
        --output "$PATCH_XZ"
fi

if [ ! -f "$PATCH" ]; then
    xz --decompress --keep --stdout "$PATCH_XZ" > "$PATCH"
fi

if [ ! -d "$SOURCE_DIR" ]; then
    mkdir -p "$SOURCE_DIR"
    tar -xf "$ARCHIVE" -C "$SOURCE_DIR" --strip-components=1
    cd "$SOURCE_DIR"
    patch -p1 --batch --forward < "$PATCH"
else
    cd "$SOURCE_DIR"
fi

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
    --enable IRQ_FORCED_THREADING \
    --enable EXPERT \
    --enable PREEMPT_RT \
    --disable PREEMPT_NONE \
    --disable PREEMPT_VOLUNTARY \
    --disable PREEMPT_DYNAMIC \
    --disable MODULES
make ARCH="$ARCH" olddefconfig
make ARCH="$ARCH" -j"$(nproc)" bzImage

mkdir -p "$ROOT_DIR/kernel"
cp "arch/x86/boot/bzImage" "$ROOT_DIR/kernel/bzImage-rt"
cp ".config" "$ROOT_DIR/kernel/config-x86_64-rt"
printf 'RT kernel created: %s\n' "$ROOT_DIR/kernel/bzImage-rt"
