// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline catalog capture through the application read ports.

#![expect(
    clippy::panic,
    reason = "offline test fixtures and unexpected port calls"
)]
use std::sync::atomic::{AtomicUsize, Ordering};

use elzevir_app::capture_review::{EditionOrigin, FieldStatus, ReviewError};
use elzevir_app::{
    capture_lookup::{CaptureCatalog, IsbnEvidence, LocalCandidates, LookupError, lookup_isbn},
    catalog::CatalogReadError,
    drafts::{Draft, DraftQuery, DraftSource, DraftSummary, SourceOutcome, SourceResult},
    source_search::{AskedServer, NoAnswer},
    source_servers::ServerId,
};
use elzevir_domain::{capture::CaptureFields, catalog::AgentKind};
use elzevir_marc::{Field, Record, Subfield, Tag};

fn field(tag: [u8; 3], value: &str) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators: *b"  ",
        subfields: vec![Subfield {
            code: b'a',
            value: value.as_bytes().to_vec(),
        }],
    }
}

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
    fn sources(&self) -> Vec<AskedServer> {
        panic!("use the existing aggregate lookup")
    }
    fn search_one(&self, _: ServerId, _: &DraftQuery, _: u32) -> Option<SourceResult> {
        panic!("unexpected extra request")
    }
    fn search(&self, query: &DraftQuery, page: u32) -> Vec<SourceResult> {
        self.0.fetch_add(1, Ordering::Relaxed);
        assert_eq!(page, 1);
        assert_eq!(query, &DraftQuery::of_isbn("9780306406157"));
        let mut drafts: Vec<_> = [
            vec!["9788560342013", "0-306-40615-2"],
            vec!["9788560342013"],
            vec![],
            vec!["see 9780306406157"],
            vec!["9780306406158"],
            vec!["9780306406157", "9780306406158"],
        ]
        .into_iter()
        .map(|values| Draft {
            origin: "sru:North".into(),
            record: Record {
                leader: *b"00000nam a2200000 a 4500",
                fields: vec![
                    field(*b"240", "Tides"),
                    field(*b"245", "Title as printed"),
                    field(*b"100", "Aster Vale"),
                    field(*b"710", "Atlas Collective"),
                ]
                .into_iter()
                .chain(values.iter().map(|v| field(*b"020", v)))
                .collect(),
            }
            .into(),
            original: None,
            summary: DraftSummary {
                title: "Title as printed".into(),
                isbns: values.into_iter().map(str::to_owned).collect(),
                ..Default::default()
            },
        })
        .collect();
        // A summary alone must never vouch for an unreadable or unrelated native record.
        let [matching, different, ..] = drafts.as_slice() else {
            panic!("fixture needs two ISBN candidates");
        };
        let mut malformed = matching.clone();
        malformed.record = Record {
            leader: *b"00000nam a2200000 a 4500",
            fields: Vec::new(),
        }
        .into();
        let mut unrelated = different.clone();
        unrelated.summary.clone_from(&matching.summary);
        drafts.extend([malformed, unrelated]);
        vec![
            SourceResult {
                source: "North".into(),
                outcome: SourceOutcome::Found {
                    kept: None,
                    loosened: Vec::new(),
                    total: 45,
                    skipped: 1,
                    missing: 4,
                    drafts,
                },
            },
            SourceResult {
                source: "South".into(),
                outcome: SourceOutcome::NoResponse(NoAnswer::Broken),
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
        missing,
        drafts,
        ..
    } = &north.outcome
    else {
        panic!("missing page")
    };
    assert_eq!((*total, *skipped, *missing), (45, 1, 4));
    assert_eq!(
        drafts.iter().map(|d| d.evidence).collect::<Vec<_>>(),
        [
            IsbnEvidence::Exact,
            IsbnEvidence::Different,
            IsbnEvidence::Unverified,
            IsbnEvidence::Unverified,
            IsbnEvidence::Unverified,
            IsbnEvidence::Exact,
            IsbnEvidence::Exact,
            IsbnEvidence::Exact,
        ]
    );
    assert_eq!(drafts[0].summary.isbns[1], "0-306-40615-2");
    assert_eq!(drafts[0].origin, "sru:North");
    assert_eq!(drafts[0].summary.title, "Title as printed");
    assert_eq!(south.outcome, SourceOutcome::NoResponse(NoAnswer::Broken));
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

#[test]
fn review_uses_native_work_and_ordered_headings_and_preserves_both_sides() {
    let sources = Sources::default();
    let lookup = lookup_isbn("9780306406157", &Catalog { fail: false }, Some(&sources)).unwrap();
    let photo = CaptureFields {
        work_title: Some(" Tides ".into()),
        contributions: vec![
            (AgentKind::Person, "Aster Vale".into()),
            (AgentKind::Organization, "Atlas Collective".into()),
        ],
        isbns: vec!["9780306406157".into(), "9788560342013".into()],
        ..CaptureFields::default()
    };
    let review = lookup.review_source(photo.clone(), 0, 0).unwrap();
    assert_eq!(
        (review.title, review.contributions, review.isbns),
        (
            FieldStatus::Agrees,
            FieldStatus::Agrees,
            FieldStatus::Agrees
        )
    );
    assert_eq!(review.photograph, photo);
    assert_eq!(review.edition.work_title.as_deref(), Some("Tides"));
    assert_eq!(review.edition.isbns, ["9788560342013", "0-306-40615-2"]);
    assert_eq!(
        review.origin,
        EditionOrigin::Draft {
            origin: "sru:North".into(),
            position: 0
        }
    );

    let mut changed = photo.clone();
    changed.work_title = Some("Tídes".into());
    changed.contributions.reverse();
    changed.isbns.pop();
    let review = lookup.review_source(changed, 0, 0).unwrap();
    assert_eq!(
        (review.title, review.contributions, review.isbns),
        (
            FieldStatus::NeedsReview,
            FieldStatus::NeedsReview,
            FieldStatus::NeedsReview
        )
    );
    let mut partial = photo.clone();
    partial.work_title = None;
    partial.contributions[0].0 = AgentKind::Organization;
    assert_eq!(
        lookup.review_source(partial.clone(), 0, 0).unwrap().title,
        FieldStatus::EditionOnly
    );
    assert_eq!(
        lookup.review_source(partial, 0, 0).unwrap().contributions,
        FieldStatus::NeedsReview
    );
    for (source, position) in [(1, 0), (2, 0), (0, 1), (0, 25), (30, 0)] {
        assert!(matches!(
            lookup.review_source(photo.clone(), source, position),
            Err(ReviewError::Unavailable)
        ));
    }
    assert!(matches!(
        lookup.review_source(CaptureFields::default(), 0, 0),
        Err(ReviewError::DifferentReading)
    ));
    assert_eq!(sources.0.load(Ordering::Relaxed), 1);
}

#[test]
fn an_extra_bad_isbn_needs_review_and_a_summary_cannot_override_the_source_record() {
    let lookup = lookup_isbn(
        "9780306406157",
        &Catalog { fail: false },
        Some(&Sources::default()),
    )
    .unwrap();
    let photo = CaptureFields {
        isbns: vec![lookup.isbn.clone()],
        ..Default::default()
    };
    assert_eq!(
        lookup.review_source(photo.clone(), 0, 5).unwrap().isbns,
        FieldStatus::NeedsReview
    );
    for position in [6, 7] {
        assert!(matches!(
            lookup.review_source(photo.clone(), 0, position),
            Err(ReviewError::Unavailable)
        ));
    }
}

#[test]
fn photographic_lookup_resolves_only_the_selected_position_before_io() {
    use elzevir_app::capture_lookup::lookup_photograph;

    struct NoRead;
    impl CaptureCatalog for NoRead {
        fn isbn_candidates(&self, _: &str) -> Result<LocalCandidates, CatalogReadError> {
            panic!("an invalid photo choice must not query the catalog")
        }
    }
    let sources = Sources::default();
    for (values, position) in [
        (vec![], 0),
        (vec!["9780306406157"], 1),
        (vec!["9780306406157"], usize::MAX),
        (vec!["9780306406158"], 0),
    ] {
        let photo = CaptureFields {
            isbns: values.into_iter().map(str::to_owned).collect(),
            ..Default::default()
        };
        assert!(matches!(
            lookup_photograph(photo, position, &NoRead, Some(&sources)),
            Err(LookupError::InvalidIsbn)
        ));
    }
    assert_eq!(sources.0.load(Ordering::Relaxed), 0);
    let photo = CaptureFields {
        work_title: Some("Only visible in the photograph".into()),
        isbns: vec!["9788560342013".into(), "0-306-40615-2".into()],
        ..Default::default()
    };
    let lookup =
        lookup_photograph(photo.clone(), 1, &Catalog { fail: false }, Some(&sources)).unwrap();
    assert_eq!(lookup.candidates().isbn, "9780306406157");
    assert!(matches!(
        lookup.review_source(0, 1),
        Err(ReviewError::Unavailable)
    ));
    let review = lookup.review_source(0, 0).unwrap();
    assert_eq!(review.photograph, photo);
    assert_eq!(review.edition.work_title.as_deref(), Some("Tides"));
    assert_eq!(sources.0.load(Ordering::Relaxed), 1);
}
