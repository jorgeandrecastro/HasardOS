#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BUILD_DIR="$ROOT_DIR/build"
DISK="$BUILD_DIR/hasardos.img"
ROOT_SIZE_MB=${ROOT_SIZE_MB:-512}
KERNEL=${KERNEL:-"$ROOT_DIR/kernel/bzImage"}

"$ROOT_DIR/scripts/build-initramfs.sh" >/dev/null

if [ ! -f "$KERNEL" ]; then
    printf 'Kernel not found: %s\n' "$KERNEL" >&2
    exit 1
fi

mkdir -p "$BUILD_DIR"
truncate -s "${ROOT_SIZE_MB}M" "$DISK"

printf 'label: dos\nstart=1MiB,type=83,bootable\n' | sfdisk "$DISK" >/dev/null

LOOP=$(sudo -A losetup --find --show --partscan "$DISK")
PART="${LOOP}p1"
cleanup() {
    if mountpoint -q "$BUILD_DIR/disk-mnt" 2>/dev/null; then
        sudo -A umount "$BUILD_DIR/disk-mnt"
    fi
    sudo -A losetup --detach "$LOOP"
}
trap cleanup EXIT INT TERM

for i in 1 2 3 4 5; do
    [ -b "$PART" ] && break
    sleep 1
done
if [ ! -b "$PART" ]; then
    printf 'Partition device not available: %s\n' "$PART" >&2
    exit 1
fi

sudo -A mkfs.ext4 -F -q "$PART"
mkdir -p "$BUILD_DIR/disk-mnt"
sudo -A mount "$PART" "$BUILD_DIR/disk-mnt"

sudo -A mkdir -p \
    "$BUILD_DIR/disk-mnt/boot/slot-a" \
    "$BUILD_DIR/disk-mnt/boot/slot-b" \
    "$BUILD_DIR/disk-mnt/boot/grub"

for slot in a b; do
    sudo -A cp "$KERNEL" "$BUILD_DIR/disk-mnt/boot/slot-$slot/kernel"
    sudo -A cp "$BUILD_DIR/initramfs.cpio.gz" \
        "$BUILD_DIR/disk-mnt/boot/slot-$slot/initramfs.cpio.gz"
done

cat > "$BUILD_DIR/grub.cfg" <<'EOF'
set timeout=1
serial --unit=0 --speed=115200
terminal_input serial
terminal_output serial

load_env
if [ -z "$active" ]; then
    set active=a
    set confirmed=true
    set attempts=0
fi

set selected="$active"
if [ "$confirmed" = "false" ]; then
    if [ -n "$attempted" ]; then
        if [ "$attempts" = "3" ]; then
            unset attempted
            set confirmed=true
            set attempts=0
            save_env active attempted confirmed attempts
        else
            set selected="$attempted"
            if [ "$attempts" = "0" ]; then
                set attempts=1
            elif [ "$attempts" = "1" ]; then
                set attempts=2
            else
                set attempts=3
            fi
            save_env attempts
        fi
    fi
fi

set default=0
if [ "$selected" = "b" ]; then
    set default=1
fi

menuentry "HasardOS slot A" {
    linux /boot/slot-a/kernel console=ttyS0 rdinit=/init panic=-1 hasardos.boot_device=/dev/sda1 hasardos.slot=$selected
    initrd /boot/slot-a/initramfs.cpio.gz
}

menuentry "HasardOS slot B" {
    linux /boot/slot-b/kernel console=ttyS0 rdinit=/init panic=-1 hasardos.boot_device=/dev/sda1 hasardos.slot=$selected
    initrd /boot/slot-b/initramfs.cpio.gz
}
EOF

grub-script-check "$BUILD_DIR/grub.cfg"
sudo -A cp "$BUILD_DIR/grub.cfg" "$BUILD_DIR/disk-mnt/boot/grub/grub.cfg"
cat > "$BUILD_DIR/hasardos.bootstate" <<'EOF'
active = "a"
confirmed = true
attempts = 0
EOF
sudo -A cp "$BUILD_DIR/hasardos.bootstate" "$BUILD_DIR/disk-mnt/boot/hasardos.bootstate"
sudo -A chown root:root "$BUILD_DIR/disk-mnt/boot/hasardos.bootstate"
sudo -A chmod 0644 "$BUILD_DIR/disk-mnt/boot/hasardos.bootstate"
sudo -A grub-editenv "$BUILD_DIR/disk-mnt/boot/grub/grubenv" create
sudo -A grub-editenv "$BUILD_DIR/disk-mnt/boot/grub/grubenv" \
    set active=a confirmed=true attempts=0

sudo -A grub-install \
    --target=i386-pc \
    --boot-directory="$BUILD_DIR/disk-mnt/boot" \
    --modules="normal linux serial part_msdos ext2 loadenv" \
    "$LOOP" >/dev/null

sudo -A sync
cleanup
trap - EXIT INT TERM

printf 'Disk image created: %s (%s MiB)\n' "$DISK" "$ROOT_SIZE_MB"
