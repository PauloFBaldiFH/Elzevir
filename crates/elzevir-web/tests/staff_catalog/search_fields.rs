// SPDX-License-Identifier: GPL-3.0-or-later
//! Every field of Koha's form reaches the servers (docs/specs/catalog/copy-cataloging.md,
//! item 16c).
use std::sync::Mutex;

use elzevir_app::drafts::DraftField;

use super::*;

/// Remembers what was searched, and finds nothing.
#[derive(Default)]
struct Heard(Mutex<Vec<(DraftField, String)>>);

impl DraftSource for Heard {
    fn sources(&self) -> Vec<AskedServer> {
        asked(&["Exemplo"])
    }

    fn search_one(&self, _: ServerId, query: &DraftQuery, _: u32) -> Option<SourceResult> {
        *self.0.lock().unwrap() = query
            .fields()
            .map(|(field, value)| (field, value.to_owned()))
            .collect();
        Some(SourceResult {
            source: "Exemplo".to_owned(),
            outcome: SourceOutcome::NoResponse(NoAnswer::Broken),
        })
    }
}

#[tokio::test]
async fn the_station_has_every_field_of_kohas_form() {
    let heard = Arc::new(Heard::default());
    let editor = Arc::new(common::Editor::default());
    let app = router(state(editor).with_draft_sources(Arc::clone(&heard) as _));
    let ana = signed_in(&app).await;
    let form = body(send(&app, get("/equipe/acervo/nova", Some(&ana), None)).await).await;
    let fields = [
        ("isbn", DraftField::Isbn),
        ("issn", DraftField::Issn),
        ("title", DraftField::Title),
        ("author", DraftField::Author),
        ("any", DraftField::Any),
        ("year", DraftField::Year),
        ("subject", DraftField::Subject),
        ("lc_call_number", DraftField::LcCallNumber),
        ("dewey", DraftField::Dewey),
        ("control_number", DraftField::ControlNumber),
        ("standard_identifier", DraftField::StandardIdentifier),
    ];
    let (_, station) = form.split_once("class=\"draft-station\"").unwrap();
    for (name, field) in fields {
        assert!(station.contains(&format!("name=\"{name}\"")), "{name}");
        let search = format!("/equipe/acervo/fontes/0?{name}=1899");
        let answer = send(&app, get(&search, Some(&ana), None)).await;
        assert_eq!(answer.status(), StatusCode::OK, "{name}");
        assert_eq!(*heard.0.lock().unwrap(), [(field, "1899".to_owned())]);
    }
    let folded = station
        .find("<details class=\"draft-more-fields\">")
        .unwrap();
    assert!(station.find("name=\"any\"").unwrap() < folded);
    assert!(folded < station.find("name=\"year\"").unwrap());
}
