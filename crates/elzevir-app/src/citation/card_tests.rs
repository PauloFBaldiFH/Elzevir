// SPDX-License-Identifier: GPL-3.0-or-later
//! The ABNT reference and the catalog card on records built field by field
//! (docs/specs/catalog/catalog-card.md).

use elzevir_marc::{Field, Record};

use super::tests::{book, control, data, leader};
use super::{CatalogCard, Reference, abnt, catalog_card};

fn record(fields: Vec<Field>) -> Record {
    Record {
        leader: leader(*b"am"),
        fields,
    }
}

fn reference(fields: Vec<Field>) -> String {
    abnt(&record(fields)).text()
}

fn publisher() -> Field {
    data(
        *b"260",
        *b"  ",
        &[(b'a', "Curitiba :"), (b'b', "Ed. UFPR,"), (b'c', "2004.")],
    )
}

#[test]
fn a_book_s_reference_has_its_title_in_bold_and_its_complementary_elements() {
    assert_eq!(
        abnt(&book()),
        Reference {
            before: "LEMOS, Ana Maria. ".to_owned(),
            title: "The rio".to_owned(),
            // The illustrator is not an author (item 13).
            after:
                ": um romance. 2. ed. São Paulo: Editora {Exemplo}, c2009. 320 p. (Coleção Rio, 3)."
                    .to_owned(),
        }
    );
}

#[test]
fn every_author_is_given_each_kind_of_name_its_own_way() {
    let names = reference(vec![
        data(*b"100", *b"1 ", &[(b'a', "Fuks, Mario,"), (b'd', "1959-")]),
        data(*b"245", *b"10", &[(b'a', "Conselhos /"), (b'c', "Fuks.")]),
        publisher(),
        data(*b"700", *b"1 ", &[(b'a', "Perissinotto, Renato M.")]),
        data(*b"700", *b"1 ", &[(b'a', "Souza, Nelson Rosário de.")]),
        data(*b"700", *b"0 ", &[(b'a', "Pelé,"), (b'4', "aut")]),
        data(*b"700", *b"  ", &[(b'a', "Marcílio, Maria L.")]),
        data(*b"700", *b"1 ", &[(b'a', "Lima, Ana"), (b'e', "tradutora")]),
        data(
            *b"700",
            *b"12",
            &[(b'a', "Assis, Machado de."), (b't', "Contos.")],
        ),
        data(
            *b"710",
            *b"1 ",
            &[(b'a', "Brasil."), (b'b', "Ministério da Justiça.")],
        ),
        data(
            *b"711",
            *b"2 ",
            &[
                (b'a', "Congresso Brasileiro de Biblioteconomia"),
                (b'n', "(10. :"),
                (b'd', "1979 :"),
                (b'c', "Curitiba)"),
            ],
        ),
    ]);
    assert_eq!(
        names,
        "FUKS, Mario; PERISSINOTTO, Renato M.; SOUZA, Nelson Rosário de; PELÉ; MARCÍLIO, Maria L.; BRASIL. Ministério da Justiça; CONGRESSO BRASILEIRO DE BIBLIOTECONOMIA, 10., 1979, Curitiba. Conselhos. Curitiba: Ed. UFPR, 2004."
    );
}

#[test]
fn without_authors_the_organizers_are_given_with_their_role() {
    let organized = reference(vec![
        data(
            *b"245",
            *b"00",
            &[
                (b'a', "Democracia e participação :"),
                (b'b', "os conselhos /"),
            ],
        ),
        publisher(),
        data(*b"700", *b"1 ", &[(b'a', "Fuks, Mario,"), (b'e', "org.")]),
        data(*b"700", *b"1 ", &[(b'a', "Souza, Nelson"), (b'4', "edt")]),
        data(*b"700", *b"1 ", &[(b'a', "Lima, Ana"), (b'4', "trl")]),
    ]);
    assert_eq!(
        organized,
        "FUKS, Mario; SOUZA, Nelson (org.). Democracia e participação: os conselhos. Curitiba: Ed. UFPR, 2004."
    );
}

#[test]
fn without_authorship_the_title_starts_in_capitals_with_its_article() {
    let plain = abnt(&record(vec![
        data(*b"245", *b"00", &[(b'a', "Democracia e participação.")]),
        publisher(),
    ]));
    assert_eq!(plain.before, "DEMOCRACIA e participação");
    assert_eq!(plain.title, "");
    assert_eq!(plain.after, ". Curitiba: Ed. UFPR, 2004.");
    let article = reference(vec![
        data(*b"245", *b"02", &[(b'a', "A rosa do povo /")]),
        publisher(),
    ]);
    assert_eq!(article, "A ROSA do povo. Curitiba: Ed. UFPR, 2004.");
}

#[test]
fn unknown_place_publisher_and_date_have_their_marks() {
    let unknown = |publication: Field, coded: &str| {
        reference(vec![
            control(*b"008", coded),
            data(*b"245", *b"00", &[(b'a', "Anais")]),
            data(*b"250", *b"  ", &[(b'a', "1. ed")]),
            publication,
        ])
    };
    assert_eq!(
        unknown(
            data(*b"260", *b"  ", &[(b'a', "[S.l. :"), (b'b', "s.n.],")]),
            "250321s198u    xx            000 0 por d"
        ),
        "ANAIS. [S. l.: s. n.], [198-?]."
    );
    assert_eq!(
        unknown(
            data(*b"264", *b" 1", &[(b'b', "IBGE,")]),
            "250321s1991    xx            000 0 por d"
        ),
        "ANAIS. [S. l.]: IBGE, [1991]."
    );
    assert_eq!(
        unknown(
            data(*b"260", *b"  ", &[(b'a', "Palotina :"), (b'b', "[s.n.]")]),
            "250321s||||    xx            000 0 por d"
        ),
        "ANAIS. Palotina: [s. n.], [s. d.]."
    );
}

#[test]
fn a_book_s_card_follows_aacr2_with_the_record_s_punctuation() {
    let card = catalog_card(&book());
    assert_eq!(
        card,
        CatalogCard {
            call_number: Vec::new(),
            heading: Some("Lemos, Ana Maria. 1950-".to_owned()),
            body: "The rio / um romance : Ana Maria Lemos. – 2. ed. – São Paulo : Editora {Exemplo}, c2009."
                .to_owned(),
            paragraphs: vec![
                "320 p. ; 21 cm. – (Coleção Rio ; 3)".to_owned(),
                "Inclui índice.".to_owned(),
                "ISBN 9788535914849".to_owned(),
            ],
            tracings: "1. Rios – Paraná. 2. Rios. I. Souza, J. P. II. Título.".to_owned(),
            // The record's `082 $2` gives the edition.
            classification: vec!["CDD 22. ed. – 869.3".to_owned()],
            prepared_by: None,
        }
    );
}

#[test]
fn a_title_main_entry_card_has_no_heading_and_traces_the_title_its_record_traces() {
    let card = catalog_card(&record(vec![
        data(*b"080", *b"  ", &[(b'a', "321.7")]),
        data(*b"082", *b"04", &[(b'a', "323.042098162"), (b'2', "22")]),
        data(*b"020", *b"  ", &[(b'a', "8570414560"), (b'q', "(broch.)")]),
        data(
            *b"245",
            *b"10",
            &[
                (b'a', "Democracia e participação :"),
                (b'b', "os conselhos /"),
                (b'c', "Mario Fuks (org.). -"),
            ],
        ),
        publisher(),
        data(*b"300", *b"  ", &[(b'a', "246p. ;"), (b'c', "21cm. -")]),
        data(*b"490", *b"1 ", &[(b'a', "Pesquisa ;"), (b'v', "n.103)")]),
        data(*b"504", *b"  ", &[(b'a', "Inclui bibliografia.")]),
        data(*b"590", *b"  ", &[(b'a', "Doação.")]),
        data(
            *b"651",
            *b" 4",
            &[(b'a', "Curitiba (PR)"), (b'x', "Política.")],
        ),
        data(
            *b"700",
            *b"1 ",
            &[(b'a', "Fuks, Mario,"), (b'd', "1959-"), (b'e', "org.")],
        ),
        data(
            *b"830",
            *b" 0",
            &[(b'a', "Pesquisa (Ed. UFPR)"), (b'v', "n.103.")],
        ),
        data(*b"952", *b"  ", &[(b'a', "MAIN")]),
        data(*b"952", *b"  ", &[(b'o', "321.8 F97")]),
    ]));
    assert_eq!(card.heading, None);
    assert_eq!(card.call_number, ["F97"]);
    assert_eq!(
        card.body,
        "Democracia e participação : os conselhos / Mario Fuks (org.). – Curitiba : Ed. UFPR, 2004."
    );
    assert_eq!(
        card.paragraphs,
        [
            "246p. ; 21cm. – (Pesquisa ; n.103)",
            "Inclui bibliografia.",
            "ISBN 8570414560 (broch.)"
        ]
    );
    assert_eq!(
        card.tracings,
        "1. Curitiba (PR) – Política. I. Fuks, Mario, 1959- II. Título. III. Série."
    );
    assert_eq!(
        card.classification,
        ["CDD 22. ed. – 323.042098162", "CDU 321.7"]
    );
    assert!(card.text().starts_with("F97\tDemocracia e participação"));
    // A title the record does not trace (first indicator 0) gets no added entry.
    let untraced = catalog_card(&record(vec![
        data(*b"245", *b"00", &[(b'a', "Anais.")]),
        data(*b"700", *b"1 ", &[(b'a', "Fuks, Mario.")]),
    ]));
    assert_eq!(untraced.tracings, "I. Fuks, Mario.");
}

#[test]
fn the_cataloguer_line_ends_the_copied_text() {
    let card = CatalogCard {
        prepared_by: Some(
            "Ficha catalográfica elaborada por Maria Fictícia – CRB-9/0000".to_owned(),
        ),
        ..catalog_card(&book())
    };
    assert!(card.text().ends_with(
        "CDD 22. ed. – 869.3\n\nFicha catalográfica elaborada por Maria Fictícia – CRB-9/0000"
    ));
}
