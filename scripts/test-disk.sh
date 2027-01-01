#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
DISK="$ROOT_DIR/build/hasardos.img"

"$ROOT_DIR/scripts/build-disk.sh"

file "$DISK"
fdisk -l "$DISK" | grep -F 'Linux'

MOUNT="$ROOT_DIR/build/disk-test-mnt"
LOOP=
cleanup() {
    if mountpoint -q "$MOUNT" 2>/dev/null; then
        sudo -A umount "$MOUNT"
    fi
    if [ -n "$LOOP" ] && losetup "$LOOP" >/dev/null 2>&1; then
        sudo -A losetup --detach "$LOOP"
    fi
}
trap cleanup EXIT INT TERM
LOOP=$(sudo -A losetup --find --show --partscan "$DISK")
PART="${LOOP}p1"
mkdir -p "$MOUNT"
sudo -A mount "$PART" "$MOUNT"
cat > "$ROOT_DIR/build/candidate.bootstate" <<'EOF'
active = "a"
attempted = "b"
confirmed = false
attempts = 0
EOF
sudo -A cp "$ROOT_DIR/build/candidate.bootstate" "$MOUNT/boot/hasardos.bootstate"
sudo -A grub-editenv "$MOUNT/boot/grub/grubenv" \
    set active=a attempted=b confirmed=false attempts=0
sudo -A umount "$MOUNT"
sudo -A losetup --detach "$LOOP"
LOOP=

log="$ROOT_DIR/build/qemu-disk.log"
timeout --signal=TERM 20 "$ROOT_DIR/scripts/run-disk.sh" >"$log" 2>&1 || status=$?
status=${status:-0}
if [ "$status" -ne 0 ] && [ "$status" -ne 124 ]; then
    printf 'Disk QEMU exited unexpectedly with status %s\n' "$status" >&2
    exit 1
fi

grep -Fq "HasardOS init: PID 1 started" "$log"
grep -Fq "selected boot slot b" "$log"
grep -Fq "boot slot confirmed after stability period" "$log"

LOOP=$(sudo -A losetup --find --show --partscan "$DISK")
sudo -A mount "${LOOP}p1" "$MOUNT"
grep -Fq 'active = "b"' "$MOUNT/boot/hasardos.bootstate"
grep -Fq 'confirmed = true' "$MOUNT/boot/hasardos.bootstate"
if grep -Fq 'attempted =' "$MOUNT/boot/hasardos.bootstate"; then
    printf 'Candidate boot remained unconfirmed on disk\n' >&2
    sudo -A umount "$MOUNT"
    sudo -A losetup --detach "$LOOP"
    exit 1
fi
grub_env=$(sudo -A grub-editenv "$MOUNT/boot/grub/grubenv" list)
printf '%s\n' "$grub_env" | grep -Fx 'active=b'
printf '%s\n' "$grub_env" | grep -Fx 'confirmed=true'
if printf '%s\n' "$grub_env" | grep -Fq 'attempted='; then
    printf 'GRUB candidate state remained active after confirmation\n' >&2
    sudo -A umount "$MOUNT"
    sudo -A losetup --detach "$LOOP"
    exit 1
fi
sudo -A umount "$MOUNT"
sudo -A losetup --detach "$LOOP"
LOOP=
trap - EXIT INT TERM

printf 'PASS disk: GRUB selects B and PID 1 persists confirmation on disk\n'
