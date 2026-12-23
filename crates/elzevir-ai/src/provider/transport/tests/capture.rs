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

#[tokio::test]
async fn subjects_are_asked_in_the_interface_language_with_the_images_alone() {
    let server = Server::new().await;
    let client = server
        .provider(Protocol::ChatCompletions, HOST, DEADLINE)
        .with_vision_model("catalog-vision")
        .unwrap();
    for (text, count) in [(r#"{"Work":{"subject":["Marés"]}}"#, Some(1)), ("{}", None)] {
        let serving = async {
            let (mut stream, _, body) = server.request().await;
            let instructions = body["messages"][0]["content"].as_str().unwrap();
            assert!(instructions.contains("Work.subject") && instructions.contains("tag pt-BR"));
            // The images and one fixed sentence: nothing of the record.
            let sent = body["messages"][1]["content"].as_array().unwrap();
            assert_eq!(sent.len(), 2);
            assert_eq!(
                sent[0]["text"],
                "Suggest the subjects of the publication in the attached photographs."
            );
            let reply = json!({
                "choices":[{"finish_reason":"stop","message":{"role":"assistant","content":text}}],
                "usage":{"prompt_tokens":82,"completion_tokens":27}
            });
            stream
                .write_all(&success(&reply.to_string()))
                .await
                .unwrap();
        };
        let photos = vec![photo(12, 18)];
        let read = crate::subjects::read_subject_photos(&client, photos, "pt-BR");
        let reading = tokio::join!(read, serving).0.unwrap();
        assert_eq!(reading.terms.map(|terms| terms.as_slice().len()), count);
        assert_eq!(reading.usage, USAGE);
    }
}

fn title_reply() -> String {
    json!({
        "type":"message", "role":"assistant", "stop_reason":"end_turn",
        "content":[{"type":"text", "text":include_str!("../../../../tests/title-page.json")}]
    })
    .to_string()
}

// One response per explicit operation. The peer only receives synthetic evidence.
async fn one_exchange(
    client: &HttpsProvider,
    server: &Server,
    jpeg: Vec<u8>,
    response: Vec<u8>,
) -> (Result<PhotoReading, CaptureError>, usize) {
    let serving = async {
        let (mut stream, headers, body) = server.request().await;
        assert!(headers.starts_with("POST /v1/exchange HTTP/1.1\r\n"));
        assert_eq!(body["model"], "catalog-vision");
        let bytes: usize = headers
            .lines()
            .find_map(|line| line.strip_prefix("content-length: "))
            .unwrap()
            .parse()
            .unwrap();
        stream.write_all(&response).await.unwrap();
        bytes
    };
    tokio::time::timeout(Duration::from_mins(1), async {
        tokio::join!(read_catalog_photos(client, vec![jpeg]), serving)
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn outage_releases_the_slot_for_an_explicit_new_reading() {
    let server = Server::new().await;
    let client = server
        .provider(Protocol::AnthropicMessages, HOST, DEADLINE)
        .with_vision_model("catalog-vision")
        .unwrap();
    let down = b"HTTP/1.1 503 Unavailable\r\nContent-Length: 7\r\nConnection: close\r\n\r\nPRIVATE";
    let (failed, _) = one_exchange(&client, &server, photo(12, 18), down.to_vec()).await;
    assert!(matches!(
        failed,
        Err(CaptureError::Photo(PhotoError::Exchange(
            TransportError::Protocol(ProviderError::Unavailable)
        )))
    ));
    let (recovered, _) =
        one_exchange(&client, &server, photo(12, 18), success(&title_reply())).await;
    assert_eq!(
        recovered.unwrap().proposal.unwrap().work_title(),
        Some("The Library of Tides")
    );
}

#[tokio::test]
async fn one_synthetic_catalog_page_fits_the_exchange_budget() {
    // Text-like bands on a lightly patterned page. No external file or font.
    let pixels = image::GrayImage::from_fn(1240, 1754, |x, y| {
        let line =
            (145..1060).contains(&x) && (210..1320).contains(&y) && y % 61 < 19 && x % 17 < 13;
        image::Luma([if line {
            32
        } else {
            245 + u8::try_from((x ^ y) % 9).unwrap()
        }])
    });
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
        .encode_image(&pixels)
        .unwrap();
    let input = jpeg.len();
    let server = Server::new().await;
    let client = server
        .provider(Protocol::AnthropicMessages, HOST, Duration::from_secs(45))
        .with_vision_model("catalog-vision")
        .unwrap();
    let reply = title_reply();
    let wire = success(&reply);
    let start = std::time::Instant::now();
    let (reading, sent) = one_exchange(&client, &server, jpeg, wire).await;
    let elapsed = start.elapsed();
    assert_eq!(
        reading.unwrap().proposal.unwrap().isbns(),
        ["9780306406157"]
    );
    assert!(sent <= 6 * 1024 * 1024);
    assert!(reply.len() <= MAX_ENVELOPE_BYTES);
    println!(
        "jpeg={input} request={sent} response={} elapsed={elapsed:?}",
        reply.len()
    );
}

#[tokio::test]
async fn deceptive_titles_reject_the_reading_but_keep_usage() {
    for protocol in [Protocol::ChatCompletions, Protocol::AnthropicMessages] {
        let reply = r#"{"Work":{"title":"Private\u202e123"},"Instance":{"identifiedBy":[{"Isbn":"0306406152"}]}}"#;
        let error = read(protocol, reply).await.err().unwrap();
        assert!(matches!(
            error,
            CaptureError::InvalidProposal {
                reason: ProposalError::InvalidText,
                usage: USAGE,
            }
        ));
        assert!(!format!("{error:?} {error}").contains("Private"));
    }
}
