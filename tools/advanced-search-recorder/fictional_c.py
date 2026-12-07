# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes the fictional catalog of the part c proof (task 9.10c8).

    python3 tools/advanced-search-recorder/fictional_c.py \
        crates/elzevir/tests/data/advanced-search-fictional-c.mrc

Every name, title, code and number here is invented: no record comes from any library.
The same seed always writes the same 80 MARC21 records (ISO 2709, UTF-8), with what part
c searches and sorts: Items (`952`) in the fictional branch `FICB` with an acquisition
date (`$d`, each one different, so an order by date has no ties), a Dewey call number
(`$o`, with `$2 ddc`; a few Items have none) and statuses (lost, damaged, withdrawn,
restricted, not for loan, and on loan through `$q`). `001` holds `ficcaoc` and the
record's position from 1.

Koha's `items.homebranch` and `itype` need the branch `FICB` and the item type `FICL`:
create them on the oracle before `bulkmarcimport.pl` and remove them with the records.
"""
import datetime
import random
import sys

from fictional import control, field, isbn13, record

WORDS = ["Vento", "Jardim", "Serra", "Ponte", "Estrela", "Caminho", "Ilha", "Lanterna",
         "Farol", "Varanda", "Rio", "Colina"]
TAILS = ["das águas", "do norte", "de papel", "sem fim", "de vidro", "do sertão",
         "da memória", "azul", "de inverno"]
AUTHORS = ["Moraes, Beatriz Lins", "Nogueira, Caetano", "Prado, Iolanda",
           "Queiroz, Otávio Sá", "Rezende, Lia Matos", "Siqueira, Bento"]
SUBJECTS = ["Poesia brasileira", "Geografia", "Música popular", "Botânica", "Educação"]
PUBLISHERS = [("São Paulo", "Editora Aurora"), ("Porto Alegre", "Edições Rezende"),
              ("Natal", "Casa Prado de Livros"), ("Belém", "Editora Igarapé")]
# Dewey classes, with leading zeros and short and long numbers, so that a shelf order
# that reads them as text and one that reads them as numbers would differ.
CLASSES = ["028.5", "082", "370.1", "520", "580", "623.89", "781.6", "82", "869.1",
           "869.3", "869.34", "910.4", "981.5"]
STATES = (["shelf"] * 6 + ["loan"] * 2
          + ["lost", "damaged", "withdrawn", "notforloan", "restricted"])
STATE_SUBFIELDS = {"shelf": [], "loan": [("q", "2026-11-30")], "lost": [("1", "1")],
                   "damaged": [("4", "1")], "withdrawn": [("0", "1")],
                   "notforloan": [("7", "1")], "restricted": [("5", "1")]}


def acquisition_dates(count):
    """`count` different days between 1988 and 2026, in random order."""
    first = datetime.date(1988, 1, 1).toordinal()
    last = datetime.date(2026, 11, 30).toordinal()
    days = random.sample(range(first, last + 1), count)
    return [datetime.date.fromordinal(day).isoformat() for day in days]


def call_number(author):
    """A Dewey class and a Cutter-like mark of the author, or none (one record in ten)."""
    if random.random() < 0.1:
        return None
    mark = author[0] + str(random.randint(100, 999)) + random.choice("abcv")
    return f"{random.choice(CLASSES)} {mark}"


def items(n, author, dates):
    shelf_mark = call_number(author)
    fields = []
    for copy in range(1, random.choice([1, 1, 2]) + 1):
        subfields = [("a", "FICB"), ("b", "FICB"), ("c", "FICA"), ("d", dates.pop())]
        if shelf_mark:
            subfields += [("o", shelf_mark), ("2", "ddc")]
        subfields += [("p", f"FICC{n:04d}{copy}"), ("y", "FICL")]
        subfields += STATE_SUBFIELDS[random.choice(STATES)]
        fields.append(field("952", "  ", subfields))
    return fields


def main(path):
    random.seed(9108)
    dates = acquisition_dates(160)
    out = b""
    for n in range(1, 81):
        title = f"{random.choice(WORDS)} {random.choice(TAILS)}"
        year = random.randint(1935, 2024)
        place, publisher = random.choice(PUBLISHERS)
        author = random.choice(AUTHORS)
        fields = [
            control("001", f"ficcaoc{n:04d}"),
            control("008", f"261207s{year}    bl            000 0 por d"),
            field("020", "  ", [("a", isbn13(2000 + n))]),
            field("100", "1 ", [("a", author)]),
            field("245", "10", [("a", title)]),
            field("264", " 1", [("a", place), ("b", publisher), ("c", str(year))]),
            field("650", " 4", [("a", random.choice(SUBJECTS))]),
        ]
        fields += items(n, author, dates)
        out += record(fields)
    with open(path, "wb") as file:
        file.write(out)


if __name__ == "__main__":
    main(sys.argv[1])
