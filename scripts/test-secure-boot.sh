#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BUILD="$ROOT_DIR/build"
CERT="$ROOT_DIR/keys/uki-certificate.pem"
KEY="$ROOT_DIR/keys/uki-private.pem"

"$ROOT_DIR/scripts/build-uki-disk.sh"

openssl x509 -in "$CERT" -outform DER -out "$BUILD/uki-db.der"
cert-to-efi-sig-list -g 11111111-2222-3333-4444-555555555555 \
    "$BUILD/uki-db.der" "$BUILD/uki-db.esl"

cp /usr/share/OVMF/OVMF_VARS_4M.ms.fd "$BUILD/OVMF_VARS_UKI_TEST.fd"

log="$BUILD/qemu-secure-boot.log"
timeout --signal=TERM 20 qemu-system-x86_64 \
    -machine q35,smm=on \
    -m 128M \
    -nographic \
    -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.secboot.fd \
    -drive if=pflash,format=raw,file="$BUILD/OVMF_VARS_UKI_TEST.fd" \
    -drive file="$BUILD/HasardOS-uki.img",format=raw,if=ide \
    >"$log" 2>&1 || status=$?

status=${status:-0}
if [ "$status" -ne 0 ] && [ "$status" -ne 124 ]; then
    exit 1
fi

grep -Fq "HasardOS init: PID 1 started" "$log"
grep -Fq "Run /init as init process" "$log"
printf 'PASS secure boot: signed UKI reaches PID 1 under OVMF\n'
