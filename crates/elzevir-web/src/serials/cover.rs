// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving serial issues by their covers: one field, one reading after another
//! (docs/specs/serials/receiving.md, items 35 to 44).

use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::cover_receiving::{CoverReading, Offer, TitleSubscription, read_cover};
use elzevir_app::serial_issues::{Issue, IssueId};
use elzevir_app::serial_items::MadeItems;
use elzevir_app::staff::Permission;
use elzevir_app::subscription_search::SubscriptionQuery;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::serial::cover_code::{AddOn, CoverCode, Issn};
use elzevir_domain::serial::receiving::{IssueState, Missing};
use elzevir_web_templates::{
    CoverAnswer, CoverChoice, CoverLine, CoverOption, CoverOther, CoverOutcome, StaffCoverReceiving,
};
use serde::Deserialize;

use super::issues::{issue_number, state_class, state_label};
use super::patterns::today;
use super::receive::{FormChange, NotReceived, as_first_shown, receive_url, reread};
use super::subscription_page::{Read, read};
use super::subscriptions::{LIST, open, ports};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, active_branch, render};

/// The page's route (item 35).
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/equipe/periodicos/receber", get(form).post(receive))
}

/// Most subscriptions of one title a cover is compared with; a title has a handful.
const MAX_SUBSCRIPTIONS: usize = 100;

/// One subscription of the title, as its page reads it, with its issues.
struct Title {
    id: SubscriptionId,
    found: Read,
    issues: Vec<Issue>,
}

impl Title {
    fn number(&self, state: &AppState, issue: &Issue) -> String {
        issue_number(
            &state.inner.i18n,
            self.found.pattern.as_ref(),
            &self.found.line.subscription.draft,
            issue,
        )
    }

    fn issue(&self, id: IssueId) -> Option<&Issue> {
        self.issues.iter().find(|issue| issue.id == id)
    }

    /// The subscription as the cover is compared with it (item 36).
    fn compared(&self) -> TitleSubscription<'_> {
        let subscription = &self.found.line.subscription;
        TitleSubscription {
            id: self.id,
            branch: subscription.draft.branch,
            closed: subscription.closed,
            pattern: self.found.pattern.as_ref().map(|pattern| &pattern.pattern),
            frequency: self.found.frequency.as_ref().map(|found| found.rule),
            issues: &self.issues,
        }
    }

    /// A line about this subscription.
    fn line(&self, code: &str, outcome: CoverOutcome, text: String) -> CoverLine {
        CoverLine {
            title: Some((
                self.found.line.title.clone(),
                format!("{LIST}/{}", self.id.0),
            )),
            ..CoverLine::of(code, outcome, text)
        }
    }

    /// The link to the subscription's receiving form, on `issue` when there is one.
    fn form_link(&self, state: &AppState, issue: Option<IssueId>) -> (String, String) {
        let url = receive_url(self.id);
        let url = issue.map_or_else(|| url.clone(), |id| format!("{url}?fasciculo={}", id.0));
        (url, state.inner.i18n.get("cover-open-form"))
    }
}

/// The staff member who may receive issues, or the answer that ends the request.
fn opened(state: &AppState, headers: &HeaderMap) -> Result<ActiveSession, Box<Response>> {
    let (session, _) = open(state, headers)?;
    if session.identity.can(Permission::ReceiveIssues) {
        Ok(session)
    } else {
        Err(Box::new(crate::refusal::lacks(&[
            Permission::ReceiveIssues,
        ])))
    }
}

fn page(state: &AppState, session: &ActiveSession, answer: CoverAnswer) -> Response {
    render(&StaffCoverReceiving {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        answer,
    })
    .into_response()
}

/// `GET /equipe/periodicos/receber` (item 35).
pub(crate) async fn form(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match opened(&state, &headers) {
        Ok(session) => page(&state, &session, CoverAnswer::default()),
        Err(response) => *response,
    }
}

/// The posted form: a code just read, or, with none, the issue chosen for the cover read
/// before (item 38).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Posted {
    csrf: String,
    codigo: String,
    /// The cover the choice is for.
    capa: String,
    /// The chosen issue: subscription, issue and the version the person saw.
    escolha: String,
    /// The number of the supplement, when that is what was chosen.
    suplemento: String,
}

/// What a person answers about the cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chosen {
    /// It is for this issue, seen in this version.
    Issue(Offer, i64),
    /// This expected issue did not come, so the cover is for the one after it (item 43).
    Absent(Offer, i64),
    /// It is a supplement or special issue of this subscription (item 44).
    Supplement(SubscriptionId),
}

/// What the value of an issue that did not come ends with.
const ABSENT: &str = ".faltou";
/// What the value of a supplement ends with.
const SUPPLEMENT: &str = ".suplemento";

impl Chosen {
    /// The choice in `text`, as [`Self::value`] writes it.
    fn read(text: &str) -> Option<Self> {
        if let Some(subscription) = text.strip_suffix(SUPPLEMENT) {
            return subscription
                .parse()
                .ok()
                .map(|id| Self::Supplement(SubscriptionId(id)));
        }
        let (text, absent) = text
            .strip_suffix(ABSENT)
            .map_or((text, false), |text| (text, true));
        let mut parts = text.split('.').map(|part| part.parse::<i64>().ok());
        let (subscription, issue, version) = (parts.next()??, parts.next()??, parts.next()??);
        let offer = Offer {
            subscription: SubscriptionId(subscription),
            issue: IssueId(issue),
        };
        parts.next().is_none().then_some(if absent {
            Self::Absent(offer, version)
        } else {
            Self::Issue(offer, version)
        })
    }

    /// What the form sends for the choice.
    fn value(self) -> String {
        let issue = |offer: Offer, version: i64, end: &str| {
            format!("{}.{}.{version}{end}", offer.subscription.0, offer.issue.0)
        };
        match self {
            Self::Issue(offer, version) => issue(offer, version, ""),
            Self::Absent(offer, version) => issue(offer, version, ABSENT),
            Self::Supplement(id) => format!("{}{SUPPLEMENT}", id.0),
        }
    }
}

/// `POST /equipe/periodicos/receber`: reads a cover, or answers the choice of the one
/// before. The script asks for the answer alone (`HX-Request`).
pub(crate) async fn receive(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Posted>,
) -> Response {
    let session = match opened(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut code = posted.codigo.trim();
    // A cover read while the supplement's number has the focus is a reading all the same.
    if code.is_empty() && CoverCode::read(posted.suplemento.trim()).is_some() {
        code = posted.suplemento.trim();
    }
    // A reading never confirms the choice left open by the one before (item 38).
    let answer = if code.is_empty() {
        choose(&state, &session, &posted).await
    } else {
        read_code(&state, &session, code).await
    };
    let Ok(answer) = answer else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if headers.contains_key("hx-request") {
        render(&answer.part(&state.inner.i18n)).into_response()
    } else {
        page(&state, &session, answer)
    }
}

/// The subscriptions of the title with `issn`, in the order the index lists them.
async fn titles(state: &AppState, issn: &Issn) -> Result<Vec<Title>, ()> {
    let ports = ports(state).ok_or(())?;
    let (issn, today) = (issn.clone(), today(state));
    let found = tokio::task::spawn_blocking(move || {
        let asked = SubscriptionQuery {
            words: issn.as_str(),
            branch: None,
            vendor: None,
            state: None,
            ending: None,
            today,
        };
        let page = ports
            .index
            .search(&asked, 0, MAX_SUBSCRIPTIONS)
            .map_err(drop)?;
        let lines = ports
            .subscriptions
            .lines(&page.subscriptions)
            .map_err(drop)?;
        // The index also finds the number in a title: only the title's own ISSN counts.
        Ok::<_, ()>(
            lines
                .into_iter()
                .filter(|line| {
                    line.issns
                        .iter()
                        .any(|written| Issn::read(written.trim()).as_ref() == Some(&issn))
                })
                .map(|line| line.subscription.id)
                .collect::<Vec<_>>(),
        )
    })
    .await
    .map_err(drop)??;
    let mut titles = Vec::with_capacity(found.len());
    for id in found {
        titles.extend(title(state, id).await?);
    }
    Ok(titles)
}

/// Subscription `id` with its issues, when it exists.
async fn title(state: &AppState, id: SubscriptionId) -> Result<Option<Title>, ()> {
    let Some(found) = read(state, ports(state).ok_or(())?, id).await? else {
        return Ok(None);
    };
    let issues = reread(state, id).await?;
    Ok(Some(Title { id, found, issues }))
}

/// What reading `code` does (items 36 to 39).
async fn read_code(
    state: &AppState,
    session: &ActiveSession,
    code: &str,
) -> Result<CoverAnswer, ()> {
    let t = &state.inner.i18n;
    let refused =
        |text: String| CoverAnswer::line(CoverLine::of(code, CoverOutcome::Refused, text));
    let Some(cover) = CoverCode::read(code) else {
        return Ok(refused(t.get("cover-not-a-code")));
    };
    let titles = titles(state, &cover.issn).await?;
    let subscriptions: Vec<TitleSubscription<'_>> = titles.iter().map(Title::compared).collect();
    let branch = active_branch::active(state, session).await;
    let reading = read_cover(cover.add_on, branch, today(state), &subscriptions);
    let of = |id: SubscriptionId| titles.iter().find(|title| title.id == id).ok_or(());
    // The cover of a supplement often has the code of an issue that is here already.
    let only_supplement = || choice(state, code, &titles, &[], None, false);
    Ok(match reading {
        CoverReading::NoSubscription => {
            let issn = cover.issn.to_string();
            let mut line = CoverLine::of(
                code,
                CoverOutcome::Refused,
                t.get_with("cover-no-subscription", "issn", &issn),
            );
            line.links.push((
                format!("/equipe/acervo?q={issn}"),
                t.get("cover-search-catalog"),
            ));
            CoverAnswer::line(line)
        }
        CoverReading::Closed(id) => {
            let title = of(id)?;
            CoverAnswer::line(title.line(
                code,
                CoverOutcome::Refused,
                t.get("cover-subscription-closed"),
            ))
        }
        CoverReading::NothingExpected(id) => {
            let title = of(id)?;
            let mut line = title.line(code, CoverOutcome::Refused, t.get("cover-nothing-expected"));
            line.links.push(title.form_link(state, None));
            CoverAnswer {
                line: Some(line),
                choice: Some(only_supplement()),
            }
        }
        CoverReading::Already(offer) => CoverAnswer {
            choice: Some(only_supplement()),
            ..already(state, code, of(offer.subscription)?, offer.issue)?
        },
        CoverReading::Receive(offer) => {
            arrived(state, session, code, of(offer.subscription)?, offer.issue).await?
        }
        CoverReading::Choose { offers, likely } => {
            let first = of(offers.first().ok_or(())?.subscription)?;
            let choice = choice(
                state,
                code,
                &titles,
                &offers,
                likely,
                cover.add_on.is_some(),
            );
            let mut line = first.line(code, CoverOutcome::Asking, t.get("cover-choose-first"));
            line.links.push(first.form_link(state, None));
            CoverAnswer {
                line: Some(line),
                choice: Some(choice),
            }
        }
    })
}

/// The issues a person chooses from, the likely one marked (item 38).
fn choice(
    state: &AppState,
    code: &str,
    titles: &[Title],
    offers: &[Offer],
    likely: Option<usize>,
    add_on: bool,
) -> CoverChoice {
    let t = &state.inner.i18n;
    let found = |offer: &Offer| {
        let title = titles.iter().find(|title| title.id == offer.subscription)?;
        Some((title, title.issue(offer.issue)?))
    };
    let branch = |title: &Title| {
        let branch = title.found.line.subscription.draft.branch;
        title.found.codes.branch(branch).to_owned()
    };
    let options = offers
        .iter()
        .enumerate()
        .filter_map(|(place, offer)| {
            let (title, issue) = found(offer)?;
            let day = issue.published.or(issue.planned);
            Some(CoverOption {
                value: Chosen::Issue(*offer, issue.row_version).value(),
                number: title.number(state, issue),
                day: day.map_or_else(|| t.get("subscriptions-no-date"), |day| shown(t, day)),
                state: state_label(t, issue.state),
                state_class: state_class(issue.state),
                branch: branch(title),
                chosen: likely == Some(place),
            })
        })
        .collect();
    // Only the expected issue has another after it, made when it leaves that state.
    let absent = offers
        .iter()
        .filter_map(|offer| {
            let (title, issue) = found(offer)?;
            (issue.state == IssueState::Expected).then(|| CoverOther {
                value: Chosen::Absent(*offer, issue.row_version).value(),
                text: t.get_with("cover-absent", "number", &title.number(state, issue)),
                branch: branch(title),
            })
        })
        .collect();
    let supplements = titles
        .iter()
        .filter(|title| !title.found.line.subscription.closed)
        .map(|title| CoverOther {
            value: Chosen::Supplement(title.id).value(),
            text: t.get("cover-supplement"),
            branch: branch(title),
        })
        .collect();
    CoverChoice {
        code: code.to_owned(),
        title: titles
            .first()
            .map(|title| title.found.line.title.clone())
            .unwrap_or_default(),
        unmatched: add_on && likely.is_none(),
        options,
        absent,
        supplements,
    }
}

/// The line of an issue that is in the library already (item 39).
fn already(state: &AppState, code: &str, title: &Title, issue: IssueId) -> Result<CoverAnswer, ()> {
    let number = title.number(state, title.issue(issue).ok_or(())?);
    let mut line = title.line(
        code,
        CoverOutcome::Again,
        state
            .inner
            .i18n
            .get_with("cover-already", "number", &number),
    );
    line.links.push(title.form_link(state, None));
    Ok(CoverAnswer::line(line))
}

/// Receives the chosen issue, or the one after the issue that did not come (items 38 and
/// 43).
async fn choose(
    state: &AppState,
    session: &ActiveSession,
    posted: &Posted,
) -> Result<CoverAnswer, ()> {
    // Nothing read and nothing chosen: the page as it opens.
    let Some(chosen) = Chosen::read(&posted.escolha) else {
        return Ok(CoverAnswer::default());
    };

    let t = &state.inner.i18n;
    let code = posted.capa.trim();
    let changed = || {
        let line = CoverLine::of(code, CoverOutcome::Refused, t.get("cover-changed"));
        Ok(CoverAnswer::line(line))
    };
    let (offer, version) = match chosen {
        Chosen::Supplement(id) => {
            return supplement(state, session, code, id, posted.suplemento.trim()).await;
        }
        Chosen::Issue(offer, version) | Chosen::Absent(offer, version) => (offer, version),
    };
    if !posted.suplemento.trim().is_empty() {
        let text = t.get("cover-supplement-not-chosen");
        return Ok(CoverAnswer::line(CoverLine::of(
            code,
            CoverOutcome::Refused,
            text,
        )));
    }
    let Some(title) = title(state, offer.subscription).await? else {
        return changed();
    };
    let Some(issue) = title.issue(offer.issue) else {
        return changed();
    };
    if issue.state == IssueState::Arrived {
        return already(state, code, &title, issue.id);
    }
    if issue.row_version != version {
        return changed();
    }
    if matches!(chosen, Chosen::Absent(..)) {
        if issue.state != IssueState::Expected {
            return changed();
        }
        return after_absent(state, session, code, title, offer.issue).await;
    }
    arrived(state, session, code, &title, issue.id).await
}

/// Adds the supplement `number` of subscription `id`, which the subscription did not expect,
/// as the receiving form's line for it does (items 12 and 44).
async fn supplement(
    state: &AppState,
    session: &ActiveSession,
    code: &str,
    id: SubscriptionId,
    number: &str,
) -> Result<CoverAnswer, ()> {
    let t = &state.inner.i18n;
    let Some(title) = title(state, id).await? else {
        let text = t.get("cover-changed");
        return Ok(CoverAnswer::line(CoverLine::of(
            code,
            CoverOutcome::Refused,
            text,
        )));
    };
    if number.is_empty() {
        let text = t.get("cover-supplement-unnamed");
        return Ok(CoverAnswer::line(title.line(
            code,
            CoverOutcome::Refused,
            text,
        )));
    }
    let added = FormChange::Added(number);
    let items = match change(state, session, code, &title, added, number).await? {
        Ok((_, items)) => items,
        Err(line) => return Ok(CoverAnswer::line(line)),
    };
    let text = t.get_with("cover-received", "number", number);
    let mut line = title.line(code, CoverOutcome::Received, text);
    items_made(state, &title, &items, &mut line);
    line.links
        .extend(super::routing::kept_list(state, session, id).await);
    Ok(CoverAnswer::line(line))
}

/// Marks the expected issue `absent` as never received and receives the issue that is
/// expected after it, unless the cover's add-on says that it is not that one either (item
/// 43).
async fn after_absent(
    state: &AppState,
    session: &ActiveSession,
    code: &str,
    title: Title,
    absent: IssueId,
) -> Result<CoverAnswer, ()> {
    let t = &state.inner.i18n;
    let issue = title.issue(absent).ok_or(())?;
    let never = IssueState::Missing(Missing::NeverReceived);
    let number = title.number(state, issue);
    let never = FormChange::Listed(issue, never);
    let next = match change(state, session, code, &title, never, &number).await? {
        Ok((next, _)) => next,
        Err(line) => return Ok(CoverAnswer::line(line)),
    };
    let marked = t.get_with("cover-absent-marked", "number", &number);
    let title = self::title(state, title.id).await?.ok_or(())?;
    let Some(next) = next.and_then(|next| title.issue(next)) else {
        let mut line = title.line(code, CoverOutcome::Refused, t.get("cover-nothing-expected"));
        line.details.push(marked);
        line.links.push(title.form_link(state, None));
        return Ok(CoverAnswer::line(line));
    };
    let add_on = CoverCode::read(code).and_then(|cover| cover.add_on);
    let mut answer = if is_for(state, add_on, &title, next) {
        arrived(state, session, code, &title, next.id).await?
    } else {
        let offers = [Offer {
            subscription: title.id,
            issue: next.id,
        }];
        let mut line = title.line(code, CoverOutcome::Asking, t.get("cover-choose-first"));
        line.links.push(title.form_link(state, None));
        CoverAnswer {
            line: Some(line),
            choice: Some(choice(
                state,
                code,
                std::slice::from_ref(&title),
                &offers,
                None,
                add_on.is_some(),
            )),
        }
    };
    if let Some(line) = answer.line.as_mut() {
        line.details.insert(0, marked);
    }
    Ok(answer)
}

/// Whether a cover with `add_on` is for `issue` alone: its add-on names it or may name it,
/// or there is none to say otherwise.
fn is_for(state: &AppState, add_on: Option<AddOn>, title: &Title, issue: &Issue) -> bool {
    let subscription = TitleSubscription {
        issues: std::slice::from_ref(issue),
        ..title.compared()
    };
    matches!(
        read_cover(add_on, None, today(state), &[subscription]),
        CoverReading::Receive(_)
            | CoverReading::Choose {
                likely: Some(_),
                ..
            }
    )
}

/// Makes `asked` on the issue `number` as the subscription's receiving form does; the line
/// of a refusal when the form would refuse it (items 39 and 40).
async fn change(
    state: &AppState,
    session: &ActiveSession,
    code: &str,
    title: &Title,
    asked: FormChange<'_>,
    number: &str,
) -> Result<Result<(Option<IssueId>, MadeItems), CoverLine>, ()> {
    let auto_barcode = crate::catalog_settings::auto_barcode(state)
        .await
        .map_err(drop)?;
    let subscription = (title.id, &title.found, title.issues.as_slice());
    match as_first_shown(state, session, subscription, asked, auto_barcode).await {
        Ok(changed) => Ok(Ok(changed)),
        Err(NotReceived::Failed) => Err(()),
        Err(NotReceived::Refused(reasons)) => {
            let text = state
                .inner
                .i18n
                .get_with("cover-not-received", "number", number);
            let listed = match asked {
                FormChange::Listed(issue, _) => Some(issue.id),
                FormChange::Added(_) => None,
            };
            let mut line = title.line(code, CoverOutcome::Refused, text);
            line.details = reasons;
            line.links.push(title.form_link(state, listed));
            Ok(Err(line))
        }
    }
}

/// Receives `issue` and says what came of it (items 40 and 41).
async fn arrived(
    state: &AppState,
    session: &ActiveSession,
    code: &str,
    title: &Title,
    issue: IssueId,
) -> Result<CoverAnswer, ()> {
    let t = &state.inner.i18n;
    let issue = title.issue(issue).ok_or(())?;
    let number = title.number(state, issue);
    let asked = FormChange::Listed(issue, IssueState::Arrived);
    let changed = change(state, session, code, title, asked, &number).await?;
    let (next, items) = match changed {
        Ok(changed) => changed,
        Err(line) => return Ok(CoverAnswer::line(line)),
    };
    let mut line = title.line(
        code,
        CoverOutcome::Received,
        t.get_with("cover-received", "number", &number),
    );
    items_made(state, title, &items, &mut line);
    // The issue is received: what the line cannot read it leaves out.
    if let Ok(issues) = reread(state, title.id).await
        && let Some(next) = next.and_then(|next| issues.iter().find(|issue| issue.id == next))
    {
        let day = next
            .planned
            .map_or_else(|| t.get("subscriptions-no-date"), |day| shown(t, day));
        line.next = Some(t.get_texts(
            "cover-next",
            &[("number", &title.number(state, next)), ("day", &day)],
        ));
    }
    if issue.state == IssueState::Expected
        && let Some(asked) = asked_alerts(state, title).await
    {
        line.details
            .push(t.get_numbers("cover-alerts", &[("count", asked)]));
    }
    line.links
        .extend(super::routing::kept_list(state, session, title.id).await);
    Ok(CoverAnswer::line(line))
}

/// Says the Items made and the copies whose barcode was taken (item 22.6).
fn items_made(state: &AppState, title: &Title, items: &MadeItems, line: &mut CoverLine) {
    let t = &state.inner.i18n;
    if !items.items.is_empty() {
        let count = u64::try_from(items.items.len()).unwrap_or(u64::MAX);
        line.links.push((
            format!(
                "/equipe/acervo/instancia/{}/exemplares",
                title.found.line.subscription.draft.instance.0
            ),
            t.get_numbers("cover-items", &[("count", count)]),
        ));
    }
    for taken in &items.taken {
        line.details
            .push(t.get_with("cover-taken", "barcode", &taken.barcode));
    }
}

/// How many readers asked for a notice of the title's new issues, when it offers them:
/// only the number, for who they are belongs to the patrons' pages.
async fn asked_alerts(state: &AppState, title: &Title) -> Option<u64> {
    if !title.found.line.subscription.draft.history.offers_alerts {
        return None;
    }
    let alerts = Arc::clone(state.serial_alerts.as_ref()?);
    let id = title.id;
    let asked = tokio::task::spawn_blocking(move || alerts.subscription_alerts(id))
        .await
        .ok()?
        .ok()?;
    u64::try_from(asked.len()).ok().filter(|count| *count > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_reads_back_what_the_form_sends() {
        let offer = Offer {
            subscription: SubscriptionId(7),
            issue: IssueId(12),
        };
        for chosen in [
            Chosen::Issue(offer, 3),
            Chosen::Absent(offer, 3),
            Chosen::Supplement(SubscriptionId(7)),
        ] {
            assert_eq!(Chosen::read(&chosen.value()), Some(chosen));
        }
        for wrong in [
            "",
            "7",
            "7.12",
            "7.12.x",
            "7.12.3.4",
            "7.12.faltou",
            "7.12.suplemento",
        ] {
            assert_eq!(Chosen::read(wrong), None, "{wrong}");
        }
    }
}
