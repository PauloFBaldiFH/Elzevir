// SPDX-License-Identifier: GPL-3.0-or-later
//! The Works with no Instance that the staff search and the move dialog find
//! (docs/specs/catalog/moving.md, items 29 and 30).

use elzevir_app::lone_works::{LoneWorkBatch, LoneWorkIndex, LoneWorksFound};
use elzevir_app::search::SearchError;

use super::*;

/// Work 2 for any words with "memórias", and then nine in all.
struct Lone;

impl LoneWorkIndex for Lone {
    fn cursor(&self) -> Result<i64, SearchError> {
        Ok(0)
    }

    fn apply(&self, _: LoneWorkBatch) -> Result<(), SearchError> {
        Ok(())
    }

    fn search(&self, text: &str, _: usize) -> Result<LoneWorksFound, SearchError> {
        Ok(if text.contains("memórias") {
            LoneWorksFound {
                total: 9,
                works: vec![WorkId(2)],
            }
        } else {
            LoneWorksFound::default()
        })
    }
}

fn app_with_lone_works() -> Router {
    router(state(Arc::new(common::Editor::default())).with_lone_works(Arc::new(Lone)))
}

#[tokio::test]
async fn a_search_by_words_names_the_works_that_have_no_instance() {
    let app = app_with_lone_works();
    let ana = signed_in(&app).await;
    let page = async |uri: &str| body(send(&app, get(uri, Some(&ana), None)).await).await;
    let found = page("/equipe/acervo?q=mem%C3%B3rias").await;
    assert!(found.contains("9 Works with no Instance yet"), "{found}");
    let link = r#"<a href="/equipe/acervo?at=w2#f-w2">Memórias póstumas de Brás Cubas</a>"#;
    assert!(found.contains(link), "{found}");
    assert!(found.contains("Type more words"), "{found}");
    // A filter keeps records, and these Works have none.
    for uri in [
        "/equipe/acervo?q=casmurro",
        "/equipe/acervo?q=mem%C3%B3rias&year_from=1900",
        "/equipe/acervo?q=mem%C3%B3rias&from=30",
        "/equipe/acervo",
    ] {
        assert!(!page(uri).await.contains("lone-works"), "{uri}");
    }
}

#[tokio::test]
async fn the_move_dialog_offers_a_work_that_has_no_instance() {
    let app = app_with_lone_works();
    let ana = signed_in(&app).await;
    let uri = "/equipe/acervo/instancia/10/mover?para=as+mem%C3%B3rias";
    let dialog = body(send(&app, get(uri, Some(&ana), None)).await).await;
    assert!(
        dialog.contains("Memórias póstumas de Brás Cubas"),
        "{dialog}"
    );
}
