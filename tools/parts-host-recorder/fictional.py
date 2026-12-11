# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes the fictional catalog of the parts and host proof (task 9.5e).

    python3 tools/parts-host-recorder/fictional.py \
        crates/elzevir-store/tests/data/parts-host-fictional.mrc

Every title and number here is invented: no record comes from any library. The same
MARC21 records (ISO 2709, UTF-8) are stored both in the Koha oracle and in Elzevir's test,
so Koha's component list and Elzevir's parts can be compared host by host
(docs/specs/catalog/parts-and-host.md, item 28). `001` holds a number from 9500001 (all
digits, since Koha links only a `$w` whose number is digits); `003` is the fictional agency
`XX-Ficticia`. The parts name their host in each way
a `773` can: by `$w` with and without the agency, by `$w` alone without a title, by title
with the number of another host, as a monograph rather than a component part, and from the
host's side by a `774`.
"""
import sys

FT, RT, US = b"\x1e", b"\x1d", b"\x1f"
AGENCY = "XX-Ficticia"
JOURNAL = "Boletim inventado dos faróis"
COLLECTION = "Coletânea inventada dos mares"


def field(tag, indicators, subfields):
    data = b"".join(US + code.encode() + value.encode("utf-8") for code, value in subfields)
    return tag, indicators.encode() + data + FT


def control(tag, value):
    return tag, value.encode() + FT


def record(level, number, title, *others):
    """A record whose leader has bibliographic `level` (`a` component part, `s` serial,
    `m` monograph), with `001`, `003`, `245` and `others`."""
    fields = [
        control("001", number),
        control("003", AGENCY),
        field("245", "10", [("a", title)]),
        *others,
    ]
    directory, data = b"", b""
    for tag, body in fields:
        directory += tag.encode() + b"%04d%05d" % (len(body), len(data))
        data += body
    base = 24 + len(directory) + 1
    length = base + len(data) + 1
    leader = b"%05dna%s a22%05d   4500" % (length, level.encode(), base)
    return leader + directory + FT + data + RT


def host(*subfields):
    return field("773", "0 ", list(subfields))


RECORDS = [
    # 1: the journal, host of 2 to 6.
    record("s", "9500001", JOURNAL),
    # 2: by `$w` with the agency, and the title.
    record("a", "9500002", "Lanterna do cabo",
           host(("t", JOURNAL), ("w", f"({AGENCY})9500001"), ("g", "v. 1, p. 1-9"))),
    # 3: by `$w` without the agency, and the title.
    record("a", "9500003", "Sinal de bruma",
           host(("t", JOURNAL), ("w", "9500001"), ("g", "v. 1, p. 10-19"))),
    # 4: by `$w` alone, without a title.
    record("a", "9500004", "Torre de vigia",
           host(("w", f"({AGENCY})9500001"), ("g", "v. 2, p. 1-8"))),
    # 5: the journal's title, but the number of another host, which is not stored.
    record("a", "9500005", "Farol alheio",
           host(("t", JOURNAL), ("w", "(XX-Outro)9500009"), ("g", "v. 7"))),
    # 6: a monograph, not a component part, that names the journal by `$w` and title.
    record("m", "9500006", "Mapa das costas",
           host(("t", JOURNAL), ("w", f"({AGENCY})9500001"))),
    # 7: the collection, which names its part 8 in a `774`.
    record("m", "9500007", COLLECTION,
           field("774", "0 ", [("t", "Onda breve"), ("w", f"({AGENCY})9500008"),
                               ("g", "p. 9-30")])),
    # 8: the collection's part, with no `773` of its own.
    record("a", "9500008", "Onda breve"),
]


def main():
    with open(sys.argv[1], "wb") as out:
        out.write(b"".join(RECORDS))


if __name__ == "__main__":
    main()
