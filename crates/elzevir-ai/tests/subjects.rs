// SPDX-License-Identifier: GPL-3.0-or-later
//! The headings a model suggests from a photograph.

use elzevir_ai::ProposalError;
use elzevir_ai::subjects::{MAX_SUBJECTS, validate_subjects};
use elzevir_data::bibframe::{Entity, property};
use serde_json::json;

#[test]
fn the_headings_keep_their_order_and_stay_out_of_diagnostics() {
    assert!(property("subject").is_some_and(|p| p.applies_to(Entity::Work)));
    let reply = r#"{"Work":{"subject":[" Marés ","Navegação -- História"]}}"#;
    let terms = validate_subjects(reply.as_bytes()).unwrap();
    assert_eq!(terms.as_slice(), ["Marés", "Navegação -- História"]);
    assert_eq!(format!("{terms:?}"), "SubjectTerms { count: 2, .. }");
}

#[test]
fn nothing_but_a_few_plain_headings_is_accepted() {
    let many = json!({ "Work": { "subject": vec!["Tides"; MAX_SUBJECTS + 1] } }).to_string();
    let long = json!({ "Work": { "subject": ["x".repeat(513)] } }).to_string();
    for (reply, error) in [
        ("{}", ProposalError::Empty),
        (r#"{"Work":{}}"#, ProposalError::Empty),
        (r#"{"Work":{"subject":[]}}"#, ProposalError::Empty),
        (r#"{"Work":{"subject":[" "]}}"#, ProposalError::InvalidText),
        (
            r#"{"Work":{"subject":["Tides","a\nb"]}}"#,
            ProposalError::InvalidText,
        ),
        (&long, ProposalError::InvalidText),
        (&many, ProposalError::TooManyValues),
        (
            r#"{"Work":{"subject":"Tides"}}"#,
            ProposalError::InvalidStructure,
        ),
        (
            r#"{"Work":{"subject":[{"Topic":"Tides"}]}}"#,
            ProposalError::InvalidStructure,
        ),
        (
            r#"{"Work":{"subject":["Tides"],"title":"Tides"}}"#,
            ProposalError::InvalidStructure,
        ),
        (
            r#"{"Work":{"subject":["Tides"]},"Instance":{}}"#,
            ProposalError::InvalidStructure,
        ),
        (r#"{"Work":[["Tides"]]}"#, ProposalError::InvalidStructure),
        (
            r#"{"Work":{"subject":["Tides"]}} and more"#,
            ProposalError::InvalidStructure,
        ),
        ("Tides", ProposalError::InvalidStructure),
    ] {
        assert_eq!(validate_subjects(reply.as_bytes()), Err(error), "{reply}");
    }
}
