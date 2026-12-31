#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
OUTPUT="$ROOT_DIR/build/HasardOS.efi"

if [ ! -f "$OUTPUT" ]; then
    "$ROOT_DIR/scripts/build-uki.sh"
fi

file "$OUTPUT"
grep -a -Fq "rdinit=/init" "$OUTPUT"
printf 'PASS UKI: EFI file exists and contains the initrd command line\n'
