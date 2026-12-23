// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::provider::Usage;
use crate::suggestions::{GapError, GapOutcome, suggest_catalog_gaps};
use elzevir_domain::{
    capture::{CaptureFields, GapRequest, MissingWorkFields},
    catalog::AgentKind,
};
use serde_json::json;

const ISBN: &str = "9780306406157";

fn fields(title: Option<&str>, contributor: bool) -> CaptureFields {
    CaptureFields {
        work_title: title.map(str::to_owned),
        contributions: if contributor {
            vec![(AgentKind::Person, "Private heading".into())]
        } else {
            Vec::new()
        },
        isbns: vec!["0-306-40615-2".into(), "9788560342013".into()],
        ..Default::default()
    }
}

#[tokio::test]
async fn complete_one_sided_and_conflicting_evidence_send_nothing() {
    let server = Server::new().await;
    let client = server.provider(Protocol::ChatCompletions, HOST, DEADLINE);
    for (photo, edition) in [
        (fields(Some("Known"), true), fields(Some("Known"), true)),
        (fields(None, false), fields(Some("Complete source"), true)),
        (
            fields(Some("Conflicting"), true),
            fields(Some("Title"), false),
        ),
        (fields(None, true), fields(Some("Title"), false)),
    ] {
        let request = GapRequest::from_evidence(ISBN, &photo, &edition);
        assert!(matches!(
            suggest_catalog_gaps(&client, "", request.as_ref()).await,
            Ok(GapOutcome::NotRequested)
        ));
    }
    assert!(
        tokio::time::timeout(Duration::from_millis(25), server.listener.accept())
            .await
            .is_err()
    );
}

async fn suggest(
    protocol: Protocol,
    scope: MissingWorkFields,
    answer: &str,
) -> Result<GapOutcome, GapError> {
    let server = Server::new().await;
    let client = server.provider(protocol, HOST, DEADLINE);
    let photo = fields(None, false);
    let edition = fields(
        (scope == MissingWorkFields::Contributions).then_some("Private title"),
        scope == MissingWorkFields::Title,
    );
    let request = GapRequest::from_evidence(ISBN, &photo, &edition).unwrap();
    assert_eq!(request.fields(), scope);
    let serving = async {
        let (mut stream, _, body) = server.request().await;
        let (instructions, evidence, budget, reply) = match protocol {
            Protocol::ChatCompletions => (
                &body["messages"][0]["content"],
                &body["messages"][1]["content"],
                &body["max_completion_tokens"],
                json!({"choices":[{"message":{"role":"assistant","content":answer},"finish_reason":"stop"}],"usage":{"prompt_tokens":17,"completion_tokens":9}}),
            ),
            Protocol::AnthropicMessages => (
                &body["system"],
                &body["messages"][0]["content"],
                &body["max_tokens"],
                json!({"type":"message","role":"assistant","stop_reason":"end_turn","content":[{"type":"text","text":answer}],"usage":{"input_tokens":17,"output_tokens":9}}),
            ),
        };
        let instructions = instructions.as_str().unwrap();
        assert_eq!(
            instructions.contains("Work.title"),
            scope != MissingWorkFields::Contributions
        );
        assert_eq!(
            instructions.contains("Work.contribution"),
            scope != MissingWorkFields::Title
        );
        assert_eq!(evidence, ISBN);
        assert_eq!(budget, 1024);
        let wire = body.to_string();
        for withheld in [
            "Private title",
            "Private heading",
            "9788560342013",
            "0-306-40615-2",
        ] {
            assert!(!wire.contains(withheld));
        }
        stream
            .write_all(&success(&reply.to_string()))
            .await
            .unwrap();
    };
    tokio::join!(
        suggest_catalog_gaps(&client, "text-model", Some(&request)),
        serving
    )
    .0
}

const USAGE: Option<Usage> = Some(Usage {
    input_tokens: 17,
    output_tokens: 9,
    cache_creation_input_tokens: None,
    cache_read_input_tokens: None,
});

#[tokio::test]
async fn permits_only_requested_values_and_preserves_abstention_and_usage() {
    for protocol in [Protocol::ChatCompletions, Protocol::AnthropicMessages] {
        let answer = suggest(
            protocol,
            MissingWorkFields::Title,
            r#"{"Work":{"title":"Tides"}}"#,
        )
        .await
        .unwrap();
        let GapOutcome::Completed {
            suggestion: Some(proposal),
            usage: USAGE,
        } = answer
        else {
            panic!("expected suggested title with usage")
        };
        assert_eq!(proposal.work_title(), Some("Tides"));
        let answer = suggest(
            protocol,
            MissingWorkFields::TitleAndContributions,
            r#"{"Work":{"contribution":[{"Person":"Vale"}]}}"#,
        )
        .await
        .unwrap();
        let GapOutcome::Completed {
            suggestion: Some(proposal),
            usage: USAGE,
        } = answer
        else {
            panic!("expected partial suggestion with usage")
        };
        assert_eq!(proposal.contributions()[0].heading, "Vale");
        assert!(matches!(
            suggest(protocol, MissingWorkFields::Contributions, "{}").await,
            Ok(GapOutcome::Completed {
                suggestion: None,
                usage: USAGE
            })
        ));
    }
}

#[tokio::test]
async fn rejects_mixed_scope_isbns_and_forged_provenance_without_echoing_text() {
    for (scope, reply) in [
        (
            MissingWorkFields::Contributions,
            r#"{"Work":{"title":"Private","contribution":[{"Person":"Vale"}]}}"#,
        ),
        (
            MissingWorkFields::Title,
            r#"{"Work":{"contribution":[{"Person":"Private"}]}}"#,
        ),
        (
            MissingWorkFields::TitleAndContributions,
            r#"{"Work":{"title":"Private"},"Instance":{"identifiedBy":[{"Isbn":"9780306406157"}]}}"#,
        ),
        // A model that has only an ISBN guesses these.
        (
            MissingWorkFields::Title,
            r#"{"Work":{"title":"Private"},"Instance":{"provisionActivity":{"date":"2008"}}}"#,
        ),
        (
            MissingWorkFields::Title,
            r#"{"Work":{"title":"Private","language":["por"]}}"#,
        ),
    ] {
        assert!(matches!(
            suggest(Protocol::ChatCompletions, scope, reply).await,
            Err(GapError::OutsideRequest { usage: USAGE })
        ));
    }
    let err = suggest(
        Protocol::AnthropicMessages,
        MissingWorkFields::Title,
        r#"{"Work":{"title":"Private"},"origin":"approved"}"#,
    )
    .await
    .err()
    .unwrap();
    assert!(!format!("{err:?} {err}").contains("Private"));
    assert!(matches!(
        err,
        GapError::InvalidProposal { usage: USAGE, .. }
    ));
}

#[tokio::test]
async fn deceptive_headings_reject_the_suggestion_but_keep_usage() {
    for protocol in [Protocol::ChatCompletions, Protocol::AnthropicMessages] {
        let reply = r#"{"Work":{"title":"Private","contribution":[{"Person":"X\u2066Y"}]}}"#;
        let error = suggest(protocol, MissingWorkFields::TitleAndContributions, reply)
            .await
            .err()
            .unwrap();
        assert!(matches!(
            error,
            GapError::InvalidProposal {
                reason: crate::ProposalError::InvalidText,
                usage: USAGE,
            }
        ));
        assert!(!format!("{error:?} {error}").contains("Private"));
    }
}
