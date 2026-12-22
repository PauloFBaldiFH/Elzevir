// SPDX-License-Identifier: GPL-3.0-or-later
//! A connection test with fixed, synthetic content and no library data.

use std::io::Cursor;

use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder};
use serde_json::json;

use super::{HttpsProvider, ModelList, PhotoError, Protocol, ProviderError, TransportError};
use crate::provider::{
    ChatDialect,
    dialogue::{Dialogue, Setup, Step},
    tools::Tool,
};

/// How one step of the test ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Check {
    /// The model did what was asked.
    Passed,
    /// The model replied without doing it, so the capability is not proven.
    NotShown,
    /// The exchange failed.
    Failed(TransportError),
    /// Not tried, because the model did not answer a plain question.
    Skipped,
}

/// The result of one test, without any text from the provider.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Probe {
    /// The provider's list of models.
    pub models: Result<ModelList, TransportError>,
    /// A plain question.
    pub answer: Check,
    /// A call to a test tool, read by events.
    pub tool: Check,
    /// The colors of a synthetic picture.
    pub image: Check,
    /// The dialect the last answer used, to be kept with the profile.
    pub dialect: ChatDialect,
}

// Room for a model that reasons before a one-word answer.
const OUTPUT_TOKENS: u32 = 4096;
const INSTRUCTIONS: &str = "This is a connection test. Do only what the message asks.";
const TOOL: &str = "connection_check";
const WORD: &str = "atlas";
const COLORS: [&str; 8] = [
    "red", "orange", "yellow", "green", "blue", "purple", "black", "white",
];
const STRIPES: [(&str, [u8; 3]); 3] = [
    ("yellow", [250, 220, 0]),
    ("blue", [0, 40, 220]),
    ("red", [220, 0, 0]),
];

impl HttpsProvider {
    /// Tests the connection and what the named model can do. It sends up to four
    /// small requests that the provider may bill. Nothing is kept or retried,
    /// except for one attempt in the other dialect of Chat Completions.
    pub async fn probe(&self, model: &str) -> Probe {
        let models = self.models().await;
        let mut client = self.clone();
        let mut answer = client.probe_answer(model).await;
        if self.protocol == Protocol::ChatCompletions
            && matches!(
                answer,
                Check::Failed(TransportError::Protocol(ProviderError::Http(400 | 422)))
            )
        {
            let other = match self.dialect {
                ChatDialect::OpenAi => ChatDialect::Compatible,
                ChatDialect::Compatible => ChatDialect::OpenAi,
            };
            let second = self.clone().with_chat_dialect(other);
            let retried = second.probe_answer(model).await;
            // The same refusal twice is not about the dialect.
            if retried == Check::Passed {
                (client, answer) = (second, retried);
            }
        }
        let (tool, image) = if answer == Check::Passed {
            (
                client.probe_tool(model).await,
                client.probe_image(model).await,
            )
        } else {
            (Check::Skipped, Check::Skipped)
        };
        Probe {
            models,
            answer,
            tool,
            image,
            dialect: client.dialect,
        }
    }

    async fn probe_answer(&self, model: &str) -> Check {
        let question = "Reply with the single word: ready";
        match self
            .text(model, INSTRUCTIONS, question, OUTPUT_TOKENS)
            .await
        {
            Ok(_) => Check::Passed,
            Err(error) => Check::Failed(error),
        }
    }

    async fn probe_tool(&self, model: &str) -> Check {
        let step = async {
            let mut dialogue = test_dialogue(self.protocol, model)?;
            self.converse(&mut dialogue, |_| {}).await
        };
        match step.await {
            Ok(Step::Calls { calls, .. }) => {
                let called = calls.iter().any(|call| {
                    call.arguments
                        .get("word")
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|word| word.trim().eq_ignore_ascii_case(WORD))
                });
                if called {
                    Check::Passed
                } else {
                    Check::NotShown
                }
            }
            Ok(Step::Answer { .. }) => Check::NotShown,
            Err(error) => Check::Failed(error),
        }
    }

    async fn probe_image(&self, model: &str) -> Check {
        let Some(picture) = picture() else {
            return Check::Skipped;
        };
        let question = "The picture has three vertical stripes. Name the color of each one in \
                        English, from left to right, and write nothing else.";
        let reply = self
            .photos_with(model, INSTRUCTIONS, question, vec![picture], OUTPUT_TOKENS)
            .await;
        match reply {
            Ok(reply) if names_stripes(&reply.text) => Check::Passed,
            Ok(_) => Check::NotShown,
            Err(PhotoError::Exchange(error)) => Check::Failed(error),
            // The picture is ours and within every limit, so nothing was learned.
            Err(_) => Check::Skipped,
        }
    }
}

fn test_dialogue(protocol: Protocol, model: &str) -> Result<Dialogue, ProviderError> {
    let schema = json!({
        "type":"object",
        "properties":{"word":{"type":"string","description":"The word to check."}},
        "required":["word"],
        "additionalProperties":false
    });
    let tool = Tool::new(TOOL, "Checks the connection with one word.", schema)?;
    let mut dialogue = Dialogue::new(
        protocol,
        Setup {
            model: model.to_owned(),
            instructions: INSTRUCTIONS.to_owned(),
            tools: vec![tool],
            output_tokens: OUTPUT_TOKENS,
        },
    )?;
    dialogue.ask(&format!("Call the tool {TOOL} with the word {WORD}."))?;
    Ok(dialogue)
}

fn picture() -> Option<Vec<u8>> {
    let pixels = RgbImage::from_fn(192, 96, |x, _| {
        let stripe = STRIPES.iter().rev().zip([128, 64, 0]);
        let color = stripe.into_iter().find(|(_, start)| x >= *start);
        Rgb(color.map_or([0; 3], |((_, color), _)| *color))
    });
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(Cursor::new(&mut jpeg), 90)
        .encode_image(&pixels)
        .ok()?;
    Some(jpeg)
}

fn names_stripes(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    let named = text
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|word| COLORS.contains(word));
    named.eq(STRIPES.iter().map(|(name, _)| *name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_shows_the_colors_in_the_expected_order() {
        let pixels = image::load_from_memory(&picture().unwrap())
            .unwrap()
            .to_rgb8();
        for ((_, color), x) in STRIPES.iter().zip([32, 96, 160]) {
            let seen = pixels.get_pixel(x, 48).0;
            let near = seen.iter().zip(color).all(|(a, b)| a.abs_diff(*b) < 12);
            assert!(near, "{seen:?} is not {color:?}");
        }
    }

    #[test]
    fn only_the_three_names_in_order_prove_that_the_picture_was_read() {
        for text in ["Yellow, blue, red", "1. yellow\n2. BLUE\n3. red."] {
            assert!(names_stripes(text));
        }
        for text in [
            "",
            "I cannot see pictures.",
            "red, blue, yellow",
            "yellow, blue",
            "yellow, green, blue, red",
        ] {
            assert!(!names_stripes(text), "{text}");
        }
    }
}
