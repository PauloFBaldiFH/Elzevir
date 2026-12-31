// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_app::listing::sort_key;
use elzevir_app::search::{IndexBatch, SearchIndex};
use elzevir_domain::catalog::InstanceId;

use super::*;
use crate::tests::{document, indexed};

/// An Instance titled `title` with `subjects`.
fn titled(instance: i64, title: &str, subjects: &[&str]) -> elzevir_app::search::SearchDocument {
    let mut document = document(instance, instance, None, &["por"], &["Central"]);
    title.clone_into(&mut document.title);
    title.clone_into(&mut document.work_title);
    document.title_key = sort_key(title);
    document.subjects = subjects
        .iter()
        .map(|subject| (*subject).to_owned())
        .collect();
    document
}

fn page(index: &TantivyIndex, field: BrowseField, from: &BrowseFrom) -> BrowsePage {
    index.browse(field, from, SearchScope::Staff).unwrap()
}

fn texts(page: &BrowsePage) -> Vec<(&str, usize)> {
    page.headings
        .iter()
        .map(|heading| (heading.text.as_str(), heading.instances))
        .collect()
}

#[test]
fn headings_are_folded_counted_and_shown_in_their_commonest_form() {
    let index = indexed(vec![
        titled(1, "Mar", &["Educação", "Água"]),
        titled(2, "Rio", &["educacao"]),
        titled(3, "Lago", &["Educação  "]),
        titled(4, "Monte", &["Astronomia"]),
    ]);
    let subjects = page(&index, BrowseField::Subject, &BrowseFrom::At(String::new()));
    assert_eq!(
        texts(&subjects),
        [("Água", 1), ("Astronomia", 1), ("Educação", 3)]
    );
    assert_eq!(subjects.headings[2].key, "educacao");
    assert_eq!((subjects.previous, subjects.next), (None, None));
    // The typed text starts the page at the first heading at or after it.
    let from = page(
        &index,
        BrowseField::Subject,
        &BrowseFrom::At("AST".to_owned()),
    );
    assert_eq!(texts(&from), [("Astronomia", 1), ("Educação", 3)]);
    assert_eq!(from.previous.as_deref(), Some("astronomia"));
    // Another field's headings stay apart.
    let titles = page(&index, BrowseField::Title, &BrowseFrom::At("m".to_owned()));
    assert_eq!(texts(&titles), [("Mar", 1), ("Monte", 1), ("Rio", 1)]);
}

#[test]
fn pages_go_forward_and_back_by_key() {
    let documents = (1..=45)
        .map(|n| titled(n, &format!("Título {n:02}"), &[]))
        .collect();
    let index = indexed(documents);
    let first = page(&index, BrowseField::Title, &BrowseFrom::At(String::new()));
    assert_eq!(first.headings.len(), BROWSE_PAGE);
    assert_eq!(first.headings[0].text, "Título 01");
    assert_eq!(first.previous, None);
    assert_eq!(first.next.as_deref(), Some("titulo 21"));
    let second = page(
        &index,
        BrowseField::Title,
        &BrowseFrom::At("titulo 21".to_owned()),
    );
    assert_eq!(second.headings[0].text, "Título 21");
    assert_eq!(second.previous.as_deref(), Some("titulo 21"));
    assert_eq!(second.next.as_deref(), Some("titulo 41"));
    let third = page(
        &index,
        BrowseField::Title,
        &BrowseFrom::At("titulo 41".to_owned()),
    );
    assert_eq!(third.headings.len(), 5);
    assert_eq!(third.next, None);
    // Back from the third page is the second one.
    let back = page(
        &index,
        BrowseField::Title,
        &BrowseFrom::Before("titulo 41".to_owned()),
    );
    assert_eq!(back.headings, second.headings);
    assert_eq!(back.next.as_deref(), Some("titulo 41"));
    // Back from near the start is the first page, whole.
    let start = page(
        &index,
        BrowseField::Title,
        &BrowseFrom::Before("titulo 03".to_owned()),
    );
    assert_eq!(start.headings, first.headings);
    assert_eq!(start.previous, None);
}

#[test]
fn hidden_and_removed_instances_leave_no_heading() {
    let mut hidden = titled(2, "Rio", &["Segredo"]);
    hidden.finders = elzevir_app::search::Finders::Staff;
    let index = indexed(vec![
        titled(1, "Mar", &["Oceano"]),
        hidden,
        titled(3, "Lago", &["Água doce"]),
    ]);
    index
        .apply(IndexBatch {
            upserts: Vec::new(),
            removals: vec![InstanceId(3)],
            cursor: 2,
            unread: Vec::new(),
        })
        .unwrap();
    let staff = page(&index, BrowseField::Subject, &BrowseFrom::At(String::new()));
    assert_eq!(texts(&staff), [("Oceano", 1), ("Segredo", 1)]);
    let public = index
        .browse(
            BrowseField::Subject,
            &BrowseFrom::At(String::new()),
            SearchScope::Public,
        )
        .unwrap();
    assert_eq!(texts(&public), [("Oceano", 1)]);
}
