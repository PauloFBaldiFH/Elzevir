// SPDX-License-Identifier: GPL-3.0-or-later
//! The claims page: the vendors with late and missing issues, one vendor's issues with
//! tick boxes, and the claim e-mailed to its contacts and then recorded
//! (docs/specs/serials/late-issues.md, items 17 to 21).

use std::collections::HashMap;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::serial_claims::{
    ClaimLine, ClaimMessage, ClaimRecord, ClaimRecorded, PreparedClaim, Recipient, SerialClaims,
    prepare_claim,
};
use elzevir_app::serial_issues::{IssueCommand, IssueId, IssueOutput, IssuesError, SerialIssues};
use elzevir_app::serials::{Pattern, PatternId, SerialSettings};
use elzevir_app::staff::Permission;
use elzevir_app::vendors::{StoredVendor, VendorId, Vendors};
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_web_templates::{
    ClaimPreview, ClaimRow, ClaimVendorLink, ClaimVendorShown, I18n, StaffSerialClaims,
};
use jiff::civil::Date;
use serde::Deserialize;

use super::issues::{day, state_class, state_label};
use super::patterns::today;
use super::subscriptions::number_of;
use crate::print_notices::built_in_text;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The page's address.
const PATH: &str = "/equipe/periodicos/reclamacoes";

/// Whether the staff member may claim issues, so the page is listed for them (item 15).
pub(crate) fn claims_issues(state: &AppState, session: &ActiveSession) -> bool {
    state.serial_claims.is_some() && session.identity.can(Permission::ClaimIssues)
}

/// The page on the claimable issues of `vendor`.
pub(super) fn vendor_url(vendor: VendorId) -> String {
    format!("{PATH}?fornecedor={}", vendor.0)
}

/// What the page reads and writes through.
struct Ports {
    claims: Arc<dyn SerialClaims>,
    issues: Arc<dyn SerialIssues>,
    vendors: Arc<dyn Vendors>,
    settings: Arc<dyn SerialSettings>,
}

/// The signed-in staff member who may claim, with the ports, or the answer that ends the
/// request.
fn open(state: &AppState, headers: &HeaderMap) -> Result<(ActiveSession, Ports), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let (Some(claims), Some(issues), Some(vendors), Some(settings)) = (
        state.serial_claims.clone(),
        state.serial_issues.clone(),
        state.vendors.clone(),
        state.serials.clone(),
    ) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::ClaimIssues) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::ClaimIssues])));
    }
    Ok((
        session,
        Ports {
            claims,
            issues,
            vendors,
            settings,
        },
    ))
}

/// Runs a blocking read off the async threads; `None` when it failed.
async fn blocking<T: Send + 'static>(
    read: impl FnOnce() -> Option<T> + Send + 'static,
) -> Option<T> {
    tokio::task::spawn_blocking(read).await.ok().flatten()
}

/// What the page shows of one vendor: the vendor as stored, its claimable issues and the
/// patterns that number them.
struct VendorRead {
    vendor: Option<StoredVendor>,
    lines: Vec<ClaimLine>,
    patterns: HashMap<PatternId, Pattern>,
}

async fn vendor_read(ports: &Ports, vendor: VendorId, today: Date) -> Option<VendorRead> {
    let (claims, vendors, settings) = (
        Arc::clone(&ports.claims),
        Arc::clone(&ports.vendors),
        Arc::clone(&ports.settings),
    );
    blocking(move || {
        Some(VendorRead {
            vendor: vendors.vendor(vendor).ok()?,
            lines: claims.claimable(vendor, today).ok()?,
            patterns: settings
                .patterns()
                .ok()?
                .into_iter()
                .map(|pattern| (pattern.id, pattern))
                .collect(),
        })
    })
    .await
}

/// The number of a line's issue as the subscription's list reads it (receiving.md,
/// item 16).
fn number(t: &I18n, read: &VendorRead, line: &ClaimLine) -> String {
    let issue = &line.issue;
    issue.number.clone().unwrap_or_else(|| {
        let on = issue
            .published
            .or(issue.planned)
            .unwrap_or(line.first_issue);
        number_of(
            t,
            read.patterns.get(&line.pattern),
            line.language,
            issue.values,
            on,
        )
    })
}

/// A recipient as the page and the result say it: the name and the address.
fn recipient_text(t: &I18n, recipient: &Recipient) -> String {
    if recipient.name.trim().is_empty() {
        recipient.email.clone()
    } else {
        t.get_texts(
            "claims-recipient",
            &[("name", &recipient.name), ("email", &recipient.email)],
        )
    }
}

/// Who a claim from `vendor` goes to, in words; none without a claims contact (item 12).
fn recipients_text(t: &I18n, vendor: &StoredVendor) -> Option<String> {
    let (to, copies) = vendor.vendor.claim_recipients()?;
    let shown = |contact: &elzevir_domain::acquisitions::vendor::Contact| {
        recipient_text(
            t,
            &Recipient {
                name: contact.name.clone(),
                email: contact.email.clone(),
            },
        )
    };
    let to = shown(to);
    Some(if copies.is_empty() {
        t.get_with("claims-to", "to", &to)
    } else {
        let copies: Vec<String> = copies.into_iter().map(shown).collect();
        t.get_texts(
            "claims-to-copies",
            &[("to", &to), ("copies", &copies.join(", "))],
        )
    })
}

/// The line of one issue in the claim's e-mail (item 19).
fn mail_line(t: &I18n, read: &VendorRead, line: &ClaimLine) -> String {
    let number = number(t, read, line);
    let date = line.issue.planned.map_or_else(
        || t.get("notice-claim-no-date"),
        |date| crate::patrons::shown(t, date),
    );
    let issn = line.issns.join(", ");
    let key = if issn.is_empty() {
        "notice-claim-issue-no-issn"
    } else {
        "notice-claim-issue"
    };
    t.get_texts(
        key,
        &[
            ("title", &line.title),
            ("issn", &issn),
            ("number", &number),
            ("date", &date),
        ],
    )
}

/// The page's rows, with the issues in `ticked` ticked.
fn rows(t: &I18n, read: &VendorRead, ticked: &[IssueId]) -> Vec<ClaimRow> {
    read.lines
        .iter()
        .map(|line| {
            let issue = &line.issue;
            let number = number(t, read, line);
            ClaimRow {
                id: issue.id.0,
                ticked: ticked.contains(&issue.id),
                tick_label: t.get_texts(
                    "claims-tick-label",
                    &[("number", &number), ("title", &line.title)],
                ),
                title: line.title.clone(),
                issn: line.issns.join(", "),
                branch: line.branch.clone(),
                number,
                state: state_label(t, issue.state),
                state_class: state_class(issue.state),
                since: day(t, issue.planned),
                published: day(t, issue.published),
                claims: line.claims.to_string(),
                claimed_on: line.claimed_on.map_or_else(
                    || t.get("claims-never"),
                    |date| crate::patrons::shown(t, date),
                ),
                note: issue.note.clone().unwrap_or_default(),
            }
        })
        .collect()
}

/// What the page shows besides the lists.
#[derive(Default)]
struct Shown {
    vendor: Option<VendorId>,
    ticked: Vec<IssueId>,
    done: Vec<String>,
    refused: Option<String>,
    /// The e-mail a claim of the ticked issues would send (item 19a).
    message: Option<ClaimMessage>,
}

/// The page, as `shown` asks.
async fn page_of(
    state: &AppState,
    session: &ActiveSession,
    ports: &Ports,
    shown: Shown,
) -> Response {
    let t = &state.inner.i18n;
    let today = today(state);
    let claims = Arc::clone(&ports.claims);
    let Some(vendors) = blocking(move || claims.claim_vendors(today).ok()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let vendor = match shown.vendor {
        Some(id) => match vendor_read(ports, id, today).await {
            Some(read) => read.vendor.as_ref().map(|stored| ClaimVendorShown {
                id: id.0,
                name: stored.vendor.name.clone(),
                url: crate::vendors::keeps_vendors(state, session)
                    .then(|| crate::vendors::page_of(id)),
                recipients: recipients_text(t, stored),
                rows: rows(t, &read, &shown.ticked),
            }),
            None => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        },
        None => None,
    };
    let code = if shown.refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let body = render(&StaffSerialClaims {
        t,
        csrf: &session.csrf,
        action: PATH,
        can_send: state.claim_mail.is_some(),
        vendors: vendors
            .into_iter()
            .map(|vendor| ClaimVendorLink {
                count: t.get_numbers(
                    "claims-vendor-count",
                    &[("count", u64::try_from(vendor.issues).unwrap_or(u64::MAX))],
                ),
                url: format!("{PATH}?fornecedor={}", vendor.vendor.0),
                current: shown.vendor == Some(vendor.vendor),
                name: vendor.name,
            })
            .collect(),
        vendor,
        preview: shown.message.map(|message| ClaimPreview {
            title: t.get_numbers(
                "claims-preview",
                &[(
                    "count",
                    u64::try_from(shown.ticked.len()).unwrap_or(u64::MAX),
                )],
            ),
            subject: message.subject,
            body: message.body,
            issues: shown.ticked.iter().map(|id| id.0).collect(),
        }),
        done: shown.done,
        refused: shown.refused,
    });
    (code, body).into_response()
}

/// Query string of the page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PageQuery {
    /// The vendor shown.
    fornecedor: Option<String>,
    /// How many issues the last claim counted.
    reclamados: Option<u64>,
    /// How many it kept as they were (item 14).
    mantidos: Option<u64>,
}

/// `GET /equipe/periodicos/reclamacoes` (item 17).
pub(crate) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Response {
    let (session, ports) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let vendor = query
        .fornecedor
        .as_deref()
        .and_then(|id| id.parse().ok())
        .map(VendorId);
    let mut done = Vec::new();
    if let Some(count) = query.reclamados {
        done.push(t.get_numbers("claims-done", &[("count", count)]));
    }
    if let Some(count) = query.mantidos.filter(|count| *count > 0) {
        done.push(t.get_numbers("claims-kept", &[("count", count)]));
    }
    let shown = Shown {
        vendor,
        done,
        ..Shown::default()
    };
    page_of(&state, &session, &ports, shown).await
}

/// The posted form: the vendor and the ticked issues.
#[derive(Debug, Default)]
struct Posted {
    csrf: String,
    vendor: Option<VendorId>,
    ticked: Vec<IssueId>,
    asked: Asked,
}

/// Which button was pressed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Asked {
    /// Send the claim of the ticked issues.
    #[default]
    Send,
    /// Show the message of the ticked issues (item 19a).
    See,
    /// Tick every issue of the vendor and show the message (item 19a).
    SeeAll,
}

impl Posted {
    fn read(pairs: Vec<(String, String)>) -> Self {
        let mut posted = Self::default();
        for (name, value) in pairs {
            match name.as_str() {
                "csrf" => posted.csrf = value,
                "fornecedor" => posted.vendor = value.trim().parse().ok().map(VendorId),
                "acao" => {
                    posted.asked = match value.as_str() {
                        "ver" => Asked::See,
                        "ver-todos" => Asked::SeeAll,
                        _ => Asked::Send,
                    }
                }
                "fasciculo" => posted.ticked.extend(value.trim().parse().ok().map(IssueId)),
                _ => {}
            }
        }
        posted
    }
}

/// Why a claim did not go, as the page says it.
enum NotSent {
    /// Refused before anything went, with the message.
    Refused(String),
    /// The answer that ends the request.
    Ended(Response),
}

/// `POST /equipe/periodicos/reclamacoes`: shows the message of the ticked issues, or
/// e-mails their claim and then records it (items 14 and 18 to 20).
pub(crate) async fn claim(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let posted = Posted::read(pairs);
    let (session, ports) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(vendor) = posted.vendor else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if posted.asked != Asked::Send {
        let all = posted.asked == Asked::SeeAll;
        let ticked = (!all).then_some(posted.ticked.as_slice());
        let shown = match written(&state, &ports, vendor, ticked).await {
            Ok((prepared, message)) => Shown {
                vendor: Some(vendor),
                ticked: prepared.lines.iter().map(|line| line.issue.id).collect(),
                message: Some(message),
                ..Shown::default()
            },
            Err(NotSent::Refused(message)) => Shown {
                vendor: Some(vendor),
                ticked: posted.ticked,
                refused: Some(message),
                ..Shown::default()
            },
            Err(NotSent::Ended(response)) => return response,
        };
        return page_of(&state, &session, &ports, shown).await;
    }
    match send_and_record(&state, &session, &ports, vendor, &posted.ticked).await {
        Ok(recorded) => Redirect::to(&format!(
            "{PATH}?fornecedor={}&reclamados={}&mantidos={}",
            vendor.0,
            recorded.claimed.len(),
            recorded.kept.len()
        ))
        .into_response(),
        Err(NotSent::Refused(message)) => {
            let shown = Shown {
                vendor: Some(vendor),
                ticked: posted.ticked,
                refused: Some(message),
                ..Shown::default()
            };
            page_of(&state, &session, &ports, shown).await
        }
        Err(NotSent::Ended(response)) => response,
    }
}

/// The claim of the `ticked` issues, or of every claimable one of the vendor, with its
/// e-mail as it would go; what is shown and what is sent are written here (items 18 to 19a).
async fn written(
    state: &AppState,
    ports: &Ports,
    vendor: VendorId,
    ticked: Option<&[IssueId]>,
) -> Result<(PreparedClaim, ClaimMessage), NotSent> {
    let t = &state.inner.i18n;
    let unavailable = || NotSent::Ended(StatusCode::SERVICE_UNAVAILABLE.into_response());
    if state.claim_mail.is_none() {
        return Err(NotSent::Refused(t.get("claim-error-no-mail")));
    }
    let today = today(state);
    let read = vendor_read(ports, vendor, today)
        .await
        .ok_or_else(unavailable)?;
    let every: Vec<IssueId>;
    let ticked = if let Some(ticked) = ticked {
        ticked
    } else {
        every = read.lines.iter().map(|line| line.issue.id).collect();
        &every
    };
    let prepared = match prepare_claim(read.vendor.as_ref(), &read.lines, ticked, today) {
        Ok(prepared) => prepared,
        Err(IssuesError::Refused(refusal)) => {
            let key = match refusal {
                elzevir_app::serial_issues::IssueRefusal::Empty => "issues-none-ticked",
                other => other.message_key(),
            };
            return Err(NotSent::Refused(t.get(key)));
        }
        Err(_) => return Err(unavailable()),
    };
    let claims = Arc::clone(&ports.claims);
    let text = blocking(move || claims.claim_text().ok())
        .await
        .ok_or_else(unavailable)?
        .unwrap_or_else(|| built_in_text(state.library_texts(), NoticeTextKind::Claim));
    let lines: Vec<String> = prepared
        .lines
        .iter()
        .map(|line| mail_line(state.library_texts(), &read, line))
        .collect();
    let message = prepared.message(&text, &lines);
    Ok((prepared, message))
}

/// Writes the claim, sends its e-mail and records it; nothing is recorded unless the
/// e-mail went (item 14).
async fn send_and_record(
    state: &AppState,
    session: &ActiveSession,
    ports: &Ports,
    vendor: VendorId,
    ticked: &[IssueId],
) -> Result<ClaimRecorded, NotSent> {
    let t = &state.inner.i18n;
    let (prepared, message) = written(state, ports, vendor, Some(ticked)).await?;
    let Some(mail) = state.claim_mail.clone() else {
        return Err(NotSent::Refused(t.get("claim-error-no-mail")));
    };
    let sent = tokio::task::spawn_blocking(move || mail.send_claim(&message)).await;
    if !matches!(sent, Ok(Ok(()))) {
        return Err(NotSent::Refused(t.get("claim-error-mail")));
    }
    record(state, session, ports, &prepared, today(state)).await
}

/// Records the claim whose e-mail went (items 13 and 14).
async fn record(
    state: &AppState,
    session: &ActiveSession,
    ports: &Ports,
    prepared: &PreparedClaim,
    today: Date,
) -> Result<ClaimRecorded, NotSent> {
    let command = IssueCommand::Claim(Box::new(ClaimRecord {
        vendor: prepared.vendor,
        issues: prepared.lines.iter().map(|line| line.issue.id).collect(),
        today,
        carry_notes: state.technical().carry_notes().value,
        numbering: crate::late_numbering(&state.inner.i18n),
    }));
    let issues = Arc::clone(&ports.issues);
    let actor = session.identity.id;
    match tokio::task::spawn_blocking(move || issues.change(actor, command)).await {
        Ok(Ok(IssueOutput::Claimed(recorded))) => Ok(recorded),
        // The e-mail went: a refusal now leaves the issues as they were, and the page
        // says so rather than claiming again.
        Ok(Err(IssuesError::Refused(refusal))) => Err(NotSent::Refused(state.inner.i18n.get_with(
            "claims-sent-not-recorded",
            "reason",
            &state.inner.i18n.get(refusal.message_key()),
        ))),
        _ => Err(NotSent::Ended(
            StatusCode::SERVICE_UNAVAILABLE.into_response(),
        )),
    }
}
