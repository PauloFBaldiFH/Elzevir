// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff form of a serial subscription, new or stored, and the choice of the Instance
//! of a new one (docs/specs/serials/subscriptions.md, item 23).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::{CodeLists, Place};
use elzevir_app::serials::{Frequency, Pattern, SerialSettings};
use elzevir_app::staff::Permission;
use elzevir_app::subscriptions::{
    HistorySettings, InstanceHeading, Subscription, SubscriptionCommand, SubscriptionDraft,
    SubscriptionId, SubscriptionLanguage, SubscriptionOutput, SubscriptionRefusal, Subscriptions,
    SubscriptionsError,
};
use elzevir_app::vendors::{VendorId, VendorLine};
use elzevir_domain::catalog::{BranchId, CollectionId, InstanceId, PolicyId, SublocationId};
use elzevir_domain::serial::RowState;
use elzevir_domain::serial::frequency::{Count, FrequencyRule, TimeUnit};
use elzevir_domain::serial::history::MAX_ISSUE_COUNT;
use elzevir_domain::serial::numbering::Slot;
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::{
    LengthUnit, MAX_IRREGULAR, TermsForm, TermsRefusal, starting_values,
};
use elzevir_domain::subscription_copy::LeftEmpty;
use elzevir_web_templates::{
    ChoiceGroup, ContentChoice, I18n, StaffSubscriptionForm, StaffSubscriptionPick,
    SubscriptionChoice, SubscriptionCounter, SubscriptionInstance,
};
use jiff::civil::Date;
use serde::Deserialize;

mod preview;

use super::frequencies::frequency_name;
use super::patterns::{pattern_name, today};
use super::subscriptions::LIST;
use crate::move_search;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The address of a new subscription.
const NEW: &str = "/equipe/periodicos/assinaturas/nova";

/// Instances the choice lists at most (item 23.2).
const CHOICES: usize = 10;

/// Most characters of the Instance search.
const MAX_SEARCH_CHARS: usize = 200;

/// Irregular positions read: one more than the rules allow, so that too many are still
/// refused (item 3.6) without reading an endless list.
const IRREGULAR_READ: usize = MAX_IRREGULAR + 1;

/// A new subscription's length, in issues (item 23.7).
const DEFAULT_LENGTH: &str = "12";

/// The ports the form uses.
#[derive(Clone)]
struct Ports {
    subscriptions: Arc<dyn Subscriptions>,
    settings: Arc<dyn SerialSettings>,
}

/// Whether the operator may edit subscriptions, as `authorize` checks it for the edit
/// form; the history form asks for the same permission.
pub(crate) fn edits_subscriptions(state: &AppState, session: &ActiveSession) -> bool {
    state.subscriptions.is_some()
        && state.serials.is_some()
        && session.identity.can(Permission::EditSubscriptions)
}

/// The signed-in staff member with `permission`, with the ports, or the answer that ends
/// the request (items 23.2 and 23.3).
fn authorize(
    state: &AppState,
    headers: &HeaderMap,
    permission: Permission,
) -> Result<(ActiveSession, Ports), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let (Some(subscriptions), Some(settings)) =
        (state.subscriptions.clone(), state.serials.clone())
    else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(permission) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((
        session,
        Ports {
            subscriptions,
            settings,
        },
    ))
}

/// The history settings as typed (history-and-alerts.md, items 2 and 5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct HistoryFields {
    /// Whether the history is kept by hand.
    manual: bool,
    /// Whether patrons may ask for new-issue alerts (history-and-alerts.md, item 18).
    alerts: bool,
    /// The counts of latest issues, as typed.
    staff_count: String,
    opac_count: String,
}

/// The form as typed: every field as text, so that a refused form comes back as it was.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Fields {
    csrf: String,
    row_version: i64,
    instance: String,
    /// The subscription a new one was copied from (item 23.11); empty when none.
    copied_from: String,
    branch: String,
    sublocation: String,
    collection: String,
    adds_items: bool,
    item_policy: String,
    previous_policy: String,
    vendor: String,
    call_number: String,
    note: String,
    staff_note: String,
    history: HistoryFields,
    frequency: String,
    pattern: String,
    counters_for: String,
    language: String,
    values: [String; 3],
    inner: [String; 3],
    first_issue: String,
    start: String,
    length: String,
    length_unit: String,
    end: String,
    grace_days: String,
    irregular: Vec<String>,
    skip_numbers: bool,
    expected_on: String,
    /// Whether the form only asks for its preview again (item 12), not to be saved.
    preview_only: bool,
    /// The weekday boxes ticked, 0 for Sunday (item 9).
    weekdays: BTreeSet<u8>,
    /// The weekday boxes that were ticked when the form was drawn.
    weekdays_was: BTreeSet<u8>,
}

fn slot_name(slot: Slot) -> &'static str {
    match slot {
        Slot::X => "x",
        Slot::Y => "y",
        Slot::Z => "z",
    }
}

fn shown_date(date: Option<Date>) -> String {
    date.map(|date| date.to_string()).unwrap_or_default()
}

fn shown_count(count: Option<u8>) -> String {
    count.map(|count| count.to_string()).unwrap_or_default()
}

/// A count of latest issues as typed: none when empty, `Err` when it is not 1 to
/// [`MAX_ISSUE_COUNT`] (history-and-alerts.md, item 5).
fn count_of(text: &str) -> Result<Option<u8>, ()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    match text.parse::<u8>() {
        Ok(count) if (1..=MAX_ISSUE_COUNT).contains(&count) => Ok(Some(count)),
        _ => Err(()),
    }
}

pub(super) fn length_fields(length: Option<Length>) -> (String, &'static str) {
    match length {
        Some(Length::Issues(count)) => (count.to_string(), "issues"),
        Some(Length::Weeks(count)) => (count.to_string(), "weeks"),
        Some(Length::Months(count)) => (count.to_string(), "months"),
        None => (String::new(), "issues"),
    }
}

impl Fields {
    /// The posted pairs; a repeated `irregular` keeps every position.
    fn read(pairs: Vec<(String, String)>) -> Self {
        let mut fields = Self::default();
        for (name, value) in pairs {
            let slot = |prefix: &str| {
                name.strip_prefix(prefix).and_then(|rest| match rest {
                    "x" => Some(Slot::X),
                    "y" => Some(Slot::Y),
                    "z" => Some(Slot::Z),
                    _ => None,
                })
            };
            if let Some(slot) = slot("value_") {
                *at_mut(&mut fields.values, slot) = value;
                continue;
            }
            if let Some(slot) = slot("inner_") {
                *at_mut(&mut fields.inner, slot) = value;
                continue;
            }
            match name.as_str() {
                "csrf" => fields.csrf = value,
                "row_version" => fields.row_version = value.trim().parse().unwrap_or(0),
                "instance" => fields.instance = value,
                "copied_from" => fields.copied_from = value,
                "branch" => fields.branch = value,
                "sublocation" => fields.sublocation = value,
                "collection" => fields.collection = value,
                "adds_items" => fields.adds_items = true,
                "item_policy" => fields.item_policy = value,
                "previous_policy" => fields.previous_policy = value,
                "vendor" => fields.vendor = value,
                "call_number" => fields.call_number = value,
                "note" => fields.note = value,
                "staff_note" => fields.staff_note = value,
                "manual_history" => fields.history.manual = true,
                "offers_alerts" => fields.history.alerts = true,
                "staff_issue_count" => fields.history.staff_count = value,
                "opac_issue_count" => fields.history.opac_count = value,
                "frequency" => fields.frequency = value,
                "pattern" => fields.pattern = value,
                "counters_for" => fields.counters_for = value,
                "language" => fields.language = value,
                "first_issue" => fields.first_issue = value,
                "start" => fields.start = value,
                "length" => fields.length = value,
                "length_unit" => fields.length_unit = value,
                "end" => fields.end = value,
                "grace_days" => fields.grace_days = value,
                "irregular" if fields.irregular.len() < IRREGULAR_READ => {
                    fields.irregular.push(value);
                }
                "skip_numbers" => fields.skip_numbers = true,
                "expected_on" => fields.expected_on = value,
                "intent" => fields.preview_only = value == "preview",
                "weekday" => fields.weekdays.extend(weekday_of_text(&value)),
                "weekday_was" => fields.weekdays_was.extend(weekday_of_text(&value)),
                // Unknown names are ignored: they change nothing.
                _ => {}
            }
        }
        fields
    }

    /// A new subscription of `instance`: today's dates and a year of a monthly serial
    /// (item 23.7).
    fn blank(instance: InstanceId, today: Date) -> Self {
        Self {
            instance: instance.0.to_string(),
            first_issue: today.to_string(),
            start: today.to_string(),
            length: DEFAULT_LENGTH.to_owned(),
            length_unit: "issues".to_owned(),
            grace_days: "0".to_owned(),
            ..Self::default()
        }
    }

    /// The fields of a stored subscription.
    fn of(subscription: &Subscription) -> Self {
        let draft = &subscription.draft;
        let terms = &draft.terms;
        let (length, unit) = length_fields(terms.length);
        Self {
            row_version: subscription.row_version,
            instance: draft.instance.0.to_string(),
            branch: draft.branch.0.to_string(),
            sublocation: draft
                .sublocation
                .map(|id| id.0.to_string())
                .unwrap_or_default(),
            collection: draft
                .collection
                .map(|id| id.0.to_string())
                .unwrap_or_default(),
            adds_items: draft.adds_items,
            item_policy: draft
                .item_policy
                .map(|id| id.0.to_string())
                .unwrap_or_default(),
            previous_policy: draft
                .previous_policy
                .map(|id| id.0.to_string())
                .unwrap_or_default(),
            vendor: draft.vendor.map(|id| id.0.to_string()).unwrap_or_default(),
            call_number: terms.call_number.clone().unwrap_or_default(),
            note: terms.note.clone().unwrap_or_default(),
            staff_note: terms.staff_note.clone().unwrap_or_default(),
            history: HistoryFields {
                manual: draft.history.manual,
                alerts: draft.history.offers_alerts,
                staff_count: shown_count(draft.history.staff_count),
                opac_count: shown_count(draft.history.opac_count),
            },
            frequency: draft.frequency.0.to_string(),
            pattern: draft.pattern.0.to_string(),
            counters_for: draft.pattern.0.to_string(),
            language: draft
                .language
                .map(|language| language.tag().to_owned())
                .unwrap_or_default(),
            values: terms.values.map(|value| value.to_string()),
            inner: terms.inner.map(|value| value.to_string()),
            first_issue: terms.first_issue.to_string(),
            start: terms.start.to_string(),
            length,
            length_unit: unit.to_owned(),
            end: shown_date(terms.typed_end),
            grace_days: terms.grace_days.to_string(),
            irregular: terms.irregular.iter().map(ToString::to_string).collect(),
            skip_numbers: terms.skip_numbers,
            expected_on: shown_date(subscription.expected.and_then(|issue| issue.planned)),
            ..Self::default()
        }
    }

    /// A new subscription of `instance` with what `subscription` says, but for the fields the
    /// library leaves empty (item 23.11).
    ///
    /// Koha: `serials/subscription-add.pl`, `op=dup`
    fn copy_of(subscription: &Subscription, instance: InstanceId, empty: LeftEmpty) -> Self {
        let mut fields = Self {
            row_version: 0,
            instance: instance.0.to_string(),
            copied_from: subscription.id.0.to_string(),
            expected_on: String::new(),
            ..Self::of(subscription)
        };
        for name in empty.names() {
            fields.clear(name);
        }
        fields
    }

    /// Empties the field that the library's choice calls `name`.
    fn clear(&mut self, name: &str) {
        let field = match name {
            "branch" => &mut self.branch,
            "sublocation" => &mut self.sublocation,
            "collection" => &mut self.collection,
            "item_policy" => &mut self.item_policy,
            "previous_policy" => &mut self.previous_policy,
            "vendor" => &mut self.vendor,
            "call_number" => &mut self.call_number,
            "note" => &mut self.note,
            "staff_note" => &mut self.staff_note,
            "staff_issue_count" => &mut self.history.staff_count,
            "opac_issue_count" => &mut self.history.opac_count,
            "frequency" => {
                // The positions that do not come out are the frequency's.
                self.irregular.clear();
                &mut self.frequency
            }
            "pattern" => &mut self.pattern,
            // The form then takes the pattern's own starting values.
            "counters" => &mut self.counters_for,
            "language" => &mut self.language,
            "first_issue" => &mut self.first_issue,
            "start" => &mut self.start,
            "length" => &mut self.length,
            "end" => &mut self.end,
            "grace_days" => &mut self.grace_days,
            "offers_alerts" => {
                self.history.alerts = false;
                return;
            }
            // The Instance is chosen before the form opens.
            _ => return,
        };
        field.clear();
    }

    fn length_unit(&self) -> LengthUnit {
        length_unit_of(&self.length_unit)
    }
}

/// A weekday box's value, 0 (Sunday) to 6.
fn weekday_of_text(text: &str) -> Option<u8> {
    text.trim().parse().ok().filter(|day| *day < 7)
}

fn id_of(text: &str) -> Option<i64> {
    text.trim().parse().ok().filter(|id| *id > 0)
}

/// What a length counts, by the value of its menu; issues unless weeks or months.
pub(super) fn length_unit_of(value: &str) -> LengthUnit {
    match value {
        "weeks" => LengthUnit::Weeks,
        "months" => LengthUnit::Months,
        _ => LengthUnit::Issues,
    }
}

pub(super) fn date_of(text: &str) -> Option<Date> {
    text.trim().parse().ok()
}

/// A number typed, or `invalid` when it is not one; `empty` when nothing was typed.
pub(super) fn number_of(text: &str, empty: i64, invalid: i64) -> i64 {
    let text = text.trim();
    if text.is_empty() {
        empty
    } else {
        text.parse().unwrap_or(invalid)
    }
}

/// The counters' starting values and counted issues: as typed when the fields are the
/// chosen pattern's, otherwise the pattern's starting values (items 5 and 23.5).
fn counters(fields: &Fields, pattern: &Pattern) -> ([i64; 3], [i64; 3]) {
    let defaults = starting_values(&pattern.pattern);
    if fields.counters_for.trim() != pattern.id.0.to_string() {
        return (defaults, [0; 3]);
    }
    let has = |slot: Slot| pattern.pattern.counter(slot).is_some();
    // An out-of-range number is refused by the rules (item 3.7).
    let values = Slot::ALL.map(|slot| {
        let default = *at(&defaults, slot);
        if has(slot) {
            number_of(at(&fields.values, slot), default, i64::MAX)
        } else {
            default
        }
    });
    let inner = Slot::ALL.map(|slot| {
        if has(slot) {
            number_of(at(&fields.inner, slot), 0, -1)
        } else {
            0
        }
    });
    (values, inner)
}

/// The value of `slot` in a counters' array.
const fn at<T>(array: &[T; 3], slot: Slot) -> &T {
    let [x, y, z] = array;
    match slot {
        Slot::X => x,
        Slot::Y => y,
        Slot::Z => z,
    }
}

/// The value of `slot` in a counters' array, to change it.
fn at_mut<T>(array: &mut [T; 3], slot: Slot) -> &mut T {
    let [x, y, z] = array;
    match slot {
        Slot::X => x,
        Slot::Y => y,
        Slot::Z => z,
    }
}

/// Where a refusal of the rules shows.
const fn terms_field(refusal: TermsRefusal) -> &'static str {
    match refusal {
        TermsRefusal::NoFirstIssue => "first_issue",
        TermsRefusal::NoStart => "start",
        TermsRefusal::NoLengthOrEnd
        | TermsRefusal::BadLength
        | TermsRefusal::IrregularNeedsIssues => "length",
        TermsRefusal::EndBeforeStart => "end",
        TermsRefusal::BadGracePeriod => "grace_days",
        TermsRefusal::BadIrregular => "form",
        TermsRefusal::BadCounter(_) => "counters",
        TermsRefusal::CallNumberTooLong => "call_number",
        TermsRefusal::NoteTooLong => "note",
        TermsRefusal::StaffNoteTooLong => "staff_note",
    }
}

/// Where a refusal of the store shows.
const fn stored_field(refusal: SubscriptionRefusal) -> &'static str {
    match refusal {
        SubscriptionRefusal::UnknownBranch | SubscriptionRefusal::OtherBranch => "branch",
        SubscriptionRefusal::SublocationOfAnotherBranch => "sublocation",
        SubscriptionRefusal::CollectionOfAnotherBranch => "collection",
        SubscriptionRefusal::UnknownPolicy => "item_policy",
        SubscriptionRefusal::UnknownPreviousPolicy => "previous_policy",
        SubscriptionRefusal::UnknownVendor | SubscriptionRefusal::InactiveVendor => "vendor",
        SubscriptionRefusal::UnknownFrequency | SubscriptionRefusal::RetiredFrequency => {
            "frequency"
        }
        SubscriptionRefusal::UnknownPattern | SubscriptionRefusal::RetiredPattern => "pattern",
        SubscriptionRefusal::IrregularNeedsIssues => "length",
        SubscriptionRefusal::Unknown
        | SubscriptionRefusal::Stale
        | SubscriptionRefusal::UnknownInstance
        | SubscriptionRefusal::HasIssues { .. }
        | SubscriptionRefusal::NotSwitched(_)
        | SubscriptionRefusal::BadIssueCount
        | SubscriptionRefusal::History(_)
        | SubscriptionRefusal::Closed
        | SubscriptionRefusal::Renewal(_)
        | SubscriptionRefusal::Suggestion(_)
        | SubscriptionRefusal::BatchSize
        | SubscriptionRefusal::BatchChangesNothing
        | SubscriptionRefusal::UnknownBatch
        | SubscriptionRefusal::BatchDay
        | SubscriptionRefusal::BatchNotWaiting
        | SubscriptionRefusal::BatchUndone
        | SubscriptionRefusal::HistoryStale => "form",
    }
}

/// Refusals by field; `form` holds those of no field.
#[derive(Debug, Default)]
struct Refusals(BTreeMap<&'static str, String>);

impl Refusals {
    fn add(&mut self, field: &'static str, message: String) {
        self.0.entry(field).or_insert(message);
    }
}

/// What the lists offer and the rules read.
struct Settings {
    frequencies: Vec<Frequency>,
    patterns: Vec<Pattern>,
    codes: CodeLists,
    vendors: Vec<VendorLine>,
}

/// The frequency chosen, among those the lists hold.
fn chosen_frequency<'a>(fields: &Fields, settings: &'a Settings) -> Option<&'a Frequency> {
    id_of(&fields.frequency).and_then(|id| settings.frequencies.iter().find(|row| row.id.0 == id))
}

/// The pattern chosen, among those the lists hold.
fn chosen_pattern<'a>(fields: &Fields, settings: &'a Settings) -> Option<&'a Pattern> {
    id_of(&fields.pattern).and_then(|id| settings.patterns.iter().find(|row| row.id.0 == id))
}

/// The terms as typed, for the rules to check (item 3).
fn terms_form(fields: &Fields, values: [i64; 3], inner: [i64; 3]) -> TermsForm {
    let length = (!fields.length.trim().is_empty())
        .then(|| (fields.length_unit(), number_of(&fields.length, 0, 0)));
    TermsForm {
        first_issue: date_of(&fields.first_issue),
        start: date_of(&fields.start),
        length,
        end: date_of(&fields.end),
        grace_days: number_of(&fields.grace_days, 0, -1),
        irregular: fields
            .irregular
            .iter()
            .map(|position| number_of(position, 0, 0))
            .collect::<BTreeSet<_>>(),
        skip_numbers: fields.skip_numbers,
        values,
        inner,
        call_number: Some(fields.call_number.clone()),
        note: Some(fields.note.clone()),
        staff_note: Some(fields.staff_note.clone()),
    }
}

/// The draft the fields give, or every refusal at once (items 3 and 23.8).
fn draft(t: &I18n, fields: &Fields, settings: &Settings) -> Result<SubscriptionDraft, Refusals> {
    let mut refusals = Refusals::default();
    let instance = id_of(&fields.instance).map(InstanceId);
    if instance.is_none() {
        refusals.add(
            "form",
            t.get(SubscriptionRefusal::UnknownInstance.message_key()),
        );
    }
    let branch = id_of(&fields.branch).map(BranchId);
    if branch.is_none() {
        refusals.add(
            "branch",
            t.get(SubscriptionRefusal::UnknownBranch.message_key()),
        );
    }
    let frequency = chosen_frequency(fields, settings);
    if frequency.is_none() {
        refusals.add(
            "frequency",
            t.get(SubscriptionRefusal::UnknownFrequency.message_key()),
        );
    }
    let pattern = chosen_pattern(fields, settings);
    if pattern.is_none() {
        refusals.add(
            "pattern",
            t.get(SubscriptionRefusal::UnknownPattern.message_key()),
        );
    }
    let (values, inner) = pattern.map_or(([0; 3], [0; 3]), |pattern| counters(fields, pattern));
    let form = terms_form(fields, values, inner);
    // Without a frequency only the other rules are checked.
    let rule = frequency.map_or(
        FrequencyRule::OneEvery {
            unit: TimeUnit::Month,
            units: Count::ONE,
        },
        |frequency| frequency.rule,
    );
    let terms = form.check(rule).map_err(|refused| {
        for refusal in refused {
            refusals.add(terms_field(refusal), t.get(refusal.message_key()));
        }
    });
    let history = history_settings(t, fields, &mut refusals);
    match (instance, branch, frequency, pattern, terms) {
        (Some(instance), Some(branch), Some(frequency), Some(pattern), Ok(terms))
            if refusals.0.is_empty() =>
        {
            Ok(SubscriptionDraft {
                instance,
                branch,
                sublocation: id_of(&fields.sublocation).map(SublocationId),
                collection: id_of(&fields.collection).map(CollectionId),
                adds_items: fields.adds_items,
                item_policy: id_of(&fields.item_policy).map(PolicyId),
                previous_policy: id_of(&fields.previous_policy).map(PolicyId),
                vendor: id_of(&fields.vendor).map(VendorId),
                frequency: frequency.id,
                pattern: pattern.id,
                language: SubscriptionLanguage::from_tag(fields.language.trim()),
                terms,
                history,
            })
        }
        _ => Err(refusals),
    }
}

/// The history settings typed, with a refusal beside each count out of range.
fn history_settings(t: &I18n, fields: &Fields, refusals: &mut Refusals) -> HistorySettings {
    let mut count = |field: &'static str, text: &str| {
        count_of(text).unwrap_or_else(|()| {
            refusals.add(
                field,
                t.get(SubscriptionRefusal::BadIssueCount.message_key()),
            );
            None
        })
    };
    HistorySettings {
        manual: fields.history.manual,
        staff_count: count("staff_issue_count", &fields.history.staff_count),
        opac_count: count("opac_issue_count", &fields.history.opac_count),
        offers_alerts: fields.history.alerts,
    }
}

/// The name of a counter the form shows: the pattern's, the factory one, or its place
/// (item 23.5).
fn counter_label(t: &I18n, pattern: &Pattern, slot: Slot) -> String {
    let own = pattern
        .pattern
        .counter(slot)
        .and_then(|counter| counter.label.clone());
    let factory = pattern
        .factory
        .map(|factory| format!("serial-pattern-{}-label-{}", factory.key(), slot_name(slot)))
        .filter(|key| t.has(key))
        .map(|key| t.get(&key));
    own.or(factory).unwrap_or_else(|| {
        t.get_numbers(
            "subscription-form-counter",
            &[("position", u64::try_from(slot.index() + 1).unwrap_or(1))],
        )
    })
}

/// The counters' fields of the chosen pattern, with the values typed or its starting ones.
fn counter_fields(
    t: &I18n,
    fields: &Fields,
    pattern: Option<&Pattern>,
) -> Vec<SubscriptionCounter> {
    let Some(pattern) = pattern else {
        return Vec::new();
    };
    let (values, inner) = counters(fields, pattern);
    let typed = fields.counters_for.trim() == pattern.id.0.to_string();
    Slot::ALL
        .into_iter()
        .filter_map(|slot| {
            let counter = pattern.pattern.counter(slot)?;
            let shown = |typed_text: &String, value: i64| {
                if typed {
                    typed_text.clone()
                } else {
                    value.to_string()
                }
            };
            Some(SubscriptionCounter {
                slot: slot_name(slot),
                label: counter_label(t, pattern, slot),
                value: shown(at(&fields.values, slot), *at(&values, slot)),
                inner: (counter.every > 1).then(|| {
                    (
                        t.get_numbers(
                            "subscription-form-inner",
                            &[("every", counter.every.unsigned_abs())],
                        ),
                        shown(at(&fields.inner, slot), *at(&inner, slot)),
                    )
                }),
            })
        })
        .collect()
}

fn choice(value: String, label: String, selected: bool) -> ContentChoice {
    ContentChoice {
        value,
        label,
        selected,
    }
}

/// The vendors offered: the active ones, and the one chosen, marked when inactive
/// (docs/specs/acquisitions/vendors.md, item 11).
fn vendors(t: &I18n, vendors: &[VendorLine], chosen: &str) -> Vec<ContentChoice> {
    vendors
        .iter()
        .filter_map(|vendor| {
            let value = vendor.id.0.to_string();
            let selected = value == chosen.trim();
            if vendor.active {
                Some(choice(value, vendor.name.clone(), selected))
            } else if selected {
                let label = t.get_texts(
                    "subscription-page-vendor-inactive",
                    &[("name", &vendor.name)],
                );
                Some(choice(value, label, true))
            } else {
                None
            }
        })
        .collect()
}

/// The rows offered: in use, or the one already chosen (item 23.4).
fn offered<T>(
    rows: &[T],
    chosen: &str,
    id: impl Fn(&T) -> i64,
    state: impl Fn(&T) -> RowState,
    name: impl Fn(&T) -> String,
) -> Vec<ContentChoice> {
    rows.iter()
        .filter(|row| state(row) == RowState::InUse || id(row).to_string() == chosen.trim())
        .map(|row| {
            let value = id(row).to_string();
            let selected = value == chosen.trim();
            choice(value, name(row), selected)
        })
        .collect()
}

/// `places` under their branches' names, in the branches' order.
pub(crate) fn grouped<Id: Copy>(
    codes: &CodeLists,
    places: &[Place<Id>],
    chosen: &str,
    id: impl Fn(Id) -> i64,
) -> Vec<ChoiceGroup> {
    codes
        .branches
        .iter()
        .filter_map(|branch| {
            let choices: Vec<_> = places
                .iter()
                .filter(|place| place.branch == branch.id)
                .map(|place| {
                    let value = id(place.id).to_string();
                    let selected = value == chosen.trim();
                    choice(value, place.name.clone(), selected)
                })
                .collect();
            (!choices.is_empty()).then(|| ChoiceGroup {
                label: branch.name.clone(),
                choices,
            })
        })
        .collect()
}

/// The circulation policies, for the policies of new Items and of previous issues.
/// The circulation policies a new Item may have; one Koha did not lend says so
/// (docs/specs/catalog/items.md, item 48).
pub(crate) fn policies(t: &I18n, codes: &CodeLists, chosen: &str) -> Vec<ContentChoice> {
    codes
        .policies
        .iter()
        .map(|policy| {
            let value = policy.id.0.to_string();
            let selected = value == chosen.trim();
            let name = if codes.not_lent_in_koha.contains(&policy.id) {
                t.get_texts("items-type-not-lent", &[("type", &policy.name)])
            } else {
                policy.name.clone()
            };
            choice(value, name, selected)
        })
        .collect()
}

pub(crate) fn branches(codes: &CodeLists, chosen: &str) -> Vec<ContentChoice> {
    codes
        .branches
        .iter()
        .map(|branch| {
            let value = branch.id.0.to_string();
            let selected = value == chosen.trim();
            choice(value, branch.name.clone(), selected)
        })
        .collect()
}

/// The languages of the names: the library's, or one of Elzevir's (item 1.4).
fn languages(t: &I18n, chosen: &str) -> Vec<ContentChoice> {
    [
        ("", "subscription-page-language-library"),
        ("en", "subscription-page-language-en"),
        ("pt-BR", "subscription-page-language-pt-BR"),
    ]
    .into_iter()
    .map(|(tag, key)| choice(tag.to_owned(), t.get(key), chosen.trim() == tag))
    .collect()
}

pub(super) fn length_units(t: &I18n, chosen: LengthUnit) -> Vec<ContentChoice> {
    [
        (
            LengthUnit::Issues,
            "issues",
            "subscription-form-unit-issues",
        ),
        (LengthUnit::Weeks, "weeks", "subscription-form-unit-weeks"),
        (
            LengthUnit::Months,
            "months",
            "subscription-form-unit-months",
        ),
    ]
    .into_iter()
    .map(|(unit, value, key)| choice(value.to_owned(), t.get(key), unit == chosen))
    .collect()
}

/// What the page needs besides the fields.
struct Page<'a> {
    session: &'a ActiveSession,
    settings: &'a Settings,
    heading: InstanceHeading,
    /// The stored subscription, when editing.
    stored: Option<&'a Subscription>,
}

/// The heading's Fluent key, where the form posts, where "Back" leads and the address that
/// chooses another Instance, of an edit, of a copy of `copied_from` and of a new subscription.
fn addresses(
    stored: Option<&Subscription>,
    copied_from: Option<i64>,
) -> (&'static str, String, String, Option<String>) {
    match (stored, copied_from) {
        (Some(stored), _) => (
            "subscription-edit",
            format!("{LIST}/{}/editar", stored.id.0),
            format!("{LIST}/{}", stored.id.0),
            None,
        ),
        (None, Some(source)) => (
            "subscription-copy",
            NEW.to_owned(),
            format!("{LIST}/{source}"),
            Some(format!("{NEW}?copiar={source}&busca=")),
        ),
        (None, None) => (
            "subscription-new",
            NEW.to_owned(),
            LIST.to_owned(),
            Some(NEW.to_owned()),
        ),
    }
}

fn form_page(state: &AppState, page: &Page<'_>, fields: &Fields, refusals: Refusals) -> Response {
    let t = &state.inner.i18n;
    let settings = page.settings;
    let mut errors = refusals.0;
    let refused = errors.remove("form").into_iter().collect::<Vec<_>>();
    let status = if refused.is_empty() && errors.is_empty() {
        StatusCode::OK
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };
    let pattern = chosen_pattern(fields, settings);
    let copied_from = id_of(&fields.copied_from).filter(|_| page.stored.is_none());
    let (heading_key, action, cancel, change_instance) = addresses(page.stored, copied_from);
    let body = render(&StaffSubscriptionForm {
        t,
        csrf: &page.session.csrf,
        heading_key,
        action,
        cancel,
        change_instance,
        copied_from,
        instance: SubscriptionInstance {
            id: id_of(&fields.instance).unwrap_or_default(),
            title: page.heading.title.clone(),
            issn: page.heading.issns.join(", "),
        },
        row_version: fields.row_version,
        refused,
        errors,
        branches: branches(&settings.codes, &fields.branch),
        sublocations: grouped(
            &settings.codes,
            &settings.codes.locations,
            &fields.sublocation,
            |id: SublocationId| id.0,
        ),
        collections: grouped(
            &settings.codes,
            &settings.codes.collections,
            &fields.collection,
            |id: CollectionId| id.0,
        ),
        adds_items: fields.adds_items,
        item_policies: policies(t, &settings.codes, &fields.item_policy),
        previous_policies: policies(t, &settings.codes, &fields.previous_policy),
        vendors: vendors(t, &settings.vendors, &fields.vendor),
        call_number: fields.call_number.clone(),
        note: fields.note.clone(),
        staff_note: fields.staff_note.clone(),
        manual_history: fields.history.manual,
        offers_alerts: fields.history.alerts,
        staff_count: fields.history.staff_count.clone(),
        opac_count: fields.history.opac_count.clone(),
        frequencies: offered(
            &settings.frequencies,
            &fields.frequency,
            |row| row.id.0,
            |row| row.state,
            |row| frequency_name(t, row),
        ),
        patterns: offered(
            &settings.patterns,
            &fields.pattern,
            |row| row.id.0,
            |row| row.state,
            |row| pattern_name(t, row),
        ),
        counters_for: pattern.map(|row| row.id.0.to_string()).unwrap_or_default(),
        counters: counter_fields(t, fields, pattern),
        languages: languages(t, &fields.language),
        first_issue: fields.first_issue.clone(),
        start: fields.start.clone(),
        length: fields.length.clone(),
        length_units: length_units(t, fields.length_unit()),
        end: fields.end.clone(),
        grace_days: fields.grace_days.clone(),
        expected_on: page
            .stored
            .and_then(|stored| stored.expected)
            .map(|_| fields.expected_on.clone()),
        preview: preview::build(t, fields, settings),
    });
    (status, body).into_response()
}

/// The lists and codes, read off the async runtime.
async fn settings(state: &AppState, ports: &Ports) -> Result<Settings, Box<Response>> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let serials = Arc::clone(&ports.settings);
    let vendor_port = state.vendors.clone();
    let read = tokio::task::spawn_blocking(move || {
        Some(Settings {
            frequencies: serials.frequencies().ok()?,
            patterns: serials.patterns().ok()?,
            codes: catalog.codes_for_new_items().ok()?,
            // A server without the vendor registry offers no vendor.
            vendors: match vendor_port {
                Some(port) => port.vendors().ok()?,
                None => Vec::new(),
            },
        })
    });
    read.await
        .ok()
        .flatten()
        .ok_or_else(|| Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()))
}

/// The title and ISSNs of `instance`, or 404.
async fn heading(ports: &Ports, instance: InstanceId) -> Result<InstanceHeading, Box<Response>> {
    let subscriptions = Arc::clone(&ports.subscriptions);
    match tokio::task::spawn_blocking(move || subscriptions.heading(instance)).await {
        Ok(Ok(Some(heading))) => Ok(heading),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// The stored subscription `id`, or 404.
async fn stored(ports: &Ports, id: &str) -> Result<Subscription, Box<Response>> {
    let Some(id) = id_of(id).map(SubscriptionId) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let subscriptions = Arc::clone(&ports.subscriptions);
    match tokio::task::spawn_blocking(move || subscriptions.subscription(id)).await {
        Ok(Ok(Some(subscription))) => Ok(subscription),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Query string of a new subscription.
#[derive(Deserialize)]
pub(crate) struct NewParams {
    instancia: Option<String>,
    busca: Option<String>,
    /// The subscription to copy (item 23.11).
    copiar: Option<String>,
}

/// `GET /equipe/periodicos/assinaturas/nova`: the choice of the Instance, or the form for
/// the one chosen, blank or with what another subscription says (items 23.2, 23.7 and
/// 23.11).
pub(crate) async fn new_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<NewParams>,
) -> Response {
    let (session, ports) = match authorize(&state, &headers, Permission::CreateSubscriptions) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let source = match params.copiar.as_deref() {
        Some(id) => match stored(&ports, id).await {
            Ok(source) => Some(source),
            Err(response) => return *response,
        },
        None => None,
    };
    let empty = state.technical().copy_leaves_empty().value;
    let chosen = params.instancia.as_deref().and_then(id_of).map(InstanceId);
    // A copy keeps its title, unless another was asked for or the library leaves it empty.
    let kept = source
        .as_ref()
        .filter(|_| params.busca.is_none() && !empty.has("instance"))
        .map(|source| source.draft.instance);
    let Some(instance) = chosen.or(kept) else {
        let copied = source.map(|source| source.id);
        return pick(&state, params.busca.as_deref().unwrap_or_default(), copied).await;
    };
    let shown = async {
        let heading = heading(&ports, instance).await?;
        let settings = settings(&state, &ports).await?;
        Ok::<_, Box<Response>>((heading, settings))
    };
    match shown.await {
        Ok((heading, settings)) => {
            let page = Page {
                session: &session,
                settings: &settings,
                heading,
                stored: None,
            };
            let mut fields = match &source {
                Some(source) => Fields::copy_of(source, instance, empty),
                None => Fields::blank(instance, today(&state)),
            };
            // A library with one branch has nothing to choose (item 23.7).
            if let [only] = settings.codes.branches.as_slice() {
                fields.branch = only.id.0.to_string();
            }
            form_page(&state, &page, &fields, Refusals::default())
        }
        Err(response) => *response,
    }
}

/// The Instances the search finds, each leading to its form (item 23.2).
async fn pick(state: &AppState, search: &str, copied: Option<SubscriptionId>) -> Response {
    let search: String = search.trim().chars().take(MAX_SEARCH_CHARS).collect();
    let index = Arc::clone(&state.inner.opac.index);
    let text = search.clone();
    let hits = tokio::task::spawn_blocking(move || {
        if text.is_empty() {
            Ok(Vec::new())
        } else {
            move_search::hits(&*index, &text)
        }
    })
    .await;
    let Ok(Ok(hits)) = hits else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let mut seen = BTreeSet::new();
    let choices = hits
        .into_iter()
        .filter(|hit| seen.insert(hit.instance))
        .take(CHOICES)
        .map(|hit| SubscriptionChoice {
            url: match copied {
                Some(source) => format!("{NEW}?instancia={}&copiar={}", hit.instance.0, source.0),
                None => format!("{NEW}?instancia={}", hit.instance.0),
            },
            detail: [hit.main_contributor, hit.date]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · "),
            title: hit.title,
        })
        .collect();
    render(&StaffSubscriptionPick {
        t: &state.inner.i18n,
        search,
        copied_from: copied.map(|source| source.0),
        choices,
    })
}

/// `GET /equipe/periodicos/assinaturas/{id}/editar`: a stored subscription to edit
/// (item 23.3).
pub(crate) async fn edit_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let (session, ports) = match authorize(&state, &headers, Permission::EditSubscriptions) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let shown = async {
        let subscription = stored(&ports, &id).await?;
        let heading = heading(&ports, subscription.draft.instance).await?;
        let settings = settings(&state, &ports).await?;
        Ok::<_, Box<Response>>((subscription, heading, settings))
    };
    match shown.await {
        Ok((subscription, heading, settings)) => {
            let page = Page {
                session: &session,
                settings: &settings,
                heading,
                stored: Some(&subscription),
            };
            let fields = Fields::of(&subscription);
            form_page(&state, &page, &fields, Refusals::default())
        }
        Err(response) => *response,
    }
}

/// `POST /equipe/periodicos/assinaturas/nova`: creates a subscription (items 13 and 23).
pub(crate) async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    save(state, headers, None, Fields::read(pairs)).await
}

/// `POST /equipe/periodicos/assinaturas/{id}/editar`: rewrites a subscription (items 14
/// and 23).
pub(crate) async fn update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    save(state, headers, Some(id), Fields::read(pairs)).await
}

async fn save(state: AppState, headers: HeaderMap, id: Option<String>, fields: Fields) -> Response {
    let permission = if id.is_some() {
        Permission::EditSubscriptions
    } else {
        Permission::CreateSubscriptions
    };
    let (session, ports) = match authorize(&state, &headers, permission) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let read = async {
        let existing = match &id {
            Some(id) => Some(stored(&ports, id).await?),
            None => None,
        };
        // An edit keeps its Instance, whatever the form says.
        let instance = existing.as_ref().map_or_else(
            || id_of(&fields.instance).map(InstanceId),
            |subscription| Some(subscription.draft.instance),
        );
        let Some(instance) = instance else {
            return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
        };
        let heading = heading(&ports, instance).await?;
        let settings = settings(&state, &ports).await?;
        Ok::<_, Box<Response>>((existing, instance, heading, settings))
    };
    let (existing, instance, heading, settings) = match read.await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let mut fields = fields;
    fields.instance = instance.0.to_string();
    preview::apply_weekdays(&mut fields, &settings);
    let page = Page {
        session: &session,
        settings: &settings,
        heading,
        stored: existing.as_ref(),
    };
    if fields.preview_only {
        return form_page(&state, &page, &fields, Refusals::default());
    }
    let t = &state.inner.i18n;
    let outcome = match draft(t, &fields, &settings) {
        Ok(draft) => {
            let command = match &existing {
                Some(subscription) => SubscriptionCommand::Edit {
                    id: subscription.id,
                    row_version: fields.row_version,
                    draft: Box::new(draft),
                    expected_on: date_of(&fields.expected_on).filter(|day| {
                        subscription.expected.and_then(|issue| issue.planned) != Some(*day)
                    }),
                },
                None => SubscriptionCommand::Create {
                    draft: Box::new(draft),
                },
            };
            apply(&ports, &session, command, t).await
        }
        Err(refusals) => Err(Ok(refusals)),
    };
    match outcome {
        Ok(saved) => Redirect::to(&format!("{LIST}/{}", saved.0)).into_response(),
        Err(Ok(refusals)) => form_page(&state, &page, &fields, refusals),
        Err(Err(response)) => *response,
    }
}

/// Sends `command` to the writer: the subscription saved, its refusals, or the answer
/// that ends the request.
async fn apply(
    ports: &Ports,
    session: &ActiveSession,
    command: SubscriptionCommand,
    t: &I18n,
) -> Result<SubscriptionId, Result<Refusals, Box<Response>>> {
    let subscriptions = Arc::clone(&ports.subscriptions);
    let actor = session.identity.id;
    match tokio::task::spawn_blocking(move || subscriptions.change(actor, command)).await {
        Ok(Ok(SubscriptionOutput::Saved { id, .. })) => Ok(id),
        Ok(Err(SubscriptionsError::Refused(refusal))) => {
            let mut refusals = Refusals::default();
            refusals.add(stored_field(refusal), t.get(refusal.message_key()));
            Err(Ok(refusals))
        }
        Ok(Err(SubscriptionsError::Busy)) => Err(Err(Box::new(
            (StatusCode::SERVICE_UNAVAILABLE, "busy").into_response(),
        ))),
        Ok(
            Ok(
                SubscriptionOutput::Deleted
                | SubscriptionOutput::HistorySaved
                | SubscriptionOutput::Batch(_)
                | SubscriptionOutput::Switched { .. },
            )
            | Err(SubscriptionsError::Unavailable(_)),
        )
        | Err(_) => Err(Err(Box::new(
            StatusCode::SERVICE_UNAVAILABLE.into_response(),
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_posted_pairs_keep_every_irregular_position_and_counter() {
        let fields = Fields::read(pairs(&[
            ("branch", "2"),
            ("irregular", "3"),
            ("irregular", "8"),
            ("value_y", "4"),
            ("inner_z", "1"),
            ("adds_items", "1"),
            ("weekday", "0"),
            ("weekday", "7"),
            ("weekday_was", "6"),
            ("intent", "preview"),
            ("unknown", "x"),
        ]));
        assert!(fields.preview_only);
        assert_eq!(fields.weekdays, BTreeSet::from([0]));
        assert_eq!(fields.weekdays_was, BTreeSet::from([6]));
        assert_eq!(fields.branch, "2");
        assert_eq!(fields.irregular, ["3", "8"]);
        assert_eq!(fields.values[1], "4");
        assert_eq!(fields.inner[2], "1");
        assert!(fields.adds_items);
        assert!(!fields.skip_numbers);
    }

    #[test]
    fn numbers_typed_empty_or_wrong_are_told_apart() {
        assert_eq!(number_of(" 12 ", 0, -1), 12);
        assert_eq!(number_of("", 7, -1), 7);
        assert_eq!(number_of("doze", 7, -1), -1);
        assert_eq!(id_of("0"), None);
        assert_eq!(id_of(" 5"), Some(5));
        assert_eq!(date_of("2026-02-30"), None);
        assert_eq!(date_of("2026-02-28"), Some(jiff::civil::date(2026, 2, 28)));
    }

    #[test]
    fn each_refusal_shows_beside_its_field() {
        assert_eq!(terms_field(TermsRefusal::EndBeforeStart), "end");
        assert_eq!(terms_field(TermsRefusal::BadCounter(Slot::Y)), "counters");
        assert_eq!(stored_field(SubscriptionRefusal::RetiredPattern), "pattern");
        assert_eq!(stored_field(SubscriptionRefusal::Stale), "form");
    }
}
