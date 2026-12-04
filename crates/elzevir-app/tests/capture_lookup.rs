// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline catalog capture through the application read ports.

#![expect(
    clippy::panic,
    reason = "offline test fixtures and unexpected port calls"
)]
use std::sync::atomic::{AtomicUsize, Ordering};

use elzevir_app::{
    capture_lookup::{CaptureCatalog, IsbnEvidence, LocalCandidates, LookupError, lookup_isbn},
    catalog::CatalogReadError,
    drafts::{Draft, DraftQuery, DraftSource, DraftSummary, SourceOutcome, SourceResult},
};
use elzevir_marc::Record;

struct Catalog {
    fail: bool,
}
impl CaptureCatalog for Catalog {
    fn isbn_candidates(&self, isbn: &str) -> Result<LocalCandidates, CatalogReadError> {
        assert_eq!(isbn, "9780306406157");
        if self.fail {
            return Err(CatalogReadError("unavailable".into()));
        }
        Ok(LocalCandidates::default())
    }
}

#[derive(Default)]
struct Sources(AtomicUsize);
impl DraftSource for Sources {
    fn sources(&self) -> Vec<String> {
        panic!("use the existing aggregate lookup")
    }
    fn search_one(&self, _: usize, _: &DraftQuery, _: u32) -> Option<SourceResult> {
        panic!("unexpected extra request")
    }
    fn search(&self, query: &DraftQuery, page: u32) -> Vec<SourceResult> {
        self.0.fetch_add(1, Ordering::Relaxed);
        assert_eq!(page, 1);
        assert_eq!(
            query,
            &DraftQuery {
                isbn: Some("9780306406157".into()),
                ..Default::default()
            }
        );
        let drafts = [
            vec!["9788560342013", "0-306-40615-2"],
            vec!["9788560342013"],
            vec![],
            vec!["see 9780306406157"],
            vec!["9780306406158"],
        ]
        .into_iter()
        .map(|values| Draft {
            origin: "sru:North".into(),
            record: Record {
                leader: *b"00000nam a2200000 a 4500",
                fields: vec![],
            },
            summary: DraftSummary {
                title: "Title as printed".into(),
                isbns: values.into_iter().map(str::to_owned).collect(),
                ..Default::default()
            },
        })
        .collect();
        vec![
            SourceResult {
                source: "North".into(),
                outcome: SourceOutcome::Found {
                    total: 45,
                    skipped: 1,
                    drafts,
                },
            },
            SourceResult {
                source: "South".into(),
                outcome: SourceOutcome::NoResponse,
            },
            SourceResult {
                source: "West".into(),
                outcome: SourceOutcome::Refused("unavailable".into()),
            },
        ]
    }
}

#[test]
fn the_first_page_keeps_each_sources_evidence_and_failures() {
    let sources = Sources::default();
    let result = lookup_isbn("0-306-40615-2", &Catalog { fail: false }, Some(&sources)).unwrap();
    assert_eq!(sources.0.load(Ordering::Relaxed), 1);
    assert_eq!(result.isbn, "9780306406157");
    let [north, south, west] = result.sources.as_slice() else {
        panic!("three sources")
    };
    assert_eq!(
        (&*north.source, &*south.source, &*west.source),
        ("North", "South", "West")
    );
    let SourceOutcome::Found {
        total,
        skipped,
        drafts,
    } = &north.outcome
    else {
        panic!("missing page")
    };
    assert_eq!((*total, *skipped), (45, 1));
    assert_eq!(
        drafts.iter().map(|d| d.evidence).collect::<Vec<_>>(),
        [
            IsbnEvidence::Exact,
            IsbnEvidence::Different,
            IsbnEvidence::Unverified,
            IsbnEvidence::Unverified,
            IsbnEvidence::Unverified,
        ]
    );
    assert_eq!(drafts[0].summary.isbns[1], "0-306-40615-2");
    assert_eq!(drafts[0].origin, "sru:North");
    assert_eq!(drafts[0].summary.title, "Title as printed");
    assert_eq!(south.outcome, SourceOutcome::NoResponse);
    assert_eq!(west.outcome, SourceOutcome::Refused("unavailable".into()));
}
#[test]
fn bad_input_never_reaches_a_port_and_a_failed_local_read_stops_remote_lookup() {
    let sources = Sources::default();
    for bad in ["", "9780306406158", "read 9780306406157", &" ".repeat(300)] {
        assert!(matches!(
            lookup_isbn(bad, &Catalog { fail: false }, Some(&sources)),
            Err(LookupError::InvalidIsbn)
        ));
    }
    assert!(matches!(
        lookup_isbn("9780306406157", &Catalog { fail: true }, Some(&sources)),
        Err(LookupError::Catalog(_))
    ));
    assert_eq!(sources.0.load(Ordering::Relaxed), 0);
}
