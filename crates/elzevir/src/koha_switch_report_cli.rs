// SPDX-License-Identifier: GPL-3.0-or-later
//! The three lists of the switch report on the terminal, and its record in the audit log
//! (docs/specs/migration/koha-preferences.md, items 10 to 12; koha-cutover.md, item 11a).

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::KohaRule;
use elzevir_app::koha_switch_report::{
    Outcome, PreferenceFate, PreferenceLine, ReportLine, RuleFate, RuleLine, SwitchReport,
    SwitchStep,
};
use elzevir_domain::circulation_rules::{AbsentModule, PendingRule};
use elzevir_store::ElzevirStore;

/// Records the report; the audit row is the whole effect (item 11a).
pub(crate) fn record(store: &ElzevirStore, report: SwitchReport) -> Result<(), String> {
    let answer = store
        .submit(WriteCommand::KohaSwitchReported(Box::new(report)))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    match answer {
        WriteOutput::KohaSwitchReportRecorded => Ok(()),
        _ => Err("unexpected answer from the store".to_owned()),
    }
}

/// The heading of a list of preferences.
const fn preference_heading(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Applied => "applied",
        Outcome::StoredWithoutEffect => "stored without effect, in [koha_legacy]",
        Outcome::NotBrought => "not brought",
    }
}

/// The preferences in their three lists, by name only (item 12).
pub(crate) fn preference_lists(lines: &[PreferenceLine]) -> Vec<String> {
    let mut out = Vec::new();
    for outcome in Outcome::ALL {
        let listed: Vec<&PreferenceLine> = lines
            .iter()
            .filter(|line| line.fate.outcome() == outcome)
            .collect();
        out.push(format!(
            "{} ({}):",
            preference_heading(outcome),
            listed.len()
        ));
        out.extend(listed.into_iter().map(|line| match &line.fate {
            PreferenceFate::Field(field) => format!("  {} -> {field}", line.name),
            fate => format!("  {}: {}", line.name, preference_reason(fate)),
        }));
    }
    out
}

fn preference_reason(fate: &PreferenceFate) -> String {
    let text = match fate {
        PreferenceFate::Field(field) => return format!("-> {field}"),
        PreferenceFate::TurnedOff(field) => {
            return format!("written to {field}, turned off: the library decides");
        }
        PreferenceFate::FieldRefuses(field) => {
            let refused = format!("{field} does not take this value");
            let held = crate::language_bundle("en")
                .ok()
                .and_then(|t| elzevir_web::koha_switch::report::held_meanwhile(&t, field));
            return match held {
                Some(value) => format!("{refused}; until the library sets it: {value}"),
                None => refused,
            };
        }
        PreferenceFate::Step(step) => return format!("read by the switch: {}", step_name(*step)),
        PreferenceFate::Choice(key) => {
            return format!("policy choice {key}, saved by switch-from-koha");
        }
        PreferenceFate::ColumnsLeft(columns) => {
            return format!(
                "no rule of Elzevir hides by {}; the rest came",
                columns.join(", ")
            );
        }
        PreferenceFate::Unreadable => {
            "not columns with lists of values, which is all that Koha can use"
        }
        PreferenceFate::NoFieldYet => "Elzevir does not have the setting for it yet",
        PreferenceFate::BecomesRule => "it becomes the default of a circulation rule",
        PreferenceFate::LaterModule => "a module this version does not have",
        PreferenceFate::ToDecide => "where it goes is still to be decided",
        PreferenceFate::Secret => "a password or a key, not copied",
        PreferenceFate::NotInVersion => "not a Koha 26.05 preference",
        PreferenceFate::Fixed => "Elzevir behaves one fixed way",
        PreferenceFate::Interface => "Elzevir's interface does it its own way",
        PreferenceFate::AddStation => {
            "authorize each self-service computer under Administration > Self-service stations"
        }
        PreferenceFate::Platform => "the platform takes care of it",
    };
    text.to_owned()
}

const fn step_name(step: SwitchStep) -> &'static str {
    match step {
        SwitchStep::PullOrder => "order of the branches that pull for holds",
        SwitchStep::TransferLimits => "branch transfer limits",
        SwitchStep::Guarantors => "guarantors",
        SwitchStep::Covers => "covers",
        SwitchStep::LabelTemplates => "label templates",
        SwitchStep::AuthorityRecords => "authority records",
        SwitchStep::Appearance => "appearance",
        SwitchStep::Languages => "the languages and the forms of dates, times and amounts",
        SwitchStep::NoticeLanguages => "the language of the notices of each patron",
        SwitchStep::CashRegisters => "the cash registers",
        SwitchStep::Sales => "the point of sale",
        SwitchStep::Desks => "the desks inside the branches",
        SwitchStep::ArticleCopies => "the copies of articles",
        SwitchStep::Rotation => "the rotations of items among branches",
        SwitchStep::HomeDelivery => "home delivery",
        SwitchStep::Edi => "the EDIFACT accounts of vendors",
        SwitchStep::InterlibraryLoan => "the requests to other libraries",
        SwitchStep::CourseReserves => "the course reserves",
        SwitchStep::Bookings => "the bookings",
        SwitchStep::Kits => "the kits",
        SwitchStep::Recalls => "the recalls",
        SwitchStep::NewItems => "where new items start",
        SwitchStep::FineValues => "the fine values of the circulation rules",
        SwitchStep::PublicVisibility => "what the public does not see",
        SwitchStep::PatronCategories => "what each patron category says",
        SwitchStep::ItemStatuses => "the rules of the item statuses",
        SwitchStep::LostItemCharges => "what a lost item of each item type costs",
        SwitchStep::SortBins => "the bins of the sorters",
        SwitchStep::StaffAccounts => "the permission to choose the due date of each staff account",
        SwitchStep::RecordTypes => "each Item comes with the item type of its record",
        SwitchStep::GeneralRule => "the circulation rule for any branch, category and item type",
    }
}

/// The circulation rules in their three lists, rule by rule (item 11a).
pub(crate) fn rule_lists(report: &SwitchReport) -> Vec<String> {
    let mut out = Vec::new();
    for outcome in Outcome::ALL {
        let listed: Vec<&RuleLine> = report
            .lines(outcome)
            .filter_map(|line| match line {
                ReportLine::Rule(rule) => Some(rule),
                ReportLine::Preference(_) => None,
            })
            .collect();
        let heading = match outcome {
            Outcome::Applied => "applied",
            Outcome::StoredWithoutEffect => "stored without effect",
            Outcome::NotBrought => "not brought",
        };
        out.push(format!("circulation rules {heading} ({}):", listed.len()));
        out.extend(listed.into_iter().map(rule_line));
    }
    out
}

fn rule_line(line: &RuleLine) -> String {
    let reason = rule_reason(line.fate);
    match &line.rule {
        Some(rule) if rule.id == 0 => format!(
            "  {} ({}): {}",
            rule.name,
            scope(rule),
            reason.unwrap_or_default()
        ),
        Some(rule) => format!(
            "  id {}: {} = {:?} ({}){}",
            line.id,
            rule.name,
            rule.value,
            scope(rule),
            reason.map_or_else(String::new, |reason| format!(": {reason}"))
        ),
        None => format!("  id {}: {}", line.id, reason.unwrap_or_default()),
    }
}

fn scope(rule: &KohaRule) -> String {
    let code = |code: &Option<String>| code.as_deref().unwrap_or("any").to_owned();
    format!(
        "branch {}, category {}, item type {}",
        code(&rule.branch),
        code(&rule.category),
        code(&rule.item_type)
    )
}

fn rule_reason(fate: RuleFate) -> Option<&'static str> {
    Some(match fate {
        RuleFate::Decides => return None,
        RuleFate::Note => "the note of the rule line",
        RuleFate::SuspendsByTheDay => {
            "loans by the day only: here a loan by the hour never suspends, and in Koha it does"
        }
        RuleFate::NeverSuspends => {
            "it only covers loans by the hour, which never suspend here, and in Koha they do"
        }
        RuleFate::SummedTypes => {
            "in Koha it counted the types under this one together, and here each is counted apart"
        }
        RuleFate::Pending(PendingRule::HoldRules) => "no effect until evolution item W2-20",
        RuleFate::Pending(PendingRule::WaitingHoldCancellation) => {
            "no effect until evolution item W2-22"
        }
        RuleFate::Pending(PendingRule::Fees) => "no effect until evolution item W2-33",
        RuleFate::Hidden(AbsentModule::Recalls) => "recalls, a module this version does not have",
        RuleFate::Hidden(AbsentModule::Bookings) => "bookings, a module this version does not have",
        RuleFate::Hidden(AbsentModule::ArticleRequests) => {
            "article requests, a module this version does not have"
        }
        RuleFate::Hidden(AbsentModule::UnseenRenewals) => {
            "unseen renewals, which this version does not count"
        }
        RuleFate::Left(why) => crate::switch_cli::rule_leftover(why),
    })
}
