#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)

[ -s "$ROOT_DIR/LICENSE" ]
[ -s "$ROOT_DIR/THIRD_PARTY_NOTICES.md" ]
grep -Fq 'GNU GENERAL PUBLIC LICENSE' "$ROOT_DIR/LICENSE"
grep -Fq 'Third-party notices' "$ROOT_DIR/THIRD_PARTY_NOTICES.md"

if git -C "$ROOT_DIR" ls-files keys | grep -q .; then
    printf 'Private key files are tracked by Git\n' >&2
    exit 1
fi

FOUND=0
for bundle in "$ROOT_DIR"/build/updates/*.tar.zst; do
    [ -f "$bundle" ] || continue
    if tar --zstd -tf "$bundle" 2>/dev/null | grep -E '(^|/)(private|secret|update-private)' >/dev/null; then
        printf 'Update bundle contains private key material: %s\n' "$bundle" >&2
        exit 1
    fi
done

printf 'PASS secrets: no private key files or bundle key material detected\n'
