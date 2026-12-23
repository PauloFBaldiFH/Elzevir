// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn choices() -> FieldChoices {
    FieldChoices {
        title: Choice::Edition,
        contributions: Choice::Omit,
        isbns: Choice::Photograph,
    }
}

#[test]
fn conflict_uses_only_the_chosen_side_and_an_edited_list_is_operator_supplied() {
    let review = review(Some("Photo"), Some("Edition"));
    let contributors = vec![
        (AgentKind::Organization, " Atlas ".into()),
        (AgentKind::Person, "Vale".into()),
    ];
    let preview = review
        .select_fields(
            None,
            FieldChoices {
                contributions: Choice::Replace(contributors),
                ..choices()
            },
        )
        .unwrap();
    assert_eq!(preview.record.work_title, "Edition");
    assert_eq!(preview.record.instance.title, "Edition");
    assert_eq!(preview.title, Some(Origin::Edition(&review.origin)));
    assert_eq!(preview.contributions, Some(Origin::Operator));
    assert_eq!(preview.isbns, Some(Origin::Photograph));
    assert_eq!(preview.record.instance.identifiers[0].value, "0306406152");
    let headings: Vec<_> = preview
        .record
        .contributions
        .iter()
        .map(|c| (c.kind, c.heading.as_str()))
        .collect();
    assert_eq!(
        headings,
        [
            (AgentKind::Organization, "Atlas"),
            (AgentKind::Person, "Vale")
        ]
    );
}

#[test]
fn a_suggestion_requires_both_a_gap_and_a_value() {
    let gap = review(None, None);
    let suggestion = CaptureFields {
        work_title: Some("Suggested".into()),
        ..Default::default()
    };
    let choose = || FieldChoices {
        title: Choice::Suggestion,
        ..choices()
    };
    assert!(gap.select_fields(None, choose()).is_err());
    assert!(
        review(Some("Photo"), None)
            .select_fields(Some(&suggestion), choose())
            .is_err()
    );
    let preview = gap.select_fields(Some(&suggestion), choose()).unwrap();
    assert_eq!(preview.title, Some(Origin::Suggestion));
    assert_eq!(preview.contributions, None);
    assert!(preview.record.contributions.is_empty());
}

#[test]
fn missing_sources_invalid_isbns_and_omitted_required_title_are_rejected() {
    let review = review(None, Some("Edition"));
    assert!(
        review
            .select_fields(
                None,
                FieldChoices {
                    title: Choice::Photograph,
                    ..choices()
                }
            )
            .is_err()
    );
    assert!(matches!(
        review.select_fields(
            None,
            FieldChoices {
                title: Choice::Omit,
                ..choices()
            }
        ),
        Err(SelectionError::Invalid(_))
    ));
    assert!(matches!(
        review.select_fields(
            None,
            FieldChoices {
                isbns: Choice::Replace(vec!["9780306406158".into()]),
                ..choices()
            }
        ),
        Err(SelectionError::Invalid(_))
    ));
    assert!(
        review
            .select_fields(
                Some(&review.photograph),
                FieldChoices {
                    isbns: Choice::Suggestion,
                    ..choices()
                }
            )
            .is_err()
    );
}

fn review(photo: Option<&str>, edition: Option<&str>) -> CaptureReview {
    use crate::capture_lookup::{CaptureLookup, IsbnEvidence, SourceCandidate};
    use crate::drafts::{SourceOutcome, SourceResult};
    let fields = |title: Option<&str>| CaptureFields {
        work_title: title.map(String::from),
        isbns: vec!["0-306-40615-2".into()],
        ..Default::default()
    };
    CaptureLookup {
        isbn: "9780306406157".into(),
        local: crate::capture_lookup::LocalCandidates::default(),
        sources: vec![SourceResult {
            source: "North".into(),
            outcome: SourceOutcome::Found {
                kept: None,
                loosened: Vec::new(),
                total: 1,
                skipped: 0,
                missing: 0,
                drafts: vec![SourceCandidate {
                    origin: "sru:North".into(),
                    summary: crate::drafts::DraftSummary::default(),
                    description: Some(fields(edition)),
                    evidence: IsbnEvidence::Exact,
                }],
            },
        }],
    }
    .review_source(fields(photo), 0, 0)
    .unwrap()
}

#[test]
fn an_empty_replacement_cannot_leave_a_provenance_mark_on_an_absent_field() {
    let review = review(Some("Photo"), Some("Edition"));
    for contributors in [vec![], vec![(AgentKind::Person, "  ".into())]] {
        assert!(
            review
                .select_fields(
                    None,
                    FieldChoices {
                        contributions: Choice::Replace(contributors),
                        ..choices()
                    }
                )
                .is_err()
        );
    }
    for values in [vec![], vec![" ".into()]] {
        assert!(
            review
                .select_fields(
                    None,
                    FieldChoices {
                        isbns: Choice::Replace(values),
                        ..choices()
                    }
                )
                .is_err()
        );
    }
}

#[test]
fn duplicate_review_uses_the_replacement_identifiers_of_the_final_preview() {
    use crate::capture_matches::FinalIsbns;

    let review = review(Some("Photo"), Some("Edition"));
    let preview = review
        .select_fields(
            None,
            FieldChoices {
                isbns: Choice::Replace(vec!["978-85-359-1066-7".into()]),
                ..choices()
            },
        )
        .unwrap();
    assert_eq!(
        FinalIsbns::from_preview(&preview).unwrap().keys(),
        ["9788535910667"]
    );
    let without = review
        .select_fields(
            None,
            FieldChoices {
                isbns: Choice::Omit,
                ..choices()
            },
        )
        .unwrap();
    assert!(
        FinalIsbns::from_preview(&without)
            .unwrap()
            .keys()
            .is_empty()
    );
}

#[test]
fn unreadable_incomplete_or_unrelated_matches_cannot_prepare_a_revision() {
    use crate::capture_confirmation::PrepareError;
    use crate::capture_matches::{CaptureMatches, FinalIsbns, MatchSnapshot};
    use crate::catalog::CatalogReadError;

    enum Lookup {
        Failed,
        Truncated,
        OtherKeys,
    }
    impl CaptureMatches for Lookup {
        fn capture_matches(&self, keys: &FinalIsbns) -> Result<MatchSnapshot, CatalogReadError> {
            match self {
                Self::Failed => Err(CatalogReadError("read unavailable".into())),
                Self::Truncated | Self::OtherKeys => Ok(MatchSnapshot {
                    isbns: if matches!(self, Self::OtherKeys) {
                        FinalIsbns::from_values([]).unwrap()
                    } else {
                        keys.clone()
                    },
                    candidates: vec![],
                    truncated: matches!(self, Self::Truncated),
                }),
            }
        }
    }

    let review = review(Some("Photo"), Some("Edition"));
    assert!(matches!(
        review.match_selection(choices(), None, &Lookup::Failed),
        Err(PrepareError::Catalog(_))
    ));
    for lookup in [Lookup::Truncated, Lookup::OtherKeys] {
        assert!(matches!(
            review.match_selection(choices(), None, &lookup),
            Err(PrepareError::Matches)
        ));
    }
}
