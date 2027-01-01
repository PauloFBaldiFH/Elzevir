// SPDX-License-Identifier: GPL-3.0-or-later
//! The registry of additional patron fields
//! (docs/specs/circulation/patron-attributes.md, items 1 to 7 and 21 to 23).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::patron_fields::{FieldChange, FieldKind, FieldOption, PatronFieldSpec};
use elzevir_app::patrons::{PatronCommand, PatronDesk, PatronDeskError, PatronRefusal};
use elzevir_app::staff::Permission;
use elzevir_domain::patron::{PatronCategoryId, PatronFieldId, PatronFieldOptionId};
use elzevir_domain::patron_field_format::{DateRange, LONGEST, TextFormat, TextLength};
use elzevir_web_templates::{FieldFormatForm, I18n, PatronFieldForm, StaffPatronFields};
use jiff::civil::Date;

use crate::patrons::{CategoriesParams, failed, open};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

const FIELDS: &str = "/equipe/leitores/campos";

/// `GET /equipe/leitores/campos`.
pub(crate) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<CategoriesParams>,
) -> Response {
    match open(&state, &headers, |session| {
        session.identity.can(Permission::EditPatrons)
    }) {
        Ok((session, desk)) => fields_page(&state, &session, desk, params.saved(), None).await,
        Err(response) => *response,
    }
}

/// What the values of a text field have to be; none for a format this page does not send,
/// and a refusal for lengths that no text has (item 21).
fn text_format<'a>(
    value: &impl Fn(&str) -> Option<&'a str>,
) -> Option<Result<TextFormat, PatronRefusal>> {
    let bound = |key: &str, without: u32| match value(key).unwrap_or_default().trim() {
        "" => Some(without),
        typed => typed.parse().ok(),
    };
    let length = bound("shortest", 1)
        .zip(bound("longest", LONGEST))
        .and_then(|(shortest, longest)| TextLength::new(shortest, longest));
    let name = value("format").unwrap_or("text");
    let format = TextFormat::from_name(name, length.unwrap_or(TextLength::ANY))?;
    // A format with its own length does not read the ones typed.
    Some(if length.is_none() && format.length().is_some() {
        Err(PatronRefusal::BadFieldFormat)
    } else {
        Ok(format)
    })
}

/// The days of a date field; a refusal for what is no day, or no day between them.
fn date_range<'a>(value: &impl Fn(&str) -> Option<&'a str>) -> Result<DateRange, PatronRefusal> {
    let day = |key: &str| match value(key).unwrap_or_default().trim() {
        "" => Ok(None),
        typed => typed
            .parse::<Date>()
            .map(Some)
            .map_err(|_| PatronRefusal::BadFieldFormat),
    };
    DateRange::new(day("earliest")?, day("latest")?).ok_or(PatronRefusal::BadFieldFormat)
}

/// What one posted form asks for, or why it cannot be; `None` for a form that makes no
/// sense.
fn field_change(pairs: &[(String, String)]) -> Option<Result<FieldChange, PatronRefusal>> {
    let value = |key: &str| {
        pairs
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    };
    let checked = |key: &str| value(key) == Some("1");
    let id = value("id")
        .and_then(|id| id.parse().ok())
        .map(PatronFieldId);
    let action = value("action")?;
    if action == "delete" {
        return Some(Ok(FieldChange::Delete(id?)));
    }
    let kind = match value("kind")? {
        "text" => match text_format(&value)? {
            Ok(format) => FieldKind::Text(format),
            Err(refusal) => return Some(Err(refusal)),
        },
        "date" => match date_range(&value) {
            Ok(range) => FieldKind::Date(range),
            Err(refusal) => return Some(Err(refusal)),
        },
        "list" => {
            // Existing options come as `option.ID`; an empty one is removed.
            let mut options: Vec<FieldOption> = pairs
                .iter()
                .filter_map(|(name, label)| {
                    let id = name.strip_prefix("option.")?.parse().ok()?;
                    (!label.trim().is_empty()).then(|| FieldOption {
                        id: Some(PatronFieldOptionId(id)),
                        label: label.clone(),
                    })
                })
                .collect();
            options.extend(
                value("new_options")
                    .unwrap_or_default()
                    .lines()
                    .filter(|line| !line.trim().is_empty())
                    .map(|line| FieldOption {
                        id: None,
                        label: line.to_owned(),
                    }),
            );
            FieldKind::List(options)
        }
        _ => return None,
    };
    let spec = PatronFieldSpec {
        name: value("name").unwrap_or_default().to_owned(),
        kind,
        repeatable: checked("repeatable"),
        unique: checked("unique"),
        required: checked("required"),
        categories: pairs
            .iter()
            .filter(|(name, _)| name == "category")
            .filter_map(|(_, category)| category.parse().ok())
            .filter(|category| *category != 0)
            .map(PatronCategoryId)
            .collect(),
        opac_shown: checked("opac_shown"),
        searchable: checked("searchable"),
        printed_on_cards: checked("printed_on_cards"),
        purpose: checked("sensitive").then(|| value("purpose").unwrap_or_default().to_owned()),
    };
    let uncover = checked("uncover") && !checked("sensitive");
    match action {
        "create" => Some(Ok(FieldChange::Create(spec))),
        "update" => Some(Ok(FieldChange::Update {
            field: id?,
            spec,
            uncover,
        })),
        _ => None,
    }
}

/// `POST /equipe/leitores/campos`.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, desk) = match open(&state, &headers, |session| {
        session.identity.can(Permission::EditPatrons)
    }) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let csrf = pairs
        .iter()
        .find(|(name, _)| name == "csrf")
        .map_or("", |(_, value)| value.as_str());
    if !tokens_match(&session.csrf, csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let change = match field_change(&pairs) {
        Some(Ok(change)) => change,
        Some(Err(refusal)) => {
            let text = state.inner.i18n.get(refusal.message_key());
            let mut response = fields_page(&state, &session, desk, false, Some(text)).await;
            if response.status() == StatusCode::OK {
                *response.status_mut() = status_of(refusal);
            }
            return response;
        }
        None => return (StatusCode::BAD_REQUEST, "unknown change").into_response(),
    };
    let field = match &change {
        FieldChange::Update { field, .. } | FieldChange::Delete(field) => Some(*field),
        FieldChange::Create(_) => None,
    };
    // The page does not offer it to who may not see the values (item 32).
    if matches!(change, FieldChange::Update { uncover: true, .. })
        && !session.identity.can(Permission::SensitivePatronData)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let actor = session.identity.id;
    let writer = Arc::clone(&desk);
    let outcome = tokio::task::spawn_blocking(move || {
        writer.apply(actor, PatronCommand::ChangeField(Box::new(change)))
    })
    .await;
    match outcome {
        Ok(Ok(_)) => Redirect::to(&format!("{FIELDS}?saved=1")).into_response(),
        Ok(Err(PatronDeskError::Refused(refusal))) => {
            let text = match refusal {
                PatronRefusal::FieldPrintedOnCards { .. } => printing_designs(&state, field).await,
                _ => state.inner.i18n.get(refusal.message_key()),
            };
            let mut response = fields_page(&state, &session, desk, false, Some(text)).await;
            if response.status() == StatusCode::OK {
                *response.status_mut() = status_of(refusal);
            }
            response
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

const fn status_of(refusal: PatronRefusal) -> StatusCode {
    match refusal {
        PatronRefusal::FieldNameTaken
        | PatronRefusal::FieldHasRepeats
        | PatronRefusal::FieldHasShared
        | PatronRefusal::FieldOptionInUse
        | PatronRefusal::FieldInUse
        | PatronRefusal::FieldPrintedOnCards { .. }
        | PatronRefusal::FieldStaysSensitive
        | PatronRefusal::FieldKindInUse => StatusCode::CONFLICT,
        PatronRefusal::UnknownField | PatronRefusal::UnknownCategory => StatusCode::NOT_FOUND,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    }
}

/// Why a field keeps being printed on cards: the card designs that print it, by name
/// (patron-cards.md, item 15).
async fn printing_designs(state: &AppState, field: Option<PatronFieldId>) -> String {
    let t = &state.inner.i18n;
    let designs = match (state.print_settings.clone(), field) {
        (Some(settings), Some(field)) => {
            tokio::task::spawn_blocking(move || settings.card_designs())
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default()
                .into_iter()
                .filter(|design| design.fields.design.additional_fields().contains(&field.0))
                .map(|design| match (design.fields.name, design.factory) {
                    (Some(name), _) => name,
                    (None, Some(factory)) => t.get(factory.name_key()),
                    (None, None) => String::new(),
                })
                .collect::<Vec<_>>()
        }
        _ => Vec::new(),
    };
    t.get_with(
        "patron-field-error-printed-on-cards",
        "designs",
        &designs.join(", "),
    )
}

/// The format of a field as its form shows it; a length that the field always has is empty.
fn format_form(kind: &FieldKind) -> FieldFormatForm {
    let format = match kind {
        FieldKind::Text(format) => *format,
        FieldKind::Date(_) | FieldKind::List(_) => TextFormat::default(),
    };
    let (shortest, longest) = format.length().unwrap_or(TextLength::ANY).range();
    let (earliest, latest) = match kind {
        FieldKind::Date(range) => range.ends(),
        FieldKind::Text(_) | FieldKind::List(_) => (None, None),
    };
    let day = |day: Option<Date>| day.map(|day| day.to_string()).unwrap_or_default();
    let length = |length: u32, always: u32| {
        if length == always {
            String::new()
        } else {
            length.to_string()
        }
    };
    FieldFormatForm {
        name: format.name(),
        shortest: length(shortest, 1),
        longest: length(longest, LONGEST),
        earliest: day(earliest),
        latest: day(latest),
    }
}

/// What a field takes, said beside it on the form of a patron; none for one that takes
/// anything (item 24).
pub(crate) fn format_text(t: &I18n, kind: &FieldKind) -> Option<String> {
    let of_length = |key: &str, length: TextLength| {
        let (shortest, longest) = length.range();
        let lengths = [("shortest", shortest.into()), ("longest", longest.into())];
        let said = match (shortest, longest) {
            (1, LONGEST) => None,
            (shortest, longest) if shortest == longest => Some("patron-format-length-exact"),
            (1, _) => Some("patron-format-length-most"),
            (_, LONGEST) => Some("patron-format-length-least"),
            _ => Some("patron-format-length"),
        };
        let parts = [
            (!key.is_empty()).then(|| t.get(key)),
            said.map(|key| t.get_numbers(key, &lengths)),
        ];
        let parts: Vec<_> = parts.into_iter().flatten().collect();
        (!parts.is_empty()).then(|| parts.join(" "))
    };
    match kind {
        FieldKind::Text(format) => match format {
            TextFormat::Free(length) => of_length("", *length),
            TextFormat::Digits(length) => of_length("patron-format-digits-hint", *length),
            TextFormat::LettersAndDigits(length) => {
                of_length("patron-format-letters-digits-hint", *length)
            }
            TextFormat::Email => Some(t.get("patron-format-email-hint")),
            TextFormat::Cpf => Some(t.get("patron-format-cpf-hint")),
            TextFormat::PostalCode => Some(t.get("patron-format-postal-code-hint")),
            TextFormat::Phone => Some(t.get("patron-format-phone-hint")),
        },
        FieldKind::Date(range) => {
            let day = |day: Date| crate::patrons::shown(t, day);
            match range.ends() {
                (None, None) => None,
                (Some(first), None) => {
                    Some(t.get_with("patron-format-since", "first", &day(first)))
                }
                (None, Some(last)) => Some(t.get_with("patron-format-until", "last", &day(last))),
                (Some(first), Some(last)) => Some(format!(
                    "{} {}",
                    t.get_with("patron-format-since", "first", &day(first)),
                    t.get_with("patron-format-until", "last", &day(last))
                )),
            }
        }
        FieldKind::List(_) => None,
    }
}

async fn fields_page(
    state: &AppState,
    session: &ActiveSession,
    desk: Arc<dyn PatronDesk>,
    saved: bool,
    refused: Option<String>,
) -> Response {
    let read = tokio::task::spawn_blocking(move || {
        Ok((
            desk.fields()?,
            desk.categories()?,
            desk.values_outside_format()?,
        ))
    })
    .await;
    let (fields, categories, outside) = match read {
        Ok(Ok(read)) => read,
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    render(&StaffPatronFields {
        t,
        csrf: &session.csrf,
        fields: fields
            .into_iter()
            .map(|line| {
                let format = format_form(&line.spec.kind);
                let outside = outside.iter().find(|(field, _)| *field == line.id);
                let (kind, options) = match line.spec.kind {
                    FieldKind::Text(_) => ("text", Vec::new()),
                    FieldKind::Date(_) => ("date", Vec::new()),
                    FieldKind::List(options) => (
                        "list",
                        options
                            .into_iter()
                            .filter_map(|option| Some((option.id?.0, option.label)))
                            .collect(),
                    ),
                };
                PatronFieldForm {
                    id: line.id.0,
                    name: line.spec.name,
                    kind,
                    format,
                    outside: outside.map(|(_, patrons)| {
                        t.get_numbers("patron-field-outside", &[("count", *patrons)])
                    }),
                    purpose: line.spec.purpose,
                    options,
                    repeatable: line.spec.repeatable,
                    unique: line.spec.unique,
                    required: line.spec.required,
                    categories: line
                        .spec
                        .categories
                        .iter()
                        .map(|category| category.0)
                        .collect(),
                    opac_shown: line.spec.opac_shown,
                    searchable: line.spec.searchable,
                    printed_on_cards: line.spec.printed_on_cards,
                    patrons: t.get_numbers("patron-category-patrons", &[("count", line.patrons)]),
                }
            })
            .collect(),
        categories: categories
            .into_iter()
            .map(|category| (category.id.0, category.name))
            .collect(),
        may_uncover: session.identity.can(Permission::SensitivePatronData),
        saved,
        refused,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(raw: &[(&str, &str)]) -> Vec<(String, String)> {
        raw.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn a_list_form_keeps_ids_drops_empty_options_and_adds_new_lines() {
        let change = field_change(&pairs(&[
            ("action", "update"),
            ("id", "4"),
            ("name", "Shift"),
            ("kind", "list"),
            ("category", "3"),
            ("category", "5"),
            ("repeatable", "1"),
            ("option.7", "Morning"),
            ("option.8", " "),
            ("new_options", "Evening\r\n\r\nNight"),
        ]))
        .unwrap()
        .unwrap();
        let FieldChange::Update { field, spec, .. } = change else {
            panic!("not an update");
        };
        assert_eq!(field, PatronFieldId(4));
        assert!(spec.repeatable && !spec.unique);
        assert_eq!(spec.categories, [PatronCategoryId(3), PatronCategoryId(5)]);
        let FieldKind::List(options) = spec.kind else {
            panic!("not a list");
        };
        let ids: Vec<_> = options.iter().map(|option| option.id).collect();
        assert_eq!(ids, [Some(PatronFieldOptionId(7)), None, None]);
        assert_eq!(options[2].label, "Night");
    }

    #[test]
    fn a_format_reads_its_lengths_or_days_and_refuses_what_nothing_fits() {
        let kind = |raw: &[(&str, &str)]| {
            let mut posted = pairs(&[("action", "create"), ("name", "Code")]);
            posted.extend(pairs(raw));
            match field_change(&posted).unwrap()? {
                FieldChange::Create(spec) => Ok(spec.kind),
                other => panic!("unexpected {other:?}"),
            }
        };
        let digits = [("kind", "text"), ("format", "digits"), ("longest", " 10 ")];
        let ten = TextLength::new(1, 10).unwrap();
        assert_eq!(kind(&digits), Ok(FieldKind::Text(TextFormat::Digits(ten))));
        let email = [("kind", "text"), ("format", "email"), ("longest", "0")];
        assert_eq!(kind(&email), Ok(FieldKind::Text(TextFormat::Email)));
        assert_eq!(kind(&[("kind", "text")]), Ok(FieldKind::TEXT));
        for wrong in [
            [("kind", "text"), ("shortest", "9"), ("longest", "2")],
            [("kind", "text"), ("shortest", "x"), ("longest", "")],
            [
                ("kind", "date"),
                ("earliest", "2027-02-01"),
                ("latest", "2027-01-01"),
            ],
            [("kind", "date"), ("earliest", "soon"), ("latest", "")],
        ] {
            assert_eq!(
                kind(&wrong),
                Err(PatronRefusal::BadFieldFormat),
                "{wrong:?}"
            );
        }
        let since = [("kind", "date"), ("earliest", "2027-02-01")];
        let first = Date::constant(2027, 2, 1);
        let range = DateRange::new(Some(first), None).unwrap();
        assert_eq!(kind(&since), Ok(FieldKind::Date(range)));
        assert_eq!(format_form(&FieldKind::Date(range)).earliest, "2027-02-01");
    }

    #[test]
    fn forms_that_make_no_sense_are_none() {
        assert!(field_change(&pairs(&[("action", "delete")])).is_none());
        assert!(field_change(&pairs(&[("action", "create"), ("kind", "colour")])).is_none());
        assert!(field_change(&pairs(&[("action", "update"), ("kind", "text")])).is_none());
    }
}
