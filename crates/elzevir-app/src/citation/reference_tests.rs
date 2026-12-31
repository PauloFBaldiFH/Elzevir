// SPDX-License-Identifier: GPL-3.0-or-later
//! The ABNT reference against the examples of NBR 6023:2018, each in the section that
//! gives it (docs/specs/catalog/catalog-card.md, items 4 to 14e). The records are written
//! as a cataloguer would write them for the work of the example.

use elzevir_marc::{Field, Record};
use jiff::civil::{Date, date};

use super::tests::{control, data, leader};
use super::{Reference, abnt, abnt_read_on};

const NO_DAY: Date = date(2026, 12, 24);

fn of(kind: [u8; 2], fields: Vec<Field>) -> Record {
    Record {
        leader: leader(kind),
        fields,
    }
}

fn author(name: &str) -> Field {
    data(*b"100", *b"1 ", &[(b'a', name)])
}

fn title(parts: &[(u8, &str)]) -> Field {
    data(*b"245", *b"10", parts)
}

fn published(place: &str, publisher: &str, date: &str) -> Field {
    data(
        *b"260",
        *b"  ",
        &[(b'a', place), (b'b', publisher), (b'c', date)],
    )
}

fn at(address: &str) -> Field {
    data(*b"856", *b"40", &[(b'u', address)])
}

/// The reference of a record read on `day`, without a deposit.
fn read(record: &Record, day: Date) -> String {
    abnt_read_on(record, None, day).text()
}

#[test]
fn a_book_as_in_7_1_1() {
    let book = of(
        *b"am",
        vec![
            author("Luck, Heloisa."),
            title(&[(b'a', "Liderança em gestão escolar /")]),
            data(*b"250", *b"  ", &[(b'a', "4. ed.")]),
            published("Petrópolis :", "Vozes,", "2010."),
        ],
    );
    let reference = abnt(&book);
    assert_eq!(
        reference.text(),
        "LUCK, Heloisa. Liderança em gestão escolar. 4. ed. Petrópolis: Vozes, 2010."
    );
    assert_eq!(reference.title, "Liderança em gestão escolar");
    let two = of(
        *b"am",
        vec![
            author("Gomes, A. C."),
            title(&[
                (b'a', "Estática romântica :"),
                (b'b', "textos doutrinários comentados /"),
            ]),
            published("São Paulo :", "Atlas,", "1992."),
            data(*b"700", *b"1 ", &[(b'a', "Vechi, C. A.")]),
        ],
    );
    assert_eq!(
        read(&two, NO_DAY),
        "GOMES, A. C.; VECHI, C. A. Estática romântica: textos doutrinários comentados. São Paulo: Atlas, 1992."
    );
}

#[test]
fn an_academic_work_as_in_7_1_2() {
    let thesis = |publication: Field, note: &str| {
        of(
            *b"am",
            vec![
                author("Aguiar, André Andrade de."),
                title(&[(
                    b'a',
                    "Avaliação da microbiota bucal em pacientes sob uso crônico de penicilina e benzatina /",
                )]),
                publication,
                data(*b"502", *b"  ", &[(b'a', note)]),
            ],
        )
    };
    let expected = "AGUIAR, André Andrade de. Avaliação da microbiota bucal em pacientes sob uso crônico de penicilina e benzatina. 2009. Tese (Doutorado em Cardiologia) – Faculdade de Medicina, Universidade de São Paulo, São Paulo, 2009.";
    let note = "Tese (Doutorado em Cardiologia) - Faculdade de Medicina, Universidade de São Paulo, São Paulo, 2009.";
    assert_eq!(
        read(
            &thesis(published("São Paulo :", "[s.n.],", "2009."), note),
            NO_DAY
        ),
        expected
    );
    // The institution given as the publisher is not a publisher.
    let institution = published("São Paulo :", "Universidade de São Paulo,", "2009.");
    assert_eq!(read(&thesis(institution, note), NO_DAY), expected);
    // A note without its year takes the record's.
    let undated = "Tese (Doutorado em Cardiologia) - Faculdade de Medicina, Universidade de São Paulo, São Paulo.";
    assert_eq!(
        read(
            &thesis(published("São Paulo :", "[s.n.],", "2009."), undated),
            NO_DAY
        ),
        expected
    );
    // The book a publisher made of a thesis is a book.
    let book = read(
        &thesis(published("São Paulo :", "Editora Fictícia,", "2011."), note),
        NO_DAY,
    );
    assert!(
        book.ends_with(" benzatina. São Paulo: Editora Fictícia, 2011."),
        "{book}"
    );
}

#[test]
fn an_academic_work_in_parts_reads_as_one_in_words() {
    let thesis = |parts: &[(u8, &str)]| {
        let work = of(
            *b"am",
            vec![
                author("Exemplo, Ana."),
                title(&[(b'a', "Um estudo inventado /")]),
                published("São Paulo :", "[s.n.],", "2009."),
                data(*b"502", *b"  ", parts),
            ],
        );
        read(&work, NO_DAY)
    };
    let institution = (b'c', "Universidade Fictícia");
    assert_eq!(
        thesis(&[
            (b'b', "Doutorado em Cardiologia"),
            institution,
            (b'd', "2009")
        ]),
        "EXEMPLO, Ana. Um estudo inventado. 2009. Tese (Doutorado em Cardiologia) – Universidade Fictícia, São Paulo, 2009."
    );
    // The degree may already say the kind, and the year may be the record's.
    assert_eq!(
        thesis(&[(b'b', "Dissertação (Mestrado em História)"), institution]),
        "EXEMPLO, Ana. Um estudo inventado. 2009. Dissertação (Mestrado em História) – Universidade Fictícia, São Paulo, 2009."
    );
    // A degree that says neither is not guessed: the reference is the one of a book.
    assert_eq!(
        thesis(&[(b'b', "Ph. D."), institution, (b'd', "2009")]),
        "EXEMPLO, Ana. Um estudo inventado. São Paulo: [s. n.], 2009."
    );
}

#[test]
fn an_academic_work_gives_its_leaves_as_in_7_1_2() {
    let work = of(
        *b"am",
        vec![
            author("Rodrigues, Ana Lúcia Aquilas."),
            title(&[(
                b'a',
                "Impacto de um programa de exercícios no local de trabalho /",
            )]),
            data(*b"264", *b" 0", &[(b'c', "2009")]),
            data(*b"260", *b"  ", &[(b'c', "2009.")]),
            data(*b"300", *b"  ", &[(b'a', "82 f. ;"), (b'c', "30 cm.")]),
            data(
                *b"502",
                *b"  ",
                &[(
                    b'a',
                    "Dissertação (Mestrado em Fisiopatologia Experimental) – Faculdade de Medicina, Universidade de São Paulo, São Paulo, 2009.",
                )],
            ),
        ],
    );
    assert_eq!(
        read(&work, NO_DAY),
        "RODRIGUES, Ana Lúcia Aquilas. Impacto de um programa de exercícios no local de trabalho. 2009. 82 f. Dissertação (Mestrado em Fisiopatologia Experimental) – Faculdade de Medicina, Universidade de São Paulo, São Paulo, 2009."
    );
}

#[test]
fn what_is_read_online_gives_its_address_and_the_day_as_in_7_2_2() {
    let poem = of(
        *b"am",
        vec![
            author("Alves, Castro."),
            title(&[(b'a', "Navio negreiro /")]),
            published("[S.l.] :", "Virtual Books,", "2000."),
            at("http://www.terra.com.br/virtualbooks/navionegreiro.htm"),
        ],
    );
    assert_eq!(
        read(&poem, date(2002, 1, 10)),
        "ALVES, Castro. Navio negreiro. [S. l.]: Virtual Books, 2000. Disponível em: http://www.terra.com.br/virtualbooks/navionegreiro.htm. Acesso em: 10 jan. 2002."
    );
    // The month of May is never shortened.
    assert!(read(&poem, date(2010, 5, 7)).ends_with(" Acesso em: 7 maio 2010."));
    assert!(read(&poem, date(2009, 9, 4)).ends_with(" Acesso em: 4 set. 2009."));
}

#[test]
fn only_the_address_of_the_work_itself_counts() {
    let with = |second: u8, address: &str| {
        of(
            *b"am",
            vec![
                title(&[(b'a', "Anais /")]),
                data(*b"856", [b'4', second], &[(b'u', address)]),
            ],
        )
    };
    let deposit = Some("https://biblioteca.example/repository/7");
    for (record, expected) in [
        (
            with(b'0', "https://exemplo.example/a"),
            Some("https://exemplo.example/a"),
        ),
        (with(b'2', "https://exemplo.example/capa"), None),
        (with(b'0', "javascript:alert(1)"), None),
    ] {
        let text = read(&record, NO_DAY);
        if let Some(address) = expected {
            assert!(
                text.contains(&format!("Disponível em: {address}. ")),
                "{text}"
            );
            continue;
        }
        assert!(!text.contains("Disponível em"), "{text}");
        // Without an address of its own, the work is read in the library's deposit.
        let deposited = abnt_read_on(&record, deposit, NO_DAY).text();
        assert!(
            deposited.ends_with(
                " Disponível em: https://biblioteca.example/repository/7. Acesso em: 24 dez. 2026."
            ),
            "{deposited}"
        );
    }
}

#[test]
fn a_serial_as_in_7_7_1_and_7_7_2() {
    let serial = |name: &str, publication: Field, coded: &str, issn: &str, more: Vec<Field>| {
        let mut fields = vec![
            control(*b"008", coded),
            data(*b"022", *b"  ", &[(b'a', issn)]),
            title(&[(b'a', name)]),
            publication,
        ];
        fields.extend(more);
        of(*b"as", fields)
    };
    let geography = serial(
        "Revista brasileira de geografia.",
        published("Rio de Janeiro :", "IBGE,", "1939-"),
        "",
        "0034-723X",
        vec![],
    );
    let reference = abnt(&geography);
    assert_eq!(
        reference,
        Reference {
            before: "REVISTA BRASILEIRA DE GEOGRAFIA".to_owned(),
            title: String::new(),
            after: ". Rio de Janeiro: IBGE, 1939- . ISSN 0034-723X.".to_owned(),
        }
    );
    // The years come from the coded dates when the publication has none.
    let bare = |date: &[(u8, &str)]| {
        let mut parts = vec![
            (b'a', "Bruxelles :"),
            (b'b', "Association Nationale Catholique du Nursing"),
        ];
        parts.extend(date);
        data(*b"260", *b"  ", &parts)
    };
    let ended = serial(
        "Nursing",
        bare(&[]),
        "261126d19291975be            000 0 fre d",
        "0029-6457",
        vec![],
    );
    assert_eq!(
        read(&ended, NO_DAY),
        "NURSING. Bruxelles: Association Nationale Catholique du Nursing, 1929-1975. ISSN 0029-6457."
    );
    let online = serial(
        "Acta cirúrgica brasileira",
        published(
            "São Paulo :",
            "Sociedade Brasileira para o Desenvolvimento da Pesquisa em Cirurgia,",
            "",
        ),
        "261126c19979999bl            000 0 por d",
        "1678-2674",
        vec![at("http://www.scielo.br/acb")],
    );
    assert_eq!(
        read(&online, date(2013, 8, 22)),
        "ACTA CIRÚRGICA BRASILEIRA. São Paulo: Sociedade Brasileira para o Desenvolvimento da Pesquisa em Cirurgia, 1997- . ISSN 1678-2674. Disponível em: http://www.scielo.br/acb. Acesso em: 22 ago. 2013."
    );
}

#[test]
fn a_title_in_another_language_follows_an_equals_sign_as_in_8_2_3() {
    let light = of(
        *b"am",
        vec![
            author("Eletropaulo."),
            title(&[
                (b'a', "A cidade da Light, 1899-1930 ="),
                (b'b', "The city of the Light Company, 1899-1930 /"),
            ]),
            published("São Paulo :", "Eletropaulo,", "1990."),
        ],
    );
    assert_eq!(
        read(&light, NO_DAY),
        "ELETROPAULO. A cidade da Light, 1899-1930 = The city of the Light Company, 1899-1930. São Paulo: Eletropaulo, 1990."
    );
}

#[test]
fn references_file_by_their_elements_as_in_9_1() {
    let mut names = [
        "LEMOS FILHO, José. Outro. ",
        "ÁVILA, Rui. Livro. ",
        "LEMOS, Ana. Um. ",
        "O GUARANI. ",
        "AZEVEDO, Caio. Livro. ",
        "LEMOS, Ana. Dois. ",
    ]
    .map(|before| Reference {
        before: before.to_owned(),
        ..Reference::default()
    });
    names.sort_by_key(Reference::filing_key);
    assert_eq!(
        names.map(|reference| reference.before),
        [
            "ÁVILA, Rui. Livro. ",
            "AZEVEDO, Caio. Livro. ",
            "LEMOS, Ana. Dois. ",
            "LEMOS, Ana. Um. ",
            "LEMOS FILHO, José. Outro. ",
            "O GUARANI. ",
        ]
    );
}
