// SPDX-License-Identifier: GPL-3.0-or-later
//! Acceptance tests for the native proposal boundary.

use elzevir_ai::{MAX_PROPOSAL_BYTES, ProposalError, validate_proposal};
use elzevir_data::bibframe::{Entity, is_a, property};
use elzevir_domain::capture::StatedText;
use elzevir_domain::catalog::AgentKind;
use serde_json::json;

#[test]
fn fictional_title_page_preserves_entities_and_order() -> Result<(), ProposalError> {
    let proposal = validate_proposal(include_bytes!("title-page.json"))?;
    assert_eq!(proposal.work_title(), Some("The Library of Tides"));
    let headings: Vec<_> = proposal
        .contributions()
        .iter()
        .map(|v| (v.kind, v.heading.as_str()))
        .collect();
    assert_eq!(
        headings,
        [
            (AgentKind::Person, "Aster Vale"),
            (AgentKind::Organization, "Tide Atlas Collective")
        ]
    );
    assert_eq!(proposal.isbns(), ["9780306406157"]);
    Ok(())
}

#[test]
fn accepted_property_paths_belong_to_the_pinned_ontology() {
    for (entity, key, range) in [
        (Entity::Work, "title", "Title"),
        (Entity::Work, "contribution", "Contribution"),
        (Entity::Instance, "identifiedBy", "Identifier"),
        (Entity::Instance, "provisionActivity", "ProvisionActivity"),
        (Entity::Instance, "extent", "Extent"),
    ] {
        assert!(property(key).is_some_and(|p| p.applies_to(entity) && p.ranges.contains(&range)));
    }
    // The ontology declares no range for a language, only the class it suggests.
    assert!(property("language").is_some_and(|p| {
        p.applies_to(Entity::Work) && p.suggested_values.contains(&"Language")
    }));
    for key in ["editionStatement", "seriesStatement"] {
        assert!(property(key).is_some_and(|p| p.applies_to(Entity::Instance)));
    }
    assert!(is_a("Isbn", "Identifier") && is_a("Person", "Agent") && is_a("Organization", "Agent"));
}

#[test]
fn a_gap_can_be_proposed_without_a_complete_record() -> Result<(), ProposalError> {
    let p = validate_proposal(br#"{"Instance":{"identifiedBy":[{"Isbn":"0-8044-2957-x"}]}}"#)?;
    assert_eq!(p.isbns(), ["9780804429573"]);
    assert_eq!(p.work_title(), None);
    assert!(p.contributions().is_empty());
    Ok(())
}

#[test]
fn structural_errors_are_atomic_and_do_not_echo_input() {
    for wire in [
        "{}",
        r#"{"Instance":{"identifiedBy":[]}}"#,
        r#"{"Work":{"title":"OK","title":"other"}}"#,
        r#"{"Work":{"title":"a"},"Work":{}}"#,
        r#"{"Work":{"title":null}}"#,
        r#"{"Work":null}"#,
        r#"{"Work":{"title": ["a","b"]}}"#,
        r#"{"Work":{"identifiedBy":[]}}"#,
        r#"{"Work":{"contribution":[{"Isbn":"123"}]}}"#,
        r#"{"Instance":{"title":"x"}}"#,
        r#"{"Work":{"title":"OK","origin":"ReadFromPhoto"}}"#,
        r#"{"Item":{"barcode":"123"}}"#,
        r#"{"Work":{"title":"OK","summary":"unsupported"}}"#,
        r#"{"Work":{"title":"OK"}}"x"#,
        r#"[{"title":"x"}]"#,
        r#"{"Work":["x",[]]}"#,
        r#"{"Instance":[[]]}"#,
        r#"{"Work":{"title":" OK "},"Instance":{"identifiedBy":[{"Isbn":"incomplete"}"#,
        r#"{"Work":{"contribution":[{"Person":"first","Organization":"second"}]}}"#,
    ] {
        assert!(
            validate_proposal(wire.as_bytes()).is_err(),
            "accepted {wire}"
        );
    }
    let private = "confidential-marker";
    let error = validate_proposal(json!({private: "value"}).to_string().as_bytes()).unwrap_err();
    assert!(!format!("{error:?} {error}").contains(private));
}

#[test]
fn text_and_isbn_validation_preserve_meaning() {
    for input in ["", "  ", "a\nb"] {
        assert!(validate_proposal(json!({"Work":{"title":input}}).to_string().as_bytes()).is_err());
        assert!(
            validate_proposal(
                json!({"Work":{"contribution":[{"Person":input}]}})
                    .to_string()
                    .as_bytes()
            )
            .is_err()
        );
    }
    for input in ["9780306406158", "prefix 9780306406157", "03064061X2"] {
        assert_eq!(
            validate_proposal(
                json!({"Instance":{"identifiedBy":[{"Isbn":input}]}})
                    .to_string()
                    .as_bytes()
            ),
            Err(ProposalError::InvalidIsbn)
        );
    }
    let duplicates =
        br#"{"Instance":{"identifiedBy":[{"Isbn":"0306406152"},{"Isbn":"9780306406157"}]}}"#;
    assert_eq!(
        validate_proposal(duplicates),
        Err(ProposalError::DuplicateIsbn)
    );
}

#[test]
fn byte_count_text_cardinality_and_depth_limits() {
    let mut wire = br#"{"Work":{"title":" T "}}"#.to_vec();
    wire.resize(MAX_PROPOSAL_BYTES, b' ');
    assert_eq!(validate_proposal(&wire).unwrap().work_title(), Some(" T "));
    wire.push(b' ');
    assert_eq!(validate_proposal(&wire), Err(ProposalError::TooLarge));
    for (count, valid) in [(256, true), (257, false)] {
        let input = json!({"Work":{"title":"é".repeat(count)}});
        assert_eq!(
            validate_proposal(input.to_string().as_bytes()).is_ok(),
            valid
        );
    }
    for (count, valid) in [(32, true), (33, false)] {
        let input = json!({"Work":{"contribution":vec![json!({"Person":"A"}); count]}});
        assert_eq!(
            validate_proposal(input.to_string().as_bytes()).is_ok(),
            valid
        );
    }
    assert!(
        validate_proposal(
            format!(
                r#"{{"Work":{{"title":{}0{}}}}}"#,
                "[".repeat(512),
                "]".repeat(512)
            )
            .as_bytes()
        )
        .is_err()
    );
}

#[test]
fn malformed_bytes_and_partial_documents_fail_closed() {
    let valid = include_bytes!("title-page.json").trim_ascii_end();
    for split in 0..valid.len() {
        assert_eq!(
            validate_proposal(&valid[..split]),
            Err(ProposalError::InvalidStructure)
        );
    }
    assert_eq!(
        validate_proposal(b"{\"Work\":{\"title\":\"\xff\"}}"),
        Err(ProposalError::InvalidStructure)
    );
    assert_eq!(
        validate_proposal(br#"{"Work":{"title":"read","tit\u006ce":"other"}}"#),
        Err(ProposalError::InvalidStructure)
    );
}

#[test]
fn a_validated_reading_supplies_native_fields_for_comparison() -> Result<(), ProposalError> {
    let fields: elzevir_domain::capture::CaptureFields =
        validate_proposal(include_bytes!("title-page.json"))?.into();
    assert_eq!(fields.work_title.as_deref(), Some("The Library of Tides"));
    assert_eq!(
        fields.contributions,
        [
            (AgentKind::Person, "Aster Vale".into()),
            (AgentKind::Organization, "Tide Atlas Collective".into()),
        ]
    );
    assert_eq!(fields.isbns, ["9780306406157"]);
    Ok(())
}

#[test]
fn diagnostics_do_not_echo_validated_evidence() {
    let proposal = validate_proposal(include_bytes!("title-page.json")).unwrap();
    let heading = &proposal.contributions()[0];
    let diagnostics = format!("{proposal:?} {proposal:#?} {heading:?} {heading:#?}");
    for private in ["Tides", "Aster", "Collective", "9780306406157"] {
        assert!(
            !diagnostics.contains(private),
            "diagnostics exposed evidence"
        );
    }
    assert_eq!(proposal.work_title(), Some("The Library of Tides"));
    assert_eq!(heading.heading, "Aster Vale");
}

#[test]
fn reject_misleading_layout_in_any_field_after_json_decoding() {
    for control in ('\u{2028}'..='\u{202e}').chain('\u{2066}'..='\u{2069}') {
        let value = format!("Private{control}heading");
        for work in [
            json!({"title":value}),
            json!({"title":"Keep", "contribution":[{"Person":value}]}),
            json!({"contribution":[{"Person":"Keep"}, {"Organization":value}]}),
        ] {
            let doc = json!({"Work":work, "Instance":{"identifiedBy":[{"Isbn":"0306406152"}]}});
            assert_eq!(
                validate_proposal(doc.to_string().as_bytes()),
                Err(ProposalError::InvalidText)
            );
        }
    }
    for wire in [
        br#"{"Work":{"title":"A\u202eB"}}"#.as_slice(),
        br#"{"Work":{"contribution":[{"Person":" \u200b\u200c\u200d\u200e\u200f "}]}}"#,
        br#"{"Work":{"title":"\u00ad\u061c \u2060\ufeff"}}"#,
    ] {
        assert_eq!(validate_proposal(wire), Err(ProposalError::InvalidText));
    }
}

#[test]
fn keep_multilingual_evidence_exactly_as_received() {
    let title = "  ספר · Cafe\u{301} · 👩\u{200d}🔬  ";
    let name = "کتاب\u{200c}ها";
    let doc = json!({"Work":{"title":title,"contribution":[{"Organization":name}]}});
    let proposal = validate_proposal(doc.to_string().as_bytes()).unwrap();
    let fields: elzevir_domain::capture::CaptureFields = proposal.into();
    assert_eq!(fields.work_title.as_deref(), Some(title));
    assert_eq!(
        fields.contributions,
        [(AgentKind::Organization, name.to_owned())]
    );
}

#[test]
fn raw_identifier_bound_precedes_normalization() {
    let input = |size| {
        let isbn = format!("{:size$}", "0306406152");
        let doc = json!({"Work":{"title":"Keep"},"Instance":{"identifiedBy":[{"Isbn":isbn}]}});
        validate_proposal(doc.to_string().as_bytes())
    };
    assert_eq!(input(256).unwrap().isbns(), ["9780306406157"]);
    assert_eq!(input(257), Err(ProposalError::InvalidIsbn));
}

const IMPRINT: &str = r#"{"Work":{"language":["por","spa"]},"Instance":{
    "editionStatement":"3ª edição","extent":"256 p.","seriesStatement":"Coleção Azul ; 4",
    "provisionActivity":{"place":"Olinda","agent":"Editora Buriti","date":"2008"}}}"#;

#[test]
fn what_the_publication_states_is_read_property_by_property() {
    let proposal = validate_proposal(IMPRINT.as_bytes()).unwrap();
    let stated = [
        (StatedText::Edition, "3ª edição"),
        (StatedText::Place, "Olinda"),
        (StatedText::Publisher, "Editora Buriti"),
        (StatedText::Date, "2008"),
        (StatedText::Extent, "256 p."),
        (StatedText::Series, "Coleção Azul ; 4"),
    ]
    .map(|(text, value)| (text, value.to_owned()));
    assert_eq!(*proposal.stated(), stated.into());
    assert_eq!(proposal.languages(), ["por", "spa"]);
    assert!(!format!("{proposal:?}").contains("Buriti"));
    // One of them alone is already a proposal.
    for alone in [
        r#"{"Instance":{"extent":"256 p."}}"#,
        r#"{"Instance":{"provisionActivity":{"date":"2008"}}}"#,
        r#"{"Work":{"language":["por"]}}"#,
    ] {
        assert!(validate_proposal(alone.as_bytes()).is_ok(), "{alone}");
    }
}

#[test]
fn one_wrong_value_refuses_the_whole_wider_reading() {
    for (from, to, error) in [
        (r#""256 p.""#, "null", ProposalError::InvalidStructure),
        (r#""256 p.""#, "256", ProposalError::InvalidStructure),
        (r#""256 p.""#, r#"" ""#, ProposalError::InvalidText),
        ("Olinda", r"Olin\u202eda", ProposalError::InvalidText),
        (
            r#""agent""#,
            r#""publisher""#,
            ProposalError::InvalidStructure,
        ),
        (
            r#""extent""#,
            r#""dimensions""#,
            ProposalError::InvalidStructure,
        ),
        (r#""spa""#, r#""por""#, ProposalError::InvalidLanguage),
        (r#""spa""#, r#""pt-BR""#, ProposalError::InvalidLanguage),
        (r#""spa""#, r#""ESP""#, ProposalError::InvalidLanguage),
    ] {
        let changed = IMPRINT.replacen(from, to, 1);
        assert_ne!(changed, IMPRINT);
        assert_eq!(validate_proposal(changed.as_bytes()), Err(error), "{to}");
    }
    for wrong in [
        r#"{"Instance":{"provisionActivity":["Olinda","Buriti","2008"]}}"#,
        r#"{"Instance":{"provisionActivity":null}}"#,
        r#"{"Work":{"language":"por"}}"#,
    ] {
        let read = validate_proposal(wrong.as_bytes());
        assert_eq!(read, Err(ProposalError::InvalidStructure), "{wrong}");
    }
    let empty = br#"{"Instance":{"provisionActivity":{}},"Work":{"language":[]}}"#;
    assert_eq!(validate_proposal(empty), Err(ProposalError::Empty));
}
