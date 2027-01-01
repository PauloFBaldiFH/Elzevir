// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_app::field_search::{
    FieldQuery, FieldSearch, FieldTerm, SearchField, Truncation, WordMatch,
};
use elzevir_app::listing::filing_key;
use elzevir_app::search::{IndexBatch, SearchIndex, SearchQuery, SearchScope};

use super::*;
use crate::tests::{document, indexed};

fn book(instance: i64, title: &str, author: &str) -> SearchDocument {
    let mut document = document(instance, instance, None, &["por"], &[]);
    title.clone_into(&mut document.title);
    title.clone_into(&mut document.work_title);
    document.title_key = filing_key(title, None, &["por"]);
    document.contributors = vec![author.to_owned()];
    document
}

fn found(index: &TantivyIndex, text: &str) -> Vec<i64> {
    let page = index
        .search(&SearchQuery::words(text), SearchScope::Public, 0, 50)
        .unwrap();
    page.hits.iter().map(|hit| hit.instance.0).collect()
}

/// Two editions of `title` after six books about it, which repeat the title in their
/// subjects, notes and summaries.
fn shelf(title: &str, author: &str) -> Vec<SearchDocument> {
    let about = [
        format!("{title} : roteiro de leitura"),
        format!("{title} : guia de estudo"),
        format!("{title} em quadrinhos"),
        format!("Análise de {title}"),
        format!("Resumo de {title}"),
        format!("{title} comentado"),
    ];
    let mut shelf: Vec<SearchDocument> = about
        .iter()
        .zip(1..)
        .map(|(guide, number)| SearchDocument {
            // A Work with no Hub keeps the title proper alone.
            work_title: guide.split(" : ").next().unwrap_or(guide).to_owned(),
            subjects: vec![title.to_owned(), format!("{author}. {title} -- Crítica")],
            notes: vec![format!("Estudo de {title}.")],
            summary: Some(format!("Sobre {title}.")),
            ..book(number, guide, "Guia, Autor")
        })
        .collect();
    shelf.extend([7, 8].map(|number| book(number, title, author)));
    shelf
}

#[test]
fn the_book_comes_before_the_guides_about_it() {
    for (title, author) in [
        ("Vidas secas", "Ramos, Graciliano"),
        ("O cortiço", "Azevedo, Aluísio"),
        ("Capitães da areia", "Amado, Jorge"),
        ("A moreninha", "Macedo, Joaquim Manuel de"),
        ("Iracema", "Alencar, José de"),
    ] {
        let mut index = indexed(shelf(title, author));
        let family = author.split(',').next().unwrap();
        for completed in [false, true] {
            index.complete_words(completed);
            for typed in [
                title.to_owned(),
                title.to_uppercase(),
                format!("{title} {family}"),
                format!("{family} {title}"),
            ] {
                let order = found(&index, &typed);
                assert_eq!(order[..2], [7, 8], "{typed}: {order:?}");
                assert_eq!(order.len(), 8, "{typed}");
            }
        }
    }
    // The title without its article is the title too, and words that only start one weigh
    // less than the whole of another.
    let index = indexed(shelf("O cortiço", "Azevedo, Aluísio"));
    assert_eq!(found(&index, "cortiço")[..2], [7, 8]);
}

#[test]
fn a_title_that_begins_with_the_words_comes_before_one_that_has_them() {
    let index = indexed(vec![
        SearchDocument {
            subjects: vec!["Memórias póstumas de Brás Cubas".into(), "Memórias".into()],
            ..book(1, "Leitura de Memórias póstumas", "Lima, Ana")
        },
        book(2, "Memórias póstumas de Brás Cubas", "Assis, Machado de"),
    ]);
    assert_eq!(found(&index, "memorias postumas"), [2, 1]);
}

#[test]
fn a_code_comes_before_the_title_and_a_title_finds_nothing_by_itself() {
    let index = indexed(vec![
        book(1, "1984", "Orwell, George"),
        SearchDocument {
            barcodes: vec!["1984".into()],
            ..book(2, "Outro livro", "Lima, Ana")
        },
    ]);
    assert_eq!(found(&index, "1984"), [2, 1]);
    // What the words leave out stays out, though the title is the one typed.
    let index = indexed(vec![book(1, "Vidas secas", "Ramos, Graciliano")]);
    assert_eq!(found(&index, "vidas -secas"), Vec::<i64>::new());
}

#[test]
fn a_barcode_is_found_in_any_case_and_a_number_after_its_label() {
    let index = indexed(vec![
        SearchDocument {
            barcodes: vec!["AUD0001".into()],
            identifiers: vec!["9788535902771".into()],
            ..book(1, "Um livro", "Lima, Ana")
        },
        book(2, "Outro livro", "Lima, Ana"),
    ]);
    for typed in [
        "AUD0001",
        "aud0001",
        "ISBN 978-85-359-0277-1",
        "isbn: 9788535902771",
    ] {
        assert_eq!(found(&index, typed), [1], "{typed}");
    }
}

#[test]
fn a_lone_quotation_mark_does_not_stop_the_words_from_being_completed() {
    let mut index = indexed(vec![book(1, "Vidas secretas", "Lima, Ana")]);
    index.complete_words(true);
    assert_eq!(found(&index, "\"vidas secre"), [1]);
    assert_eq!(found(&index, "\"vidas secre\""), Vec::<i64>::new());
}

/// Two hundred and forty equal books read page by page while the desk changes others: each
/// change moves a record to another place of the index.
#[test]
fn no_record_is_read_twice_or_missed_while_the_index_changes() {
    let ties = |number| book(number, "Caderno de exercícios", "Souza, Tiê");
    let index = indexed((1..=240).map(ties).collect());
    let mut read = Vec::new();
    for page in 0..12 {
        let asked = SearchQuery::words("caderno de exercícios");
        let hits = index
            .search(&asked, SearchScope::Public, page * 20, 20)
            .unwrap()
            .hits;
        read.extend(hits.iter().map(|hit| hit.instance.0));
        let changed = (i64::try_from(page).unwrap() * 53 + 11) % 240 + 1;
        index
            .apply(IndexBatch {
                upserts: vec![ties(changed)],
                removals: Vec::new(),
                cursor: i64::try_from(page).unwrap() + 2,
                unread: Vec::new(),
            })
            .unwrap();
    }
    assert_eq!(read, (1..=240).collect::<Vec<i64>>());
}

#[test]
fn an_approximate_word_forgives_its_errors_wherever_they_are() {
    let mut shelf: Vec<SearchDocument> = ["computadores", "bibliotecas", "microbibliotecas"]
        .into_iter()
        .zip(1..)
        .map(|(title, number)| book(number, title, "Lima, Ana"))
        .collect();
    shelf.push(book(4, "Animais", "Lima, Ana"));
    let index = indexed(shelf);
    let near = |field, text: &str| -> Vec<i64> {
        let query = FieldQuery::Term(FieldTerm {
            field,
            matching: WordMatch::Approximate,
            truncation: Truncation::None,
            text: text.to_owned(),
        });
        index
            .search_fields(&query, SearchScope::Public, 0, 10)
            .unwrap()
            .hits
            .iter()
            .map(|hit| hit.instance.0)
            .collect()
    };
    for (typed, record) in [
        // One error, at the start, in the middle and at the end.
        ("konputadores", 1),
        ("compudadores", 1),
        ("computadorez", 1),
        ("bibliotecaz", 2),
        // Two.
        ("bibliotexaz", 2),
        ("pipliotecas", 2),
        ("bibliotexa", 2),
        ("microbibliotexaz", 3),
        ("microbibliotexas", 3),
        ("computadorex", 1),
        ("animaix", 4),
    ] {
        for field in [SearchField::Any, SearchField::Title] {
            assert_eq!(near(field, typed), [record], "{typed}");
        }
    }
    assert!(near(SearchField::Contributor, "bibliotecaz").is_empty());
    assert!(near(SearchField::Title, "bablyotexaz").is_empty());
}
