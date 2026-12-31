#!/usr/bin/env python3

import gzip
import sys


def align4(value):
    return (value + 3) & ~3


def parse_fields(header):
    if header[:6] != b"070701":
        raise RuntimeError("archive is not newc format")
    return [int(header[index:index + 8], 16) for index in range(6, 110, 8)]


def encode_header(fields):
    return b"070701" + b"".join(f"{value:08x}".encode("ascii") for value in fields)


def main():
    if len(sys.argv) != 3:
        raise SystemExit("usage: normalize-cpio.py INPUT OUTPUT_CPIO_GZ")

    source = sys.stdin.buffer if sys.argv[1] == "-" else open(sys.argv[1], "rb")
    archive = source.read()
    position = 0
    inode = 1
    normalized = bytearray()

    while position + 110 <= len(archive):
        header = archive[position:position + 110]
        fields = parse_fields(header)
        mode = fields[1]
        filesize = fields[6]
        namesize = fields[11]
        name_start = position + 110
        name_end = name_start + namesize
        data_start = align4(name_end)
        data_end = data_start + filesize
        if data_end > len(archive):
            raise RuntimeError("truncated cpio data")

        name = archive[name_start:name_end]
        data = archive[data_start:data_end]
        normalized_fields = [
            inode,
            mode,
            0,
            0,
            1,
            0,
            filesize,
            0,
            0,
            0,
            0,
            namesize,
            0,
        ]
        normalized_header = encode_header(normalized_fields)
        normalized.extend(normalized_header)
        normalized.extend(name)
        normalized.extend(b"\0" * ((- (len(normalized_header) + namesize)) % 4))
        normalized.extend(data)
        normalized.extend(b"\0" * ((-filesize) % 4))

        inode += 1
        position = align4(data_end)
        if name.rstrip(b"\0") == b"TRAILER!!!":
            break

    with open(sys.argv[2], "wb") as output:
        with gzip.GzipFile(fileobj=output, mode="wb", filename="", mtime=0, compresslevel=9) as gzip_output:
            gzip_output.write(normalized)


if __name__ == "__main__":
    main()
