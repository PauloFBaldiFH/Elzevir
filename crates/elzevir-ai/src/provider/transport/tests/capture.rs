// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::capture::{CaptureError, PhotoReading, read_catalog_photos};
use crate::{ProposalError, provider::Usage};
use serde_json::json;

async fn read(protocol: Protocol, text: &str) -> Result<PhotoReading, CaptureError> {
    let server = Server::new().await;
    let client = server
        .provider(protocol, HOST, DEADLINE)
        .with_vision_model("catalog-vision")
        .unwrap();
    let serving = async {
        let (mut stream, _, body) = server.request().await;
        let (instructions, message, limit, reply) = match protocol {
            Protocol::ChatCompletions => {
                assert_eq!(body["messages"][0]["role"], "system");
                (
                    &body["messages"][0]["content"],
                    &body["messages"][1],
                    &body["max_completion_tokens"],
                    json!({
                        "choices":[{"finish_reason":"stop","message":{"role":"assistant","content":text}}],
                        "usage":{"prompt_tokens":82,"completion_tokens":27}
                    }),
                )
            }
            Protocol::AnthropicMessages => (
                &body["system"],
                &body["messages"][0],
                &body["max_tokens"],
                json!({
                    "type":"message","role":"assistant","stop_reason":"end_turn","content":[{"type":"text","text":text}],
                    "usage":{"input_tokens":82,"output_tokens":27}
                }),
            ),
        };
        assert!(
            instructions
                .as_str()
                .unwrap()
                .contains("Instance.identifiedBy")
        );
        assert_eq!(message["role"], "user");
        assert_eq!(message["content"].as_array().unwrap().len(), 2);
        assert_eq!(limit, 2048);
        assert!(body.get("tools").is_none());
        stream
            .write_all(&success(&reply.to_string()))
            .await
            .unwrap();
    };
    tokio::join!(read_catalog_photos(&client, vec![photo(12, 18)]), serving).0
}

const USAGE: Option<Usage> = Some(Usage {
    input_tokens: 82,
    output_tokens: 27,
    cache_creation_input_tokens: None,
    cache_read_input_tokens: None,
});

#[tokio::test]
async fn a_capture_returns_only_validated_values_and_reported_usage() {
    for protocol in [Protocol::ChatCompletions, Protocol::AnthropicMessages] {
        let reading = read(protocol, include_str!("../../../../tests/title-page.json"))
            .await
            .unwrap();
        assert_eq!(reading.usage, USAGE);
        let p = reading.proposal.unwrap();
        assert_eq!(p.work_title(), Some("The Library of Tides"));
        assert_eq!(p.contributions()[0].heading, "Aster Vale");
        assert_eq!(p.isbns(), ["9780306406157"]);
    }
}

#[tokio::test]
async fn an_empty_reading_keeps_usage_and_never_invents_a_value() {
    let reading = read(Protocol::ChatCompletions, "{}").await.unwrap();
    assert!(reading.proposal.is_none());
    assert_eq!(reading.usage, USAGE);
}

#[tokio::test]
async fn bad_values_or_model_claims_reject_the_entire_reading() {
    for (text, expected) in [
        (
            r#"{"Work":{"title":"PRIVATE"},"Instance":{"identifiedBy":[{"Isbn":"9780306406158"}]}}"#,
            ProposalError::InvalidIsbn,
        ),
        (
            r#"{"Work":{"title":"PRIVATE"},"source":"verified"}"#,
            ProposalError::InvalidStructure,
        ),
        ("PRIVATE", ProposalError::InvalidStructure),
    ] {
        let error = read(Protocol::AnthropicMessages, text).await.err().unwrap();
        assert!(!format!("{error:?} {error}").contains("PRIVATE"));
        assert!(
            matches!(error, CaptureError::InvalidProposal { reason, usage: USAGE } if reason == expected)
        );
    }
}

#[tokio::test]
async fn disabled_vision_is_an_exchange_error() {
    let server = Server::new().await;
    let client = server.provider(Protocol::ChatCompletions, HOST, DEADLINE);
    assert!(matches!(
        read_catalog_photos(&client, vec![photo(2, 3)]).await,
        Err(CaptureError::Photo(PhotoError::NotEnabled))
    ));
}
