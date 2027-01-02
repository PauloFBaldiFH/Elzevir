// SPDX-License-Identifier: GPL-3.0-or-later
//! The institution's policy choices under Administration
//! (docs/specs/operations/policy-choices.md, items 17 to 21): each choice of the registry
//! with its value in force and its source, what saving the other value would touch, the
//! last change with its undo, and the History.

mod exceptions;
mod from_file;

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::circulation_settings::{
    Choice, ChoiceException, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
    CirculationSettingsError, CirculationSettingsRefusal, CirculationSettingsStore, Impact,
    LastChange, LoggedChange, MoneyLimit, OptionName, OptionSet, Policies, PolicyRows,
    choice_permission, in_force, last_change, most, text_value,
};
use elzevir_app::staff::Permission;
use elzevir_data::policy_choice::{
    Channel, ChoiceInfo, ChoiceType, Moment, Sensitivity, TextFormat,
};
use elzevir_domain::catalog::Money;
use elzevir_domain::interlibrary_notices::RequestMails;
use elzevir_domain::opac_policy::SUGGESTION_FIELDS;
use elzevir_domain::policy::Source;
use elzevir_domain::registration_mail::RegistrationMail;
use elzevir_domain::suggestion::SuggestionMail;
use elzevir_web_templates::{ChoiceGroupShown, ChoiceShown, I18n, StaffCirculationChoices};
use serde::Deserialize;

use crate::circulation_rules::{Names, names};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

pub(crate) use exceptions::save as save_exception;
pub(crate) use from_file::bring;

const PAGE: &str = "/equipe/admin/escolhas";

/// Whether the staff bar offers the page: whoever may change some of the choices sees
/// them all, each with the permission that changes it
/// (docs/specs/operations/staff-profiles.md, item 43d).
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.circulation_settings.is_some()
        && crate::staff_bar::CHOICES
            .iter()
            .any(|policy| session.identity.can(*policy))
}

/// Whether the operator keeps the reasons for a desk exception, which go with the block
/// matrix (item 43d).
pub(crate) fn keeps_reasons(state: &AppState, session: &ActiveSession) -> bool {
    state.circulation_settings.is_some() && session.identity.can(Permission::MoneyPolicy)
}

/// The place of `choice` on the page.
fn anchor(choice: ChoiceKey) -> String {
    choice.key().replace('.', "-")
}

/// The address of `choice` on the page.
pub(crate) fn href(choice: ChoiceKey) -> String {
    format!("{PAGE}#{}", anchor(choice))
}

/// The value of `choice` in force under `policies`, and where it comes from.
pub(crate) fn in_force_text(t: &I18n, choice: ChoiceKey, policies: &Policies) -> String {
    let resolved = in_force(policies, choice);
    source_text(t, choice, resolved.value, resolved.source)
}

/// The signed-in operator and the choices, for who may change some of them, or the answer
/// that ends the request.
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn CirculationSettingsStore>), Box<Response>> {
    open_for(state, headers, &crate::staff_bar::CHOICES)
}

/// The signed-in operator and the choices, for who has any of `needed`, or the answer that
/// ends the request.
pub(crate) fn open_for(
    state: &AppState,
    headers: &HeaderMap,
    needed: &[Permission],
) -> Result<(ActiveSession, Arc<dyn CirculationSettingsStore>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(store) = state.circulation_settings.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !needed.iter().any(|needed| session.identity.can(*needed)) {
        return Err(Box::new(crate::refusal::lacks(needed)));
    }
    Ok((session, store))
}

/// A value of `choice` as read: yes, no, or the file's or Koha's when nothing is saved.
pub(crate) fn value_text(t: &I18n, choice: ChoiceKey, value: Option<ChoiceValue>) -> String {
    match value {
        Some(ChoiceValue::Boolean(true)) => t.get("choice-yes"),
        Some(ChoiceValue::Boolean(false)) => t.get("choice-no"),
        Some(ChoiceValue::MoneyLimit(limit)) => limit_text(t, limit),
        Some(ChoiceValue::Option(name)) => option_text(t, choice, name),
        Some(ChoiceValue::WholeNumber(number)) => number.to_string(),
        Some(ChoiceValue::OptionSet(set)) => set_text(t, choice, set),
        Some(ChoiceValue::Text(text)) if text.is_empty() => t.get("choice-none"),
        Some(ChoiceValue::Text(text)) => text,
        None => t.get("choice-unsaved"),
    }
}

/// The values of a set choice as the screen names them, joined; "None" for the empty set.
fn set_text(t: &I18n, choice: ChoiceKey, set: OptionSet) -> String {
    let names = set.names();
    if names.is_empty() {
        return t.get("choice-none");
    }
    names
        .iter()
        .map(|name| t.get(&format!("{}-{name}", choice.info().question)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A value of a list choice as the screen names it: its own label, by the question of the
/// choice. Two choices can share one of Koha's words (`ignoreCalendar`), each with its
/// own label, so the word alone does not say which.
fn option_text(t: &I18n, choice: ChoiceKey, name: OptionName) -> String {
    if ChoiceValue::Option(name).fits(choice) {
        t.get(&format!("{}-{}", choice.info().question, name.0))
    } else {
        name.0.to_owned()
    }
}

/// A money limit as read: "No limit", or the amount.
fn limit_text(t: &I18n, limit: MoneyLimit) -> String {
    match limit {
        MoneyLimit::NoLimit => t.get("choice-no-limit"),
        MoneyLimit::Above(amount) => crate::circulation::money(t, amount),
    }
}

/// A choice and a value, as a History line names them (item 21).
pub(crate) fn said(t: &I18n, choice: ChoiceKey, value: Option<ChoiceValue>) -> String {
    t.get_texts(
        "choice-said",
        &[
            ("choice", &t.get(choice.info().question)),
            ("value", &value_text(t, choice, value)),
        ],
    )
}

/// Choices and values, as one History line names them.
pub(crate) fn said_all(t: &I18n, choices: &[(ChoiceKey, Option<ChoiceValue>)]) -> String {
    choices
        .iter()
        .map(|(choice, value)| said(t, *choice, value.clone()))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Where the value in force comes from (item 17).
pub(crate) fn source_text(
    t: &I18n,
    choice: ChoiceKey,
    value: ChoiceValue,
    source: Source,
) -> String {
    let value = value_text(t, choice, Some(value));
    match source {
        // A choice Koha does not have falls back to Elzevir's own default (item 32).
        Source::KohaDefault if choice.info().no_koha_origin.is_some() => {
            t.get_with("choice-source-elzevir", "value", &value)
        }
        Source::KohaDefault => t.get_with("choice-source-koha", "value", &value),
        Source::File(key) => t.get_texts("choice-source-file", &[("value", &value), ("key", key)]),
        Source::Institution { row_version } => t.get_texts(
            "choice-source-institution",
            &[("value", &value), ("version", &row_version.to_string())],
        ),
        // The page shows what the whole library has, never the value of one operation.
        Source::Exception { .. } => t.get_with("choice-source-exception", "value", &value),
    }
}

const fn channel_key(channel: Channel) -> &'static str {
    match channel {
        Channel::Desk => "choice-channel-desk",
        Channel::Opac => "choice-channel-opac",
        Channel::Api => "choice-channel-api",
        Channel::Sip2 => "choice-channel-sip2",
        Channel::PeriodicRun => "choice-channel-periodic-run",
        Channel::Catalog => "choice-channel-catalog",
        Channel::Harvest => "choice-channel-harvest",
    }
}

/// Where the choice decides and when a saved value applies.
pub(crate) fn applies_text(t: &I18n, info: &ChoiceInfo) -> String {
    let channels = info
        .consumers
        .iter()
        .map(|channel| t.get(channel_key(*channel)))
        .collect::<Vec<_>>()
        .join(", ");
    let moment = match info.moment {
        Moment::NextOperations => "choice-moment-next-operations",
    };
    t.get_with(moment, "channels", &channels)
}

/// What saving `value` would touch (items 19 and 23).
#[expect(clippy::too_many_lines, reason = "one match arm per impact")]
fn preview_text(t: &I18n, choice: ChoiceKey, impact: Impact, value: ChoiceValue) -> String {
    let shown_value = value_text(t, choice, Some(value));
    let (key, loans, patrons) = match impact {
        Impact::LoansPastEnrolment { loans, patrons } => {
            ("choice-preview-past-enrolment", loans, patrons)
        }
        Impact::LoansAtEnrolmentEnd { loans, patrons } => {
            ("choice-preview-at-enrolment-end", loans, patrons)
        }
        Impact::NextServices => {
            return t.get_with("choice-preview-next-services", "value", &shown_value);
        }
        Impact::KeptReports { now, over } => {
            return t.get_numbers(
                "choice-preview-kept-reports",
                &[("now", now), ("over", over)],
            );
        }
        Impact::PatronsToTell { day, ending, told } => {
            return t.get_texts(
                "choice-preview-expiry-notice",
                &[
                    ("date", &crate::patrons::shown(t, day)),
                    ("ending", &ending.to_string()),
                    ("told", &told.to_string()),
                ],
            );
        }
        Impact::HoldsToRemind {
            day,
            holds,
            patrons,
            told,
        } => {
            return t.get_texts(
                "choice-preview-hold-reminder",
                &[
                    ("date", &crate::patrons::shown(t, day)),
                    ("holds", &holds.to_string()),
                    ("patrons", &patrons.to_string()),
                    ("told", &told.to_string()),
                ],
            );
        }
        Impact::BranchesWithoutEmail { branches, without } => {
            let key = match choice {
                ChoiceKey::NewSuggestionMail => "choice-preview-suggestion-branches",
                ChoiceKey::RequestMails => "choice-preview-request-branches",
                ChoiceKey::RegistrationMail => "choice-preview-registration-branches",
                _ => "choice-preview-branches-without-email",
            };
            return t.get_numbers(key, &[("branches", branches), ("without", without)]);
        }
        Impact::PrintsShortened { waiting, shortened } => {
            return t.get_numbers(
                "choice-preview-prints-shortened",
                &[("waiting", waiting), ("shortened", shortened)],
            );
        }
        Impact::HoldsThatMayMove { now, after, holds } => {
            return t.get_numbers(
                "choice-preview-holds-that-may-move",
                &[("now", now), ("after", after), ("holds", holds)],
            );
        }
        Impact::PatronsWithoutAddress { patrons } => {
            let key = "choice-preview-patrons-without-address";
            return t.get_numbers(key, &[("patrons", patrons)]);
        }
        Impact::PatronsToAccept { patrons } => {
            return t.get_numbers("choice-preview-patrons-to-accept", &[("patrons", patrons)]);
        }
        Impact::StaffPasswords { patrons } => {
            return t.get_numbers("choice-preview-staff-passwords", &[("patrons", patrons)]);
        }
        Impact::PatronsWhoSignIn { patrons, others } => {
            let numbers = [("patrons", patrons), ("others", others)];
            return t.get_numbers("choice-preview-catalog-closes", &numbers);
        }
        Impact::CardsWithoutCode { patrons, all } => {
            let numbers = [("patrons", patrons), ("all", all)];
            return t.get_numbers("choice-preview-cards-without-code", &numbers);
        }
        Impact::MoreWaysToSignIn { emails, id_numbers } => {
            let emails = emails.map(|(own, shared)| {
                let numbers = [("own", own), ("shared", shared)];
                t.get_numbers("choice-preview-sign-in-email", &numbers)
            });
            let id_numbers = id_numbers.map(|patrons| {
                t.get_numbers("choice-preview-sign-in-id-number", &[("patrons", patrons)])
            });
            let texts: Vec<_> = emails.into_iter().chain(id_numbers).collect();
            return texts.join(" ");
        }
        Impact::HoldsPickedUpElsewhere { holds, elsewhere } => {
            let numbers = [("holds", holds), ("elsewhere", elsewhere)];
            return t.get_numbers("choice-preview-holds-elsewhere", &numbers);
        }
        Impact::BasketsWithoutMoment { baskets } => {
            return t.get_numbers("choice-preview-baskets", &[("baskets", baskets)]);
        }
        Impact::RoutingListsHidden { lists } => {
            return t.get_numbers("choice-preview-routing-lists", &[("lists", lists)]);
        }
        Impact::SharedInventoryNumbers { items } => {
            return t.get_numbers("choice-preview-inventory-numbers", &[("items", items)]);
        }
        Impact::NewHeadings => return t.get("choice-preview-new-headings"),
        Impact::FundsInUse { funds } => {
            return t.get_numbers("choice-preview-funds", &[("funds", funds)]);
        }
        Impact::WaitingSuggestions { suggestions } => {
            return t.get_numbers(
                "choice-preview-waiting-suggestions",
                &[("suggestions", suggestions)],
            );
        }
        Impact::PatronsAtSuggestionLimit { patrons } => {
            return t.get_numbers("choice-preview-suggestion-limit", &[("patrons", patrons)]);
        }
        Impact::SuggestedTitles { titles } => {
            return t.get_numbers("choice-preview-suggested-titles", &[("titles", titles)]);
        }
        Impact::RestrictedPages { pages, nowhere } => {
            let key = if nowhere {
                "choice-preview-networks-none"
            } else {
                "choice-preview-networks"
            };
            return t.get_numbers(key, &[("pages", pages)]);
        }
        Impact::PatronsWithPassword { patrons } => {
            let key = match choice {
                ChoiceKey::Renewals => "choice-preview-renewals-at-desk",
                ChoiceKey::HoldRequests => "choice-preview-holds-at-desk",
                _ => "choice-preview-accounts-end",
            };
            return t.get_numbers(key, &[("patrons", patrons)]);
        }
        Impact::PasswordsNoLongerOpen { passwords } => {
            let key = match choice {
                ChoiceKey::StaffByInstitutionOnly => "choice-preview-staff-passwords-end",
                _ => "choice-preview-patron-passwords-end",
            };
            return t.get_numbers(key, &[("passwords", passwords)]);
        }
        Impact::SecondFactorAsked { accounts, without } => {
            return t.get_numbers(
                "choice-preview-second-factor",
                &[("accounts", accounts), ("without", without)],
            );
        }
        Impact::PatronsToMove { patrons } => {
            return t.get_numbers("choice-preview-patrons-to-move", &[("patrons", patrons)]);
        }
        Impact::AccountsToClose { accounts: n } => {
            return t.get_numbers("choice-preview-accounts-to-close", &[("accounts", n)]);
        }
        Impact::LastBorrowersToForget { names } => {
            return t.get_numbers("choice-preview-last-borrowers", &[("names", names)]);
        }
        Impact::ClaimsToGiveUp { claims: n } => {
            return t.get_numbers("choice-preview-claims-to-give-up", &[("claims", n)]);
        }
        Impact::ClaimsToForget { claims: n } => {
            return t.get_numbers("choice-preview-claims-to-forget", &[("claims", n)]);
        }
        Impact::PatronsOverLimit { now, after } => {
            return counts(t, "choice-preview-debt-limit", now, after, &shown_value);
        }
        Impact::PatronsAtFineCap { now, after } => {
            return counts(t, "choice-preview-fine-cap", now, after, &shown_value);
        }
        Impact::EnrolmentsEnding { now, after } => {
            return counts(t, "choice-preview-ending-soon", now, after, &shown_value);
        }
        Impact::LongQueues { now, after } => {
            return counts(t, "choice-preview-long-queues", now, after, &shown_value);
        }
        Impact::LoansNotRenewing { now, after } => {
            return counts(t, "choice-preview-not-renewing", now, after, &shown_value);
        }
    };
    t.get_numbers(key, &[("loans", loans), ("patrons", patrons)])
}

/// A preview that counts patrons now and with the value previewed.
fn counts(t: &I18n, key: &str, now: u64, after: u64, value: &str) -> String {
    t.get_texts(
        key,
        &[
            ("now", &now.to_string()),
            ("after", &after.to_string()),
            ("value", value),
        ],
    )
}

/// The last change and the form that undoes it: saving the value it replaced, or
/// emptying the column when it replaced none (item 20).
fn last_text(t: &I18n, choice: ChoiceKey, last: &LastChange) -> (String, String) {
    let when = last.at.as_deref().map_or_else(
        || t.get("history-unknown-time"),
        |at| crate::patrons::logged_text(t, at),
    );
    let who = last
        .actor
        .clone()
        .unwrap_or_else(|| t.get("trail-no-account"));
    let mut text = t.get_texts(
        "choice-last-change",
        &[
            ("when", &when),
            ("who", &who),
            ("was", &value_text(t, choice, last.before.clone())),
            ("became", &value_text(t, choice, last.after.clone())),
        ],
    );
    if let Some(reason) = &last.reason {
        text.push(' ');
        text.push_str(&t.get_with("choice-reason-said", "reason", reason));
    }
    (text, undo_value(last.before.clone()))
}

/// The value the undo button posts to restore `before`: `save:` and the value, or
/// `reset:` when nothing was saved (item 20).
fn undo_value(before: Option<ChoiceValue>) -> String {
    match before {
        Some(ChoiceValue::Boolean(true)) => "save:yes".to_owned(),
        Some(ChoiceValue::Boolean(false)) => "save:no".to_owned(),
        Some(ChoiceValue::MoneyLimit(MoneyLimit::NoLimit)) => "save:no_limit".to_owned(),
        Some(ChoiceValue::MoneyLimit(MoneyLimit::Above(Money(cents)))) => format!("save:c{cents}"),
        Some(ChoiceValue::Option(name)) => format!("save:{}", name.0),
        Some(ChoiceValue::WholeNumber(number)) => format!("save:n{number}"),
        Some(ChoiceValue::OptionSet(set)) => format!("save:{}", set.names().join(",")),
        Some(ChoiceValue::Text(text)) => format!("save:t{text}"),
        None => "reset:".to_owned(),
    }
}

/// What the page reads, together.
struct Shown {
    rows: PolicyRows,
    policy: Policies,
    /// What the file and Koha's defaults alone give (item 30).
    file: Policies,
    changes: Vec<LoggedChange>,
    /// Whether some circulation rule charges an overdue fine.
    fines: bool,
    /// The preview of each choice and the value it previews: for a yes-or-no choice the
    /// value other than the one in force; for an amount, the one the person asked to see.
    impacts: Vec<(ChoiceKey, ChoiceValue, Option<Impact>)>,
    /// What the person typed in the form previewed or refused, kept for them.
    typed: Option<Typed>,
    /// The exceptions for branches and patron categories (item 109).
    exceptions: Vec<ChoiceException>,
    /// The same as `typed`, of the form of an exception.
    tried: Option<exceptions::Tried>,
}

/// Most characters of an amount or a text typed that come back to the person.
const TEXT_MAX_CHARS: usize = 800;

/// What the person typed in one choice's form, kept when the page comes back to them.
#[derive(Clone)]
struct Typed {
    choice: ChoiceKey,
    value: Option<ChoiceValue>,
    amount: String,
    reason: String,
}

/// The value a yes-or-no choice would take if saved now: the other one. An amount has no
/// single other value: its preview waits for the amount the person types.
fn other(value: &ChoiceValue) -> Option<ChoiceValue> {
    match value {
        ChoiceValue::Boolean(on) => Some(ChoiceValue::Boolean(!on)),
        ChoiceValue::MoneyLimit(_)
        | ChoiceValue::Option(_)
        | ChoiceValue::WholeNumber(_)
        | ChoiceValue::OptionSet(_)
        | ChoiceValue::Text(_) => None,
    }
}

async fn read(
    store: &Arc<dyn CirculationSettingsStore>,
    typed: Option<Typed>,
    at: jiff::Zoned,
) -> Result<Shown, Box<Response>> {
    let store = Arc::clone(store);
    let read = move || -> Result<Shown, CirculationSettingsError> {
        let rows = store.rows()?;
        let policy = store.resolved(&rows);
        let mut impacts = Vec::new();
        for choice in ChoiceKey::ALL {
            let previewed = match &typed {
                Some(typed) if typed.choice == choice => typed.value.clone(),
                _ => other(&in_force(&policy, choice).value),
            };
            if let Some(value) = previewed {
                let impact = store.impact(choice, value.clone(), &at)?;
                impacts.push((choice, value, impact));
            }
        }
        Ok(Shown {
            rows,
            policy,
            file: store.file_policies(),
            changes: store.changes()?,
            fines: store.open_fines()?.charged,
            impacts,
            typed,
            exceptions: store.exceptions()?,
            tried: None,
        })
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(shown)) => Ok(shown),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Whether the library saved a value for `choice` in the row.
#[expect(clippy::too_many_lines, reason = "one match arm per choice")]
fn saved(rows: &PolicyRows, choice: ChoiceKey) -> bool {
    let row = &rows.circulation;
    match choice {
        ChoiceKey::PatronDetails => rows.opac.patron_details.is_some(),
        ChoiceKey::ApproveDetails => rows.opac.approve_details.is_some(),
        ChoiceKey::PasswordChange => rows.opac.password_change.is_some(),
        ChoiceKey::Maintenance => rows.opac.maintenance.is_some(),
        ChoiceKey::PublicCatalog => rows.opac.public_catalog.is_some(),
        ChoiceKey::PublicReadingLists => rows.opac.public_reading_lists.is_some(),
        ChoiceKey::ReadingListInstructors => rows.opac.reading_list_instructors.is_some(),
        ChoiceKey::PatronAccounts => rows.opac.patron_accounts.is_some(),
        ChoiceKey::Renewals => rows.opac.renewals.is_some(),
        ChoiceKey::HoldRequests => rows.opac.hold_requests.is_some(),
        ChoiceKey::SentWorkKinds => rows.opac.sent_work_kinds.is_some(),
        ChoiceKey::SentEmbargoMonths => rows.opac.sent_embargo_months.is_some(),
        ChoiceKey::SentFileMegabytes => rows.opac.sent_file_megabytes.is_some(),
        ChoiceKey::SentOnlyPdf => rows.opac.sent_only_pdf.is_some(),
        ChoiceKey::SentDeclaration => rows.opac.sent_declaration.is_some(),
        ChoiceKey::ApprovedAtOnce => rows.opac.approved_at_once.is_some(),
        ChoiceKey::OverLimitWaits => rows.opac.over_limit_waits.is_some(),
        ChoiceKey::RequestMails => rows.opac.request_mails.is_some(),
        ChoiceKey::RequestMailAddress => rows.opac.request_mail_address.is_some(),
        ChoiceKey::LoanTerms => rows.opac.loan_terms.is_some(),
        ChoiceKey::LoanTermsAnswers => rows.opac.loan_terms_answers.is_some(),
        ChoiceKey::CopyTerms => rows.opac.copy_terms.is_some(),
        ChoiceKey::CopyTermsAnswers => rows.opac.copy_terms_answers.is_some(),
        ChoiceKey::StatusNames => rows.opac.status_names.is_some(),
        ChoiceKey::CopiesWanted => rows.opac.copies_wanted.is_some(),
        ChoiceKey::CopiesWantedOfTitle => rows.opac.copies_wanted_of_title.is_some(),
        ChoiceKey::CopiesWantedOfItem => rows.opac.copies_wanted_of_item.is_some(),
        ChoiceKey::CopiesFormats => rows.opac.copies_formats.is_some(),
        ChoiceKey::CopiesFollowHost => rows.opac.copies_follow_host.is_some(),
        ChoiceKey::CopiesLink => rows.opac.copies_link.is_some(),
        ChoiceKey::OthersSuggestions => rows.opac.others_suggestions.is_some(),
        ChoiceKey::VisitorSuggestions => rows.opac.visitor_suggestions.is_some(),
        ChoiceKey::NewSuggestionMail => rows.opac.new_suggestion_mail.is_some(),
        ChoiceKey::CreateItems => rows.technical.create_items.is_some(),
        ChoiceKey::FundValuesIncludeTax => rows.technical.fund_values_include_tax.is_some(),
        ChoiceKey::PriceRounding => rows.technical.price_rounding.is_some(),
        ChoiceKey::OrdersFrom => rows.technical.orders_from.is_some(),
        ChoiceKey::OrdersReplyTo => rows.technical.orders_reply_to.is_some(),
        ChoiceKey::OrderColumns => rows.technical.order_columns.is_some(),
        ChoiceKey::OrderText => rows.technical.order_text.is_some(),
        ChoiceKey::ConsiderHeadingUse => rows.technical.consider_heading_use.is_some(),
        ChoiceKey::ShowHeadingUse => rows.technical.show_heading_use.is_some(),
        ChoiceKey::AuthorityHierarchy => rows.technical.authority_hierarchy.is_some(),
        ChoiceKey::RelatedTermsInSearch => rows.technical.related_terms_in_search.is_some(),
        ChoiceKey::ContentWarningField => rows.technical.content_warning_field.is_some(),
        ChoiceKey::CallNumberFrom => rows.technical.call_number_from.is_some(),
        ChoiceKey::KohaItemPrices => rows.technical.koha_item_prices.is_some(),
        ChoiceKey::FieldHelpAddress => rows.technical.field_help_address.is_some(),
        ChoiceKey::PlayerSites => rows.technical.player_sites.is_some(),
        ChoiceKey::ImportProtected => rows.technical.import_protected.is_some(),
        ChoiceKey::ImportFills => rows.technical.import_fills.is_some(),
        ChoiceKey::ImportJoins => rows.technical.import_joins.is_some(),
        ChoiceKey::ImportKeepsMissing => rows.technical.import_keeps_missing.is_some(),
        ChoiceKey::CopyLeavesEmpty => rows.technical.copy_leaves_empty.is_some(),
        ChoiceKey::OnlineNoticeDays => rows.technical.online_notice_days.is_some(),
        ChoiceKey::StaffApiCallDays => rows.technical.staff_api_call_days.is_some(),
        ChoiceKey::CarryNotes => rows.technical.carry_notes.is_some(),
        ChoiceKey::PreviousIssueLoanable => rows.technical.previous_issue_loanable.is_some(),
        ChoiceKey::UniqueInventoryNumber => rows.technical.unique_inventory_number.is_some(),
        ChoiceKey::ExistingHeadingsOnly => rows.technical.existing_headings_only.is_some(),
        ChoiceKey::RenewalAddsSuggestion => rows.technical.renewal_adds_suggestion.is_some(),
        ChoiceKey::RoutingLists => rows.technical.routing_lists.is_some(),
        ChoiceKey::RoutingAddsHolds => rows.technical.routing_adds_holds.is_some(),
        ChoiceKey::StaffIssueCount => rows.technical.staff_issue_count.is_some(),
        ChoiceKey::OpacIssueCount => rows.technical.opac_issue_count.is_some(),
        ChoiceKey::ClaimsFrom => rows.technical.claims_from.is_some(),
        ChoiceKey::ClaimsReplyTo => rows.technical.claims_reply_to.is_some(),
        ChoiceKey::PurchaseSuggestions => rows.opac.purchase_suggestions.is_some(),
        ChoiceKey::MaxOpenSuggestions => rows.opac.max_open_suggestions.is_some(),
        ChoiceKey::MaxTotalSuggestions => rows.opac.max_total_suggestions.is_some(),
        ChoiceKey::SuggestionPeriodDays => rows.opac.suggestion_period_days.is_some(),
        ChoiceKey::SuggestionAuthor
        | ChoiceKey::SuggestionPublisher
        | ChoiceKey::SuggestionPlace
        | ChoiceKey::SuggestionSeries
        | ChoiceKey::SuggestionIsbn
        | ChoiceKey::SuggestionYear
        | ChoiceKey::SuggestionQuantity
        | ChoiceKey::SuggestionFormat
        | ChoiceKey::SuggestionReason
        | ChoiceKey::SuggestionNote
        | ChoiceKey::SuggestionBranch => SUGGESTION_FIELDS
            .iter()
            .zip(&rows.opac.suggestion_fields)
            .any(|(field, saved)| *field == choice && saved.is_some()),
        ChoiceKey::SuggestionMailAddress => rows.opac.suggestion_mail_address.is_some(),
        ChoiceKey::CopiesShow => rows.opac.copies_show.is_some(),
        ChoiceKey::BranchFacets => rows.opac.branch_facets.is_some(),
        ChoiceKey::ResultsShow => rows.opac.results_show.is_some(),
        ChoiceKey::PlaceLooksAt => rows.opac.place_looks_at.is_some(),
        ChoiceKey::OwnBranchFirst => rows.opac.own_branch_first.is_some(),
        ChoiceKey::BranchPages => rows.opac.branch_pages.is_some(),
        ChoiceKey::NewsOfAnyBranch => rows.opac.news_of_any_branch.is_some(),
        ChoiceKey::SignInWith => rows.opac.sign_in_with.is_some(),
        ChoiceKey::VirtualCard => rows.opac.virtual_card.is_some(),
        ChoiceKey::VirtualCardCode => rows.opac.virtual_card_code.is_some(),
        ChoiceKey::Savings => rows.opac.savings.is_some(),
        ChoiceKey::LibraryNetworks => rows.opac.library_networks.is_some(),
        ChoiceKey::HiddenRecordsNetworks => rows.opac.hidden_records_networks.is_some(),
        ChoiceKey::AuthorInformation => rows.opac.author_information.is_some(),
        ChoiceKey::HiddenNotes => rows.opac.hidden_notes.is_some(),
        ChoiceKey::PasswordReset => rows.opac.password_reset.is_some(),
        ChoiceKey::ListSharing => rows.opac.list_sharing.is_some(),
        ChoiceKey::SelfRegistration => rows.opac.self_registration.is_some(),
        ChoiceKey::SelfRegistrationVerify => rows.opac.self_registration_verify.is_some(),
        ChoiceKey::SelfRegistrationWaitingDays => {
            rows.opac.self_registration_waiting_days.is_some()
        }
        ChoiceKey::SelfRegistrationUniqueEmail => {
            rows.opac.self_registration_unique_email.is_some()
        }
        ChoiceKey::RegistrationMail => rows.opac.registration_mail.is_some(),
        ChoiceKey::RegistrationMailAddress => rows.opac.registration_mail_address.is_some(),
        ChoiceKey::ProtectSystemAccounts => rows.staff.protect_system_accounts.is_some(),
        ChoiceKey::RecordSignIns => rows.staff.record_sign_ins.is_some(),
        ChoiceKey::WrongPasswordsBeforeWait => rows.staff.wrong_passwords_before_wait.is_some(),
        ChoiceKey::StaffByInstitutionOnly => rows.staff.staff_by_institution_only.is_some(),
        ChoiceKey::SecondFactor => rows.staff.second_factor.is_some(),
        ChoiceKey::SecondFactorAfterInstitution => {
            rows.staff.second_factor_after_institution.is_some()
        }
        ChoiceKey::PatronsByInstitutionOnly => rows.opac.patrons_by_institution_only.is_some(),
        ChoiceKey::SessionMinutes => rows.staff.session_minutes.is_some(),
        ChoiceKey::AskBranch => rows.staff.ask_branch.is_some(),
        ChoiceKey::BranchByNetwork => rows.staff.branch_by_network.is_some(),
        ChoiceKey::BranchOnlyFromNetwork => rows.staff.branch_only_from_network.is_some(),
        ChoiceKey::LoanRulesAtSessionBranch => rows.staff.loan_rules_at_session_branch.is_some(),
        ChoiceKey::OverdueNoticesAtSessionBranch => {
            rows.staff.overdue_notices_at_session_branch.is_some()
        }
        ChoiceKey::NoticeTextsAtSessionBranch => {
            rows.staff.notice_texts_at_session_branch.is_some()
        }
        ChoiceKey::RequestsOfOwnBranches => rows.staff.requests_of_own_branches.is_some(),
        ChoiceKey::TransfersNeedEveryBranch => rows.staff.transfers_need_every_branch.is_some(),
        ChoiceKey::BranchesKeptApart => rows.staff.branches_kept_apart.is_some(),
        ChoiceKey::DeskSounds => rows.staff.desk_sounds.is_some(),
        ChoiceKey::FirstWeekday => rows.staff.first_weekday.is_some(),
        ChoiceKey::LimitedItemFields => rows.staff.limited_item_fields.is_some(),
        ChoiceKey::OwnBranchItems => rows.staff.own_branch_items.is_some(),
        ChoiceKey::BrowseResults => rows.staff.browse_results.is_some(),
        ChoiceKey::LastPatrons => rows.staff.last_patrons.is_some(),
        ChoiceKey::PatronSuggestions => rows.staff.patron_suggestions.is_some(),
        ChoiceKey::HidePatronContacts => rows.staff.hide_patron_contacts.is_some(),
        ChoiceKey::StaffSeeHistory => rows.staff.staff_see_history.is_some(),
        ChoiceKey::OrganizationCode => rows.staff.organization_code.is_some(),
        ChoiceKey::PartOrder => rows.staff.part_order.is_some(),
        ChoiceKey::StaffSearchOrder => rows.staff.staff_search_order.is_some(),
        ChoiceKey::OpacSearchOrder => rows.opac.opac_search_order.is_some(),
        ChoiceKey::ReturnBeforeExpiry => row.return_before_expiry.is_some(),
        ChoiceKey::CheckoutDebtLimit => row.checkout_debt_limit.is_some(),
        ChoiceKey::RenewalDebtLimit => row.renewal_debt_limit.is_some(),
        ChoiceKey::HoldDebtLimit => row.hold_debt_limit.is_some(),
        ChoiceKey::OverdueFineCap => row.overdue_fine_cap.is_some(),
        ChoiceKey::RequirePaymentMethod => row.require_payment_method.is_some(),
        ChoiceKey::AllowFineOverride => row.allow_fine_override.is_some(),
        ChoiceKey::AllFinesNeedOverride => row.all_fines_need_override.is_some(),
        ChoiceKey::AllowTooManyOverride => row.allow_too_many_override.is_some(),
        ChoiceKey::AllowHoldPolicyOverride => row.allow_hold_policy_override.is_some(),
        ChoiceKey::AllowRenewalLimitOverride => row.allow_renewal_limit_override.is_some(),
        ChoiceKey::AllowRenewalDebtOverride => row.allow_renewal_debt_override.is_some(),
        ChoiceKey::AllowRenewalOnHoldOverride => row.allow_renewal_on_hold_override.is_some(),
        ChoiceKey::RenewalExceptionPassesRest => row.renewal_exception_passes_rest.is_some(),
        ChoiceKey::AllowNotForLoanOverride => row.allow_not_for_loan_override.is_some(),
        ChoiceKey::LostItemCheckout => row.lost_item_checkout.is_some(),
        ChoiceKey::AutoReturnCheckedOut => row.auto_return_checked_out.is_some(),
        ChoiceKey::ChargeLostItems => row.charge_lost_items.is_some(),
        ChoiceKey::ForgiveLostItemFine => row.forgive_lost_item_fine.is_some(),
        ChoiceKey::LostRefundDays => row.lost_refund_days.is_some(),
        ChoiceKey::PaidLostRefundDays => row.paid_lost_refund_days.is_some(),
        ChoiceKey::AllowSeveralCopies => row.allow_several_copies.is_some(),
        ChoiceKey::FillHoldsAtCheckin => row.fill_holds_at_checkin.is_some(),
        ChoiceKey::HoldsOnDamagedItems => row.holds_on_damaged_items.is_some(),
        ChoiceKey::HoldsOnOwnLoans => row.holds_on_own_loans.is_some(),
        ChoiceKey::PickupWhereOnShelf => row.pickup_where_on_shelf.is_some(),
        ChoiceKey::PickupSkipsClosedDays => row.pickup_skips_closed_days.is_some(),
        ChoiceKey::ExpireHoldsOnClosedDays => row.expire_holds_on_closed_days.is_some(),
        ChoiceKey::DebtBlocksAutomaticRenewal => row.debt_blocks_automatic_renewal.is_some(),
        ChoiceKey::RenewWhenCopiesFillHolds => row.renew_when_copies_fill_holds.is_some(),
        ChoiceKey::AllowHeldItemCheckout => row.allow_held_item_checkout.is_some(),
        ChoiceKey::BarcodeFilter => row.barcode_filter.is_some(),
        ChoiceKey::DefaultPickup => row.default_pickup.is_some(),
        ChoiceKey::DefaultEnd => row.default_hold_end.is_some(),
        ChoiceKey::DefaultEndAfter => row.default_hold_end_after.is_some(),
        ChoiceKey::DefaultEndUnit => row.default_hold_end_unit.is_some(),
        ChoiceKey::LaterDay => row.holds_for_later_day.is_some(),
        ChoiceKey::TerminalHoldsWait => row.terminal_holds_wait.is_some(),
        ChoiceKey::PassExpiredHoldOn => row.pass_expired_hold_on.is_some(),
        ChoiceKey::PrintSlipWhenSetAside => row.print_slip_when_set_aside.is_some(),
        ChoiceKey::SeveralTitles => row.several_titles.is_some(),
        ChoiceKey::HoldFeeMode => row.hold_fee_mode.is_some(),
        ChoiceKey::RentalSkipsClosedDays => row.rental_skips_closed_days.is_some(),
        ChoiceKey::ConfirmRentalFee => row.confirm_rental_fee.is_some(),
        ChoiceKey::ListAsksDebtOnce => row.list_asks_debt_once.is_some(),
        ChoiceKey::TitleHoldFee => row.title_hold_fee.is_some(),
        ChoiceKey::HoldsPerItem => row.holds_per_item.is_some(),
        ChoiceKey::OnSiteCountsInLimit => row.on_site_counts_in_limit.is_some(),
        ChoiceKey::SwitchOnSite => row.switch_on_site.is_some(),
        ChoiceKey::OnSiteWhenBlocked => row.on_site_when_blocked.is_some(),
        ChoiceKey::KeepOnSite => row.keep_on_site.is_some(),
        ChoiceKey::LoanRulesOf => row.loan_rules_of.is_some(),
        ChoiceKey::ItemBranch => row.item_branch.is_some(),
        ChoiceKey::HoldRulesOf => row.hold_rules_of.is_some(),
        ChoiceKey::OverdueNoticeOf => row.overdue_notice_of.is_some(),
        ChoiceKey::LateAfterDays => row.transfer_late_after_days.is_some(),
        ChoiceKey::PullShuffled => row.pull_shuffled.is_some(),
        ChoiceKey::PullSkipsClosed => row.pull_skips_closed.is_some(),
        ChoiceKey::SendWhenCancelled => row.send_when_cancelled.is_some(),
        ChoiceKey::PullBy => row.pull_by.is_some(),
        ChoiceKey::HoldOtherBranches => row.hold_other_branches.is_some(),
        ChoiceKey::ReturnRulesOf => row.return_rules_of.is_some(),
        ChoiceKey::ReturnAt => row.return_at.is_some(),
        ChoiceKey::SendBackAtOnce => row.send_back_at_once.is_some(),
        ChoiceKey::LossRulesOf => row.loss_rules_of.is_some(),
        ChoiceKey::RefundRulesOf => row.refund_rules_of.is_some(),
        ChoiceKey::OpacRenewalsFor => row.opac_renewals_for.is_some(),
        ChoiceKey::ApiRenewalsFor => row.api_renewals_for.is_some(),
        ChoiceKey::SeveralItems => row.several_items.is_some(),
        ChoiceKey::CourseEndNoticeDays => row.course_end_notice_days.is_some(),
        ChoiceKey::ConsentMonths => row.consent_months.is_some(),
        ChoiceKey::PastVisitDays => row.past_visit_days.is_some(),
        ChoiceKey::OfflineOldestDays => row.offline_oldest_days.is_some(),
        ChoiceKey::OpeningHours => row.opening_hours.is_some(),
        ChoiceKey::HoldByVolume => row.hold_by_volume.is_some(),
        ChoiceKey::ItemLimits => row.item_limits.is_some(),
        ChoiceKey::HoldItemInKit => row.hold_item_in_kit.is_some(),
        ChoiceKey::RecallGoesFirst => row.recall_goes_first.is_some(),
        ChoiceKey::OfflinePayments => row.offline_payments.is_some(),
        ChoiceKey::DifferenceClosedAlone => row.difference_closed_alone.is_some(),
        ChoiceKey::RequireCashSession => row.require_cash_session.is_some(),
        ChoiceKey::ReceiptNumbering => row.receipt_numbering.is_some(),
        ChoiceKey::NumberedCredits => row.numbered_credits.is_some(),
        ChoiceKey::DebtsNotCounted => row.debts_not_counted.is_some(),
        ChoiceKey::OpenReceiptAfterPayment => row.open_receipt_after_payment.is_some(),
        ChoiceKey::PatronNotes => row.patron_hold_notes.is_some(),
        ChoiceKey::PatronsChoosePickup => row.patrons_choose_pickup.is_some(),
        ChoiceKey::PatronsChooseLaterDay => row.patrons_choose_later_day.is_some(),
        ChoiceKey::RequiredDays => row.required_hold_days.is_some(),
        ChoiceKey::CountDaysAhead => row.count_holds_days_ahead.is_some(),
        ChoiceKey::LaterDayBlocksRenewal => row.later_day_blocks_renewal.is_some(),
        ChoiceKey::ExpiredPatronMayNot => row.expired_patron_may_not.is_some(),
        ChoiceKey::CreditsLowerRenewalDebt => row.credits_lower_renewal_debt.is_some(),
        ChoiceKey::RenewWhenFineIsPaid => row.renew_when_fine_is_paid.is_some(),
        ChoiceKey::StaffSetAutomaticRenewal => row.staff_set_automatic_renewal.is_some(),
        ChoiceKey::BlockWithdrawingWhen => row.block_withdrawing_when.is_some(),
        ChoiceKey::OverdueRestrictionEnd => row.overdue_restriction_end.is_some(),
        ChoiceKey::AutoUseCredits => row.auto_use_credits.is_some(),
        ChoiceKey::OverduesBlockCheckout => row.overdues_block_checkout.is_some(),
        ChoiceKey::AskPreviousLoan => row.ask_previous_loan.is_some(),
        ChoiceKey::PreviousLoanDays => row.previous_loan_days.is_some(),
        ChoiceKey::YoungerThanAudience => row.younger_than_audience.is_some(),
        ChoiceKey::TerminalLendsHeldItems => row.terminal_lends_held_items.is_some(),
        ChoiceKey::OwnDeviceLoans => row.own_device_loans.is_some(),
        ChoiceKey::OwnDeviceWithDebt => row.own_device_with_debt.is_some(),
        ChoiceKey::TerminalLendsLentItems => row.terminal_lends_lent_items.is_some(),
        ChoiceKey::TerminalAsksToCancel => row.terminal_asks_to_cancel.is_some(),
        ChoiceKey::TerminalTellsMessages => row.terminal_tells_messages.is_some(),
        ChoiceKey::TerminalTellsLocation => row.terminal_tells_location.is_some(),
        ChoiceKey::RestrictionBlocksRenewing => row.restriction_blocks_renewing.is_some(),
        ChoiceKey::BlockWithdrawnReturns => row.block_withdrawn_returns.is_some(),
        ChoiceKey::BlockLostReturns => row.block_lost_returns.is_some(),
        ChoiceKey::OverduesBlockRenewing => row.overdues_block_renewing.is_some(),
        ChoiceKey::FinesCalendar => row.fines_calendar.is_some(),
        ChoiceKey::FinesIncludeGracePeriod => row.fines_include_grace_period.is_some(),
        ChoiceKey::ChargeFinesOnClosedDays => row.charge_fines_on_closed_days.is_some(),
        ChoiceKey::SuspensionsCalendar => row.suspensions_calendar.is_some(),
        ChoiceKey::CumulativeRestrictionPeriods => row.cumulative_restriction_periods.is_some(),
        ChoiceKey::OverdueNoticeCalendar => row.overdue_notice_calendar.is_some(),
        ChoiceKey::DecreaseLoanHighHolds => row.decrease_loan_high_holds.is_some(),
        ChoiceKey::DecreaseLoanHighHoldsControl => row.decrease_loan_high_holds_control.is_some(),
        ChoiceKey::DecreaseLoanHighHoldsValue => row.decrease_loan_high_holds_value.is_some(),
        ChoiceKey::DecreaseLoanHighHoldsDuration => row.decrease_loan_high_holds_duration.is_some(),
        ChoiceKey::ItemBarcodeFallbackSearch => row.item_barcode_fallback_search.is_some(),
        ChoiceKey::MembershipExpiryDaysNotice => row.membership_expiry_days_notice.is_some(),
        ChoiceKey::HoldReminderDays => row.hold_reminder_days.is_some(),
        ChoiceKey::HoldForSuggester => row.hold_for_suggester.is_some(),
        ChoiceKey::WelcomeEmail => row.welcome_email.is_some(),
        ChoiceKey::PasswordChangeEmail => row.password_change_email.is_some(),
        ChoiceKey::PaymentReceiptEmail => row.payment_receipt_email.is_some(),
        ChoiceKey::NotifyBorrowerDeparture => row.notify_borrower_departure.is_some(),
        ChoiceKey::CardnumberShortest => row.cardnumber_shortest.is_some(),
        ChoiceKey::CardnumberLongest => row.cardnumber_longest.is_some(),
        ChoiceKey::PatronAgeRestriction => row.patron_age_restriction.is_some(),
        ChoiceKey::PatronSelfRegistrationAgeRestriction => {
            row.patron_self_registration_age_restriction.is_some()
        }
        ChoiceKey::ShowPatronFirstName => row.show_patron_first_name.is_some(),
        ChoiceKey::NoticeEmail => row.notice_email.is_some(),
        ChoiceKey::CopyToGuarantors => row.copy_to_guarantors.is_some(),
        ChoiceKey::TellWaitingHoldsAtCheckin => row.tell_waiting_holds_at_checkin.is_some(),
        ChoiceKey::TellDebtAtCheckin => row.tell_debt_at_checkin.is_some(),
        ChoiceKey::ConfirmParts => row.confirm_parts.is_some(),
        ChoiceKey::FeeOnCategoryChange => row.fee_on_category_change.is_some(),
        ChoiceKey::CategoryChangeByAge => row.category_change_by_age.is_some(),
        ChoiceKey::PatronRequiredFields => row.patron_required_fields.is_some(),
        ChoiceKey::PatronHiddenFields => row.patron_hidden_fields.is_some(),
        ChoiceKey::ServiceIdle => row.service_idle.is_some(),
        ChoiceKey::RenewalNotice => row.renewal_notice.is_some(),
        ChoiceKey::HoldPlacedPatronEmail => row.hold_placed_patron_email.is_some(),
        ChoiceKey::HoldPlacedLibraryEmail => row.hold_placed_library_email.is_some(),
        ChoiceKey::ClaimReturnedChargeFee => row.claim_returned_charge_fee.is_some(),
        ChoiceKey::ClaimReturnedLostValue => row.claim_returned_lost_value.is_some(),
        ChoiceKey::ClaimReturnedTermDays => row.claim_returned_term_days.is_some(),
        ChoiceKey::ClaimReturnedWarningThreshold => row.claim_returned_warning_threshold.is_some(),
        ChoiceKey::CleanUpReturnClaimsDays => row.clean_up_return_claims_days.is_some(),
        ChoiceKey::CanMarkHoldsToPullAsLost => row.can_mark_holds_to_pull_as_lost.is_some(),
        ChoiceKey::UpdateItemWhenLostFromHoldList => {
            row.update_item_when_lost_from_hold_list.is_some()
        }
        ChoiceKey::UpdateItemLostStatusWhenPaid => row.update_item_lost_status_when_paid.is_some(),
        ChoiceKey::UpdateItemLostStatusWhenWriteoff => {
            row.update_item_lost_status_when_writeoff.is_some()
        }
        ChoiceKey::PrintNoticesMaxLines => row.print_notices_max_lines.is_some(),
        ChoiceKey::EmailOverduesNoEmail => row.email_overdues_no_email.is_some(),
        ChoiceKey::UseDischarge => row.use_discharge.is_some(),
        ChoiceKey::DischargeOnDateAtOnce => row.discharge_on_date_at_once.is_some(),
        ChoiceKey::PatronFoldedFields => row.patron_folded_fields.is_some(),
        ChoiceKey::DependentPrefillFields => row.dependent_prefill_fields.is_some(),
        ChoiceKey::UpdateExpiryDateOnCategoryChange => {
            row.update_expiry_date_on_category_change.is_some()
        }
        ChoiceKey::UpdateMessagingPrefsOnCategoryChange => {
            row.update_messaging_prefs_on_category_change.is_some()
        }
        ChoiceKey::RestrictFailedNotices => row.restrict_failed_notices.is_some(),
        ChoiceKey::PatronChangesPickup => row.patron_changes_pickup.is_some(),
        ChoiceKey::PatronLoanNotes => row.patron_loan_notes.is_some(),
        ChoiceKey::AnyEdition => row.any_edition.is_some(),
        ChoiceKey::AnyEditionFeeEach => row.any_edition_fee_each.is_some(),
        ChoiceKey::PolicyConsent => row.policy_consent.is_some(),
        ChoiceKey::KeptPatronReports => row.kept_patron_reports.is_some(),
        ChoiceKey::KeptReports => row.kept_reports.is_some(),
        ChoiceKey::UnsubscribeReflectionDays => row.unsubscribe_reflection_days.is_some(),
        ChoiceKey::LastBorrowers => row.last_borrowers.is_some(),
        ChoiceKey::LastBorrowersDays => row.last_borrowers_days.is_some(),
        ChoiceKey::PatronActivity => row.patron_activity.is_some(),
        ChoiceKey::ChangeStaffPassword => row.change_staff_password.is_some(),
        ChoiceKey::LoanCountFields => row.loan_count_fields.is_some(),
        ChoiceKey::RenewalBase => row.renewal_base.is_some(),
        ChoiceKey::AutomaticRenewalBase => row.automatic_renewal_base.is_some(),
        ChoiceKey::AutomaticRenewalNotices => row.automatic_renewal_notices.is_some(),
        ChoiceKey::PatronsControlAutomaticRenewal => {
            row.patrons_control_automatic_renewal.is_some()
        }
        ChoiceKey::OnSiteCheckouts => row.on_site_checkouts.is_some(),
        ChoiceKey::RecordLocalUse => row.record_local_use.is_some(),
        ChoiceKey::EnrolmentRenewalBase => row.enrolment_renewal_base.is_some(),
        ChoiceKey::PatronsSuspendHolds => row.patrons_suspend_holds.is_some(),
        ChoiceKey::ExpireWaitingHolds => row.expire_waiting_holds.is_some(),
        ChoiceKey::TotalHoldsLimit => row.total_holds_limit.is_some(),
        ChoiceKey::DecreaseLoanHighHoldsIgnoreStatuses => {
            row.decrease_loan_high_holds_ignore_statuses.is_some()
        }
    }
}

/// An amount as typed in the form: the language's separator, no thousands mark.
fn amount_field(t: &I18n, limit: MoneyLimit) -> String {
    limit
        .amount()
        .map(|amount| crate::circulation::money(t, amount))
        .unwrap_or_default()
}

/// The button checked for `value`: `yes`, `no`, `no_limit`, `limit` or a value's name.
const fn picked(value: &ChoiceValue) -> &'static str {
    match value {
        ChoiceValue::Boolean(true) => "yes",
        ChoiceValue::Boolean(false) => "no",
        ChoiceValue::MoneyLimit(MoneyLimit::NoLimit) => "no_limit",
        ChoiceValue::MoneyLimit(MoneyLimit::Above(_)) => "limit",
        ChoiceValue::Option(name) => name.0,
        ChoiceValue::WholeNumber(_) => "number",
        ChoiceValue::OptionSet(_) => "set",
        ChoiceValue::Text(_) => "text",
    }
}

/// The name of the field of a text and what is typed in it, by what it reads.
const fn text_field(format: TextFormat) -> (&'static str, &'static str) {
    match format {
        TextFormat::Networks => ("choice-networks", "choice-networks-hint"),
        TextFormat::Email => ("choice-address", "choice-address-hint"),
        TextFormat::OrganizationCode => ("choice-code", "choice-code-hint"),
        TextFormat::Paragraph => ("choice-paragraph", "choice-paragraph-hint"),
        TextFormat::Lines => ("choice-lines", "choice-lines-hint"),
        TextFormat::MarcField => ("choice-marc-field", "choice-marc-field-hint"),
        TextFormat::TermPage => ("choice-term-page", "choice-term-page-hint"),
        TextFormat::Sites => ("choice-sites", "choice-sites-hint"),
    }
}

fn choice_shown(t: &I18n, names: &Names, shown: &Shown, choice: ChoiceKey) -> ChoiceShown {
    let info = choice.info();
    let resolved = in_force(&shown.policy, choice);
    let last = last_change(&shown.changes, choice).map(|last| last_text(t, choice, &last));
    let typed = shown.typed.as_ref().filter(|typed| typed.choice == choice);
    // The form shows what the person typed, else the value in force.
    let value = typed
        .and_then(|typed| typed.value.clone())
        .unwrap_or_else(|| resolved.value.clone());
    let amount = match (typed, &value) {
        (Some(typed), _) => typed.amount.clone(),
        (None, ChoiceValue::MoneyLimit(limit)) => amount_field(t, *limit),
        (None, ChoiceValue::WholeNumber(number)) => number.to_string(),
        (None, ChoiceValue::Text(text)) => text.clone(),
        (None, ChoiceValue::Boolean(_) | ChoiceValue::Option(_) | ChoiceValue::OptionSet(_)) => {
            String::new()
        }
    };
    ChoiceShown {
        key: info.key,
        anchor: anchor(choice),
        question: t.get(info.question),
        field: match info.value {
            ChoiceType::Boolean { .. } => "yes_no",
            ChoiceType::MoneyLimit { .. } => "money",
            ChoiceType::Options { .. } => "list",
            ChoiceType::WholeNumber { .. } => "number",
            ChoiceType::OptionSet { .. } => "set",
            ChoiceType::Text {
                format: TextFormat::Paragraph | TextFormat::Lines,
                ..
            } => "paragraph",
            ChoiceType::Text { .. } => "text",
        },
        reads: match info.value {
            ChoiceType::Text { format, .. } => {
                let (label, hint) = text_field(format);
                Some((t.get(label), t.get(hint)))
            }
            _ => None,
        },
        options: match info.value {
            ChoiceType::Options { values, .. } | ChoiceType::OptionSet { values, .. } => values
                .iter()
                .map(|name| (*name, t.get(&format!("{}-{name}", info.question))))
                .collect(),
            ChoiceType::Boolean { .. }
            | ChoiceType::MoneyLimit { .. }
            | ChoiceType::WholeNumber { .. }
            | ChoiceType::Text { .. } => Vec::new(),
        },
        picked: picked(&value),
        exceptions: exceptions::shown(t, names, shown, (choice, resolved.value.clone())),
        checked: match value {
            ChoiceValue::OptionSet(set) => set.names(),
            _ => Vec::new(),
        },
        amount,
        most: most(choice).to_string(),
        reason: typed.map(|typed| typed.reason.clone()).unwrap_or_default(),
        needs_reason: !matches!(info.sensitivity, Sensitivity::Ordinary),
        source: source_text(t, choice, resolved.value.clone(), resolved.source),
        origin: match (info.koha_job, info.no_koha_origin) {
            (Some(script), _) => t.get_with("choice-origin-script", "script", script),
            (None, Some(reason)) => t.get(reason),
            (None, None) => t.get_with("choice-origin", "names", &info.koha_origin.join(", ")),
        },
        applies: applies_text(t, info),
        preview: shown
            .impacts
            .iter()
            .find(|(key, _, _)| *key == choice)
            .and_then(|(_, value, impact)| {
                impact.map(|impact| preview_text(t, choice, impact, value.clone()))
            }),
        hidden: from_file::hidden(
            t,
            &shown.file,
            choice,
            (resolved.value, saved(&shown.rows, choice)),
        ),
        saved: saved(&shown.rows, choice),
        row_version: shown.rows.version(choice),
        locked: None,
        missing: None,
        undo: last.as_ref().map(|(_, undo)| undo.clone()),
        last: last.map(|(text, _)| text),
    }
}

/// What `elzevir.toml` still lacks for a choice that is on to work on the OPAC (item 89).
fn missing(state: &AppState, choice: ChoiceKey, policy: &Policies) -> Option<String> {
    let config = &state.inner.config;
    let (on, needs_mail) = match choice {
        ChoiceKey::PasswordReset => (policy.opac.password_reset().value, true),
        ChoiceKey::ListSharing => (policy.opac.list_sharing().value, false),
        ChoiceKey::SelfRegistrationVerify => (policy.opac.self_registration_verify().value, true),
        ChoiceKey::SelfRegistration => {
            let on = policy.opac.self_registration().value;
            let lacks = !policy.opac.registration_category_marked()
                && state
                    .registration
                    .as_ref()
                    .is_none_or(|door| door.file.is_none());
            return (on && lacks).then(|| state.inner.i18n.get("choice-missing-category"));
        }
        ChoiceKey::MaxTotalSuggestions | ChoiceKey::SuggestionPeriodDays => {
            let chosen = |number: u32| number > 0;
            let alone = chosen(policy.opac.max_total_suggestions().value)
                != chosen(policy.opac.suggestion_period_days().value);
            return alone.then(|| state.inner.i18n.get("choice-missing-suggestion-period"));
        }
        ChoiceKey::OrdersFrom
        | ChoiceKey::OrdersReplyTo
        | ChoiceKey::ClaimsFrom
        | ChoiceKey::ClaimsReplyTo => {
            let address = match choice {
                ChoiceKey::OrdersFrom => policy.technical.orders_from(),
                ChoiceKey::OrdersReplyTo => policy.technical.orders_reply_to(),
                ChoiceKey::ClaimsFrom => policy.technical.claims_from(),
                _ => policy.technical.claims_reply_to(),
            };
            return (!address.value.is_empty() && !config.notice_mail.sends())
                .then(|| state.inner.i18n.get("choice-missing-mail-server"));
        }
        ChoiceKey::RequestMails => {
            let on = policy.opac.request_mails().value != RequestMails::NONE;
            return (on && !config.notice_mail.sends())
                .then(|| state.inner.i18n.get("choice-missing-mail-server"));
        }
        ChoiceKey::NewSuggestionMail => {
            let on = policy.opac.new_suggestion_mail().value != SuggestionMail::Nobody;
            return (on && !config.notice_mail.sends())
                .then(|| state.inner.i18n.get("choice-missing-mail-server"));
        }
        ChoiceKey::RegistrationMail => {
            let on = policy.opac.registration_mail().value != RegistrationMail::Nobody;
            return (on && !config.notice_mail.sends())
                .then(|| state.inner.i18n.get("choice-missing-mail-server"));
        }
        ChoiceKey::OthersSuggestions | ChoiceKey::VisitorSuggestions => {
            let on = policy.opac.others_suggestions().value
                && choice == ChoiceKey::OthersSuggestions
                || policy.opac.visitor_suggestions().value
                    && choice == ChoiceKey::VisitorSuggestions;
            return (on && !policy.opac.purchase_suggestions().value)
                .then(|| state.inner.i18n.get("choice-missing-suggestions"));
        }
        _ => return None,
    };
    let lacks_mail = needs_mail && !config.notice_mail.sends();
    let key = match (config.list_sharing.is_none(), lacks_mail) {
        (false, false) => return None,
        (true, false) => "choice-missing-address",
        (false, true) => "choice-missing-mail",
        (true, true) => "choice-missing-address-and-mail",
    };
    on.then(|| state.inner.i18n.get(key))
}

/// The choices that say nothing to a library where no rule charges an overdue fine
/// (docs/specs/operations/library-profiles.md, item 32).
const ONLY_ABOUT_FINES: [ChoiceKey; 3] = [
    ChoiceKey::OverdueFineCap,
    ChoiceKey::ChargeFinesOnClosedDays,
    ChoiceKey::RenewWhenFineIsPaid,
];

/// Draws the page.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    shown: &Shown,
    notice: Option<String>,
    refused: Option<(StatusCode, String)>,
) -> Response {
    let t = &state.inner.i18n;
    let Some(names) = names(state).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let mut groups: Vec<ChoiceGroupShown> = Vec::new();
    let mut group_keys: Vec<&str> = Vec::new();
    let there = |choice: &ChoiceKey| state.modules.has_choice(choice.info().key);
    for choice in ChoiceKey::ALL.into_iter().filter(there) {
        let group = choice.info().group;
        let mut one = ChoiceShown {
            locked: crate::staff_bar::locked(t, session, choice_permission(choice)),
            missing: missing(state, choice, &shown.policy),
            ..choice_shown(t, &names, shown, choice)
        };
        if !shown.fines && ONLY_ABOUT_FINES.contains(&choice) && one.hidden.is_none() {
            one.hidden = Some(t.get("choice-without-fines"));
        }
        if let Some(existing) = group_keys
            .iter()
            .position(|key| *key == group)
            .and_then(|index| groups.get_mut(index))
        {
            existing.choices.push(one);
        } else {
            group_keys.push(group);
            groups.push(ChoiceGroupShown {
                name: t.get(group),
                file: from_file::offered(t, (&shown.file, &shown.rows), session, group),
                choices: vec![one],
            });
        }
    }
    let status = refused
        .as_ref()
        .map_or(StatusCode::OK, |(status, _)| *status);
    let body = render(&StaffCirculationChoices {
        t,
        csrf: &session.csrf,
        groups,
        reasons_link: keeps_reasons(state, session),
        notice,
        refused: refused.map(|(_, message)| message),
    });
    (status, body).into_response()
}

/// Query string of the page: what the last change did.
#[derive(Default, Deserialize)]
pub(crate) struct PageParams {
    #[serde(default)]
    feito: Option<String>,
}

/// `GET /equipe/admin/escolhas`: the choices (item 17).
pub(crate) async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let shown = match read(&store, None, crate::circulation::now(&state)).await {
        Ok(shown) => shown,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notice = match params.feito.as_deref() {
        Some("salvo") => Some(t.get("choices-saved")),
        Some("arquivo") => Some(t.get("choices-file-taken")),
        Some("excecao") => Some(t.get("choices-exception-saved")),
        Some("sem-excecao") => Some(t.get("choices-exception-removed")),
        Some("padrao") => Some(t.get("choices-reset-done")),
        _ => None,
    };
    page(&state, &session, &shown, notice, None).await
}

/// The fields a choice's form posts.
pub(crate) struct ChoiceFields {
    csrf: String,
    row_version: i64,
    choice: String,
    action: String,
    /// The radio button picked; for a set choice, every box checked, joined by commas.
    value: String,
    /// The amount typed for a money choice whose value is `limit`, or the number of a
    /// whole-number choice.
    amount: String,
    /// Why, for a choice that moves money or blocks patrons (item 23).
    reason: String,
    /// The undo button: `save:yes`, `save:no`, `save:no_limit`, `save:c<cents>`,
    /// `save:n<number>`, `save:` and the names of a set, or `reset:`, in place of the
    /// action and value (item 20).
    undo: String,
}

/// The most boxes a set's form posts: the most values a set choice of the registry declares.
fn most_checked() -> usize {
    ChoiceKey::ALL
        .into_iter()
        .map(|choice| match choice.info().value {
            ChoiceType::OptionSet { values, .. } => values.len(),
            _ => 1,
        })
        .max()
        .unwrap_or(1)
}

/// What stands for more boxes than any form has: no set has this name, so the form is
/// refused, and nothing is dropped in silence (policy-choices.md, item 20b).
const TOO_MANY: &str = "?";

impl ChoiceFields {
    /// The fields from the form's pairs, where a set's checked boxes repeat `value`; a
    /// field the form does not send is empty, and more than [`most_checked`] values are
    /// [`TOO_MANY`].
    fn from_pairs(pairs: Vec<(String, String)>) -> Self {
        let mut fields = Self {
            csrf: String::new(),
            row_version: 0,
            choice: String::new(),
            action: String::new(),
            value: String::new(),
            amount: String::new(),
            reason: String::new(),
            undo: String::new(),
        };
        let mut values: Vec<String> = Vec::new();
        let most = most_checked();
        for (name, text) in pairs {
            match name.as_str() {
                "csrf" => fields.csrf = text,
                "row_version" => fields.row_version = text.trim().parse().unwrap_or(0),
                "choice" => fields.choice = text,
                "action" => fields.action = text,
                "value" if values.len() < most => values.push(text),
                "value" => values = vec![TOO_MANY.to_owned(); most],
                "amount" => fields.amount = text,
                "reason" => fields.reason = text,
                "undo" => fields.undo = text,
                _ => {}
            }
        }
        fields.value = values.join(",");
        fields
    }
}

/// What the fields ask for.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    /// A command to apply.
    Change(CirculationSettingsCommand),
    /// The impact of a value, without saving it.
    Preview(ChoiceKey, ChoiceValue),
}

/// Why the fields ask for nothing.
#[derive(Debug, PartialEq, Eq)]
enum Unasked {
    /// They name no choice, no action, or a value no form sends.
    Malformed,
    /// The amount typed is not an amount.
    Amount(ChoiceKey),
    /// The number typed is not a whole number of zero or more.
    Number(ChoiceKey),
    /// The text typed is not what the choice reads.
    Text(ChoiceKey),
}

/// The value the fields name for `choice`.
fn value_of(choice: ChoiceKey, value: &str, amount: &str) -> Result<ChoiceValue, Unasked> {
    match (choice.info().value, value) {
        (ChoiceType::Boolean { .. }, "yes") => Ok(ChoiceValue::Boolean(true)),
        (ChoiceType::Boolean { .. }, "no") => Ok(ChoiceValue::Boolean(false)),
        (ChoiceType::MoneyLimit { .. }, "no_limit") => {
            Ok(ChoiceValue::MoneyLimit(MoneyLimit::NoLimit))
        }
        (ChoiceType::MoneyLimit { .. }, "limit") => crate::patron_account::typed_amount(amount)
            .map(|amount| ChoiceValue::MoneyLimit(MoneyLimit::Above(amount)))
            .ok_or(Unasked::Amount(choice)),
        (ChoiceType::MoneyLimit { .. }, cents) => cents
            .strip_prefix('c')
            .and_then(|cents| cents.parse::<i64>().ok())
            .map(|cents| ChoiceValue::MoneyLimit(MoneyLimit::Above(Money(cents))))
            .ok_or(Unasked::Malformed),
        (ChoiceType::Options { .. }, name) => OptionName::declared(name)
            .map(ChoiceValue::Option)
            .filter(|value| value.fits(choice))
            .ok_or(Unasked::Malformed),
        (ChoiceType::WholeNumber { .. }, "number") => whole_number(amount)
            .map(ChoiceValue::WholeNumber)
            .ok_or(Unasked::Number(choice)),
        (ChoiceType::WholeNumber { .. }, undone) => undone
            .strip_prefix('n')
            .and_then(whole_number)
            .map(ChoiceValue::WholeNumber)
            .ok_or(Unasked::Malformed),
        // The checked boxes, joined by commas; none checked is the empty set.
        (ChoiceType::OptionSet { .. }, names) => OptionSet::from_text(names)
            .map(ChoiceValue::OptionSet)
            .filter(|value| value.fits(choice))
            .ok_or(Unasked::Malformed),
        (ChoiceType::Text { format, .. }, "text") => text_value(format, amount)
            .map(ChoiceValue::Text)
            .ok_or(Unasked::Text(choice)),
        (ChoiceType::Text { format, .. }, undone) => undone
            .strip_prefix('t')
            .and_then(|text| text_value(format, text))
            .map(ChoiceValue::Text)
            .ok_or(Unasked::Malformed),
        (ChoiceType::Boolean { .. }, _) => Err(Unasked::Malformed),
    }
}

/// A whole number as typed: digits only, blanks around them allowed.
fn whole_number(typed: &str) -> Option<u32> {
    let typed = typed.trim();
    if typed.is_empty() || !typed.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    typed.parse().ok()
}

/// What the fields ask for, or why they ask for nothing.
fn command(fields: &ChoiceFields) -> Result<Asked, Unasked> {
    let choice = ChoiceKey::from_key(&fields.choice).ok_or(Unasked::Malformed)?;
    let (action, value, amount) = if fields.undo.is_empty() {
        (
            fields.action.as_str(),
            fields.value.as_str(),
            fields.amount.as_str(),
        )
    } else {
        let (action, value) = fields.undo.split_once(':').ok_or(Unasked::Malformed)?;
        (action, value, "")
    };
    let row_version = fields.row_version;
    let reason = Some(fields.reason.trim().to_owned()).filter(|reason| !reason.is_empty());
    match action {
        "save" => Ok(Asked::Change(CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value: value_of(choice, value, amount)?,
            row_version,
            reason,
        })),
        "preview" => Ok(Asked::Preview(choice, value_of(choice, value, amount)?)),
        "reset" => Ok(Asked::Change(CirculationSettingsCommand::Reset {
            choice: Choice(choice),
            row_version,
            reason,
        })),
        _ => Err(Unasked::Malformed),
    }
}

/// The refusal's message: what happened, and what to do next.
pub(crate) fn refusal_text(t: &I18n, refusal: CirculationSettingsRefusal) -> String {
    match refusal {
        CirculationSettingsRefusal::Stale => t.get("choices-error-stale"),
        CirculationSettingsRefusal::OtherRow(Choice(key))
        | CirculationSettingsRefusal::WrongType(Choice(key))
        | CirculationSettingsRefusal::NoException(Choice(key))
        | CirculationSettingsRefusal::OtherPermission(Choice(key)) => {
            t.get_with("choices-error-value", "choice", &t.get(key.info().question))
        }
        CirculationSettingsRefusal::ExceptionGone(_) => t.get("choices-error-exception-gone"),
        CirculationSettingsRefusal::NegativeAmount(Choice(key)) => t.get_with(
            "choices-error-amount",
            "choice",
            &t.get(key.info().question),
        ),
        CirculationSettingsRefusal::IssueCount(Choice(key)) => t.get_with(
            "choices-error-issue-count",
            "choice",
            &t.get(key.info().question),
        ),
        CirculationSettingsRefusal::AboveMost(Choice(key)) => t.get_texts(
            "choices-error-above-most",
            &[
                ("choice", &t.get(key.info().question)),
                ("max", &most(key).to_string()),
            ],
        ),
        CirculationSettingsRefusal::ReasonRequired(Choice(key)) => t.get_with(
            "choices-error-reason",
            "choice",
            &t.get(key.info().question),
        ),
        CirculationSettingsRefusal::NoEmergencyAccess => t.get("choices-error-no-emergency"),
        CirculationSettingsRefusal::NothingInProfile => t.get("profile-error-nothing"),
        CirculationSettingsRefusal::ProfileReason => t.get("profile-error-reason"),
        CirculationSettingsRefusal::NotUndoable => t.get("profile-error-undo"),
        CirculationSettingsRefusal::ProfileRule(kind) => t.get_with(
            "profile-error-rule",
            "rule",
            &crate::circulation_rules::label(t, kind),
        ),
        // The register of exception reasons has its own page, which names the reason.
        CirculationSettingsRefusal::ExceptionReason(refusal) => t.get_texts(
            refusal.message_key(),
            &[
                ("name", ""),
                (
                    "max",
                    &elzevir_app::desk_exceptions::MAX_REASON_CHARS.to_string(),
                ),
            ],
        ),
    }
}

/// What the person typed, to show again with a preview or a refusal.
fn typed(fields: &ChoiceFields) -> Option<Typed> {
    let choice = ChoiceKey::from_key(&fields.choice)?;
    Some(Typed {
        choice,
        value: value_of(choice, &fields.value, &fields.amount).ok(),
        amount: fields.amount.chars().take(TEXT_MAX_CHARS).collect(),
        reason: fields
            .reason
            .chars()
            .take(elzevir_app::circulation_settings::REASON_MAX_CHARS)
            .collect(),
    })
}

/// The page again, with what the person typed, and a refusal when there is one.
async fn again(
    state: &AppState,
    session: &ActiveSession,
    store: &Arc<dyn CirculationSettingsStore>,
    fields: &ChoiceFields,
    refused: Option<String>,
) -> Response {
    match read(store, typed(fields), crate::circulation::now(state)).await {
        Ok(shown) => {
            let refused = refused.map(|message| (StatusCode::UNPROCESSABLE_ENTITY, message));
            Box::pin(page(state, session, &shown, None, refused)).await
        }
        Err(response) => *response,
    }
}

/// `POST /equipe/admin/escolhas`: saves one choice, empties it, or undoes its last
/// change, over the version read (items 18 and 20).
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let fields = ChoiceFields::from_pairs(pairs);
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    // The page offers no button for a choice the account cannot change, so only a form made
    // by hand sends one; the writer checks it once more.
    if let Some(needed) = ChoiceKey::from_key(&fields.choice)
        .map(choice_permission)
        .filter(|needed| !session.identity.can(*needed))
    {
        return crate::refusal::lacks(&[needed]);
    }
    let command = match command(&fields) {
        Ok(Asked::Change(command)) => command,
        // A preview saves nothing: the page comes back with the impact of the value typed.
        Ok(Asked::Preview(..)) => {
            return Box::pin(again(&state, &session, &store, &fields, None)).await;
        }
        Err(
            wrong @ (Unasked::Amount(choice) | Unasked::Number(choice) | Unasked::Text(choice)),
        ) => {
            let t = &state.inner.i18n;
            let key = match wrong {
                Unasked::Number(_) => "choices-error-number",
                Unasked::Text(_) => match choice.info().value {
                    ChoiceType::Text {
                        format: TextFormat::OrganizationCode,
                        ..
                    } => "choices-error-code",
                    ChoiceType::Text {
                        format: TextFormat::Email,
                        ..
                    } => "choices-error-email",
                    ChoiceType::Text {
                        format: TextFormat::Paragraph,
                        ..
                    } => "choices-error-paragraph",
                    ChoiceType::Text {
                        format: TextFormat::Lines,
                        ..
                    } => "choices-error-lines",
                    ChoiceType::Text {
                        format: TextFormat::MarcField,
                        ..
                    } => "choices-error-marc-field",
                    ChoiceType::Text {
                        format: TextFormat::TermPage,
                        ..
                    } => "choices-error-term-page",
                    ChoiceType::Text {
                        format: TextFormat::Sites,
                        ..
                    } => "choices-error-sites",
                    _ => "choices-error-networks",
                },
                Unasked::Amount(_) | Unasked::Malformed => "choices-error-amount",
            };
            let message = t.get_with(key, "choice", &t.get(choice.info().question));
            return Box::pin(again(&state, &session, &store, &fields, Some(message))).await;
        }
        Err(Unasked::Malformed) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let done = match command {
        CirculationSettingsCommand::Reset { .. } => "padrao",
        _ => "salvo",
    };
    let writer = Arc::clone(&store);
    let actor = session.identity.id;
    let result = tokio::task::spawn_blocking(move || writer.change(actor, command))
        .await
        .unwrap_or_else(|error| Err(CirculationSettingsError::Unavailable(error.to_string())));
    match result {
        Ok(()) => {
            crate::access_limits::refresh(&state).await;
            Redirect::to(&format!("{PAGE}?feito={done}")).into_response()
        }
        Err(CirculationSettingsError::Refused(refusal)) => {
            // The page comes back with what is stored now, so the person sees what the
            // other change left before choosing again.
            let message = refusal_text(&state.inner.i18n, refusal);
            // A stale version shows what is stored now; any other refusal keeps what the
            // person typed, so the reason or the amount is not lost.
            let fields = if refusal == CirculationSettingsRefusal::Stale {
                ChoiceFields {
                    choice: String::new(),
                    ..fields
                }
            } else {
                fields
            };
            Box::pin(again(&state, &session, &store, &fields, Some(message))).await
        }
        Err(CirculationSettingsError::Busy | CirculationSettingsError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

#[cfg(test)]
mod channel_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(action: &str, value: &str, undo: &str) -> ChoiceFields {
        ChoiceFields {
            csrf: String::new(),
            row_version: 4,
            choice: "circulation.due_date.return_before_expiry".to_owned(),
            action: action.to_owned(),
            value: value.to_owned(),
            amount: String::new(),
            reason: String::new(),
            undo: undo.to_owned(),
        }
    }

    #[test]
    fn every_option_of_every_choice_has_its_text_in_both_languages() {
        use elzevir_data::policy_choice::ChoiceType;
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for choice in ChoiceKey::ALL {
                let info = choice.info();
                let mut keys = vec![info.question.to_owned(), info.search_words.to_owned()];
                if let ChoiceType::Options { values, .. } | ChoiceType::OptionSet { values, .. } =
                    info.value
                {
                    keys.extend(
                        values
                            .iter()
                            .map(|name| format!("{}-{name}", info.question)),
                    );
                }
                for key in keys {
                    assert!(t.has(&key), "no text for {key}");
                }
            }
        }
    }

    /// Every box of every set choice is saved, and more boxes than the form has are refused
    /// (policy-choices.md, item 20b).
    #[test]
    fn every_box_checked_is_saved() {
        let posted = |choice: ChoiceKey, values: &[&str]| {
            let mut pairs = vec![
                ("choice".to_owned(), choice.key().to_owned()),
                ("action".to_owned(), "save".to_owned()),
            ];
            let checked = values
                .iter()
                .map(|value| ("value".to_owned(), (*value).to_owned()));
            pairs.extend(checked);
            command(&ChoiceFields::from_pairs(pairs))
        };
        for choice in ChoiceKey::ALL {
            let ChoiceType::OptionSet { values, .. } = choice.info().value else {
                continue;
            };
            let Ok(Asked::Change(CirculationSettingsCommand::Save { value, .. })) =
                posted(choice, values)
            else {
                panic!("{}", choice.key());
            };
            let all = OptionSet::of(values.iter().copied()).unwrap();
            assert_eq!(value, ChoiceValue::OptionSet(all), "{}", choice.key());
            let more = vec![values[0]; most_checked() + 1];
            assert_eq!(posted(choice, &more), Err(Unasked::Malformed));
        }
    }

    #[test]
    fn the_undo_button_wins_over_the_radio() {
        let choice = Choice(ChoiceKey::ReturnBeforeExpiry);
        assert_eq!(
            command(&fields("save", "yes", "")),
            Ok(Asked::Change(CirculationSettingsCommand::Save {
                choice,
                value: ChoiceValue::Boolean(true),
                row_version: 4,
                reason: None,
            }))
        );
        assert_eq!(
            command(&fields("save", "yes", "reset:")),
            Ok(Asked::Change(CirculationSettingsCommand::Reset {
                choice,
                row_version: 4,
                reason: None,
            }))
        );
        assert_eq!(
            command(&fields("save", "maybe", "")),
            Err(Unasked::Malformed)
        );
        assert_eq!(command(&fields("drop", "", "")), Err(Unasked::Malformed));
        let mut unknown = fields("save", "yes", "");
        unknown.choice = "circulation.due_date".to_owned();
        assert_eq!(command(&unknown), Err(Unasked::Malformed));
    }

    /// A whole number is typed in the field and undone as `n` and the number; a set comes
    /// from the repeated boxes, none checked being the empty set.
    #[test]
    fn number_and_set_fields_read_what_was_typed_or_checked() {
        let pairs = |list: &[(&str, &str)]| {
            ChoiceFields::from_pairs(
                list.iter()
                    .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
                    .collect(),
            )
        };
        let duration = ChoiceKey::DecreaseLoanHighHoldsDuration;
        let typed = |amount: &str| {
            pairs(&[
                ("row_version", "4"),
                ("choice", duration.key()),
                ("action", "save"),
                ("value", "number"),
                ("amount", amount),
            ])
        };
        assert!(matches!(
            command(&typed(" 7 ")),
            Ok(Asked::Change(CirculationSettingsCommand::Save {
                value: ChoiceValue::WholeNumber(7),
                row_version: 4,
                ..
            }))
        ));
        for wrong in ["", "-1", "7 days", "1.5", "99999999999"] {
            assert_eq!(
                command(&typed(wrong)),
                Err(Unasked::Number(duration)),
                "{wrong:?}"
            );
        }
        let mut undo = typed("");
        undo.undo = "save:n12".to_owned();
        assert!(matches!(
            command(&undo),
            Ok(Asked::Change(CirculationSettingsCommand::Save {
                value: ChoiceValue::WholeNumber(12),
                ..
            }))
        ));
        assert_eq!(undo_value(Some(ChoiceValue::WholeNumber(12))), "save:n12");
        let statuses = ChoiceKey::DecreaseLoanHighHoldsIgnoreStatuses;
        let checked = |boxes: &[&str]| {
            let mut list = vec![("choice", statuses.key()), ("action", "save")];
            list.extend(boxes.iter().map(|name| ("value", *name)));
            command(&pairs(&list))
        };
        let set = OptionSet::from_text("damaged,withdrawn").unwrap();
        assert!(matches!(
            checked(&["withdrawn", "damaged"]),
            Ok(Asked::Change(CirculationSettingsCommand::Save {
                value: ChoiceValue::OptionSet(found),
                ..
            })) if found == set
        ));
        assert!(matches!(
            checked(&[]),
            Ok(Asked::Change(CirculationSettingsCommand::Save {
                value: ChoiceValue::OptionSet(OptionSet::EMPTY),
                ..
            }))
        ));
        assert_eq!(checked(&["shelved"]), Err(Unasked::Malformed));
        assert_eq!(
            undo_value(Some(ChoiceValue::OptionSet(set))),
            "save:damaged,withdrawn"
        );
        assert_eq!(
            undo_value(Some(ChoiceValue::OptionSet(OptionSet::EMPTY))),
            "save:"
        );
    }

    /// An amount is typed with a comma or a point; "No limit" is its own value; the undo
    /// carries cents; a preview saves nothing.
    #[test]
    fn money_fields_read_an_amount_or_no_limit() {
        let cap = ChoiceKey::OverdueFineCap;
        let mut typed = fields("save", "limit", "");
        typed.choice = cap.key().to_owned();
        typed.amount = " 20,50 ".to_owned();
        typed.reason = " board decision ".to_owned();
        let limit = ChoiceValue::MoneyLimit(MoneyLimit::Above(Money(2_050)));
        assert_eq!(
            command(&typed),
            Ok(Asked::Change(CirculationSettingsCommand::Save {
                choice: Choice(cap),
                value: limit.clone(),
                row_version: 4,
                reason: Some("board decision".to_owned()),
            }))
        );
        typed.action = "preview".to_owned();
        assert_eq!(command(&typed), Ok(Asked::Preview(cap, limit.clone())));
        typed.amount = "abc".to_owned();
        assert_eq!(command(&typed), Err(Unasked::Amount(cap)));
        typed.value = "no_limit".to_owned();
        assert_eq!(
            command(&typed),
            Ok(Asked::Preview(
                cap,
                ChoiceValue::MoneyLimit(MoneyLimit::NoLimit)
            ))
        );
        typed.undo = "save:c500".to_owned();
        assert!(matches!(
            command(&typed),
            Ok(Asked::Change(CirculationSettingsCommand::Save {
                value: ChoiceValue::MoneyLimit(MoneyLimit::Above(Money(500))),
                ..
            }))
        ));
        assert_eq!(undo_value(Some(limit)), "save:c2050");
        assert_eq!(
            undo_value(Some(ChoiceValue::MoneyLimit(MoneyLimit::NoLimit))),
            "save:no_limit"
        );
        typed.undo = "save:yes".to_owned();
        assert_eq!(command(&typed), Err(Unasked::Malformed));
    }
}
