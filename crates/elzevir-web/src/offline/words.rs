// SPDX-License-Identifier: GPL-3.0-or-later
//! The words of the spreadsheet, in every language of the interface, and the one to fill in
//! (docs/specs/circulation/offline.md, items 9 and 33).

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::offline_file::{ActWord, BlankSheet, Column, SheetWords};
use elzevir_domain::language::Language;
use elzevir_web_templates::I18n;

use super::opened;
use crate::AppState;

const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

const fn act_key(act: ActWord) -> &'static str {
    match act {
        ActWord::Checkout => "offline-act-checkout",
        ActWord::Return => "offline-act-return",
        ActWord::Payment => "offline-act-payment",
    }
}

/// The heading of `column`.
pub(super) const fn heading_key(column: Column) -> &'static str {
    match column {
        Column::Time => "offline-column-time",
        Column::Act => "offline-column-act",
        Column::Card => "offline-column-card",
        Column::BarcodeOrAmount => "offline-column-last",
    }
}

/// The text of `key` and the other words that mean the same, which `{key}-words` lists.
fn words<T: Copy>(t: &I18n, key: &str, meaning: T) -> Vec<(String, T)> {
    let others = t.get(&format!("{key}-words"));
    std::iter::once(t.get(key))
        .chain(others.split(',').map(|word| word.trim().to_owned()))
        .map(|word| (word, meaning))
        .collect()
}

/// The words that a spreadsheet may use, whatever the language of the interface: the desk
/// may have filled in the one of another library.
pub(super) fn sheet_words() -> SheetWords {
    let mut all = SheetWords::default();
    // Every language of the interface is read by the tests of its texts.
    for t in Language::ALL
        .into_iter()
        .filter_map(|language| I18n::of(language).ok())
    {
        for column in Column::ALL {
            all.headings.extend(words(&t, heading_key(column), column));
        }
        for act in [ActWord::Checkout, ActWord::Return, ActWord::Payment] {
            all.acts.extend(words(&t, act_key(act), act));
        }
    }
    all
}

/// `GET /equipe/circulacao/offline/planilha`.
pub(super) async fn blank(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(response) = opened(&state, &headers) {
        return *response;
    }
    let t = &state.inner.i18n;
    let blank = BlankSheet {
        name: t.get("offline-sheet"),
        headings: Column::ALL.map(|column| t.get(heading_key(column))),
        acts: [ActWord::Checkout, ActWord::Return, ActWord::Payment].map(|act| t.get(act_key(act))),
    };
    match blank.xlsx() {
        Ok(book) => crate::report_download::attachment(
            XLSX,
            &format!("{}.xlsx", t.get("offline-sheet-file")),
            book,
        ),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use elzevir_domain::call_number::folded;

    use super::*;

    /// A word that meant two columns, or two acts, would make the reading depend on the
    /// order of the languages.
    #[test]
    fn no_word_means_two_things() {
        fn check<T: Copy + PartialEq + std::fmt::Debug>(words: &[(String, T)]) {
            let mut seen: BTreeMap<String, T> = BTreeMap::new();
            for (word, meaning) in words {
                let before = seen.insert(folded(word), *meaning);
                assert!(before.is_none_or(|before| before == *meaning), "{word}");
            }
            assert!(!seen.contains_key(""));
        }
        let words = sheet_words();
        check(&words.headings);
        check(&words.acts);
        // The word of an act has no comma, which the list of the spreadsheet cannot hold.
        assert!(words.acts.iter().all(|(word, _)| !word.contains(',')));
    }
}
