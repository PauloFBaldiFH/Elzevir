// SPDX-License-Identifier: GPL-3.0-or-later
//! Choosing a change of many subscriptions, its preview and its writing
//! (docs/specs/serials/subscription-batches.md, items 1 to 9).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::CatalogReader;
use elzevir_app::serials::FrequencyId;
use elzevir_app::staff::Permission;
use elzevir_app::subscription_batches::{
    BatchDecision, ItemPlace, MAX_SUBSCRIPTIONS, NewSubscriptionBatch, PickedSubscription,
    SubscriptionChange, can_wait_for, decided,
};
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionId, SubscriptionLine, SubscriptionOutput, SubscriptionRefusal,
    SubscriptionsError,
};
use elzevir_app::suggestion_catalog::renewal_suggestion;
use elzevir_app::vendors::VendorId;
use elzevir_domain::catalog::{BranchId, CollectionId, SublocationId};
use elzevir_domain::serial::frequency::FrequencyRule;
use elzevir_web_templates::{
    ContentChoice, I18n, StaffSubscriptionBatchNew, SubscriptionBatchForm,
    SubscriptionBatchPreview, SubscriptionBatchValue, SubscriptionTick,
};
use jiff::Timestamp;
use jiff::civil::Date;

use super::batches::{BATCHES, Names, Opened, blocking, failed, may, opened};
use super::patterns::today;
use super::subscription_form::{branches, grouped};
use super::subscriptions::{Filters, LIST, ListParams, Ports};
use crate::patron_batches::count;
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::{AppState, render};

/// The radio values of the changes.
const RENEW: &str = "renovar";
const VENDOR: &str = "fornecedor";
const PLACE: &str = "lugar";

/// The form as sent.
#[derive(Debug, Default, PartialEq, Eq)]
struct Posted {
    csrf: String,
    /// The subscriptions on the page.
    listed: Vec<SubscriptionId>,
    /// Those ticked, with the version shown.
    picked: Vec<(SubscriptionId, i64)>,
    what: &'static str,
    vendor: String,
    branch: String,
    sublocation: String,
    collection: String,
    /// Whether the button of the preview was pressed.
    writes: bool,
    /// Whether the button that leaves the batch for a day was pressed.
    plans: bool,
    /// The day typed for it.
    day: String,
}

/// A ticked subscription and the version the page read: `id:version`.
fn tick_of(value: &str) -> Option<(SubscriptionId, i64)> {
    let (id, version) = value.trim().split_once(':')?;
    Some((SubscriptionId(id.parse().ok()?), version.parse().ok()?))
}

/// The number typed in a list, if one was chosen.
fn number(text: &str) -> Option<i64> {
    text.trim().parse().ok()
}

impl Posted {
    fn read(pairs: Vec<(String, String)>) -> Self {
        let mut form = Self::default();
        for (name, value) in pairs {
            match name.as_str() {
                "csrf" => form.csrf = value,
                "lista" => {
                    form.listed = value
                        .split(',')
                        .filter_map(number)
                        .map(SubscriptionId)
                        .collect();
                }
                "assinatura" => form.picked.extend(tick_of(&value)),
                "mudar" => {
                    form.what = [RENEW, VENDOR, PLACE]
                        .into_iter()
                        .find(|known| *known == value)
                        .unwrap_or_default();
                }
                "fornecedor" => form.vendor = value,
                "biblioteca" => form.branch = value,
                "sublocalizacao" => form.sublocation = value,
                "colecao" => form.collection = value,
                "acao" => {
                    form.plans = value == "agendar";
                    form.writes = form.plans || value == "gravar";
                }
                "dia" => form.day = value,
                _ => {}
            }
        }
        // The expiry worklist sends its ticks alone; a list never leaves a tick out.
        let mut known: HashSet<_> = form.listed.iter().copied().collect();
        let extra = form.picked.iter().map(|(id, _)| *id);
        form.listed.extend(extra.filter(|id| known.insert(*id)));
        form
    }

    /// The change chosen, or the Fluent key of what is missing (item 4, edge cases 3 to 5).
    fn change(&self, names: &Names) -> Result<SubscriptionChange, &'static str> {
        match self.what {
            RENEW => Ok(SubscriptionChange::Renew),
            VENDOR => {
                let vendor = names
                    .vendors
                    .iter()
                    .find(|vendor| number(&self.vendor) == Some(vendor.id.0))
                    .ok_or("subscription-unknown-vendor")?;
                if !vendor.active {
                    return Err("subscription-inactive-vendor");
                }
                Ok(SubscriptionChange::Vendor(VendorId(vendor.id.0)))
            }
            PLACE => self.place(names).map(SubscriptionChange::Place),
            _ => Err("subscription-batch-no-change"),
        }
    }

    fn place(&self, names: &Names) -> Result<ItemPlace, &'static str> {
        let codes = &names.codes;
        let branch = number(&self.branch)
            .map(BranchId)
            .filter(|id| codes.branches.iter().any(|branch| branch.id == *id))
            .ok_or("subscription-unknown-branch")?;
        let sublocation = number(&self.sublocation).map(SublocationId);
        if let Some(id) = sublocation
            && !codes
                .locations
                .iter()
                .any(|place| place.id == id && place.branch == branch)
        {
            return Err("subscription-sublocation-of-another-branch");
        }
        let collection = number(&self.collection).map(CollectionId);
        if let Some(id) = collection
            && !codes
                .collections
                .iter()
                .any(|place| place.id == id && place.branch == branch)
        {
            return Err("subscription-collection-of-another-branch");
        }
        Ok(ItemPlace {
            branch,
            sublocation,
            collection,
        })
    }

    /// The day the batch is left for, `None` when it is made at once, or the Fluent key of what is
    /// wrong with it (item 16).
    fn planned_day(&self, today: Date) -> Result<Option<Date>, &'static str> {
        if !self.plans {
            return Ok(None);
        }
        (self.day.trim().parse().ok())
            .filter(|on| can_wait_for(*on, today))
            .map(Some)
            .ok_or("subscription-batch-bad-day")
    }

    /// What the button of the preview sends again, with the versions shown (item 9).
    fn again(&self, lines: &[SubscriptionLine]) -> Vec<(&'static str, String)> {
        let mut pairs = vec![("mudar", self.what.to_owned())];
        match self.what {
            VENDOR => pairs.push(("fornecedor", self.vendor.clone())),
            PLACE => pairs.extend([
                ("biblioteca", self.branch.clone()),
                ("sublocalizacao", self.sublocation.clone()),
                ("colecao", self.collection.clone()),
            ]),
            _ => {}
        }
        let ticks = self.ticked(lines).map(|line| ("assinatura", tick(line)));
        pairs.extend(ticks);
        pairs
    }

    /// The subscriptions ticked, among those read.
    fn ticked<'a>(
        &self,
        lines: &'a [SubscriptionLine],
    ) -> impl Iterator<Item = &'a SubscriptionLine> {
        let ticked: HashSet<_> = self.picked.iter().map(|(id, _)| *id).collect();
        lines
            .iter()
            .filter(move |line| ticked.contains(&line.subscription.id))
    }

    /// Whether a ticked subscription changed or was deleted since it was shown (item 9).
    fn moved(&self, lines: &[SubscriptionLine]) -> bool {
        let now: HashMap<_, _> = lines
            .iter()
            .map(|line| (line.subscription.id, line.subscription.row_version))
            .collect();
        self.picked
            .iter()
            .any(|(id, version)| now.get(id) != Some(version))
    }
}

fn tick(line: &SubscriptionLine) -> String {
    format!(
        "{}:{}",
        line.subscription.id.0, line.subscription.row_version
    )
}

/// What the page reads: the subscriptions listed, their frequencies' rules and the names.
struct Library {
    lines: Vec<SubscriptionLine>,
    rules: HashMap<FrequencyId, FrequencyRule>,
    names: Names,
    today: Date,
}

impl Library {
    fn decided(&self, change: SubscriptionChange, line: &SubscriptionLine) -> BatchDecision {
        let subscription = &line.subscription;
        let rule = self
            .rules
            .get(&subscription.draft.frequency)
            .copied()
            .unwrap_or(FrequencyRule::Irregular);
        decided(change, subscription, rule, self.today)
    }
}

async fn library(
    state: &AppState,
    ports: &Ports,
    listed: Vec<SubscriptionId>,
) -> Result<Library, Response> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let vendors = state.vendors.clone();
    let subscriptions = Arc::clone(&ports.subscriptions);
    let settings = Arc::clone(&ports.settings);
    let today = today(state);
    blocking(move || {
        let rules = settings
            .frequencies()
            .map_err(|error| SubscriptionsError::Unavailable(error.to_string()))?
            .into_iter()
            .map(|frequency| (frequency.id, frequency.rule))
            .collect();
        Ok(Library {
            lines: subscriptions.lines(&listed)?,
            rules,
            names: Names::read(&*catalog, vendors.as_deref())?,
            today,
        })
    })
    .await
}

/// What the page says besides the form.
#[derive(Default)]
struct Outcome {
    refused: Option<String>,
    preview: Option<SubscriptionBatchPreview>,
    status: StatusCode,
}

impl Outcome {
    fn refused(status: StatusCode, text: String) -> Self {
        Self {
            refused: Some(text),
            preview: None,
            status,
        }
    }
}

fn page(
    state: &AppState,
    opened: &Opened,
    library: &Library,
    form: &Posted,
    outcome: Outcome,
) -> Response {
    let t = &state.inner.i18n;
    let codes = &library.names.codes;
    let branch_names: HashMap<_, _> = codes
        .branches
        .iter()
        .map(|branch| (branch.id, branch.name.as_str()))
        .collect();
    let ticked: HashSet<_> = form.picked.iter().map(|(id, _)| *id).collect();
    let can = |permission| opened.session.identity.can(permission);
    let listed: Vec<String> = library
        .lines
        .iter()
        .map(|line| line.subscription.id.0.to_string())
        .collect();
    let mut response = render(&StaffSubscriptionBatchNew {
        t,
        csrf: &opened.session.csrf,
        refused: outcome.refused,
        preview: outcome.preview,
        form: SubscriptionBatchForm {
            renews: can(Permission::RenewSubscriptions),
            edits: can(Permission::EditSubscriptions),
            what: form.what,
            vendors: library
                .names
                .vendors
                .iter()
                .filter(|vendor| vendor.active)
                .map(|vendor| ContentChoice {
                    value: vendor.id.0.to_string(),
                    label: vendor.name.clone(),
                    selected: number(&form.vendor) == Some(vendor.id.0),
                })
                .collect(),
            branches: branches(codes, &form.branch),
            sublocations: grouped(codes, &codes.locations, &form.sublocation, |id| id.0),
            collections: grouped(codes, &codes.collections, &form.collection, |id| id.0),
        },
        rows: library
            .lines
            .iter()
            .map(|line| {
                let subscription = &line.subscription;
                SubscriptionTick {
                    value: tick(line),
                    ticked: ticked.contains(&subscription.id),
                    title: line.title.clone(),
                    branch: branch_names
                        .get(&subscription.draft.branch)
                        .map(|name| (*name).to_owned())
                        .unwrap_or_default(),
                    vendor: library.names.vendor_or_none(t, subscription.draft.vendor),
                    end_date: subscription
                        .end_date
                        .map_or_else(|| t.get("subscriptions-no-end"), |day| shown(t, day)),
                }
            })
            .collect(),
        listed: listed.join(","),
    });
    *response.status_mut() = outcome.status;
    response
}

/// The preview of `change` in the ticked subscriptions (items 6 to 8).
fn preview(
    t: &I18n,
    library: &Library,
    form: &Posted,
    change: SubscriptionChange,
) -> SubscriptionBatchPreview {
    let mut changing = Vec::new();
    let mut left = Vec::new();
    let mut right = 0;
    for line in form.ticked(&library.lines) {
        match library.decided(change, line) {
            BatchDecision::Changes(after, _) => changing.push(SubscriptionBatchValue {
                url: format!("{LIST}/{}", line.subscription.id.0),
                title: line.title.clone(),
                before: library.names.held(t, change.held_by(&line.subscription)),
                after: library.names.held(t, after),
                since: None,
            }),
            BatchDecision::AlreadyRight => right += 1,
            BatchDecision::LeftAlone(why) => left.push(t.get_texts(
                "expiry-skipped-line",
                &[
                    ("title", &line.title),
                    ("reason", &t.get(why.message_key())),
                ],
            )),
        }
    }
    let said = |key: &str, number: usize| t.get_numbers(key, &[("count", count(number))]);
    let mut counts = vec![said("subscription-batch-changing", changing.len())];
    if right > 0 {
        counts.push(said("subscription-batch-right", right));
    }
    if !left.is_empty() {
        counts.push(said("subscription-batch-left", left.len()));
    }
    let button = if change.renews() {
        "subscription-batch-do-renew"
    } else {
        "subscription-batch-do"
    };
    SubscriptionBatchPreview {
        counts,
        button: (!changing.is_empty()).then(|| said(button, changing.len())),
        changing,
        left,
        again: form.again(&library.lines),
        day: form.day.clone(),
        from: library
            .today
            .tomorrow()
            .map_or_else(|_| String::new(), |day| day.to_string()),
    }
}

/// `GET /equipe/periodicos/assinaturas/lotes/nova`: what the list found, all ticked
/// (items 1 and 3).
pub(super) async fn choose(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let opened = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let index = Arc::clone(&opened.ports.index);
    let filters = Filters::read(&params);
    let day = today(&state);
    let found = tokio::task::spawn_blocking(move || {
        index.search(&filters.asked(day), 0, MAX_SUBSCRIPTIONS)
    })
    .await;
    let Ok(Ok(found)) = found else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let (listed, refused) = match found.total {
        0 => (Vec::new(), Some(t.get("subscription-batch-none-found"))),
        total if total > MAX_SUBSCRIPTIONS => (Vec::new(), Some(too_many(t, total))),
        _ => (found.subscriptions, None),
    };
    let library = match library(&state, &opened.ports, listed).await {
        Ok(library) => library,
        Err(response) => return response,
    };
    let form = Posted {
        picked: library
            .lines
            .iter()
            .map(|line| (line.subscription.id, line.subscription.row_version))
            .collect(),
        ..Posted::default()
    };
    let outcome = Outcome {
        refused,
        ..Outcome::default()
    };
    page(&state, &opened, &library, &form, outcome)
}

fn too_many(t: &I18n, total: usize) -> String {
    t.get_numbers(
        "subscription-batch-too-many",
        &[("count", count(total)), ("limit", count(MAX_SUBSCRIPTIONS))],
    )
}

/// `POST /equipe/periodicos/assinaturas/lotes/nova`: the preview, or the change when the
/// button of the preview was pressed (items 6 to 9).
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let opened = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let form = Posted::read(pairs);
    if !tokens_match(&opened.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let total = form.listed.len();
    let asked = if total > MAX_SUBSCRIPTIONS {
        Vec::new()
    } else {
        form.listed.clone()
    };
    let library = match library(&state, &opened.ports, asked).await {
        Ok(library) => library,
        Err(response) => return response,
    };
    let refuse = |status, text| {
        let outcome = Outcome::refused(status, text);
        page(&state, &opened, &library, &form, outcome)
    };
    if total > MAX_SUBSCRIPTIONS {
        return refuse(StatusCode::UNPROCESSABLE_ENTITY, too_many(t, total));
    }
    if form.picked.is_empty() {
        let text = t.get("subscription-batch-none-picked");
        return refuse(StatusCode::UNPROCESSABLE_ENTITY, text);
    }
    let change = match form.change(&library.names) {
        Ok(change) => change,
        Err(key) => return refuse(StatusCode::UNPROCESSABLE_ENTITY, t.get(key)),
    };
    if !may(&opened.session, change) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let show = |status, refused| {
        let outcome = Outcome {
            refused,
            preview: Some(preview(t, &library, &form, change)),
            status,
        };
        page(&state, &opened, &library, &form, outcome)
    };
    let moved = || Some(t.get("subscription-batch-moved"));
    if !form.writes {
        return show(StatusCode::OK, None);
    }
    if form.moved(&library.lines) {
        return show(StatusCode::CONFLICT, moved());
    }
    let on = match form.planned_day(library.today) {
        Ok(on) => on,
        Err(key) => return show(StatusCode::UNPROCESSABLE_ENTITY, Some(t.get(key))),
    };
    match write(&state, &opened, &library, &form, (change, on)).await {
        Ok(batch) => {
            let done = if on.is_some() { 3 } else { 1 };
            Redirect::to(&format!("{BATCHES}/{batch}?feito={done}")).into_response()
        }
        // Changed between the reading above and the writing: the versions are of before.
        Err(SubscriptionsError::Refused(
            SubscriptionRefusal::Stale | SubscriptionRefusal::Unknown,
        )) => refuse(
            StatusCode::CONFLICT,
            t.get("subscription-batch-moved-again"),
        ),
        // The vendor, the branch or the place was deleted meanwhile (edge case 4).
        Err(SubscriptionsError::Refused(refusal)) => {
            refuse(StatusCode::CONFLICT, t.get(refusal.message_key()))
        }
        Err(error) => failed(&error),
    }
}

/// Writes the batch and returns its number.
async fn write(
    state: &AppState,
    opened: &Opened,
    library: &Library,
    form: &Posted,
    (change, on): (SubscriptionChange, Option<Date>),
) -> Result<i64, SubscriptionsError> {
    let suggests = change.renews() && state.technical().renewal_adds_suggestion().value;
    let picked: Vec<_> = form
        .ticked(&library.lines)
        .map(|line| {
            let subscription = &line.subscription;
            let renewed = || matches!(library.decided(change, line), BatchDecision::Changes(..));
            let suggested = (suggests && renewed())
                .then_some((subscription.draft.instance, subscription.draft.branch));
            (subscription.id, subscription.row_version, suggested)
        })
        .collect();
    let day = library.today;
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let subscriptions = Arc::clone(&opened.ports.subscriptions);
    let actor = opened.session.identity.id;
    let done = tokio::task::spawn_blocking(move || {
        let picked = picked
            .into_iter()
            .map(|(id, row_version, suggested)| {
                Ok(PickedSubscription {
                    id,
                    row_version,
                    suggestion: suggested
                        .map(|(instance, branch)| suggestion(&*catalog, instance, branch))
                        .transpose()?,
                })
            })
            .collect::<Result<_, SubscriptionsError>>()?;
        let batch = NewSubscriptionBatch {
            change,
            picked,
            today: day,
            at: Timestamp::now(),
        };
        let command = match on {
            Some(on) => SubscriptionCommand::PlanSeveral { batch, on },
            None => SubscriptionCommand::ChangeSeveral(batch),
        };
        subscriptions.change(actor, command)
    })
    .await
    .map_err(|error| SubscriptionsError::Unavailable(error.to_string()))??;
    match done {
        SubscriptionOutput::Batch(done) => Ok(done.batch.0),
        _ => Err(SubscriptionsError::Unavailable(
            "a batch answered with another output".to_owned(),
        )),
    }
}

/// The purchase suggestion of a renewal: no note, and the subscription's branch
/// (renewal-and-expiry.md, item 10).
fn suggestion(
    catalog: &dyn CatalogReader,
    instance: elzevir_domain::catalog::InstanceId,
    branch: BranchId,
) -> Result<elzevir_app::purchase_suggestions::SuggestionFields, SubscriptionsError> {
    let view = catalog
        .instance(instance)
        .map_err(|error| SubscriptionsError::Unavailable(error.to_string()))?
        .ok_or(SubscriptionRefusal::UnknownInstance)?;
    Ok(renewal_suggestion(&view, Some(branch), None))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn posted(pairs: &[(&str, &str)]) -> Posted {
        Posted::read(
            pairs
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
        )
    }

    #[test]
    fn a_tick_names_the_subscription_and_the_version_shown() {
        assert_eq!(tick_of("12:3"), Some((SubscriptionId(12), 3)));
        assert_eq!(tick_of("12"), None);
        assert_eq!(tick_of("x:3"), None);
    }

    #[test]
    fn the_ticks_of_the_expiry_worklist_are_the_whole_list() {
        let form = posted(&[
            ("mudar", "renovar"),
            ("assinatura", "4:1"),
            ("assinatura", "2:7"),
        ]);
        assert_eq!(form.what, RENEW);
        assert_eq!(form.listed, [SubscriptionId(4), SubscriptionId(2)]);
        assert!(!form.writes);
    }

    #[test]
    fn the_list_keeps_those_not_ticked_and_an_unknown_change_is_none() {
        let form = posted(&[
            ("lista", "1,2,x,3"),
            ("assinatura", "2:1"),
            ("mudar", "apagar"),
            ("acao", "gravar"),
        ]);
        assert_eq!(form.listed, [1, 2, 3].map(SubscriptionId));
        assert_eq!(form.picked, [(SubscriptionId(2), 1)]);
        assert_eq!(form.what, "");
        assert!(form.writes);
    }

    #[test]
    fn a_batch_waits_only_for_a_day_to_come() {
        let today = jiff::civil::date(2026, 12, 25);
        let day = |action, day| posted(&[("acao", action), ("dia", day)]).planned_day(today);
        assert_eq!(day("gravar", "2027-01-02"), Ok(None));
        let on = jiff::civil::date(2027, 1, 2);
        assert_eq!(day("agendar", "2027-01-02"), Ok(Some(on)));
        for wrong in ["", "2026-12-25", "2026-12-24", "2028-01-01", "02/01/2027"] {
            assert_eq!(
                day("agendar", wrong),
                Err("subscription-batch-bad-day"),
                "{wrong}"
            );
        }
    }
}
