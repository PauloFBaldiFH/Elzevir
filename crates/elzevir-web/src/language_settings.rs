// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Languages of the OPAC" group of the appearance page: its form and saving it
//! (docs/specs/opac/language.md, item 15).

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Form, Router};
use elzevir_app::appearance::AppearanceCommand;
use elzevir_domain::language::{Language, LanguageSelector, OpacLanguages};
use elzevir_web_templates::{ContentChoice, I18n, LanguagesGroup, LanguagesOffered};

use crate::AppState;
use crate::appearance::{Shown, after, open, page, stored};
use crate::security::tokens_match;

/// The address of the form.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/equipe/admin/aparencia/idiomas", post(save))
}

const fn place_key(place: LanguageSelector) -> &'static str {
    match place {
        LanguageSelector::Both => "appearance-languages-place-both",
        LanguageSelector::Top => "appearance-languages-place-top",
        LanguageSelector::Footer => "appearance-languages-place-footer",
        LanguageSelector::Hidden => "appearance-languages-place-hidden",
    }
}

/// The group as the page shows it for `offered`.
pub(crate) fn group(t: &I18n, offered: &LanguagesOffered) -> LanguagesGroup {
    let choices = |selected: &dyn Fn(Language) -> bool| {
        Language::ALL
            .into_iter()
            .map(|language| ContentChoice {
                value: language.tag().to_owned(),
                label: language.own_name().to_owned(),
                selected: selected(language),
            })
            .collect()
    };
    LanguagesGroup {
        first: choices(&|language| language == offered.languages.first()),
        offered: choices(&|language| offered.languages.offers(language)),
        places: LanguageSelector::ALL
            .into_iter()
            .map(|place| ContentChoice {
                value: place.as_str().to_owned(),
                label: t.get(place_key(place)),
                selected: place == offered.selector,
            })
            .collect(),
    }
}

/// The fields of the form, as typed.
#[derive(Default)]
struct Fields {
    csrf: String,
    row_version: i64,
    first: String,
    offered: Vec<String>,
    place: String,
}

impl Fields {
    fn read(pairs: Vec<(String, String)>) -> Self {
        let mut fields = Self::default();
        for (name, value) in pairs {
            match name.as_str() {
                "csrf" => fields.csrf = value,
                // A version that is no number is no version anybody read.
                "row_version" => fields.row_version = value.parse().unwrap_or_default(),
                "first" => fields.first = value,
                "offered" => fields.offered.push(value),
                "place" => fields.place = value,
                _ => {}
            }
        }
        fields
    }

    /// The languages chosen, or the message key of what is wrong. The preferred one is
    /// always offered, marked or not, and the others keep the order of the form.
    fn chosen(&self) -> Result<LanguagesOffered, &'static str> {
        const UNKNOWN: &str = "appearance-languages-error";
        let list: Option<Vec<Language>> = std::iter::once(&self.first)
            .chain(&self.offered)
            .map(|tag| Language::from_tag(tag))
            .collect();
        Ok(LanguagesOffered {
            languages: OpacLanguages::of(&list.ok_or(UNKNOWN)?).ok_or(UNKNOWN)?,
            selector: LanguageSelector::from_name(&self.place)
                .ok_or("appearance-languages-error-place")?,
        })
    }
}

/// `POST /equipe/admin/aparencia/idiomas`: saves the languages of the OPAC (item 15).
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let fields = Fields::read(pairs);
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let appearance = match stored(&settings).await {
        Ok(appearance) => appearance,
        Err(response) => return *response,
    };
    let chosen = fields.chosen();
    let shown = Shown {
        row_version: fields.row_version,
        languages: chosen.as_ref().ok().cloned(),
        ..Shown::of(&appearance)
    };
    match chosen {
        Ok(chosen) => {
            let command = AppearanceCommand::Languages {
                languages: chosen.languages,
                selector: chosen.selector,
                row_version: fields.row_version,
            };
            after(&state, &session, &settings, command, Some(shown), "idiomas").await
        }
        Err(key) => {
            let message = state.inner.i18n.get(key);
            page(
                &state,
                &session,
                &appearance,
                Some(shown),
                None,
                Some((StatusCode::UNPROCESSABLE_ENTITY, message)),
            )
            .await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(first: &str, offered: &[&str], place: &str) -> Fields {
        let mut pairs = vec![("first", first), ("place", place)];
        pairs.extend(offered.iter().map(|tag| ("offered", *tag)));
        Fields::read(
            pairs
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
        )
    }

    #[test]
    fn the_preferred_language_is_always_offered_and_comes_first() {
        for offered in [&["en"][..], &["en", "pt-BR"]] {
            let chosen = fields("pt-BR", offered, "footer").chosen().unwrap();
            let tags: Vec<&str> = chosen.languages.iter().map(Language::tag).collect();
            assert_eq!(tags, ["pt-BR", "en"]);
            assert_eq!(chosen.selector, LanguageSelector::Footer);
        }
        let alone = fields("en", &[], "both").chosen().unwrap();
        assert!(!alone.languages.several());
    }

    #[test]
    fn a_hand_made_form_is_refused_with_its_reason() {
        for (first, offered) in [("", &["en"][..]), ("fr", &[]), ("en", &["xx"])] {
            assert_eq!(
                fields(first, offered, "both").chosen(),
                Err("appearance-languages-error")
            );
        }
        assert_eq!(
            fields("en", &[], "side").chosen(),
            Err("appearance-languages-error-place")
        );
    }
}
