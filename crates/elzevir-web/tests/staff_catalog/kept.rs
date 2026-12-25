// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_app::drafts::DraftField;

use super::*;

/// [`Sources`] with the answer of `Exemplo` kept from the day before, and `Fora` with
/// nothing then and now.
struct KeptSources;

impl DraftSource for KeptSources {
    fn sources(&self) -> Vec<AskedServer> {
        Sources.sources()
    }

    fn search_one(&self, server: ServerId, query: &DraftQuery, page: u32) -> Option<SourceResult> {
        let mut answer = self.search_again(server, query, page)?;
        if let SourceOutcome::Found { kept, .. } = &mut answer.outcome {
            *kept = Some("2027-01-02T12:00:00Z".parse().unwrap());
        }
        Some(answer)
    }

    fn search_again(
        &self,
        server: ServerId,
        query: &DraftQuery,
        page: u32,
    ) -> Option<SourceResult> {
        let mut answer = Sources.search_one(server, query, page)?;
        if server == ServerId(1) {
            answer.outcome = SourceOutcome::Found {
                total: 0,
                drafts: Vec::new(),
                skipped: 0,
                missing: 0,
                kept: None,
                loosened: Vec::new(),
            };
        }
        if let SourceOutcome::Found { loosened, .. } = &mut answer.outcome {
            *loosened = vec![DraftField::Isbn, DraftField::ControlNumber];
        }
        Some(answer)
    }
}

/// docs/specs/catalog/copy-cataloging.md, item 16.
#[tokio::test]
async fn a_kept_answer_says_when_it_came_and_offers_to_ask_again() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(editor).with_draft_sources(Arc::new(KeptSources)));
    let ana = signed_in(&app).await;
    for server in [0, 1] {
        let search = format!("/equipe/acervo/fontes/{server}?isbn=9788535910667");
        let kept = body(send(&app, get(&search, Some(&ana), None)).await).await;
        assert!(
            kept.contains("Kept answer: the server sent it on"),
            "{kept}"
        );
        assert!(kept.contains("2027"), "{kept}");
        assert!(kept.contains(r#"data-action="draft-again""#), "{kept}");
        // Item 16e.
        assert!(
            kept.contains("This server does not search by: ISBN, "),
            "{kept}"
        );
        let again = format!("{search}&again=1");
        let anew = body(send(&app, get(&again, Some(&ana), None)).await).await;
        assert!(!anew.contains("Kept answer"), "{anew}");
        assert!(!anew.contains("draft-again"), "{anew}");
    }
}
