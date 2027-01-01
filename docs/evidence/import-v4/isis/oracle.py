# SPDX-License-Identifier: GPL-3.0-or-later
"""Reads a base of ISIS by itself and prints one line for each table Elzevir makes.

    python3 -I oracle.py BASE.mst BASE.XRF CODE [BASE.FDT]
    python3 -I oracle.py --fields BASE.mst BASE.XRF
"""

import hashlib
import pathlib
import re
import struct
import sys


def records(mst, xrf):
    """Every record by its number, without fields when it is deleted."""
    following = struct.unpack_from("<i", mst, 4)[0]
    for mfn in range(1, following):
        block, place = divmod(mfn - 1, 127)
        pointer = struct.unpack_from("<i", xrf, block * 512 + 4 + place * 4)[0]
        if pointer <= 0:
            yield mfn, None, None
            continue
        start = ((pointer >> 11) - 1) * 512 + (pointer & 511)
        number, length, _, _, base, count, status = struct.unpack_from("<ihihhhh", mst, start)
        assert (number, base, status) == (mfn, 18 + 6 * count, 0)
        assert start + abs(length) <= len(mst)
        fields = []
        for entry in range(count):
            tag, offset, size = struct.unpack_from("<hhh", mst, start + 18 + 6 * entry)
            assert base + offset + size <= abs(length)
            fields.append((tag, mst[start + base + offset :][:size]))
        yield mfn, start, fields


def values(field):
    """The subfields of a field, by lowercase letter; "" is before the first."""
    parts = re.split(rb"\^([0-9A-Za-z])", field)
    pairs = [("", parts[0])]
    pairs += [(code.decode().lower(), text) for code, text in zip(parts[1::2], parts[2::2])]
    return [(code, text) for code, text in pairs if text]


def labels(path):
    names = {}
    if path:
        text = pathlib.Path(path).read_bytes().decode("cp850")
        for line in text.split("***", 1)[1].splitlines()[1:]:
            if line[50:].split():
                names[int(line[50:].split()[0])] = " ".join(line[:30].split())
    return names


def line(name, rows, deleted):
    digest = hashlib.sha256()
    for row in rows:
        for value in row:
            digest.update(value.encode() + b"\x1f")
        digest.update(b"\x1e")
    print(f"{name}\t{len(rows[0])}\t{len(rows) - 1}\t{digest.hexdigest()}\t{deleted}")


def main(mst, xrf, code, fdt=None):
    base = pathlib.Path(mst).stem
    everything = list(records(pathlib.Path(mst).read_bytes(), pathlib.Path(xrf).read_bytes()))
    live = sorted((start, mfn, fields) for mfn, start, fields in everything if fields)
    names = labels(fdt)
    columns = sorted({(t, c) for _, _, fields in live for t, f in fields for c, _ in values(f)})

    def header(tag, letter):
        text = f"{tag}^{letter}" if letter else str(tag)
        return f"{text} {names[tag]}" if tag in names else text

    def cell(fields, letter):
        parts = [[v.decode(code) for c, v in values(f) if c == letter] for f in fields]
        return "|".join("|".join(part) for part in parts) if any(parts) else ""

    rows = [["mfn"] + [header(*column) for column in columns]]
    for _, mfn, fields in live:
        rows.append([str(mfn)] + [cell([f for t, f in fields if t == tag], c) for tag, c in columns])
    line(base, rows, len(everything) - len(live))
    for tag in sorted({t for t, _ in columns}):
        times = [(mfn, [f for t, f in fields if t == tag]) for _, mfn, fields in live]
        if max(len(fields) for _, fields in times) < 2:
            continue
        own = [c for t, c in columns if t == tag]
        rows = [["mfn", "occurrence"] + [header(tag, c) for c in own]]
        for mfn, fields in times:
            for place, field in enumerate(fields, 1):
                rows.append([str(mfn), str(place)] + [cell([field], c) for c in own])
        line(f"{base}.{tag}", rows, 0)


if sys.argv[1] == "--fields":
    for mfn, _, fields in records(*(pathlib.Path(p).read_bytes() for p in sys.argv[2:4])):
        for tag, field in sorted(fields or [], key=lambda field: field[0]):
            print(mfn, tag, field.hex())
else:
    main(*sys.argv[1:])
