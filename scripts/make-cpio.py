#!/usr/bin/env python3

import gzip
import os
import stat
import sys


def align4(data):
    padding = (-len(data)) % 4
    return data + b"\0" * padding


def entry_header(inode, mode, size, name):
    name_bytes = name.encode("utf-8") + b"\0"
    fields = (
        0x070701,
        inode,
        mode,
        0,
        1,
        0,
        size,
        0,
        0,
        0,
        0,
        len(name_bytes),
        0,
    )
    return (
        b"070701"
        + b"".join(f"{value:08x}".encode("ascii") for value in fields[1:])
        + name_bytes
    )


def padded_entry(output, inode, mode, name, data=b""):
    header = entry_header(inode, mode, len(data), name)
    output.write(align4(header))
    output.write(align4(data))


def main():
    if len(sys.argv) != 3:
        raise SystemExit("usage: make-cpio.py ROOT OUTPUT_CPIO_GZ")

    root = os.path.abspath(sys.argv[1])
    output_path = sys.argv[2]
    entries = []
    for current, directories, files in os.walk(root):
        directories.sort()
        files.sort()
        entries.append((current, True))
        for name in files:
            entries.append((os.path.join(current, name), False))

    entries.sort(key=lambda item: os.path.relpath(item[0], root))
    inode = 1
    raw_output = b""
    chunks = []
    for path, is_directory in entries:
        relative = os.path.relpath(path, root)
        name = "." if relative == "." else relative
        if is_directory:
            mode = stat.S_IFDIR | 0o755
            data = b""
        else:
            executable = os.path.basename(path) in ("init", "service-test")
            mode = stat.S_IFREG | (0o755 if executable else 0o644)
            with open(path, "rb") as source:
                data = source.read()
        chunks.append((inode, mode, name, data))
        inode += 1

    for inode, mode, name, data in chunks:
        header = entry_header(inode, mode, len(data), name)
        raw_output += align4(header)
        raw_output += align4(data)

    trailer_name = "TRAILER!!!"
    trailer_header = entry_header(inode, 0, 0, trailer_name)
    raw_output += align4(trailer_header)

    with open(output_path, "wb") as compressed:
        with gzip.GzipFile(fileobj=compressed, mode="wb", filename="", mtime=0, compresslevel=9) as gzip_output:
            gzip_output.write(raw_output)


if __name__ == "__main__":
    main()
