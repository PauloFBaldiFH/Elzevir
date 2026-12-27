// SPDX-License-Identifier: GPL-3.0-or-later
//! The button that brings the person back from the pages of the server.
//!
//! The server's pages open in the same web view as the app's screens. A script
//! that runs in every page draws the button in those that are not the app's.

use fluent_bundle::{FluentBundle, FluentResource};
use tauri::Config;
use unic_langid::langid;

const SCRIPT: &str = include_str!("way_back.js");
const ENGLISH: &str = include_str!("../../locales/en.ftl");
const PORTUGUESE: &str = include_str!("../../locales/pt-BR.ftl");

/// The script, with the address of the app's screens and the button's text.
pub(crate) fn script(config: &Config) -> Result<String, serde_json::Error> {
    let home = match &config.build.dev_url {
        Some(url) if tauri::is_dev() => url.to_string(),
        _ if cfg!(any(windows, target_os = "android")) => "http://tauri.localhost/".to_owned(),
        _ => "tauri://localhost/".to_owned(),
    };
    let values = serde_json::json!({
        "home": home,
        "en": label(ENGLISH),
        "pt": label(PORTUGUESE),
    });
    Ok(format!("({SCRIPT})({});", serde_json::to_string(&values)?))
}

fn label(source: &str) -> String {
    const KEY: &str = "web-back";
    // The packs are part of the program and a test reads them, so the arrow
    // alone is only what is left if they were ever broken.
    let fallback = || "\u{2190}".to_owned();
    let Ok(resource) = FluentResource::try_new(source.to_owned()) else {
        return fallback();
    };
    let mut bundle = FluentBundle::new(vec![langid!("en")]);
    bundle.set_use_isolating(false);
    if bundle.add_resource(resource).is_err() {
        return fallback();
    }
    bundle
        .get_message(KEY)
        .and_then(|message| message.value())
        .map_or_else(fallback, |text| {
            bundle
                .format_pattern(text, None, &mut Vec::new())
                .into_owned()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_has_its_text_in_both_languages() {
        for source in [ENGLISH, PORTUGUESE] {
            assert!(label(source).chars().count() > 3);
        }
        assert_ne!(label(ENGLISH), label(PORTUGUESE));
    }
}
