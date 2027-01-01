#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
OUTPUT="$ROOT_DIR/build/measurements-test.txt"

"$ROOT_DIR/scripts/measure-image.sh" "$OUTPUT" >/dev/null

awk -F= '
    $1 == "kernel_bytes" && $2 > 0 { kernel = 1 }
    $1 == "initramfs_compressed_bytes" && $2 > 0 { initramfs = 1 }
    $1 == "boot_system_bytes" && $2 > 0 { boot = 1 }
    $1 == "qcow2_file_bytes" && $2 > 0 { qcow2 = 1 }
    END {
        if (!kernel || !initramfs || !boot || !qcow2) {
            exit 1
        }
    }
' "$OUTPUT"

printf 'PASS measurements: image footprint values are non-zero\n'
