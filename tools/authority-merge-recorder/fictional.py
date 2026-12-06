#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes the fictional records of the authority merge proof (task 9.4a3).

    python3 tools/authority-merge-recorder/fictional.py \
        > crates/elzevir-store/tests/data/authority-merge-fictional.mrc

Five bibliographic records that name two spellings of one person ("Ribeyro, Lia" and
"Ribeiro, Lia, 1950-") and two topics ("Hortas", "Horticultura"), in every way a merge has
to handle: the removed authority alone, the kept one alone, both in different roles, both
in the same role, both as subjects, and a record that names neither. Every name and title
is invented. The records carry no `$9`: record.pl links them to the authorities it creates
on the oracle, and Elzevir links by heading.
"""
import sys

FT, RT, US = b"\x1e", b"\x1d", b"\x1f"


def field(tag, indicators, *subfields):
    data = indicators.encode() + b"".join(US + code.encode() + value.encode() for code, value in subfields)
    return tag, data + FT


def record(*fields):
    directory, body = b"", b""
    for tag, data in fields:
        directory += tag.encode() + b"%04d%05d" % (len(data), len(body))
        body += data
    base = 24 + len(directory) + 1
    leader = b"%05dnam a22%05d a 4500" % (base + len(body) + 1, base)
    return leader + directory + FT + body + RT


REMOVED = ("a", "Ribeyro, Lia,")
KEPT = (("a", "Ribeiro, Lia,"), ("d", "1950-"))

RECORDS = [
    record(
        field("100", "1 ", REMOVED, ("e", "autor.")),
        field("245", "10", ("a", "Contos da vila de exemplo.")),
        field("650", " 4", ("a", "Hortas.")),
    ),
    record(
        field("100", "1 ", *KEPT, ("e", "autor.")),
        field("245", "10", ("a", "Guia da vila.")),
        field("650", " 4", ("a", "Horticultura.")),
    ),
    record(
        field("100", "1 ", *KEPT, ("e", "autor.")),
        field("245", "10", ("a", "Cartas de exemplo.")),
        field("650", " 4", ("a", "Hortas.")),
        field("650", " 4", ("a", "Horticultura.")),
        field("700", "1 ", REMOVED, ("e", "ilustrador.")),
    ),
    record(
        field("100", "1 ", REMOVED, ("e", "autor.")),
        field("245", "10", ("a", "Diário da horta.")),
        field("700", "1 ", *KEPT, ("e", "autor.")),
    ),
    record(
        field("100", "1 ", ("a", "Fontes, Caio,"), ("e", "autor.")),
        field("245", "10", ("a", "Jardins de exemplo.")),
        field("650", " 4", ("a", "Jardins.")),
    ),
]

sys.stdout.buffer.write(b"".join(RECORDS))
