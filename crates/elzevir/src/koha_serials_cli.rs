// SPDX-License-Identifier: GPL-3.0-or-later
//! The serial frequencies, numbering patterns and subscriptions of `migrate-koha` and
//! `switch-from-koha` (docs/specs/serials/frequencies-and-patterns.md, items 21 to 25;
//! subscriptions.md, items 25 to 27).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::{
    KohaPlan, KohaSerialsMigrated, NamedRow, SerialsRead, SubscriptionLeftOut, SubscriptionsRead,
};
use elzevir_app::serials::{SerialCommand, SerialOutput};
use elzevir_app::subscriptions::{SubscriptionCommand, SubscriptionOutput};
use elzevir_domain::serial::frequency::RuleRefusal;
use elzevir_domain::serial::numbering::{PatternRepair, Slot};
use elzevir_store::CommandFailed;
use elzevir_store::ElzevirStore;

/// The frequencies and patterns, written in one command.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<(KohaSerialsMigrated, SerialsRead), String> {
    let (batch, read) = plan.serials_batch();
    let answer = store
        .submit(WriteCommand::Serials(SerialCommand::MigrateKoha {
            batch: Box::new(batch),
        }))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::Serials(SerialOutput::KohaMigrated(done)) = answer else {
        return Err("unexpected answer from the store".to_owned());
    };
    Ok((done, read))
}

pub(crate) const fn refusal(why: RuleRefusal) -> &'static str {
    match why {
        RuleRefusal::BadCount => "a count outside 1 to 99",
        RuleRefusal::BothAboveOne => "both counts above 1",
        RuleRefusal::UnknownUnit => "an unknown unit",
    }
}

const fn letter(slot: Slot) -> &'static str {
    match slot {
        Slot::X => "X",
        Slot::Y => "Y",
        Slot::Z => "Z",
    }
}

fn repair(repair: &PatternRepair) -> String {
    match repair {
        PatternRepair::KeptAsText(word) => format!("{{{word}}} kept as text"),
        PatternRepair::StepSetToOne(slot) => format!("counter {} every set to 1", letter(*slot)),
        PatternRepair::FilledWithZero(slot) => {
            format!("counter {}'s empty numbers read as 0", letter(*slot))
        }
        PatternRepair::Clamped(slot) => {
            format!("counter {}'s numbers brought within ±999999", letter(*slot))
        }
    }
}

fn row(named: &NamedRow) -> String {
    format!("{} \"{}\"", named.koha_id, named.name)
}

/// The report: names and numbering rules only, which are the library's settings, never
/// patron data (items 22 to 24).
pub(crate) fn report(done: &KohaSerialsMigrated, read: &SerialsRead) -> String {
    let mut text = format!(
        "serial frequencies: {} as factory rows, {} of the library; numbering patterns: {} \
         as factory rows, {} of the library; {} found again from an earlier switch\n",
        done.factory_frequencies,
        done.library_frequencies,
        done.factory_patterns,
        done.library_patterns,
        done.again,
    );
    // Writing to a String cannot fail.
    for (named, why) in &read.refused {
        writeln!(
            text,
            "serial frequency left out: {}: {}",
            row(named),
            refusal(*why)
        )
        .unwrap_or_default();
    }
    for (named, factory) in &read.frequency_names {
        writeln!(
            text,
            "serial frequency {} became the factory row {}",
            row(named),
            factory.key()
        )
        .unwrap_or_default();
    }
    for (named, factory) in &read.pattern_names {
        writeln!(
            text,
            "numbering pattern {} became the factory row {}",
            row(named),
            factory.key()
        )
        .unwrap_or_default();
    }
    for (named, factory) in &read.resembling {
        writeln!(
            text,
            "numbering pattern {} has the counters of the factory row {} with another \
             formula; both are kept, retire one of them",
            row(named),
            factory.key()
        )
        .unwrap_or_default();
    }
    for (named, repairs) in &read.repaired {
        let repairs: Vec<String> = repairs.iter().map(repair).collect();
        writeln!(
            text,
            "numbering pattern {} repaired: {}; check it",
            row(named),
            repairs.join(", ")
        )
        .unwrap_or_default();
    }
    for named in &read.empty_formulas {
        writeln!(
            text,
            "numbering pattern {} had an empty formula, kept as one space",
            row(named)
        )
        .unwrap_or_default();
    }
    for (named, name) in &read.renamed {
        writeln!(text, "{} comes as \"{name}\"", row(named)).unwrap_or_default();
    }
    if read.shortened > 0 {
        writeln!(
            text,
            "numbering patterns: {} with a description or counter label cut to fit",
            read.shortened
        )
        .unwrap_or_default();
    }
    text
}

/// What the writer did with Koha's subscriptions.
#[derive(Debug, Default)]
pub(crate) struct SubscriptionsMigrated {
    /// Subscriptions written.
    written: usize,
    /// Subscriptions an earlier switch brought, left as they are.
    again: usize,
    /// Subscriptions the writer refused, by Koha number, with why.
    refused: Vec<(u64, String)>,
    /// Koha item types that name no switched circulation policy, by Koha number.
    unmapped: Vec<(u64, Vec<String>)>,
    /// Koha vendors that did not come, by Koha subscription number.
    vendors_missing: Vec<(u64, u64)>,
    /// Alert requests written (docs/specs/serials/history-and-alerts.md, item 30).
    alerts: usize,
    /// `alertid`s of the requests the writer left out: their patron did not come, or
    /// their subscription was refused.
    alerts_left: Vec<u64>,
    /// Routing list places written (docs/specs/serials/routing-lists.md, item 20).
    routing: usize,
    /// `routingid`s of the places the writer left out: their patron did not come, or
    /// their subscription was refused.
    routing_left: Vec<u64>,
}

/// The subscriptions, one command each, after the frequencies and patterns they use.
pub(crate) fn migrate_subscriptions(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<(SubscriptionsMigrated, SubscriptionsRead), String> {
    let (batch, read) = plan.subscriptions_batch();
    let mut done = SubscriptionsMigrated::default();
    // One moment for every request, since Koha keeps none (item 30).
    let at = jiff::Timestamp::now();
    for subscription in batch {
        let koha_id = subscription.koha_id;
        let types = [
            subscription.item_type.clone(),
            subscription.previous_type.clone(),
        ];
        let vendor = subscription.vendor;
        let asked: Vec<u64> = subscription
            .alerts
            .iter()
            .map(|alert| alert.koha_id)
            .collect();
        let routed: Vec<u64> = subscription
            .routing
            .places
            .iter()
            .map(|place| place.koha_id)
            .collect();
        let answer = store
            .submit(WriteCommand::Subscriptions(
                SubscriptionCommand::MigrateKoha {
                    subscription: Box::new(subscription),
                    at,
                },
            ))
            .map_err(|e| e.to_string())?
            .wait();
        match answer {
            Ok(WriteOutput::Subscriptions(SubscriptionOutput::Switched {
                again,
                unmapped,
                vendor_missing,
                alerts,
                alerts_left,
                routing,
                routing_left,
                ..
            })) => {
                done.alerts += alerts;
                done.alerts_left.extend(alerts_left);
                done.routing += routing;
                done.routing_left.extend(routing_left);
                if let Some(vendor) = vendor.filter(|_| vendor_missing) {
                    done.vendors_missing.push((koha_id, vendor));
                }
                let [new_items, previous] = types;
                let codes: Vec<String> = [
                    new_items.filter(|_| unmapped.new_items),
                    previous.filter(|_| unmapped.previous_issues),
                ]
                .into_iter()
                .flatten()
                .collect();
                if !codes.is_empty() {
                    done.unmapped.push((koha_id, codes));
                }
                if again {
                    done.again += 1;
                } else {
                    done.written += 1;
                }
            }
            Err(CommandFailed::Rejected(WriteRefusal::Subscriptions(why))) => {
                done.refused.push((koha_id, why.to_string()));
                done.alerts_left.extend(asked);
                done.routing_left.extend(routed);
            }
            Ok(_) => return Err("unexpected answer from the store".to_owned()),
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok((done, read))
}

/// Why a Koha subscription does not come, as the report says it (item 25.3).
pub(crate) fn left_out(why: &SubscriptionLeftOut) -> String {
    match why {
        SubscriptionLeftOut::NoRecord => "it has no record".to_owned(),
        SubscriptionLeftOut::NoFrequency => "it has no frequency the switch brings".to_owned(),
        SubscriptionLeftOut::NoPattern => {
            "it has no numbering pattern the switch brings".to_owned()
        }
        SubscriptionLeftOut::BadIssueOfUnit(count) => {
            format!("countissuesperunit {count} is outside 1 to 99")
        }
        SubscriptionLeftOut::Rules(rules) => rules
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; "),
    }
}

/// The report on subscriptions: Koha numbers, column names and counts, never notes or
/// patron data (items 25 to 27).
pub(crate) fn subscriptions_report(
    done: &SubscriptionsMigrated,
    read: &SubscriptionsRead,
) -> String {
    let mut text = format!(
        "serial subscriptions: {} written, {} found again from an earlier switch, {} left out\n",
        done.written,
        done.again,
        read.refused.len() + done.refused.len(),
    );
    // Writing to a String cannot fail.
    for (koha_id, why) in &read.refused {
        writeln!(
            text,
            "serial subscription {koha_id} left out: {}",
            left_out(why)
        )
        .unwrap_or_default();
    }
    for (koha_id, why) in &done.refused {
        writeln!(text, "serial subscription {koha_id} left out: {why}").unwrap_or_default();
    }
    for (koha_id, codes) in &done.unmapped {
        writeln!(
            text,
            "serial subscription {koha_id}: item types that name no circulation policy, left empty: {}",
            codes.join(", ")
        )
        .unwrap_or_default();
    }
    for (koha_id, vendor) in &done.vendors_missing {
        writeln!(
            text,
            "serial subscription {koha_id}: vendor {vendor} did not come, left empty"
        )
        .unwrap_or_default();
    }
    for (koha_id, columns) in &read.left_out {
        writeln!(
            text,
            "serial subscription {koha_id}: not kept, bring by hand if needed: {}",
            columns.join(", ")
        )
        .unwrap_or_default();
    }
    for (koha_id, parts) in &read.odd_irregularity {
        writeln!(
            text,
            "serial subscription {koha_id}: irregular issues that are not positions, dropped: {}",
            parts.join(", ")
        )
        .unwrap_or_default();
    }
    for (koha_id, locale) in &read.other_locales {
        writeln!(
            text,
            "serial subscription {koha_id}: locale \"{locale}\" became the library's language"
        )
        .unwrap_or_default();
    }
    if read.typed_ends > 0 {
        writeln!(
            text,
            "serial subscriptions: {} keep Koha's end date as typed",
            read.typed_ends
        )
        .unwrap_or_default();
    }
    if read.shortened > 0 {
        writeln!(
            text,
            "serial subscriptions: {} with a note or call number cut to fit",
            read.shortened
        )
        .unwrap_or_default();
    }
    if read.changed_counts > 0 {
        writeln!(
            text,
            "serial subscriptions: {} with a count of issues to show over 100 or not a \
             number, made 100 or the library's setting",
            read.changed_counts
        )
        .unwrap_or_default();
    }
    alerts_report(&mut text, done, read);
    routing_report(&mut text, done, read);
    text
}

/// The report's lines on routing lists: Koha numbers, never patrons
/// (docs/specs/serials/routing-lists.md, item 20).
fn routing_report(text: &mut String, done: &SubscriptionsMigrated, read: &SubscriptionsRead) {
    let mut left: Vec<u64> = read
        .routing_left
        .iter()
        .chain(&done.routing_left)
        .copied()
        .collect();
    left.sort_unstable();
    if done.routing == 0 && left.is_empty() {
        return;
    }
    // Writing to a String cannot fail.
    writeln!(
        text,
        "serial routing list places: {} written, {} left out",
        done.routing,
        left.len()
    )
    .unwrap_or_default();
    if !left.is_empty() {
        let numbers: Vec<String> = left.iter().map(ToString::to_string).collect();
        writeln!(
            text,
            "serial routing list places left out (no patron, a patron or subscription that \
             did not come, or past 500 on a list): {}",
            numbers.join(", ")
        )
        .unwrap_or_default();
    }
}

/// The report's lines on alerts: Koha numbers and letter codes, never patrons
/// (docs/specs/serials/history-and-alerts.md, item 30).
fn alerts_report(text: &mut String, done: &SubscriptionsMigrated, read: &SubscriptionsRead) {
    let mut left: Vec<u64> = read
        .alerts_left
        .iter()
        .chain(&done.alerts_left)
        .copied()
        .collect();
    left.sort_unstable();
    // Writing to a String cannot fail.
    writeln!(
        text,
        "serial alert requests: {} written, {} left out",
        done.alerts,
        left.len()
    )
    .unwrap_or_default();
    if !left.is_empty() {
        let numbers: Vec<String> = left.iter().map(ToString::to_string).collect();
        writeln!(
            text,
            "serial alert requests left out (another type, or a patron or subscription \
             that did not come): {}",
            numbers.join(", ")
        )
        .unwrap_or_default();
    }
    for (koha_id, letter) in &read.other_letters {
        writeln!(
            text,
            "serial subscription {koha_id}: alerts used letter \"{letter}\", copy its text \
             to the serial alert notice by hand"
        )
        .unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_names_a_vendor_that_did_not_come_by_number() {
        let done = SubscriptionsMigrated {
            written: 2,
            vendors_missing: vec![(5, 41)],
            ..SubscriptionsMigrated::default()
        };
        let read = SubscriptionsRead {
            changed_counts: 1,
            ..SubscriptionsRead::default()
        };
        let report = subscriptions_report(&done, &read);
        assert!(
            report
                .lines()
                .any(|line| line == "serial subscription 5: vendor 41 did not come, left empty"),
            "{report}"
        );
        assert!(
            report.lines().any(|line| line
                == "serial subscriptions: 1 with a count of issues to show over 100 or not a \
                    number, made 100 or the library's setting"),
            "{report}"
        );
    }
    #[test]
    fn the_report_lists_alert_requests_and_other_letters_by_number() {
        let done = SubscriptionsMigrated {
            written: 1,
            alerts: 3,
            alerts_left: vec![9],
            ..SubscriptionsMigrated::default()
        };
        let read = SubscriptionsRead {
            alerts_left: vec![12, 4],
            other_letters: vec![(5, "MY_ALERT".to_owned())],
            ..SubscriptionsRead::default()
        };
        let report = subscriptions_report(&done, &read);
        for line in [
            "serial alert requests: 3 written, 3 left out",
            "serial alert requests left out (another type, or a patron or subscription that \
             did not come): 4, 9, 12",
            "serial subscription 5: alerts used letter \"MY_ALERT\", copy its text to the \
             serial alert notice by hand",
        ] {
            assert!(report.lines().any(|kept| kept == line), "{report}");
        }
    }

    #[test]
    fn the_report_lists_routing_places_left_out_by_number() {
        let done = SubscriptionsMigrated {
            routing: 4,
            routing_left: vec![8],
            ..SubscriptionsMigrated::default()
        };
        let read = SubscriptionsRead {
            routing_left: vec![11, 2],
            ..SubscriptionsRead::default()
        };
        let report = subscriptions_report(&done, &read);
        for line in [
            "serial routing list places: 4 written, 3 left out",
            "serial routing list places left out (no patron, a patron or subscription that \
             did not come, or past 500 on a list): 2, 8, 11",
        ] {
            assert!(report.lines().any(|found| found == line), "{report}");
        }
        let quiet = subscriptions_report(
            &SubscriptionsMigrated::default(),
            &SubscriptionsRead::default(),
        );
        assert!(!quiet.contains("routing"), "{quiet}");
    }
}
