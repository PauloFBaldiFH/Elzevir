// SPDX-License-Identifier: GPL-3.0-or-later
//! Configuration refusals through the public server-side API.

use std::time::Duration;

use elzevir_ai::provider::{Protocol, transport::HttpsProvider};

#[test]
fn invalid_configuration_never_needs_a_connection() {
    for endpoint in [
        "http://provider.example/v1/messages",
        "https://user:password@provider.example/api",
        "https://provider.example/api?key=secret",
        "https://provider.example/api#fragment",
        "https://127.0.0.1/api",
        "https://[::1]/api",
        "https://localhost/api",
        "https://internal.local/api",
        "https://api..example/api",
        "https://metadata.service.internal/api",
    ] {
        assert!(
            HttpsProvider::new(
                Protocol::AnthropicMessages,
                endpoint,
                "test",
                Duration::from_secs(10)
            )
            .is_err()
        );
    }
}

#[test]
fn deadlines_and_secrets_are_validated_before_loading_trust() {
    for (key, deadline) in [
        ("", Duration::from_secs(1)),
        ("two words", Duration::from_secs(1)),
        ("synthetic\r\ninvalid", Duration::from_secs(1)),
        ("synthetic", Duration::ZERO),
        ("synthetic", Duration::from_secs(121)),
    ] {
        assert!(
            HttpsProvider::new(
                Protocol::ChatCompletions,
                "https://provider.example/chat",
                key,
                deadline
            )
            .is_err()
        );
    }
}
