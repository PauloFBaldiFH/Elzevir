// SPDX-License-Identifier: GPL-3.0-or-later
//! The message preferences on the patron's form: the fields, read and written
//! (docs/specs/circulation/due-notices.md, items 1 to 3;
//! docs/specs/circulation/automatic-renewal.md, item 9;
//! docs/specs/circulation/message-preferences.md, items 5 and 6).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::patrons::{Patron, PatronCommand, PatronDeskError, PatronRefusal, notices_mark};
use elzevir_app::read_mark::ReadMark;
use elzevir_domain::due_notice::{
    AdvanceNotice, DueNotice, DueNotices, MAX_DAYS_BEFORE, Transports,
};
use elzevir_domain::language::Language;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    DueNoticeChoice, DueNoticesForm, DueNoticesSection, NoticeLanguageChoice,
};

use crate::AppState;
use crate::patron_form::{FormPage, form_page, manages, stored_values};
use crate::patron_login::current_patron;
use crate::patrons::{failed, open};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The days shown for a notice before the due date that is not chosen yet.
const DEFAULT_DAYS: u8 = 3;

/// Which boxes the fields show beyond the e-mail of the six circulation messages: the
/// messages to the phone, only with a channel (message-preferences.md, items 5 and 22),
/// the purchase suggestion message, only while the library takes suggestions
/// (docs/specs/acquisitions/suggestions.md, item 24), and the new serial issue message,
/// only with serials (docs/specs/serials/history-and-alerts.md, item 28), and the message of
/// an enrolment about to end and the reminder of a hold, only while the library sends them
/// (docs/specs/circulation/expiry-notices.md, item 2, and hold-reminder.md, item 2). A
/// message whose boxes are not shown keeps what is stored.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag shows the boxes of one message, on its own"
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Boxes {
    /// The boxes of the messages to the phone.
    pub(crate) mobile: bool,
    /// The purchase suggestion message.
    pub(crate) suggestion: bool,
    /// The new serial issue message.
    pub(crate) serial: bool,
    /// The message of an enrolment about to end.
    pub(crate) expiry: bool,
    /// The reminder of a hold waiting for pickup.
    pub(crate) hold_reminder: bool,
    /// Whether the checkout message tells of renewals too.
    pub(crate) renewal: bool,
    /// What becomes of a request to another library.
    pub(crate) request: bool,
    /// A loan asked back, due sooner.
    pub(crate) recall: bool,
}

impl Boxes {
    /// The boxes this library shows now.
    pub(crate) async fn of(state: &AppState) -> Self {
        let (expiry, hold_reminder, renewal) = messages_chosen(state).await;
        Self {
            mobile: state.phone.is_some(),
            suggestion: state.takes_suggestions(),
            serial: state.serial_alerts.is_some(),
            expiry,
            hold_reminder,
            renewal,
            request: state.modules.requests().is_some(),
            recall: state.modules.has_recalls(),
        }
    }

    /// `section` of the patron form with these boxes.
    pub(crate) fn on(self, mut section: DueNoticesSection) -> DueNoticesSection {
        section.form.mobile = self.mobile;
        section.form.suggestions = self.suggestion;
        section.form.serials = self.serial;
        section.form.expiries = self.expiry;
        section.form.hold_reminders = self.hold_reminder;
        section.form.renewals = self.renewal;
        section.form.requests = self.request;
        section
    }
}

/// Whether the library tells patrons that their enrolment is about to end, whether it
/// reminds them of a hold waiting, and whether it tells them of a renewal; choices that
/// cannot be read count as not chosen.
pub(crate) async fn messages_chosen(state: &AppState) -> (bool, bool, bool) {
    crate::policy_in_force::read(state)
        .await
        .map_or((false, false, false), |policy| {
            (
                policy.membership_expiry_days_notice().value > 0,
                policy.hold_reminder_days().value > 0,
                policy.renewal_notice().value,
            )
        })
}

/// A message the fields show: wanted by e-mail, its digest, and wanted by mobile.
fn choice(notice: Option<DueNotice>) -> DueNoticeChoice {
    DueNoticeChoice {
        chosen: notice.is_some_and(|notice| notice.by.email),
        digest: notice.is_some_and(|notice| notice.digest),
        mobile: notice.is_some_and(|notice| notice.by.sms),
    }
}

/// The fields showing `notices`, their names ending with `suffix`. The main box is the
/// e-mail; the other boxes show as `boxes` says.
pub(crate) fn form_of(notices: DueNotices, suffix: String, boxes: Boxes) -> DueNoticesForm {
    DueNoticesForm {
        suffix,
        mobile: boxes.mobile,
        suggestions: boxes.suggestion,
        serials: boxes.serial,
        expiries: boxes.expiry,
        hold_reminders: boxes.hold_reminder,
        renewals: boxes.renewal,
        requests: boxes.request,
        recalls: boxes.recall,
        advance: DueNoticeChoice {
            chosen: notices.advance.is_some_and(|advance| advance.by.email),
            digest: notices.advance.is_some_and(|advance| advance.digest),
            mobile: notices.advance.is_some_and(|advance| advance.by.sms),
        },
        days: notices.advance.map_or(DEFAULT_DAYS, |advance| advance.days),
        due: choice(notices.due),
        renewal: choice(notices.renewal),
        hold: choice(notices.hold),
        checkout: choice(notices.checkout),
        checkin: choice(notices.checkin),
        suggestion: choice(notices.suggestion),
        serial: choice(notices.serial),
        expiry: choice(notices.expiry),
        hold_reminder: choice(notices.hold_reminder),
        request: choice(notices.request),
        recall: choice(notices.recall),
        languages: Vec::new(),
    }
}

/// The preferences the fields ending with `suffix` hold; what `boxes` does not show stays
/// as in `stored`: the mobile transport without the mobile boxes (message-preferences.md,
/// items 5 and 22) and the suggestion, serial, enrolment and hold reminder messages without
/// their boxes.
/// `None` when the days are
/// not a number from 1 to 30 and a notice before the due date is asked for.
pub(crate) fn read_fields(
    fields: &[(String, String)],
    suffix: &str,
    stored: DueNotices,
    boxes: Boxes,
) -> Option<DueNotices> {
    let mobile = boxes.mobile;
    let value = |name: &str| {
        let name = format!("{name}{suffix}");
        fields
            .iter()
            .find(|(field, _)| *field == name)
            .map(|(_, value)| value.trim())
    };
    let ticked = |name: &str| value(name).is_some();
    let by = |email: &str, kept: Option<Transports>| Transports {
        email: ticked(email),
        sms: if mobile {
            ticked(&format!("{email}_celular"))
        } else {
            kept.is_some_and(|kept| kept.sms)
        },
    };
    let message = |name: &str, digest: Option<&str>, kept: Option<DueNotice>| {
        let by = by(name, kept.map(|kept| kept.by));
        by.any().then(|| DueNotice {
            digest: digest.is_some_and(ticked),
            by,
        })
    };
    let advance_by = by("antes", stored.advance.map(|advance| advance.by));
    let advance = if advance_by.any() {
        let days = match value("dias").map(str::parse::<u8>) {
            Some(Ok(days)) if (1..=MAX_DAYS_BEFORE).contains(&days) => days,
            // A notice by mobile alone, its box not shown, keeps its days.
            _ if !advance_by.email && !mobile => {
                stored.advance.map_or(DEFAULT_DAYS, |advance| advance.days)
            }
            _ => return None,
        };
        Some(AdvanceNotice {
            days,
            digest: ticked("antes_resumo"),
            by: advance_by,
        })
    } else {
        None
    };
    Some(DueNotices {
        advance,
        due: message("no_dia", Some("no_dia_resumo"), stored.due),
        renewal: message("renovacao", Some("renovacao_resumo"), stored.renewal),
        hold: message("reserva", Some("reserva_resumo"), stored.hold),
        checkout: message("emprestimo", None, stored.checkout),
        checkin: message("devolucao", None, stored.checkin),
        suggestion: if boxes.suggestion {
            message("sugestao", None, stored.suggestion)
        } else {
            stored.suggestion
        },
        serial: if boxes.serial {
            message("fasciculo", None, stored.serial)
        } else {
            stored.serial
        },
        expiry: if boxes.expiry {
            message("inscricao", None, stored.expiry)
        } else {
            stored.expiry
        },
        hold_reminder: if boxes.hold_reminder {
            message("lembrete", None, stored.hold_reminder)
        } else {
            stored.hold_reminder
        },
        request: if boxes.request {
            message("pedido", None, stored.request)
        } else {
            stored.request
        },
        recall: if boxes.recall {
            message("pedido_de_volta", None, stored.recall)
        } else {
            stored.recall
        },
    })
}

/// The languages a patron may read the library's messages in, the library's first and the
/// patron's `chosen`; none while the library offers one language, when there is nothing to
/// choose (docs/specs/circulation/notice-language.md, item 1).
pub(crate) fn languages(state: &AppState, chosen: Option<Language>) -> Vec<NoticeLanguageChoice> {
    let others = state.other_languages();
    if others.is_empty() {
        return Vec::new();
    }
    let own = state.library_language();
    let chosen = chosen.filter(|language| others.contains(language));
    std::iter::once((own, ""))
        .chain(
            others
                .into_iter()
                .map(|language| (language, language.tag())),
        )
        .map(|(language, value)| NoticeLanguageChoice {
            value,
            tag: language.tag(),
            name: language.own_name(),
            chosen: chosen.unwrap_or(own) == language,
        })
        .collect()
}

/// The language the form asks the messages in, or the `stored` one when it does not say: the
/// library's is kept as no choice, so that it goes on being the library's if that changes.
/// `Err` for a language the library does not offer.
fn language_asked(
    state: &AppState,
    fields: &[(String, String)],
    stored: Option<Language>,
) -> Result<Option<Language>, StatusCode> {
    let Some((_, tag)) = fields.iter().find(|(name, _)| name == "idioma_avisos") else {
        return Ok(stored);
    };
    if tag.is_empty() {
        return Ok(None);
    }
    Language::from_tag(tag)
        .filter(|language| state.other_languages().contains(language))
        .map(Some)
        .ok_or(StatusCode::BAD_REQUEST)
}

/// The notice of `?avisos=1` after a change.
pub(crate) fn notice(avisos: Option<&str>) -> Option<&'static str> {
    (avisos == Some("1")).then_some("due-notices-saved")
}

/// The part of the edit form of `patron`.
pub(crate) fn section(
    state: &AppState,
    patron: &Patron,
    notice: Option<&'static str>,
    error: Option<&'static str>,
) -> DueNoticesSection {
    DueNoticesSection {
        action: format!("/equipe/leitores/{}/avisos", patron.id.0),
        // `form_page` shows the other boxes as the library has them.
        form: DueNoticesForm {
            languages: languages(state, patron.notice_language),
            ..form_of(patron.due_notices, String::new(), Boxes::default())
        },
        read: notices_mark(&patron.due_notices, patron.notice_language)
            .as_str()
            .to_owned(),
        auto_renew: (
            format!("/equipe/leitores/{}/renovacao", patron.id.0),
            patron.auto_renew,
        ),
        no_email: patron.notice_email.is_none(),
        other_email: patron.notice_email.is_none()
            && (patron.fields.email.is_some() || patron.fields.second_email.is_some()),
        notice,
        error,
    }
}

/// `POST /equipe/leitores/{id}/avisos`: the patron's notices before and on the due date.
pub(crate) async fn set_due_notices(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, desk) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let csrf = fields
        .iter()
        .find(|(name, _)| name == "csrf")
        .map_or("", |(_, value)| value.as_str());
    if !tokens_match(&session.csrf, csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let reader = Arc::clone(&desk);
    let stored = match tokio::task::spawn_blocking(move || reader.patron(PatronId(id))).await {
        Ok(Ok(Some(patron))) => patron,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let Some(notices) = read_fields(&fields, "", stored.due_notices, Boxes::of(&state).await)
    else {
        let error = Some(PatronRefusal::DueNoticeDays.message_key());
        let page = refused_form(&session, &stored, section(&state, &stored, None, error));
        return form_page(&state, &session, desk, page).await;
    };
    let language = match language_asked(&state, &fields, stored.notice_language) {
        Ok(language) => language,
        Err(status) => return (status, "unknown language").into_response(),
    };
    let actor = session.identity.id;
    let patron = PatronId(id);
    let sent = (fields.iter().find(|(name, _)| name == "read"))
        .map_or_else(String::new, |(_, mark)| mark.clone());
    let read = ReadMark::sent(&sent);
    let writer = Arc::clone(&desk);
    let translated = language != stored.notice_language;
    // The notices go first: their mark covers the language as well, so nothing is stored when
    // someone else changed either.
    let outcome = tokio::task::spawn_blocking(move || {
        let change = PatronCommand::SetDueNotices {
            patron,
            notices,
            read,
        };
        let done = writer.apply(actor, change)?;
        if translated {
            writer.apply(actor, PatronCommand::SetNoticeLanguage { patron, language })?;
        }
        Ok::<_, PatronDeskError>(done)
    })
    .await;
    match outcome {
        Ok(Ok(_)) => Redirect::to(&format!(
            "/equipe/leitores/{id}/editar?avisos=1#due-notices-title"
        ))
        .into_response(),
        Ok(Err(PatronDeskError::Refused(refusal @ PatronRefusal::FormStale))) => {
            let asked = Patron {
                due_notices: notices,
                notice_language: language,
                ..stored.clone()
            };
            let typed = DueNoticesSection {
                read: sent,
                ..section(&state, &asked, None, Some(refusal.message_key()))
            };
            let page = refused_form(&session, &stored, typed);
            form_page(&state, &session, desk, page).await
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The edit page of `stored`, with the notices refused in `due_notices`.
fn refused_form(
    session: &ActiveSession,
    stored: &Patron,
    due_notices: DueNoticesSection,
) -> FormPage {
    let id = stored.id.0;
    FormPage {
        action: format!("/equipe/leitores/{id}/editar"),
        title: "patron-edit",
        row_version: stored.row_version,
        values: stored_values(stored),
        typed: Vec::new(),
        sensitive: stored.covered.clone().into(),
        saved: false,
        refused: None,
        status: StatusCode::UNPROCESSABLE_ENTITY,
        password: Some(crate::patron_password::section(
            id,
            stored.has_password,
            None,
            None,
        )),
        anonymize: Some(crate::patron_privacy::section(session, id, None)),
        due_notices: Some(due_notices),
    }
}

/// `POST /conta/avisos`: the patron's own choice on the OPAC (Koha:
/// `EnhancedMessagingPreferencesOPAC`).
pub(crate) async fn set_own_due_notices(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let Some(accounts) = state.accounts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    let csrf = fields
        .iter()
        .find(|(name, _)| name == "csrf")
        .map_or("", |(_, value)| value.as_str());
    if !tokens_match(&session.csrf, csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let patron = session.identity.id;
    let reader = Arc::clone(&accounts);
    let stored = match tokio::task::spawn_blocking(move || reader.account(patron)).await {
        Ok(Ok(Some(account))) => account,
        Ok(Ok(None)) => return Redirect::to("/conta/entrar").into_response(),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let Some(notices) = read_fields(&fields, "", stored.due_notices, Boxes::of(&state).await)
    else {
        return Redirect::to("/conta?aviso=avisos_dias#due-notices-title").into_response();
    };
    let language = match language_asked(&state, &fields, stored.notice_language) {
        Ok(language) => language,
        Err(status) => return (status, "unknown language").into_response(),
    };
    let saved = tokio::task::spawn_blocking(move || {
        if language != stored.notice_language {
            accounts.set_notice_language(patron, language)?;
        }
        accounts.set_due_notices(patron, notices)
    })
    .await;
    match saved {
        Ok(Ok(())) => Redirect::to("/conta?aviso=avisos#due-notices-title").into_response(),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The posted form's token, and whether its automatic renewal box is ticked.
fn auto_renew_fields(fields: &[(String, String)]) -> (&str, bool) {
    let csrf = fields
        .iter()
        .find(|(name, _)| name == "csrf")
        .map_or("", |(_, value)| value.as_str());
    (csrf, fields.iter().any(|(name, _)| name == "renovar"))
}

/// `POST /equipe/leitores/{id}/renovacao`: whether the patron's loans are renewed
/// automatically (docs/specs/circulation/automatic-renewal.md, item 15).
pub(crate) async fn set_auto_renew(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, desk) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (csrf, on) = auto_renew_fields(&fields);
    if !tokens_match(&session.csrf, csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let actor = session.identity.id;
    let patron = PatronId(id);
    let outcome = tokio::task::spawn_blocking(move || {
        desk.apply(actor, PatronCommand::SetAutoRenew { patron, on })
    })
    .await;
    match outcome {
        Ok(Ok(_)) => Redirect::to(&format!(
            "/equipe/leitores/{id}/editar?avisos=1#due-notices-title"
        ))
        .into_response(),
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// `POST /conta/renovacao`: the patron's own choice, only where the library lets patrons
/// change it (spec, item 16; Koha: `AllowPatronToControlAutorenewal`).
pub(crate) async fn set_own_auto_renew(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let Some(accounts) = state.accounts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let policy = match crate::policy_in_force::read(&state).await {
        Ok(policy) => policy,
        Err(status) => return status.into_response(),
    };
    if !policy.patrons_control_automatic_renewal().value {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    let (csrf, on) = auto_renew_fields(&fields);
    if !tokens_match(&session.csrf, csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let patron = session.identity.id;
    match tokio::task::spawn_blocking(move || accounts.set_auto_renew(patron, on)).await {
        Ok(Ok(())) => Redirect::to("/conta?aviso=avisos#due-notices-title").into_response(),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOBILE: Boxes = Boxes {
        mobile: true,
        suggestion: false,
        serial: false,
        expiry: false,
        hold_reminder: false,
        request: false,
        recall: false,
        renewal: false,
    };

    fn fields(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_fields_give_the_preferences_and_back() {
        let read = read_fields(
            &fields(&[
                ("antes.4", "1"),
                ("dias.4", " 5 "),
                ("no_dia.4", "1"),
                ("no_dia_resumo.4", "1"),
            ]),
            ".4",
            DueNotices::default(),
            Boxes::default(),
        )
        .unwrap();
        assert_eq!(
            read,
            DueNotices {
                advance: Some(AdvanceNotice::email(5, false)),
                due: Some(DueNotice::email(true)),
                ..DueNotices::default()
            }
        );
        let form = form_of(read, ".4".to_owned(), Boxes::default());
        assert!(form.advance.chosen && form.due.chosen && form.due.digest && !form.advance.digest);
        assert_eq!(form.days, 5);
        assert_eq!(
            read_fields(&fields(&[]), "", DueNotices::default(), Boxes::default()),
            Some(DueNotices::default())
        );
        assert_eq!(
            form_of(DueNotices::default(), String::new(), Boxes::default()).days,
            DEFAULT_DAYS
        );
    }

    #[test]
    fn days_out_of_range_are_refused_only_when_asked_for() {
        for days in ["0", "31", "x", ""] {
            assert_eq!(
                read_fields(
                    &fields(&[("antes", "1"), ("dias", days)]),
                    "",
                    DueNotices::default(),
                    Boxes::default()
                ),
                None
            );
        }
        assert_eq!(
            read_fields(
                &fields(&[("dias", "x")]),
                "",
                DueNotices::default(),
                Boxes::default()
            ),
            Some(DueNotices::default())
        );
    }

    #[test]
    fn the_new_messages_and_the_kept_sms() {
        let sms = Transports {
            email: false,
            sms: true,
        };
        let stored = DueNotices {
            hold: Some(DueNotice {
                digest: false,
                by: sms,
            }),
            advance: Some(AdvanceNotice {
                days: 4,
                digest: false,
                by: sms,
            }),
            ..DueNotices::default()
        };
        // Item 5: the form shows no SMS, so the boxes off keep SMS alone.
        let read = read_fields(
            &fields(&[("emprestimo", "1"), ("devolucao", "1"), ("dias", "")]),
            "",
            stored,
            Boxes::default(),
        )
        .unwrap();
        assert_eq!(read.hold, stored.hold);
        assert_eq!(read.advance, stored.advance);
        assert_eq!(read.checkout, Some(DueNotice::email(false)));
        assert_eq!(read.checkin, Some(DueNotice::email(false)));
        // The hold box on adds e-mail to the SMS.
        let both = read_fields(
            &fields(&[("reserva", "1"), ("reserva_resumo", "1")]),
            "",
            stored,
            Boxes::default(),
        )
        .unwrap()
        .hold
        .unwrap();
        assert!(both.digest && both.by.email && both.by.sms);
        assert!(!form_of(stored, String::new(), Boxes::default()).hold.chosen);
    }

    #[test]
    fn with_a_channel_the_mobile_boxes_are_read_and_shown() {
        // Item 22 and edge case 21: the mobile box alone, and none for the others.
        let stored = DueNotices {
            checkin: Some(DueNotice {
                digest: false,
                by: Transports {
                    email: false,
                    sms: true,
                },
            }),
            ..DueNotices::default()
        };
        let read = read_fields(
            &fields(&[
                ("emprestimo_celular", "1"),
                ("antes_celular", "1"),
                ("dias", "7"),
            ]),
            "",
            stored,
            MOBILE,
        )
        .unwrap();
        let mobile = Transports {
            email: false,
            sms: true,
        };
        assert_eq!(read.checkout.map(|checkout| checkout.by), Some(mobile));
        assert_eq!(
            read.advance.map(|advance| (advance.days, advance.by)),
            Some((7, mobile))
        );
        assert_eq!(read.checkin, None);
        let form = form_of(read, String::new(), MOBILE);
        assert!(form.mobile && form.checkout.mobile && !form.checkout.chosen);
    }

    #[test]
    fn the_suggestion_box_is_read_only_when_shown() {
        // Suggestions item 24: without the box, the stored message stays.
        let stored = DueNotices {
            suggestion: Some(DueNotice::email(false)),
            ..DueNotices::default()
        };
        let hidden = read_fields(&fields(&[]), "", stored, Boxes::default()).unwrap();
        assert_eq!(hidden.suggestion, stored.suggestion);
        let shown = Boxes {
            suggestion: true,
            ..Boxes::default()
        };
        let off = read_fields(&fields(&[]), "", stored, shown).unwrap();
        assert_eq!(off.suggestion, None);
        let on = read_fields(
            &fields(&[("sugestao", "1")]),
            "",
            DueNotices::default(),
            shown,
        );
        assert_eq!(on.unwrap().suggestion, Some(DueNotice::email(false)));
        let form = form_of(stored, String::new(), shown);
        assert!(form.suggestions && form.suggestion.chosen);
    }

    #[test]
    fn the_serial_box_is_read_only_when_shown() {
        // History and alerts item 28: without the box, the stored message stays.
        let stored = DueNotices {
            serial: Some(DueNotice::email(false)),
            ..DueNotices::default()
        };
        let hidden = read_fields(&fields(&[]), "", stored, Boxes::default()).unwrap();
        assert_eq!(hidden.serial, stored.serial);
        let shown = Boxes {
            serial: true,
            ..Boxes::default()
        };
        let off = read_fields(&fields(&[]), "", stored, shown).unwrap();
        assert_eq!(off.serial, None);
        let on = read_fields(
            &fields(&[("fasciculo", "1")]),
            "",
            DueNotices::default(),
            shown,
        );
        assert_eq!(on.unwrap().serial, Some(DueNotice::email(false)));
        let form = form_of(stored, String::new(), shown);
        assert!(form.serials && form.serial.chosen && !form.suggestions);
    }
}
