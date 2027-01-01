// SPDX-License-Identifier: GPL-3.0-or-later
//! The delivery of the results of a schedule (docs/specs/operations/reports.md, "Delivery of a
//! report", items 4 to 9), which follows the runs of every minute.
//!
//! Koha: `misc/cronjobs/runreport.pl` (`--email`, `--to`, `--attachment`, `--send_empty`).

use std::sync::Arc;

use elzevir_app::reports::ReportError;
use elzevir_app::reports::ReportReader;
use elzevir_app::reports::delivery::{
    DestinationFields, MOST_FILE, MailFile, NoteDelivery, Outcome, Pending, Recipient,
    ReportMessage, Undelivered,
};
use elzevir_app::reports::file::FileFormat;
use elzevir_app::reports::kept::{Content, KeptPage, MOST_LINES, OpenError};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_web_templates::I18n;
use jiff::Timestamp;

use super::files;
use super::kept::{list_of, report_of};
use super::scheduled::{ScheduledRound, away};
use crate::AppState;

/// Delivers every result whose turn came, one after the other.
pub(super) async fn deliver(
    state: &AppState,
    reader: &Arc<dyn ReportReader>,
    round: &mut ScheduledRound,
) -> Result<(), ReportError> {
    let from = Arc::clone(reader);
    for pending in away(move || from.pending_deliveries()).await? {
        if !pending.due(Timestamp::now()) {
            continue;
        }
        let (state, reader) = (state.clone(), Arc::clone(reader));
        match away(move || one(&state, reader.as_ref(), &pending)).await? {
            Some(true) => round.delivered += 1,
            Some(false) => round.refused += 1,
            None => {}
        }
    }
    Ok(())
}

/// What a delivery comes to once the result was opened for whom it goes to.
struct Ready {
    /// What is noted when there is no message, or once it went.
    outcome: Outcome,
    message: Option<ReportMessage>,
    /// The personal fields that go with it.
    personal: Vec<String>,
}

impl Ready {
    const fn not(why: Undelivered) -> Self {
        Self {
            outcome: Outcome::Not(why),
            message: None,
            personal: Vec::new(),
        }
    }
}

/// Delivers one result, and says whether it was delivered. `None` when it waits, or is gone.
fn one(
    state: &AppState,
    reader: &dyn ReportReader,
    pending: &Pending,
) -> Result<Option<bool>, ReportError> {
    let note = |outcome, personal| {
        reader.note_delivery(NoteDelivery {
            id: pending.id,
            report_id: pending.report_id,
            to: match &pending.to {
                Recipient::Account { login, .. } => login.clone(),
                Recipient::Destination(fields) => fields.name.clone(),
            },
            outcome,
            at: Timestamp::now(),
            personal,
        })
    };
    let mut ready = match ready(state, reader, pending) {
        Ok(ready) => ready,
        // The database did not answer: the next round asks again.
        Err(Unanswered) => return Ok(None),
    };
    if let (Some(message), Some(mail)) = (&ready.message, &state.server.report_mail) {
        // The try is noted before the message leaves, so that a server that stops here does
        // not send it again at once.
        if !note(Outcome::Waiting, Vec::new())? {
            return Ok(None);
        }
        if mail.send_report(message).is_err() {
            ready = match pending.after_failure(Timestamp::now()) {
                Outcome::Not(why) => Ready::not(why),
                _ => return Ok(None),
            };
        }
    }
    let delivered = !matches!(ready.outcome, Outcome::Not(_));
    let noted = note(ready.outcome, ready.personal)?;
    Ok(noted.then_some(delivered))
}

/// The database did not answer.
struct Unanswered;

fn ready(
    state: &AppState,
    reader: &dyn ReportReader,
    pending: &Pending,
) -> Result<Ready, Unanswered> {
    let open = |account: StaffId| {
        let today = crate::patrons::today(state);
        let which = (pending.report_id, pending.result);
        match reader.kept_page(account, which, today, (0, MOST_LINES as u64)) {
            Ok(page) => Ok(Ok(page)),
            Err(OpenError::Unavailable(_)) => Err(Unanswered),
            Err(error) => Ok(Err(Undelivered::from(&error))),
        }
    };
    let exports = |account: StaffId, login: &str| {
        let account_of = state.inner.staff.by_login(login).map_err(|_| Unanswered)?;
        Ok(account_of.is_some_and(|found| {
            found.id == account && found.permissions.contains(&Permission::ReportExport)
        }))
    };
    let sends = || exports(pending.from, &pending.login);
    let t = &state.inner.i18n;
    match &pending.to {
        Recipient::Account { login, id, email } => {
            let page = match open(*id)? {
                Ok(page) => page,
                Err(why) => return Ok(Ready::not(why)),
            };
            let Some(content) = &page.content else {
                return Ok(Ready::not(Undelivered::Gone));
            };
            let Some(email) = email
                .as_ref()
                .filter(|_| state.server.report_mail.is_some())
            else {
                return Ok(Ready {
                    outcome: Outcome::Shown,
                    message: None,
                    personal: content.personal.clone(),
                });
            };
            // Nothing of a patron goes in a message to an account (Paulo, 2026-12-23).
            let goes = content.personal.is_empty() && sends()? && exports(*id, login)?;
            let file = if goes { file(t, content).ok() } else { None };
            let words = Words::of(t, pending, &page, content);
            Ok(Ready {
                outcome: if file.is_some() {
                    Outcome::Sent
                } else {
                    Outcome::Told
                },
                message: Some(words.for_account(state, email, file)),
                personal: content.personal.clone(),
            })
        }
        Recipient::Destination(destination) => {
            if state.server.report_mail.is_none() {
                return Ok(Ready::not(Undelivered::NoMail));
            }
            let page = match open(pending.from)? {
                Ok(page) => page,
                Err(why) => return Ok(Ready::not(why)),
            };
            let Some(content) = &page.content else {
                return Ok(Ready::not(Undelivered::Gone));
            };
            if !sends()? {
                return Ok(Ready::not(Undelivered::Export));
            }
            // Nobody there signs in, so a file is the only way (Paulo, 2026-12-23).
            if !content.personal.is_empty() && !destination.personal {
                return Ok(Ready::not(Undelivered::Unmarked));
            }
            let file = match file(t, content) {
                Ok(file) => file,
                Err(why) => return Ok(Ready::not(why)),
            };
            let words = Words::of(t, pending, &page, content);
            Ok(Ready {
                outcome: Outcome::Sent,
                message: Some(words.for_destination(destination, file)),
                personal: content.personal.clone(),
            })
        }
    }
}

/// The result as the CSV file of a message.
fn file(t: &I18n, content: &Content) -> Result<MailFile, Undelivered> {
    let report = report_of(t, content).ok_or(Undelivered::Gone)?;
    let options = crate::csv_file::first_csv(t);
    let format = FileFormat::Delimited {
        separator: if options.semicolon { ';' } else { ',' },
        bom: options.bom,
    };
    let whole = (
        content.heads.clone(),
        content.lines.clone(),
        content.totals.clone(),
    );
    let bytes = files::in_memory(t, &report, &content.name, format, whole)
        .map_err(|_| Undelivered::Large)?;
    if bytes.len() > MOST_FILE {
        return Err(Undelivered::Large);
    }
    Ok(MailFile {
        name: format!("{}.csv", files::file_name(&content.name)),
        media_type: "text/csv; charset=utf-8",
        bytes,
    })
}

/// The texts of a message.
struct Words<'a> {
    t: &'a I18n,
    title: String,
    day: String,
    /// What ran, when, and how many lines it gave.
    first: String,
    /// Who sends it.
    last: String,
    personal: bool,
    /// The page of the result.
    page: String,
}

impl<'a> Words<'a> {
    fn of(t: &'a I18n, pending: &Pending, page: &KeptPage, content: &Content) -> Self {
        // A header of a message takes one line.
        let title: String = (content.name.chars()).filter(|c| !c.is_control()).collect();
        let day = crate::patrons::shown(t, page.result.ran_on);
        // The page opened for whoever this is about, so it says how many.
        let lines = page.result.lines.unwrap_or(0);
        let lines = t.get_numbers("report-schedule-lines", &[("lines", lines)]);
        let ran = [("title", &*title), ("day", &day), ("lines", &lines)];
        Self {
            t,
            first: t.get_texts("report-mail-ran", &ran),
            last: t.get_with("report-mail-from", "login", &pending.login),
            personal: !content.personal.is_empty(),
            page: format!("{}/{}", list_of(pending.report_id), pending.result.0),
            title,
            day,
        }
    }

    fn message(self, to: &str, middle: &[String], file: Option<MailFile>) -> ReportMessage {
        let mut body = vec![self.first];
        body.extend_from_slice(middle);
        body.push(self.last);
        ReportMessage {
            to: to.to_owned(),
            subject: format!("{} · {}", self.title, self.day),
            body: body.join("\n\n"),
            file,
        }
    }

    fn for_account(self, state: &AppState, email: &str, file: Option<MailFile>) -> ReportMessage {
        let t = self.t;
        let place = match &state.inner.config.public_address {
            Some(public) => {
                let link = format!("{public}{}", self.page);
                t.get_with("report-mail-open", "link", &link)
            }
            None => t.get("report-mail-place"),
        };
        let mut middle = Vec::new();
        if file.is_some() {
            middle.push(t.get("report-mail-file"));
        } else if self.personal {
            middle.push(t.get("report-mail-only-link"));
        }
        middle.push(place);
        self.message(email, &middle, file)
    }

    fn for_destination(self, destination: &DestinationFields, file: MailFile) -> ReportMessage {
        let mut middle = vec![self.t.get("report-mail-file")];
        if self.personal {
            middle.push(self.t.get("report-mail-personal"));
        }
        self.message(&destination.email, &middle, Some(file))
    }
}
