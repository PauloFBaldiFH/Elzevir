# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes the fictional catalog of the part b proof (task 9.10b6).

    python3 tools/advanced-search-recorder/fictional_b.py \
        crates/elzevir/tests/data/advanced-search-fictional-b.mrc

Every name, title, code and number here is invented: no record comes from any library.
The same seed always writes the same 120 MARC21 records (ISO 2709, UTF-8), with the
fields part b searches: names as authors and subjects (persons, families, organizations
and meetings), series, the coded audience, literary form, biography and nature of the
contents of a book, the language of the original, and Items (`952`) in the fictional
branch `FICB` with shelving locations, collections and statuses, some on loan (`952 $q`).
`001` holds `ficcaob` and the record's position from 1.

Koha's `items.homebranch` and `itype` need the branch `FICB` and the item type `FICL`:
create them on the oracle before `bulkmarcimport.pl` and remove them with the records.
"""
import random
import sys

from fictional import control, field, isbn13, record

WORDS = ["Vento", "Jardim", "Serra", "Ponte", "Estrela", "Caminho", "Ilha", "Lanterna",
         "Farol", "Varanda", "Rio", "Colina"]
TAILS = ["das águas", "do norte", "de papel", "sem fim", "de vidro", "do sertão",
         "da memória", "azul", "de inverno"]
PERSONS = ["Moraes, Beatriz Lins", "Nogueira, Caetano", "Prado, Iolanda",
           "Queiroz, Otávio Sá", "Rezende, Lia Matos", "Siqueira, Bento"]
FAMILIES = ["Tavares (Família)", "Uchoa (Família)"]
ORGANIZATIONS = ["Instituto Vale Verde", "Sociedade Lanterna Azul",
                 "Associação Cantos do Rio", "Fundação Serra Clara"]
MEETINGS = ["Congresso de Leitura do Litoral", "Encontro de Bibliotecas Rurais",
            "Seminário de Botânica Andina"]
SERIES = ["Coleção Lanterna Mágica", "Série Caminhos do Sul", "Biblioteca do Navegante",
          "Cadernos de Varanda"]
SUBJECTS = ["Poesia brasileira", "Geografia", "Música popular", "Botânica", "Educação"]
PUBLISHERS = [("São Paulo", "Editora Aurora"), ("Porto Alegre", "Edições Rezende"),
              ("Natal", "Casa Prado de Livros"), ("Belém", "Editora Igarapé")]
LANGUAGES = ["por"] * 5 + ["spa", "eng"]
ORIGINALS = ["eng", "fre", "ita", "ger"]
AUDIENCES = [" "] * 4 + ["j", "j", "d", "e", "a"]
CONTENTS = ["    "] * 5 + ["b   ", "k   "]
LITERARY_FORMS = ["0", "0", "1", "1", "p", "d"]
BIOGRAPHIES = [" ", " ", " ", "a", "b"]
LOCATIONS = ["FICA", "FICA", "FICI", "FICR"]
COLLECTIONS = [None, None, "FICX", "FICY"]
# Item states, weighted: on the shelf most often.
STATES = (["shelf"] * 6 + ["loan"] * 2
          + ["lost", "damaged", "withdrawn", "notforloan"])
STATE_SUBFIELDS = {"shelf": [], "loan": [("q", "2026-11-30")], "lost": [("1", "1")],
                   "damaged": [("4", "1")], "withdrawn": [("0", "1")],
                   "notforloan": [("7", "1")]}


def fixed(year, language):
    """`008` of a book, 40 positions."""
    return ("261206s" + str(year) + "    " + "bl " + "    "
            + random.choice(AUDIENCES) + " " + random.choice(CONTENTS) + "000"
            + random.choice("01") + " " + random.choice(LITERARY_FORMS)
            + random.choice(BIOGRAPHIES) + language + " d")


def main_entry():
    kind = random.choice(["person"] * 7 + ["organization"] * 2 + ["meeting"])
    if kind == "person":
        return field("100", "1 ", [("a", random.choice(PERSONS))])
    if kind == "organization":
        return field("110", "2 ", [("a", random.choice(ORGANIZATIONS))])
    return field("111", "2 ", [("a", random.choice(MEETINGS))])


def names():
    """Subjects and added entries by name."""
    fields = []
    if random.random() < 0.3:
        fields.append(field("600", "14", [("a", random.choice(PERSONS))]))
    if random.random() < 0.12:
        fields.append(field("600", "34", [("a", random.choice(FAMILIES))]))
    if random.random() < 0.2:
        fields.append(field("610", "24", [("a", random.choice(ORGANIZATIONS))]))
    if random.random() < 0.12:
        fields.append(field("611", "24", [("a", random.choice(MEETINGS))]))
    return fields


def added():
    fields = []
    if random.random() < 0.25:
        fields.append(field("700", "1 ", [("a", random.choice(PERSONS))]))
    if random.random() < 0.15:
        fields.append(field("710", "2 ", [("a", random.choice(ORGANIZATIONS))]))
    if random.random() < 0.1:
        fields.append(field("711", "2 ", [("a", random.choice(MEETINGS))]))
    return fields


def series():
    """The series statement (`490`) and the traced series (`830`)."""
    roll = random.random()
    name, number = random.choice(SERIES), str(random.randint(1, 30))
    if roll < 0.25:
        return ([field("490", "1 ", [("a", name), ("v", number)])],
                [field("830", " 0", [("a", name), ("v", number)])])
    if roll < 0.35:
        return [field("490", "0 ", [("a", name), ("v", number)])], []
    return [], []


def items(n):
    fields = []
    for copy in range(1, random.choice([1, 1, 2]) + 1):
        subfields = [("a", "FICB"), ("b", "FICB"), ("c", random.choice(LOCATIONS))]
        collection = random.choice(COLLECTIONS)
        if collection:
            subfields.append(("8", collection))
        subfields += [("o", f"FIC {n:04d}"), ("p", f"FICB{n:04d}{copy}"), ("y", "FICL")]
        subfields += STATE_SUBFIELDS[random.choice(STATES)]
        fields.append(field("952", "  ", subfields))
    return fields


def main(path):
    random.seed(9106)
    out = b""
    for n in range(1, 121):
        title = f"{random.choice(WORDS)} {random.choice(TAILS)}"
        year = random.randint(1935, 2024)
        language = random.choice(LANGUAGES)
        place, publisher = random.choice(PUBLISHERS)
        fields = [
            control("001", f"ficcaob{n:04d}"),
            control("008", fixed(year, language)),
            field("020", "  ", [("a", isbn13(1000 + n))]),
        ]
        if n % 4 == 0:
            fields.append(field("041", "1 ", [("a", language),
                                              ("h", random.choice(ORIGINALS))]))
        fields += [
            main_entry(),
            field("245", "10", [("a", title)]),
            field("264", " 1", [("a", place), ("b", publisher), ("c", str(year))]),
        ]
        statement, traced = series()
        fields += statement
        fields += names()
        fields += [field("650", " 4", [("a", random.choice(SUBJECTS))])]
        fields += added()
        fields += traced
        fields += items(n)
        out += record(fields)
    with open(path, "wb") as file:
        file.write(out)


if __name__ == "__main__":
    main(sys.argv[1])
