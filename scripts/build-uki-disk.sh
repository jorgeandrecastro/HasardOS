#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BUILD_DIR="$ROOT_DIR/build"
DISK="$BUILD_DIR/HasardOS-uki.img"
ESP="$BUILD_DIR/uki-esp"

"$ROOT_DIR/scripts/build-uki.sh"
mkdir -p "$ESP/EFI/BOOT"
cp "$BUILD_DIR/HasardOS.efi" "$ESP/EFI/BOOT/BOOTX64.EFI"

truncate -s 64M "$DISK"
sudo -A parted -s "$DISK" mklabel gpt
sudo -A parted -s "$DISK" mkpart primary fat32 1MiB 63MiB
sudo -A parted -s "$DISK" set 1 esp on

LOOP=$(sudo -A losetup --find --show --partscan "$DISK")
PART="${LOOP}p1"
cleanup() {
    if mountpoint -q "$ESP" 2>/dev/null; then
        sudo -A umount "$ESP"
    fi
    sudo -A losetup --detach "$LOOP"
}
trap cleanup EXIT INT TERM

for i in 1 2 3 4 5; do
    [ -b "$PART" ] && break
    sleep 1
done
sudo -A mkfs.vfat -F 32 "$PART"
sudo -A mount "$PART" "$ESP"
sudo -A mkdir -p "$ESP/EFI/BOOT"
sudo -A cp "$BUILD_DIR/HasardOS.efi" "$ESP/EFI/BOOT/BOOTX64.EFI"
sudo -A sync
cleanup
trap - EXIT INT TERM

printf 'UKI EFI disk created: %s\n' "$DISK"
