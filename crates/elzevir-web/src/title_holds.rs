// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/reservar`: the staff place a hold on each title selected in the
//! catalog or in a library list, for one patron (docs/specs/circulation/holds.md, items 62
//! to 66). The titles held leave the page; the refused ones stay with why.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::accounts::SendId;
use elzevir_app::batch::{instances_of, selection};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::holds::{HoldLevel, HoldRefused, HoldRequest};
use elzevir_app::loans::LoanDesk;
use elzevir_app::opac_lists::MAX_ADDING;
use elzevir_app::patrons::{PatronDesk, PatronDeskError, PatronQuery};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money};
use elzevir_domain::hold_fee::HoldFeeDue;
use elzevir_domain::hold_volume::HoldVolume;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_web_templates::{
    HoldItemChoice, HoldTitle, I18n, Notice, PatronPick, StaffTitleHolds, TitleHolding,
};
use jiff::civil::Date;

use crate::circulation::{desk_at, now, ok, open, pickups, refusal_notices, refused};
use crate::hold_fee_texts::{self, Reader};
use crate::hold_volume_form::{self, VolumeAsked};
use crate::opac_holds::item_label;
use crate::own_list_adding::{Records, records};
use crate::patron_holds::{Pickup, pickup_of_item};
use crate::patrons::full_name;
use crate::security::{sending, tokens_match};
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Where the titles are held.
const HOLDING: &str = "/equipe/circulacao/reservar";

/// The page.
pub(crate) fn routes() -> axum::Router<AppState> {
    use axum::routing::get;
    axum::Router::new().route(HOLDING, get(form).post(place))
}

/// Whether the operator places holds for patrons, on a page of the desk.
pub(crate) fn places_holds(state: &AppState, session: &ActiveSession) -> bool {
    crate::staff_bar::circulates(state, session) && session.identity.can(Permission::Holds)
}

/// What the catalog and the lists offer the operator: nothing, one title at a time, or
/// several, as the library chose. A choice that cannot be read offers one.
pub(crate) async fn offered(state: &AppState, session: &ActiveSession) -> TitleHolding {
    if !places_holds(state, session) {
        return TitleHolding::Hidden;
    }
    match crate::policy_in_force::read(state).await {
        Ok(policy) if policy.several_titles().value => TitleHolding::Several,
        _ => TitleHolding::One,
    }
}

/// What the page asks for, as typed, kept when something was refused.
#[derive(Default)]
pub(crate) struct Typed {
    /// The card number, the CPF or the name.
    pub(crate) patron: String,
    /// The patron picked among the ones found.
    pub(crate) picked: Option<PatronId>,
    /// The Items chosen, once each and in order; none for the next one available.
    pub(crate) items: Vec<ItemId>,
    /// The volume chosen; a value no page sends is none.
    pub(crate) volume: Option<VolumeAsked>,
    /// The words the patrons on the page were found by.
    pub(crate) found_by: String,
    pub(crate) pickup: String,
    pub(crate) first: String,
    pub(crate) last: String,
    /// From which hour, where a booking may have one.
    pub(crate) from_hour: String,
    /// Until which hour.
    pub(crate) until_hour: String,
    pub(crate) note: String,
    /// The name of this sending of the form.
    pub(crate) send: String,
}

impl Typed {
    pub(crate) fn read(pairs: &[(String, String)]) -> Self {
        let field = |wanted: &str| {
            pairs
                .iter()
                .find(|(name, _)| name == wanted)
                .map(|(_, value)| value.trim().to_owned())
                .unwrap_or_default()
        };
        let mut items = Vec::new();
        for (_, value) in pairs.iter().filter(|(name, _)| name == "exemplar") {
            if let Ok(item) = value.trim().parse().map(ItemId)
                && !items.contains(&item)
            {
                items.push(item);
            }
        }
        Self {
            items,
            volume: VolumeAsked::read(pairs),
            patron: field("leitor"),
            picked: field("escolhido").parse().ok().map(PatronId),
            found_by: field("buscado"),
            pickup: field("pickup"),
            first: field("first-day"),
            last: field("last-day"),
            from_hour: field("from-hour"),
            until_hour: field("until-hour"),
            note: field("note"),
            send: field("send"),
        }
    }

    /// Both days, each empty for none; `None` when one is no date.
    pub(crate) fn days(&self) -> Option<(Option<Date>, Option<Date>)> {
        let day = |typed: &str| match typed {
            "" => Some(None),
            typed => typed.parse::<Date>().ok().map(Some),
        };
        Some((day(&self.first)?, day(&self.last)?))
    }
}

/// A title asked for, with the Items its holds are placed through.
struct AskedTitle {
    instance: InstanceId,
    title: String,
    /// What a hold on it costs the patron being served, when it does.
    fee: Option<String>,
    /// The Items with a barcode.
    items: Vec<Copy>,
    /// The volumes a hold may ask for; none for a title without any.
    volumes: Vec<HoldVolume>,
}

/// An Item that may be held.
struct Copy {
    id: ItemId,
    barcode: String,
    /// How the staff tell it apart.
    label: String,
}

impl AskedTitle {
    /// The barcode the hold is placed through, and what it asks for: the volume chosen, or any
    /// Item.
    fn through(&self, volume: Option<VolumeAsked>) -> (Option<String>, HoldLevel) {
        let barcode = |item: Option<&Copy>| item.map(|item| item.barcode.clone());
        match volume {
            Some(VolumeAsked::OfItem(wanted)) => (
                barcode(self.items.iter().find(|item| item.id == wanted)),
                HoldLevel::Volume,
            ),
            _ => (barcode(self.items.first()), HoldLevel::Record),
        }
    }

    fn shown(self, why: Option<String>) -> HoldTitle {
        HoldTitle {
            instance: self.instance.0,
            title: self.title,
            fee: self.fee,
            why,
        }
    }
}

/// The titles the request names, by `registro` and by the selected families (`head`), once
/// each and in order: at most [`MAX_ADDING`]. A family brings every Instance it has.
async fn asked(
    state: &AppState,
    pairs: &[(String, String)],
) -> Result<Vec<InstanceId>, StatusCode> {
    let mut asked = match records(pairs) {
        Records::Asked(asked) => asked,
        Records::Nothing => Vec::new(),
        Records::Malformed => return Err(StatusCode::BAD_REQUEST),
    };
    let heads = selection(
        pairs
            .iter()
            .filter(|(name, _)| name == "head")
            .map(|(_, value)| value.as_str()),
    );
    if !heads.is_empty() {
        let listing = Arc::clone(&state.inner.staff_ports.listing);
        let found = tokio::task::spawn_blocking(move || instances_of(&*listing, &heads))
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
        for instance in found {
            if !asked.contains(&instance) {
                asked.push(instance);
            }
        }
    }
    Ok(asked)
}

/// Reads the titles; one deleted since it was selected is left out.
async fn titles(state: &AppState, asked: Vec<InstanceId>) -> Result<Vec<AskedTitle>, StatusCode> {
    let worker = state.clone();
    tokio::task::spawn_blocking(move || {
        let (catalog, t) = (&worker.inner.opac.catalog, &worker.inner.i18n);
        let codes = catalog.codes()?;
        let mut titles = Vec::with_capacity(asked.len());
        for instance in asked {
            let Some(view) = catalog.instance(instance)? else {
                continue;
            };
            let items = catalog.items(instance)?;
            // The hold itself is refused, with why, when its rules cannot be read.
            let volumes = worker
                .loans
                .as_ref()
                .and_then(|desk| desk.hold_volumes(instance, None).ok())
                .unwrap_or_default();
            titles.push(AskedTitle {
                instance,
                title: view.title,
                volumes,
                fee: None,
                items: items
                    .into_iter()
                    .filter_map(|item| {
                        let label = item_label(t, &codes, &item);
                        item.barcode.map(|barcode| Copy {
                            id: item.id,
                            barcode,
                            label,
                        })
                    })
                    .collect(),
            });
        }
        Ok::<_, elzevir_app::catalog::CatalogReadError>(titles)
    })
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or(StatusCode::SERVICE_UNAVAILABLE)
}

/// Who the holds are for.
pub(crate) enum For {
    /// This patron.
    One(PatronId),
    /// Nobody yet: the operator picks one of these.
    Pick(Vec<PatronPick>),
    /// Nobody, and why.
    Nobody(&'static str),
}

/// Finds the patron: the one picked among those the same words found, the one whose card
/// number was typed, or the ones found, for the operator to pick. A name never chooses by
/// itself, even when it finds one patron only. A patron `actor` does not see is answered as
/// nobody, also when a page kept from before names them
/// (docs/specs/operations/staff-profiles.md, item 42b).
pub(crate) fn patron_of(
    patrons: &dyn PatronDesk,
    actor: StaffId,
    typed: &Typed,
) -> Result<For, PatronDeskError> {
    if let Some(picked) = typed
        .picked
        .filter(|_| typed.patron.is_empty() || typed.patron == typed.found_by)
    {
        let found = patrons.patron(picked)?.is_some();
        return Ok(if found && patrons.out_of_sight(actor, picked)?.is_none() {
            For::One(picked)
        } else {
            For::Nobody("title-holds-patron-unknown")
        });
    }
    let Some(query) = PatronQuery::parse(&typed.patron) else {
        return Ok(For::Nobody("title-holds-patron-missing"));
    };
    let found = patrons.search(actor, &query)?;
    Ok(match found.as_slice() {
        [] => For::Nobody("title-holds-patron-unknown"),
        [one] if one.cardnumber == typed.patron => For::One(one.id),
        _ => For::Pick(
            found
                .into_iter()
                .map(|row| PatronPick {
                    id: row.id.0,
                    name: full_name(&row.surname, row.first_name.as_deref()),
                    detail: format!("{} · {}", row.cardnumber, row.category_name),
                    chosen: false,
                })
                .collect(),
        ),
    })
}

/// The patron being served at this session, to be picked without typing, while the account
/// sees them.
pub(crate) async fn served(
    session: &ActiveSession,
    patrons: Arc<dyn PatronDesk>,
) -> Vec<PatronPick> {
    let Some(serving) = session.serving else {
        return Vec::new();
    };
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || match patrons.out_of_sight(actor, serving)? {
        Some(_) => Ok(None),
        None => patrons.patron(serving),
    })
    .await;
    let Ok(Ok(Some(patron))) = read else {
        return Vec::new();
    };
    vec![PatronPick {
        id: patron.id.0,
        name: full_name(&patron.fields.surname, patron.fields.first_name.as_deref()),
        detail: patron.fields.cardnumber,
        chosen: true,
    }]
}

/// What a page shows besides the titles.
#[derive(Default)]
struct Shown {
    notices: Vec<Notice>,
    picks: Vec<PatronPick>,
    /// The Items of the only title, when it has more than one.
    items: Vec<HoldItemChoice>,
    /// Its volumes, when it has some.
    volumes: Vec<HoldVolume>,
    /// The patron whose holds were placed.
    held_for: Option<PatronId>,
}

impl Shown {
    /// The one patron found, when nothing refuses the hold yet; what the page says otherwise.
    fn held_by(&mut self, t: &I18n, found: For) -> Option<PatronId> {
        match found {
            For::One(patron) if self.notices.is_empty() => Some(patron),
            For::One(_) => None,
            For::Pick(picks) => {
                self.picks = picks;
                self.notices.push(refused(t.get("title-holds-pick")));
                None
            }
            For::Nobody(why) => {
                self.notices.push(refused(t.get(why)));
                None
            }
        }
    }
}

/// The page for `titles`.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    policy: &CirculationPolicy,
    (titles, shown): (Vec<HoldTitle>, Shown),
    typed: Typed,
) -> Response {
    let t = &state.inner.i18n;
    let of_item = pickup_of_item(policy.default_pickup().value);
    // A form that came back keeps the branch it named.
    let named = typed.pickup.parse().ok().map(BranchId);
    let at = desk_at(state, session, named).await;
    let pickups = match pickups(state, at).await {
        Ok(pickups) => pickups,
        Err(response) => return response,
    };
    let others = (true, !shown.items.is_empty());
    let asked = typed.volume.unwrap_or(VolumeAsked::Nothing);
    let volumes = hold_volume_form::choices(t, &shown.volumes, others, asked);
    crate::patron_login::no_store(render(&StaffTitleHolds {
        t,
        csrf: &session.csrf,
        send: sending(&typed.send),
        titles,
        notices: shown.notices,
        record_url: shown
            .held_for
            .map(|patron| format!("/equipe/leitores/{}?secao=reservas", patron.0)),
        found_by: typed.patron.clone(),
        patron: typed.patron,
        picks: shown.picks,
        items: shown.items,
        volumes,
        several_items: policy.several_items().value,
        pickup_of_item: of_item.map(|(value, name)| (value, t.get(name))),
        from_item: named.is_none() && of_item.is_some(),
        pickups,
        may_start_later: policy.holds_for_later_day().value,
        first_day: typed.first,
        last_day: typed.last,
        note: typed.note,
    }))
}

/// The Items of the only title of `titles`, with the ones `chosen`: nothing to choose with
/// several titles, or with one Item only.
fn choosable(titles: &[AskedTitle], chosen: &[ItemId]) -> Vec<HoldItemChoice> {
    let [title] = titles else { return Vec::new() };
    if title.items.len() < 2 {
        return Vec::new();
    }
    let choice = |item: &Copy| HoldItemChoice {
        id: item.id.0,
        label: item.label.clone(),
        chosen: chosen.contains(&item.id),
        why: None,
    };
    title.items.iter().map(choice).collect()
}

/// The volumes of the only title of `titles`.
fn volumes_of(titles: &[AskedTitle]) -> Vec<HoldVolume> {
    match titles {
        [title] => title.volumes.clone(),
        _ => Vec::new(),
    }
}

/// Why the library takes no hold on so many titles at once, when it does not.
fn too_many(state: &AppState, policy: &CirculationPolicy, titles: usize) -> Option<Notice> {
    let t = &state.inner.i18n;
    if titles > 1 && !policy.several_titles().value {
        return Some(refused(t.get("title-holds-one-at-a-time")));
    }
    let most = u64::try_from(MAX_ADDING).unwrap_or(u64::MAX);
    (titles > MAX_ADDING).then(|| refused(t.get_numbers("title-holds-too-many", &[("most", most)])))
}

/// `GET /equipe/circulacao/reservar`: the titles selected, who they are for and what the
/// holds ask for; after the holds were placed (`feitas`), how many.
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let (session, patrons, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !session.identity.can(Permission::Holds) {
        return crate::refusal::lacks(&[Permission::Holds]);
    }
    let number = |wanted: &str| -> Option<u32> {
        let (_, value) = pairs.iter().find(|(name, _)| name == wanted)?;
        value.parse().ok()
    };
    let mut shown = Shown::default();
    if let (Some(placed), Some(patron)) = (number("feitas"), number("leitor")) {
        shown.held_for = Some(PatronId(i64::from(patron)));
        let count = [("count", u64::from(placed))];
        shown.notices.push(ok(state
            .inner
            .i18n
            .get_numbers("title-holds-placed", &count)));
        if let Some(charged) = number("tarifa").filter(|cents| *cents > 0) {
            let t = &state.inner.i18n;
            let charged = (HoldFeeDue::Now, Money(i64::from(charged)));
            shown.notices.push(ok(hold_fee_texts::placed(t, charged)));
        }
    }
    choose(&state, (session, patrons, loans), &pairs, shown).await
}

/// Says on each title what a hold costs the patron.
async fn tell_fees(
    state: &AppState,
    loans: Arc<dyn LoanDesk>,
    patron: PatronId,
    titles: &mut [AskedTitle],
) {
    let instances: Vec<InstanceId> = titles.iter().map(|title| title.instance).collect();
    let (worker, today) = (state.clone(), now(state).date());
    let read = tokio::task::spawn_blocking(move || {
        let who = (Reader::Staff, patron, today);
        hold_fee_texts::of_titles(&worker.inner.i18n, &*loans, who, &instances)
    });
    // The fee is told again with the answer to the hold.
    let fees = read.await.unwrap_or_default();
    for (title, fee) in titles.iter_mut().zip(fees) {
        title.fee = fee;
    }
}

/// The holds placed by one request.
#[derive(Clone, Copy)]
struct Done {
    holds: usize,
    /// The fees charged as they were placed.
    charged: Money,
}

impl Done {
    const NONE: Self = Self {
        holds: 0,
        charged: Money(0),
    };

    /// One more hold, with its fee.
    const fn and(self, fee: Option<(HoldFeeDue, Money)>) -> Self {
        let now = match fee {
            Some((HoldFeeDue::Now, Money(cents))) => cents,
            Some((HoldFeeDue::AtPickup, _)) | None => 0,
        };
        Self {
            holds: self.holds + 1,
            charged: Money(self.charged.0 + now),
        }
    }
}

/// The page to choose the patron for the titles of `pairs`.
async fn choose(
    state: &AppState,
    (session, patrons, loans): (ActiveSession, Arc<dyn PatronDesk>, Arc<dyn LoanDesk>),
    pairs: &[(String, String)],
    mut shown: Shown,
) -> Response {
    let read = async {
        let policy = crate::policy_in_force::read(state).await?;
        let titles = titles(state, asked(state, pairs).await?).await?;
        Ok::<_, StatusCode>((policy, titles))
    };
    let (policy, mut titles) = match read.await {
        Ok(read) => read,
        Err(status) => return status.into_response(),
    };
    if let Some(notice) = too_many(state, &policy, titles.len()) {
        shown.notices.push(notice);
        titles.clear();
    }
    let refusal = shown.notices.iter().any(|notice| notice.refused);
    if !titles.is_empty() {
        shown.picks = served(&session, patrons).await;
        if let [patron] = shown.picks.as_slice() {
            tell_fees(state, loans, PatronId(patron.id), &mut titles).await;
        }
        shown.items = choosable(&titles, &[]);
        shown.volumes = volumes_of(&titles);
    }
    let titles = titles.into_iter().map(|title| title.shown(None)).collect();
    let mut answer = page(state, &session, &policy, (titles, shown), Typed::default()).await;
    if refusal && answer.status() == StatusCode::OK {
        *answer.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    answer
}

/// The patron the form means, when it is one and nothing else is refused; what is missing
/// joins `shown`.
async fn one_patron(
    t: &I18n,
    (patrons, actor): (Arc<dyn PatronDesk>, StaffId),
    typed: Typed,
    shown: &mut Shown,
) -> Result<(Option<PatronId>, Typed), Box<Response>> {
    let find = move || (patron_of(&*patrons, actor, &typed), typed);
    let (found, typed) = match tokio::task::spawn_blocking(find).await {
        Ok((Ok(found), typed)) => (found, typed),
        Ok((Err(error), _)) => return Err(Box::new(crate::patrons::failed(&error))),
        Err(_) => return Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    };
    Ok((shown.held_by(t, found), typed))
}

/// Why the form of one title in volumes is refused, when it says no volume; the Items chosen
/// count only when the form says so (docs/specs/circulation/volume-holds.md, item 4).
fn volume_missing(titles: &[AskedTitle], typed: &mut Typed) -> Option<&'static str> {
    let [title] = titles else { return None };
    match typed.volume {
        None | Some(VolumeAsked::Nothing) if !title.volumes.is_empty() => {
            return Some("hold-volume-choose");
        }
        Some(VolumeAsked::Items) if typed.items.is_empty() => {
            return Some("opac-hold-items-choose");
        }
        Some(VolumeAsked::Any | VolumeAsked::OfItem(_)) => typed.items.clear(),
        _ => {}
    }
    None
}

/// `POST /equipe/circulacao/reservar`: one record-level hold on each title for the patron,
/// in order. Without `op=place` it is the page itself, for a form of titles that posts.
///
/// Koha: `reserve/placerequest.pl` with several `biblionumber`s
async fn place(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, patrons, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !session.identity.can(Permission::Holds) {
        return crate::refusal::lacks(&[Permission::Holds]);
    }
    let named = |wanted: &str| pairs.iter().find(|(name, _)| name == wanted);
    if !named("csrf").is_some_and(|(_, token)| tokens_match(&session.csrf, token)) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if named("op").is_none_or(|(_, op)| op != "place") {
        return choose(&state, (session, patrons, loans), &pairs, Shown::default()).await;
    }
    let read = async {
        let policy = crate::policy_in_force::read(&state).await?;
        let titles = titles(&state, asked(&state, &pairs).await?).await?;
        Ok::<_, StatusCode>((policy, titles))
    };
    let (policy, titles) = match read.await {
        Ok(read) => read,
        Err(status) => return status.into_response(),
    };
    let mut typed = Typed::read(&pairs);
    let (Some(days), Some(pickup)) = (typed.days(), Pickup::read(&typed.pickup)) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    let t = &state.inner.i18n;
    let mut shown = Shown::default();
    shown
        .notices
        .extend(too_many(&state, &policy, titles.len()));
    if let Some(why) = volume_missing(&titles, &mut typed) {
        shown.notices.push(refused(t.get(why)));
    }
    shown.volumes = volumes_of(&titles);
    let by = (patrons, session.identity.id);
    let (patron, typed) = match one_patron(t, by, typed, &mut shown).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    // One title with Items chosen places a hold on each of them.
    let on_items = titles.len() == 1 && !typed.items.is_empty();
    if typed.items.len() > 1 && !(on_items && policy.several_items().value) {
        return (StatusCode::BAD_REQUEST, "one item at a time").into_response();
    }
    let mut items = choosable(&titles, &typed.items);
    let Some(patron) = patron else {
        shown.items = items;
        let titles = titles.into_iter().map(|title| title.shown(None)).collect();
        return unplaced(&state, &session, &policy, (titles, shown), typed).await;
    };
    let desk = desk_at(&state, &session, None).await;
    let wanted = Wanted {
        patron,
        pickup,
        days,
        note: typed.note.clone(),
        desk,
        send: SendId::parse(&typed.send),
    };
    let by = (&session, &loans);
    let several = titles.len() > 1;
    let (mut left, mut done) = (Vec::new(), Done::NONE);
    for title in titles {
        if on_items {
            done = on_each_item(&state, by, &wanted, (&title, &typed.items), &mut items).await;
            if done.holds < typed.items.len() {
                left.push(title.shown(None));
            }
            continue;
        }
        if several && !title.volumes.is_empty() {
            left.push(title.shown(Some(t.get("hold-volume-one-by-one"))));
            continue;
        }
        let (through, level) = title.through(typed.volume);
        match placed(&state, by, &wanted, (through, level)).await {
            Ok(fee) => done = done.and(fee),
            Err(why) => left.push(title.shown(Some(why))),
        }
    }
    if left.is_empty() {
        return all_placed(&done, patron);
    }
    let numbers = [("count", u64::try_from(done.holds).unwrap_or(u64::MAX))];
    let said = if on_items {
        shown.items = items;
        "opac-hold-items-placed"
    } else {
        "title-holds-some"
    };
    shown.notices.push(refused(t.get_numbers(said, &numbers)));
    if done.charged.0 > 0 {
        let charged = (HoldFeeDue::Now, done.charged);
        shown.notices.push(ok(hold_fee_texts::placed(t, charged)));
    }
    shown.held_for = Some(patron);
    unplaced(&state, &session, &policy, (left, shown), typed).await
}

/// The page of the choice again, which says what was placed for `patron`.
fn all_placed(done: &Done, patron: PatronId) -> Response {
    let (holds, charged) = (done.holds, done.charged.0);
    let address = format!(
        "{HOLDING}?feitas={holds}&tarifa={charged}&leitor={}",
        patron.0
    );
    Redirect::to(&address).into_response()
}

/// The page again, with what was typed, after a refusal.
async fn unplaced(
    state: &AppState,
    session: &ActiveSession,
    policy: &CirculationPolicy,
    shown: (Vec<HoldTitle>, Shown),
    typed: Typed,
) -> Response {
    let mut answer = page(state, session, policy, shown, typed).await;
    if answer.status() == StatusCode::OK {
        *answer.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    answer
}

/// What is wanted of every title.
struct Wanted {
    patron: PatronId,
    pickup: Pickup,
    days: (Option<Date>, Option<Date>),
    note: String,
    desk: Option<BranchId>,
    send: Option<SendId>,
}

/// One Item-level hold on each Item `chosen` of `title`, in order; what was placed. The
/// Items held leave `items`, and the others stay chosen, each with why.
///
/// Koha: `reserve/placerequest.pl` with several `checkitem`
async fn on_each_item(
    state: &AppState,
    by: (&ActiveSession, &Arc<dyn LoanDesk>),
    wanted: &Wanted,
    (title, chosen): (&AskedTitle, &[ItemId]),
    items: &mut Vec<HoldItemChoice>,
) -> Done {
    let mut done = Done::NONE;
    for id in chosen {
        let through = title.items.iter().find(|item| item.id == *id);
        let through = through.map(|item| item.barcode.clone());
        match placed(state, by, wanted, (through, HoldLevel::Item)).await {
            Ok(fee) => {
                done = done.and(fee);
                items.retain(|item| item.id != id.0);
            }
            Err(why) => {
                if let Some(item) = items.iter_mut().find(|item| item.id == id.0) {
                    item.why = Some(why);
                }
            }
        }
    }
    done
}

/// Places one hold through the barcode given and gives its fee, or says why not; a title without an Item to
/// name it by takes none.
async fn placed(
    state: &AppState,
    (session, loans): (&ActiveSession, &Arc<dyn LoanDesk>),
    wanted: &Wanted,
    (barcode, level): (Option<String>, HoldLevel),
) -> Result<Option<(HoldFeeDue, Money)>, String> {
    let t = &state.inner.i18n;
    let Some(barcode) = barcode else {
        return Err(t.get("title-holds-no-item"));
    };
    let Ok(pickup) = wanted.pickup.branch(state, &barcode, wanted.desk).await else {
        return Err(t.get("circulation-busy"));
    };
    let (from, until) = wanted.days;
    let command = CirculationCommand::PlaceHold(
        HoldRequest {
            exception: None,
            patron: wanted.patron,
            barcode,
            level,
            pickup,
            from,
            until,
            note: Some(wanted.note.clone()),
            at: now(state),
            by_patron: false,
            send: None,
        }
        .sent_by(wanted.send.as_ref()),
    );
    let (actor, loans) = (session.identity.id, Arc::clone(loans));
    match tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await {
        Ok(Ok(CirculationOutput::HoldPlaced(placed))) => Ok(placed.fee),
        // The same form sent twice: the hold is already there, with its fee.
        Ok(
            Ok(_)
            | Err(CirculationDeskError::Refused(CirculationRefusal::Hold(HoldRefused::AlreadySent))),
        ) => Ok(None),
        Ok(Err(CirculationDeskError::Refused(refusal))) => {
            let said: Vec<String> = refusal_notices(t, &refusal)
                .into_iter()
                .map(|notice| notice.text)
                .collect();
            Err(said.join(" "))
        }
        Ok(Err(CirculationDeskError::Busy | CirculationDeskError::Unavailable(_))) | Err(_) => {
            Err(t.get("circulation-busy"))
        }
    }
}
