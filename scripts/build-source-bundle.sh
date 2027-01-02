#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BUILD_DIR="$ROOT_DIR/build"
SOURCE_DIR="$BUILD_DIR/source-bundle"
OUTPUT="$BUILD_DIR/HasardOS-sources.tar.zst"
KERNEL_SOURCE="$BUILD_DIR/kernel/linux-6.12.117.tar.xz"
KERNEL_CHECKSUMS="$BUILD_DIR/kernel/sha256sums.asc"
RT_PATCH="$BUILD_DIR/kernel/patch-6.12.117-rt23.patch.xz"
KERNEL_URL="https://cdn.kernel.org/pub/linux/kernel/v6.x"
RT_URL="https://cdn.kernel.org/pub/linux/kernel/projects/rt/6.12/older"

mkdir -p "$BUILD_DIR/kernel"
if [ ! -f "$KERNEL_SOURCE" ]; then
    curl --fail --location --retry 3 \
        "$KERNEL_URL/linux-6.12.117.tar.xz" \
        --output "$KERNEL_SOURCE"
fi
if [ ! -f "$KERNEL_CHECKSUMS" ]; then
    curl --fail --location --retry 3 \
        "$KERNEL_URL/sha256sums.asc" \
        --output "$KERNEL_CHECKSUMS"
fi
if [ ! -f "$RT_PATCH" ]; then
    curl --fail --location --retry 3 \
        "$RT_URL/patch-6.12.117-rt23.patch.xz" \
        --output "$RT_PATCH"
fi

EXPECTED=$(grep "linux-6.12.117.tar.xz$" "$KERNEL_CHECKSUMS" | awk '{print $1}')
ACTUAL=$(sha256sum "$KERNEL_SOURCE" | awk '{print $1}')
if [ -z "$EXPECTED" ] || [ "$ACTUAL" != "$EXPECTED" ]; then
    printf 'Linux source checksum mismatch for source bundle.\n' >&2
    exit 1
fi

for required in "$KERNEL_SOURCE" "$KERNEL_CHECKSUMS" "$RT_PATCH" \
    "$ROOT_DIR/kernel/config-x86_64" "$ROOT_DIR/kernel/config-arm64"
do
    if [ ! -f "$required" ]; then
        printf 'Missing source-bundle input: %s\n' "$required" >&2
        exit 1
    fi
done

rm -rf "$SOURCE_DIR"
mkdir -p "$SOURCE_DIR/kernel"

git -C "$ROOT_DIR" archive --format=tar --prefix=hasardos/ HEAD |
    tar -C "$SOURCE_DIR" -xf -
rm -f \
    "$SOURCE_DIR/hasardos/kernel/bzImage" \
    "$SOURCE_DIR/hasardos/kernel/bzImage-rt" \
    "$SOURCE_DIR/hasardos/kernel/Image"

cp "$KERNEL_SOURCE" "$SOURCE_DIR/kernel/"
cp "$KERNEL_CHECKSUMS" "$SOURCE_DIR/kernel/"
cp "$RT_PATCH" "$SOURCE_DIR/kernel/"
cp "$ROOT_DIR/kernel/config-x86_64" "$SOURCE_DIR/kernel/"
cp "$ROOT_DIR/kernel/config-x86_64-rt" "$SOURCE_DIR/kernel/"
cp "$ROOT_DIR/kernel/config-arm64" "$SOURCE_DIR/kernel/"

COMMIT=$(git -C "$ROOT_DIR" rev-parse HEAD)
{
    printf 'HasardOS corresponding-source manifest\n'
    printf 'commit=%s\n' "$COMMIT"
    printf 'linux=6.12.117\n'
    printf 'preempt_rt=23\n'
    printf 'rust_toolchain=%s\n' \
        "$(awk -F '"' '/^channel/ {print $2}' "$ROOT_DIR/rust-toolchain.toml")"
    printf '\nDebian binary package versions:\n'
    dpkg-query -W \
        -f='${Package}=${Version}\n' \
        busybox-static grub-pc-bin iptables libc6
    printf '\nUpstream source archives:\n'
    printf 'linux-6.12.117.tar.xz=https://cdn.kernel.org/pub/linux/kernel/v6.x/linux-6.12.117.tar.xz\n'
    printf 'patch-6.12.117-rt23.patch.xz=https://cdn.kernel.org/pub/linux/kernel/projects/rt/6.12/older/patch-6.12.117-rt23.patch.xz\n'
} > "$SOURCE_DIR/SOURCE_MANIFEST.txt"

cat > "$SOURCE_DIR/SOURCE_OFFER.md" <<'EOF'
# Corresponding source offer

This bundle contains the exact HasardOS repository state, generated kernel
configurations, Linux 6.12.117 source archive and PREEMPT_RT patch used to
build the matching release inputs.

BusyBox, GRUB, iptables and glibc are copied from the Debian binary packages
listed in `SOURCE_MANIFEST.txt`. On a Debian system with the matching
`deb-src` repositories enabled, retrieve their corresponding sources with:

```sh
apt source busybox grub2 iptables glibc
```

Package names and binary versions are recorded in `SOURCE_MANIFEST.txt`.
Use the exact Debian release/source repository matching that manifest.

Rust dependencies are identified by the committed `Cargo.lock` inside the
`hasardos/` directory. Their upstream sources and SPDX license expressions
are recorded by Cargo metadata and the repository third-party notices.
EOF

(
    cd "$SOURCE_DIR"
    find . -type f ! -name SHA256SUMS -print0 | sort -z |
        xargs -0 sha256sum > SHA256SUMS
)

tar --zstd -C "$BUILD_DIR" -cf "$OUTPUT" source-bundle
printf 'Source bundle created: %s\n' "$OUTPUT"
