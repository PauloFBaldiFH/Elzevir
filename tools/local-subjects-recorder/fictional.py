# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes the fictional catalog of the local subjects proof (task 9.3b).

    python3 tools/local-subjects-recorder/fictional.py \
        crates/elzevir/tests/data/local-subjects-fictional.mrc

Every name, title and term here is invented: no record comes from any library. The
same 24 MARC21 records (ISO 2709, UTF-8) are imported both into the Koha oracle and into
Elzevir's test, so the two can be compared record by record. `001` holds `ficlocal` and
the record's position from 1. They carry local subjects (`690`) and uncontrolled index
terms (`653`) in the shapes docs/specs/catalog/local-subjects.md reads: a final period,
a subdivision, a source in `$2`, several `$a`, every second indicator of `653`, and
controlled headings that share their words.
"""
import sys

FT, RT, US = b"\x1e", b"\x1d", b"\x1f"


def field(tag, indicators, subfields):
    data = b"".join(US + code.encode() + value.encode("utf-8") for code, value in subfields)
    return tag, indicators.encode() + data + FT


def control(tag, value):
    return tag, value.encode() + FT


def record(fields):
    directory, data = b"", b""
    for tag, body in fields:
        directory += tag.encode() + b"%04d%05d" % (len(body), len(data))
        data += body
    base = 24 + len(directory) + 1
    length = base + len(data) + 1
    leader = b"%05dnam a22%05d   4500" % (length, base)
    return leader + directory + FT + data + RT


def local(*subfields, indicators="  "):
    return field("690", indicators, list(subfields))


def term(*terms, indicators="  "):
    return field("653", indicators, [("a", t) for t in terms])


def heading(tag, text, indicators=" 4"):
    return field(tag, indicators, [("a", text)])


# The subject fields of each record, in record order; titles are plain and share no word
# with the subjects, so a subject search can only find a record through its subjects.
SUBJECTS = [
    [local(("a", "Acervo da Vila Exemplo."))],
    [local(("a", "Acervo da Vila Exemplo"))],
    [local(("a", "Memória escolar"), ("x", "Fotografias"))],
    [local(("a", "Memória escolar."))],
    [local(("a", "Memória escolar"), ("2", "larpcal"))],
    [heading("650", "Cerâmica"), local(("a", "Acervo da Vila Exemplo."))],
    [term("Cerâmica")],
    [term("Cerâmica", "Olaria", indicators="0 ")],
    [term("Souza, Ana Lírio", indicators=" 1")],
    [term("Cooperativa do Vale Fictício", indicators=" 2")],
    [term("Encontro de Oleiros", indicators=" 3")],
    [term("Século XIX", indicators=" 4")],
    [term("Rio Fictício", indicators=" 5")],
    [term("Cordel", indicators=" 6")],
    [term("Vila Exemplo", indicators="1 ")],
    [term("Vila Exemplo", indicators="2 "), local(("a", "Acervo da Vila Exemplo"))],
    [heading("651", "Vila Exemplo", indicators=" 4")],
    [heading("650", "Olaria"), term("Rio Fictício", indicators=" 5")],
    [term("Souza, Ana Lírio", indicators=" 1"), heading("650", "Cordel")],
    [local(("a", "Coleção Lírio"))],
    [term("Lírio", indicators=" 0")],
    [term("Memória", "Fotografias")],
    [heading("650", "Fotografias")],
    [],
]

TITLES = ["Caderno", "Livro", "Relato", "Volume", "Tomo", "Folheto"]
PUBLISHERS = [("Curitiba", "Casa do Livro Fictício"), ("Belém", "Editora Igarapé")]


def main(path):
    out = b""
    for n, subjects in enumerate(SUBJECTS, start=1):
        year = 1950 + n
        place, publisher = PUBLISHERS[n % 2]
        fields = [
            control("001", f"ficlocal{n:04d}"),
            control("008", f"261206s{year}    bl            000 0 por d"),
            field("245", "10", [("a", f"{TITLES[n % len(TITLES)]} {n}")]),
            field("264", " 1", [("a", place), ("b", publisher), ("c", str(year))]),
        ]
        fields += sorted(subjects, key=lambda tagged: tagged[0])
        out += record(fields)
    with open(path, "wb") as file:
        file.write(out)


if __name__ == "__main__":
    main(sys.argv[1])
