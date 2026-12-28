// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff page of the patron import from a Koha spreadsheet: send the file, see the
//! preview, then send it again to import (docs/specs/circulation/patron-sheet.md, item 15).

use std::collections::BTreeMap;

use axum::extract::multipart::{Field, MultipartRejection};
use axum::extract::{Multipart, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::patron_sheet::{
    ExpiryUpdate, GuarantorLeft, LineOutcome, Matchpoint, SheetImport, SheetOptions, SheetRead,
    SheetReport, read,
};
use elzevir_app::patrons::{PatronCommand, PatronDeskError, PatronOutput};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_web_templates::{SheetChoices, SheetLineView, SheetResult, StaffPatronSheet};

use crate::circulation::now;
use crate::patrons::{failed, open};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Most bytes of the file.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the limit is 8 MiB, which fits in usize on every target"
)]
const MAX_FILE: usize = elzevir_app::patron_sheet::MAX_SHEET_BYTES as usize;
/// Most bytes of an upload: the file and the form around it.
pub(crate) const MAX_SHEET_UPLOAD: usize = MAX_FILE + 64 * 1024;
/// Most bytes of one text field of the form.
const MAX_TEXT_FIELD: usize = 16 * 1024;

/// `GET /equipe/leitores/planilha`.
pub(crate) async fn page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers, |session| {
        session.identity.can(Permission::EditPatrons)
    }) {
        Ok((session, _)) => show(&state, &session, &SheetChoices::default(), None, None),
        Err(response) => *response,
    }
}

fn show(
    state: &AppState,
    session: &ActiveSession,
    choices: &SheetChoices,
    result: Option<SheetResult>,
    refused: Option<&'static str>,
) -> Response {
    render(&StaffPatronSheet {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        choices,
        result,
        refused,
    })
}

/// The bytes of a field, at most `limit`; `None` past it or on a broken upload.
pub(crate) async fn bytes(mut field: Field<'_>, limit: usize) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    loop {
        match field.chunk().await {
            Ok(Some(chunk)) if chunk.len() <= limit.saturating_sub(bytes.len()) => {
                bytes.extend_from_slice(&chunk);
            }
            Ok(None) => return Some(bytes),
            _ => return None,
        }
    }
}

/// What the form sent: its text fields, and the file.
struct Sent {
    texts: BTreeMap<String, String>,
    file: Vec<u8>,
}

async fn sent(form: &mut Multipart) -> Option<Sent> {
    let mut texts = BTreeMap::new();
    let mut file = None;
    while let Ok(Some(field)) = form.next_field().await {
        let name = field.name()?.to_owned();
        if name == "file" {
            // One byte past the limit lets the reader refuse a file too big.
            file = Some(bytes(field, MAX_FILE + 1).await?);
        } else {
            let value = String::from_utf8(bytes(field, MAX_TEXT_FIELD).await?).ok()?;
            texts.insert(name, value);
        }
    }
    Some(Sent { texts, file: file? })
}

/// The choices of the form, as it shows them again.
fn choices(texts: &BTreeMap<String, String>) -> SheetChoices {
    let text = |name: &str| texts.get(name).cloned().unwrap_or_default();
    let on = |name: &str| texts.get(name).is_some_and(|value| value == "1");
    SheetChoices {
        matchpoint: text("matchpoint").trim().to_owned(),
        defaults: text("defaults"),
        preserve: text("preserve"),
        expiry: match texts.get("expiry").map(String::as_str) {
            Some("enrolment") => "enrolment",
            Some("today") => "today",
            Some("existing") => "existing",
            _ => "kept",
        },
        overwrite: on("overwrite"),
        overwrite_passwords: on("overwrite_passwords"),
        preserve_fields: on("preserve_fields"),
    }
}

fn options(choices: &SheetChoices) -> SheetOptions {
    let matchpoint = match choices.matchpoint.as_str() {
        "" | "cardnumber" => Matchpoint::Cardnumber,
        other => Matchpoint::Field(other.to_owned()),
    };
    SheetOptions {
        matchpoint,
        overwrite: choices.overwrite,
        overwrite_passwords: choices.overwrite_passwords,
        preserve: choices
            .preserve
            .split([',', '\n'])
            .map(str::trim)
            .filter(|column| !column.is_empty())
            .map(str::to_owned)
            .collect(),
        preserve_fields: choices.preserve_fields,
        expiry: match choices.expiry {
            "enrolment" => ExpiryUpdate::FromEnrolment,
            "today" => ExpiryUpdate::FromToday,
            "existing" => ExpiryUpdate::FromExisting,
            _ => ExpiryUpdate::Kept,
        },
    }
}

/// `COLUMN=VALUE` lines.
fn defaults(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let (column, value) = line.split_once('=')?;
            Some((column.trim().to_owned(), value.trim().to_owned()))
        })
        .filter(|(column, value)| !column.is_empty() && !value.is_empty())
        .collect()
}

/// `POST /equipe/leitores/planilha`: previews, or imports with `confirm=1`.
pub(crate) async fn import(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let (session, desk) = match open(&state, &headers, |session| {
        session.identity.can(Permission::EditPatrons)
    }) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(sent) = sent(&mut form).await else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let token = sent.texts.get("csrf").map_or("", String::as_str);
    if !tokens_match(&session.csrf, token) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let chosen = choices(&sent.texts);
    let confirm = sent.texts.get("confirm").is_some_and(|value| value == "1");
    let numbers = state.inner.config.numbers.clone();
    let defaults = defaults(&chosen.defaults);
    let options = options(&chosen);
    let at = now(&state);
    let actor = session.identity.id;
    let outcome = tokio::task::spawn_blocking(move || {
        let Ok(mut sheet) = read(sent.file.as_slice(), &defaults, &numbers) else {
            return Ok(None);
        };
        // Only an import keeps passwords; a preview need not hash them.
        for line in &mut sheet.lines {
            if confirm {
                line.hash_password(hash_password)
                    .map_err(|error| PatronDeskError::Unavailable(error.to_string()))?;
            } else {
                line.cells.remove("password");
            }
        }
        let brings_passwords = options.overwrite_passwords
            && sheet.lines.iter().any(|line| line.password_hash.is_some());
        let import = SheetImport {
            options,
            lines: std::mem::take(&mut sheet.lines),
            refused: std::mem::take(&mut sheet.refused),
            at,
            confirm,
        };
        match desk.apply(actor, PatronCommand::ImportSheet(Box::new(import)))? {
            PatronOutput::SheetImported(report) => {
                let signs_out = brings_passwords && report.written && report.totals().1 > 0;
                Ok(Some((sheet, report, signs_out)))
            }
            _ => Err(PatronDeskError::Unavailable("unexpected answer".to_owned())),
        }
    })
    .await;
    match outcome {
        Ok(Ok(Some((sheet, report, signs_out)))) => {
            if signs_out {
                // The report says how many patrons, not which ones (item 14).
                crate::patron_login::password_replaced(&state, None, None);
            }
            let result = result(&sheet, &report);
            show(&state, &session, &chosen, Some(result), None)
        }
        Ok(Ok(None)) => {
            let mut response = show(
                &state,
                &session,
                &chosen,
                None,
                Some("patron-sheet-unreadable"),
            );
            *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
            response
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The report as the page shows it: numbers and keys, never a value (item 14).
fn result(sheet: &SheetRead, report: &SheetReport) -> SheetResult {
    let (imported, overwritten, already, invalid) = report.totals();
    let mut lines: Vec<SheetLineView> = report
        .lines
        .iter()
        .filter_map(|(number, outcome)| {
            let LineOutcome::Refused(why) = outcome else {
                return None;
            };
            let (key, column) = why.key();
            Some(SheetLineView {
                number: *number,
                key,
                column: column.to_owned(),
            })
        })
        .collect();
    lines.extend(
        report
            .guarantors_left
            .iter()
            .map(|(number, why)| SheetLineView {
                number: *number,
                key: match why {
                    GuarantorLeft::Unknown => "guarantor_unknown",
                    GuarantorLeft::Refused => "guarantor_refused",
                },
                column: "guarantor_id".to_owned(),
            }),
    );
    lines.sort_by_key(|line| line.number);
    SheetResult {
        written: report.written,
        imported,
        overwritten,
        already,
        invalid,
        restrictions: report.restrictions,
        lines,
        not_kept: sheet
            .not_kept
            .iter()
            .map(|(column, count)| (column.clone(), *count))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_preserved_columns_are_read_from_the_form() {
        assert_eq!(
            defaults("branchcode = CTR\nbad\ncategorycode=\n"),
            BTreeMap::from([("branchcode".to_owned(), "CTR".to_owned())])
        );
        let texts = BTreeMap::from([
            ("matchpoint".to_owned(), "ESCOLA".to_owned()),
            ("preserve".to_owned(), "email, phone\n".to_owned()),
            ("expiry".to_owned(), "today".to_owned()),
            ("overwrite".to_owned(), "1".to_owned()),
        ]);
        let options = options(&choices(&texts));
        assert_eq!(options.matchpoint, Matchpoint::Field("ESCOLA".to_owned()));
        assert_eq!(options.preserve, ["email", "phone"]);
        assert_eq!(options.expiry, ExpiryUpdate::FromToday);
        assert!(options.overwrite && !options.overwrite_passwords);
    }
}
