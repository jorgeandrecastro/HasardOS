#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
TARGET=x86_64-unknown-linux-musl

cargo test \
    --manifest-path "$ROOT_DIR/Cargo.toml" \
    --target "$TARGET"

"$ROOT_DIR/scripts/build-initramfs.sh"

INIT="$ROOT_DIR/build/initramfs/init"

file "$INIT"
case "$(file "$INIT")" in
    *"static"*) ;;
    *)
        printf 'Unexpected dynamic or unknown binary type.\n' >&2
        exit 1
        ;;
esac
if file "$INIT" | grep -Fq "with debug_info"; then
    printf 'Initramfs init still contains debug information.\n' >&2
    exit 1
fi
if readelf -S "$INIT" | grep -Eq '\\.(symtab|debug_)'; then
    printf 'Initramfs init still contains symbols or debug sections.\n' >&2
    exit 1
fi
for binary in service-test hasardos; do
    if readelf -S "$ROOT_DIR/build/initramfs/bin/$binary" | grep -Eq '\\.(symtab|debug_)'; then
        printf 'Initramfs %s still contains symbols or debug sections.\n' "$binary" >&2
        exit 1
    fi
done

gzip -t "$ROOT_DIR/build/initramfs.cpio.gz"
gzip -dc "$ROOT_DIR/build/initramfs.cpio.gz" | cpio -it | grep -Fx 'init'
gzip -dc "$ROOT_DIR/build/initramfs.cpio.gz" | cpio -it | grep -Fx 'bin/service-test'
gzip -dc "$ROOT_DIR/build/initramfs.cpio.gz" | cpio -it | grep -Fx 'bin/hasardos'
gzip -dc "$ROOT_DIR/build/initramfs.cpio.gz" | cpio -it | grep -Fx 'etc/hasardos/services/test.toml'
gzip -dc "$ROOT_DIR/build/initramfs.cpio.gz" | cpio -it | grep -Fx 'etc/hasardos/services/heartbeat.toml'
if gzip -dc "$ROOT_DIR/build/initramfs.cpio.gz" | cpio -it | grep -Fq 'crash-test.toml'; then
    printf 'Default initramfs contains the crash-test service.\n' >&2
    exit 1
fi
