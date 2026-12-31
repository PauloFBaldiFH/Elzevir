#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Independent reading of a Biblioteca Facil backup (.bkp).

Shares no code with Elzevir. For each table it prints, as
../dump-tables/oracle.py does, the columns, the rows and the SHA-256 of the
cells, header included, and then the rows the table's own header states and
the deleted rows. It never prints a value. Usage: oracle.py BACKUP
"""
import datetime
import hashlib
import pathlib
import struct
import sys
import zlib


def files(data):
    """The decompressed .dat files, found by walking the directory."""
    at = 32 + 1 + data[32]
    (count,) = struct.unpack_from("<I", data, at)
    at += 4
    for _ in range(count):
        at += 1 + data[at]
    while at < len(data):
        name = data[at + 1 : at + 1 + data[at]].decode("ascii")
        at += 1 + len(name) + (4 if name.endswith(".dat") else 0)
        (size,) = struct.unpack_from("<Q", data, at)
        at += 8 + 16 + 1
        content = b""
        while len(content) < size:
            (packed,) = struct.unpack_from("<I", data, at)
            content += zlib.decompress(data[at + 4 : at + 4 + packed])
            at += 4 + packed
        assert len(content) == size
        if name.endswith(".dat"):
            yield name[:-4], content


def cell(row, kind, offset, size):
    if row[offset] == 0:
        return ""
    value = row[offset + 1 : offset + 1 + size]
    if kind == 1:
        return value[: value.index(0)].decode("cp1252")
    if kind == 2:
        return datetime.date.fromordinal(struct.unpack("<i", value)[0]).isoformat()
    if kind == 4:
        return "true" if any(value) else "false"
    return str(int.from_bytes(value, "little", signed=True))


def main(path):
    lines = []
    for name, data in files(pathlib.Path(path).read_bytes()):
        (following,) = struct.unpack_from("<I", data, 29)
        stored = following - 1
        stated, width, count = struct.unpack_from("<IHH", data, 41)
        fields = []
        for start in range(512, 512 + 768 * count, 768):
            text = data[start + 3 : start + 3 + data[start + 2]].decode("cp1252")
            (size,) = struct.unpack_from("<H", data, start + 169)
            (offset,) = struct.unpack_from("<H", data, start + 172)
            fields.append((text, data[start + 164], offset, size))
        rows = [[field[0] for field in fields]]
        deleted = 0
        body = data[512 + 768 * count :]
        assert len(body) == stored * width
        for start in range(0, len(body), width):
            row = body[start : start + width]
            if row[0]:
                deleted += 1
                continue
            assert hashlib.md5(row[25:]).digest() == row[9:25]
            rows.append([cell(row, *field[1:]) for field in fields])
        digest = hashlib.sha256()
        for row in rows:
            for value in row:
                digest.update(value.encode() + b"\x1f")
            digest.update(b"\x1e")
        lines.append(
            f"{name}\t{len(fields)}\t{len(rows) - 1}\t{digest.hexdigest()}\t{stated}\t{deleted}"
        )
    print("\n".join(sorted(lines)))


if __name__ == "__main__":
    main(sys.argv[1])
