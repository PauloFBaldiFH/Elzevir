// SPDX-License-Identifier: GPL-3.0-or-later
//! The text of the screens, in the language of the phone.

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use unic_langid::{LanguageIdentifier, langid};

const ENGLISH: &str = include_str!("../locales/en.ftl");
const PORTUGUESE: &str = include_str!("../locales/pt-BR.ftl");

thread_local! {
    static BUNDLE: FluentBundle<FluentResource> = if portuguese() {
        bundle(langid!("pt-BR"), PORTUGUESE)
    } else {
        bundle(langid!("en"), ENGLISH)
    };
}

fn portuguese() -> bool {
    web_sys::window()
        .and_then(|window| window.navigator().language())
        .is_some_and(|language| language.to_lowercase().starts_with("pt"))
}

/// The language of the text, for the `lang` of the page.
pub(crate) fn language() -> &'static str {
    if portuguese() { "pt-BR" } else { "en" }
}

fn bundle(language: LanguageIdentifier, source: &str) -> FluentBundle<FluentResource> {
    let mut bundle = FluentBundle::new(vec![language]);
    bundle.set_use_isolating(false);
    // A pack with a mistake keeps its good messages; `check-fluent` compares
    // the packs before they get here.
    let resource =
        FluentResource::try_new(source.to_owned()).unwrap_or_else(|(resource, _)| resource);
    bundle.add_resource_overriding(resource);
    bundle
}

/// The text of a message.
pub(crate) fn t(id: &str) -> String {
    format(id, None)
}

/// The text of a message with its values.
pub(crate) fn t_with<const N: usize>(
    id: &str,
    values: [(&'static str, FluentValue<'_>); N],
) -> String {
    format(id, Some(&FluentArgs::from_iter(values)))
}

fn format(id: &str, values: Option<&FluentArgs<'_>>) -> String {
    BUNDLE.with(|bundle| {
        bundle
            .get_message(id)
            .and_then(|message| message.value())
            .map_or_else(
                || id.to_owned(),
                |text| {
                    bundle
                        .format_pattern(text, values, &mut Vec::new())
                        .into_owned()
                },
            )
    })
}
