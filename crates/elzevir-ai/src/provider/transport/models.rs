// SPDX-License-Identifier: GPL-3.0-or-later
//! The provider's own list of model names, a help for choosing one.

use std::collections::BTreeSet;

use reqwest::Url;
use serde::Deserialize;

use super::{HttpsProvider, Protocol, ProviderError, TransportError, read_whole};
use crate::provider::valid_model;

const MAX_LIST_BYTES: usize = 4 * 1024 * 1024;
const MAX_NAMES: usize = 2000;

/// Model names in the provider's order. They prove nothing about capabilities.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelList {
    /// Distinct names that can be used in a request.
    pub names: Vec<String>,
    /// Whether the provider had no more names than these.
    pub complete: bool,
}

#[derive(Deserialize)]
struct Listing {
    data: Vec<Model>,
    #[serde(default)]
    has_more: Option<bool>,
}

#[derive(Deserialize)]
struct Model {
    id: String,
}

impl HttpsProvider {
    /// Reads the list beside the approved endpoint, on the same server.
    ///
    /// # Errors
    ///
    /// Reports an endpoint without a known list, deadline, secure transport or
    /// protocol failure.
    pub async fn models(&self) -> Result<ModelList, TransportError> {
        let url = list_url(&self.endpoint, self.protocol).ok_or(TransportError::NoModelList)?;
        let response = self.exchange(self.client.get(url)).await?;
        let body = read_whole(response, MAX_LIST_BYTES).await?;
        Ok(parse(&body)?)
    }
}

fn list_url(endpoint: &Url, protocol: Protocol) -> Option<Url> {
    let suffix = match protocol {
        Protocol::ChatCompletions => "/chat/completions",
        Protocol::AnthropicMessages => "/messages",
    };
    let base = endpoint.path().strip_suffix(suffix)?;
    let mut url = endpoint.clone();
    url.set_path(&format!("{base}/models"));
    if protocol == Protocol::AnthropicMessages {
        // The largest page. The default has only 20 names.
        url.set_query(Some("limit=1000"));
    }
    Some(url)
}

fn parse(body: &[u8]) -> Result<ModelList, ProviderError> {
    let listing: Listing = serde_json::from_slice(body).map_err(|_| ProviderError::InvalidReply)?;
    let mut seen = BTreeSet::new();
    let mut names = Vec::new();
    let mut complete = !listing.has_more.unwrap_or(false);
    for Model { id } in listing.data {
        if !valid_model(&id) || !seen.insert(id.clone()) {
            continue;
        }
        if names.len() == MAX_NAMES {
            complete = false;
            break;
        }
        names.push(id);
    }
    Ok(ModelList { names, complete })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_beside_the_endpoint_or_nowhere() {
        let list = |endpoint: &str, protocol| {
            list_url(&Url::parse(endpoint).unwrap(), protocol).map(String::from)
        };
        let chat = Protocol::ChatCompletions;
        for (endpoint, protocol, expected) in [
            (
                "https://a.example/v1/chat/completions",
                chat,
                Some("https://a.example/v1/models"),
            ),
            (
                "https://a.example:8443/api/v1/chat/completions",
                chat,
                Some("https://a.example:8443/api/v1/models"),
            ),
            (
                "https://a.example/v1/messages",
                Protocol::AnthropicMessages,
                Some("https://a.example/v1/models?limit=1000"),
            ),
            ("https://a.example/v1/messages", chat, None),
            ("https://a.example/gateway", chat, None),
        ] {
            assert_eq!(list(endpoint, protocol).as_deref(), expected, "{endpoint}");
        }
    }

    #[test]
    fn names_keep_their_order_and_a_cut_is_said() {
        let list = parse(
            br#"{"object":"list","data":[{"id":"b","owned_by":"x"},{"id":"a"},{"id":"b"},{"id":" "},{"id":"x\ny"}]}"#,
        )
        .unwrap();
        assert_eq!(list.names, ["b", "a"]);
        assert!(list.complete);
        assert!(
            !parse(br#"{"data":[{"id":"a"}],"has_more":true}"#)
                .unwrap()
                .complete
        );

        let many = |count: usize| {
            let data: Vec<_> = (0..count)
                .map(|i| serde_json::json!({"id":format!("m{i}")}))
                .collect();
            parse(serde_json::json!({"data":data}).to_string().as_bytes()).unwrap()
        };
        assert!(many(MAX_NAMES).complete);
        let cut = many(MAX_NAMES + 1);
        assert!(!cut.complete && cut.names.len() == MAX_NAMES);

        for body in ["", "[]", "{}", r#"{"data":[{}]}"#, r#"{"data":{"id":"a"}}"#] {
            assert_eq!(parse(body.as_bytes()), Err(ProviderError::InvalidReply));
        }
    }
}
