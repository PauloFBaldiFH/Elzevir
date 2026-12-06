# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes the fictional catalog of the advanced search proof (task 9.10a4).

    python3 tools/advanced-search-recorder/fictional.py \
        crates/elzevir/tests/data/advanced-search-fictional.mrc

Every name, title and number here is invented: no record comes from any library. The
same seed always writes the same 160 MARC21 records (ISO 2709, UTF-8), which are imported
both into the Koha oracle and into Elzevir's test, so the two can be compared record by
record. `001` holds `ficcao` and the record's position from 1.
"""
import random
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


WORDS = ["Vento", "Jardim", "Serra", "Ponte", "Estrela", "Caminho", "Ilha", "Lanterna",
         "Farol", "Varanda", "Rio", "Colina"]
TAILS = ["das águas", "do norte", "de papel", "sem fim", "de vidro", "do sertão",
         "da memória", "azul", "de inverno", "das marés"]
AUTHORS = ["Andrade, Lúcia Ferraz", "Barros, Teodoro", "Campos, Helena Ruiz",
           "Duarte, Mário", "Esteves, Clara", "Fonseca, Rui", "Gusmão, Íris",
           "Holanda, Paulo Vidal"]
SUBJECTS = ["Poesia brasileira", "Ficção brasileira", "Geografia", "Música popular",
            "Navegação", "Botânica", "Astronomia", "Educação"]
PUBLISHERS = [("São Paulo", "Editora Aurora"), ("Recife", "Edições Maré"),
              ("Curitiba", "Casa do Livro Fictício"), ("Belém", "Editora Igarapé"),
              ("Lisboa", "Livros do Cais"), ("Madrid", "Ediciones Brisa")]
LANGUAGES = ["por"] * 5 + ["spa", "eng", "fre"]
NOTES = ["Edição comemorativa.", "Inclui índice.", "Ilustrado pela autora.",
         "Tradução revista.", "Primeira edição.", "Contém mapas dobrados."]
SUMMARIES = ["Relato de viagem pelas marés do litoral.",
             "Coletânea de poemas sobre o vento e a serra.",
             "Estudo sobre faróis e navegação costeira.",
             "Memórias de infância numa varanda do sertão.",
             "Guia de botânica para jardins de inverno.",
             "Ensaio sobre estrelas e calendários antigos."]
CLASSES = ["869.1", "869.3", "910.4", "781.6", "623.89", "580", "520", "370.1"]


def isbn13(n):
    digits = [int(d) for d in "97865" + "%07d" % (5000000 + n)]
    check = (10 - sum(d * (3 if i % 2 else 1) for i, d in enumerate(digits)) % 10) % 10
    return "".join(map(str, digits)) + str(check)


def main(path):
    random.seed(9104)
    out = b""
    for n in range(1, 161):
        title = f"{random.choice(WORDS)} {random.choice(TAILS)}"
        year = random.randint(1935, 2024)
        language = random.choice(LANGUAGES)
        place, publisher = random.choice(PUBLISHERS)
        author = random.choice(AUTHORS)
        subjects = random.sample(SUBJECTS, k=random.choice([1, 1, 2]))
        f008 = f"261206s{year}    bl            000 0 {language} d"
        fields = [
            control("001", f"ficcao{n:04d}"),
            control("008", f008),
            field("020", "  ", [("a", isbn13(n))]),
            field("082", "04", [("a", random.choice(CLASSES))]),
            field("100", "1 ", [("a", author)]),
            field("245", "10", [("a", title)]),
            field("264", " 1", [("a", place), ("b", publisher), ("c", str(year))]),
            field("500", "  ", [("a", random.choice(NOTES))]),
        ]
        if n % 3 == 0:
            fields.append(field("520", "  ", [("a", random.choice(SUMMARIES))]))
        fields += [field("650", " 4", [("a", subject)]) for subject in subjects]
        if n % 4 == 0:
            other = random.choice([a for a in AUTHORS if a != author])
            fields.append(field("700", "1 ", [("a", other)]))
        out += record(fields)
    with open(path, "wb") as file:
        file.write(out)


if __name__ == "__main__":
    main(sys.argv[1])
