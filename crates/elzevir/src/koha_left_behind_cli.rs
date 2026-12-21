// SPDX-License-Identifier: GPL-3.0-or-later
//! What stays in Koha, on the terminal of `switch-from-koha`
//! (docs/specs/migration/koha-left-behind.md, items 15 and 16; koha-cutover.md, item 11b).

use std::fmt::Write as _;

use elzevir_app::koha_left_behind::{Group, LeftBehind, LeftLine, NoticeCounterpart, Topic};

/// The report: each group with how many lines it has, what to do about it, and its lines.
/// A group without a line says so, so that nothing is left to guess.
pub(crate) fn report(left: &LeftBehind) -> String {
    let mut text = String::from("== what stays in Koha\n");
    for group in Group::ALL {
        let lines: Vec<&LeftLine> = left.group(group).collect();
        let (heading, advice) = group_text(group);
        // Writing to a String cannot fail.
        if lines.is_empty() {
            writeln!(text, "{heading}: none").unwrap_or_default();
            continue;
        }
        writeln!(text, "{heading} ({}): {advice}", lines.len()).unwrap_or_default();
        for line in lines {
            writeln!(text, "  {}", line_text(line)).unwrap_or_default();
        }
    }
    text
}

/// The heading of a group and what to do about it.
const fn group_text(group: Group) -> (&'static str, &'static str) {
    match group {
        Group::FinishFirst => (
            "to finish in Koha before the switch",
            "what is still waiting is not brought",
        ),
        Group::SetUpAgain => (
            "to set up again in Elzevir",
            "Elzevir has them, the switch does not bring them",
        ),
        Group::NotInVersion => (
            "not in this version of Elzevir",
            "consult them in the Koha copy kept",
        ),
        Group::SqlReports => (
            "saved SQL reports",
            "none is brought; the last to run come first",
        ),
        Group::Notices => (
            "notice texts of Koha",
            "none of these is brought; write again the ones the library changed",
        ),
        Group::ValueLists => (
            "lists of authorized values no step reads",
            "kept only in Koha",
        ),
        Group::AdditionalFields => (
            "additional fields of orders, subscriptions and other records",
            "neither the fields nor their values are brought",
        ),
        Group::Attachments => (
            "files kept inside the Koha database",
            "none is brought; save the ones the library needs",
        ),
        Group::Cataloguing => (
            "cataloging frameworks and rules over MARC fields",
            "Elzevir has one form with every field",
        ),
        Group::Plugins => ("plugins", "Koha plugins do not run in Elzevir"),
        Group::OtherTables => (
            "tables Koha 26.05 does not create",
            "made by a plugin or by hand",
        ),
        Group::History => (
            "history that stays in Koha",
            "consult it in the Koha copy kept",
        ),
    }
}

/// One line, with counts and names of settings only.
fn line_text(line: &LeftLine) -> String {
    match line {
        LeftLine::Counted { topic, count } => format!("{}: {count}", topic_text(*topic)),
        LeftLine::Report { name, last_run } => match last_run {
            Some(day) => format!("\"{name}\": last run on {day}"),
            None => format!("\"{name}\": never run"),
        },
        LeftLine::Notice {
            module,
            code,
            texts,
            counterpart,
        } => format!(
            "{module} {code}: {texts} texts; {}",
            match counterpart {
                NoticeCounterpart::Editable => "write it in Administration > Notices",
                NoticeCounterpart::Written => "Elzevir writes this text itself",
                NoticeCounterpart::None => "Elzevir has no such notice",
            }
        ),
        LeftLine::ValueList { category, values } => format!("{category}: {values} values"),
        LeftLine::AdditionalField {
            table,
            name,
            values,
        } => format!("{table} \"{name}\": filled in {values} records"),
        LeftLine::Framework {
            code,
            name,
            required,
        } => {
            let framework = if code.is_empty() {
                "the default framework".to_owned()
            } else {
                format!("{code} \"{name}\"")
            };
            if required.is_empty() {
                format!("{framework}: requires no field")
            } else {
                format!("{framework}: requires {}", required.join(", "))
            }
        }
        LeftLine::Plugin { class } => class.clone(),
        LeftLine::OtherTable { table, rows } => format!("{table}: {rows} rows"),
    }
}

/// The name of a counted subject.
const fn topic_text(topic: Topic) -> &'static str {
    match topic {
        Topic::OfflineOperations => "offline operations not processed",
        Topic::PatronChanges => "patron changes and registrations waiting for approval",
        Topic::HoldCancellationRequests => "cancellations of waiting holds requested",
        Topic::UnsentNotices => "notices written and not sent",
        Topic::OpenReturnClaims => "open claims that an item was returned",
        Topic::OverdueTriggers => {
            "overdue notice rules, by branch and category (until they are set in \
             Administration > Notices, no overdue notice goes out)"
        }
        Topic::RecordServers => "Z39.50 and SRU servers to search records in",
        Topic::MailServers => "mail servers",
        Topic::SipAccounts => "SIP2 terminal accounts",
        Topic::InterlibraryLoans => "interlibrary loan requests",
        Topic::CourseReserves => "courses with reserves",
        Topic::Recalls => "recalls",
        Topic::Bookings => "item bookings",
        Topic::ArticleRequests => "article requests",
        Topic::Clubs => "patron clubs",
        Topic::CurbsidePickups => "curbside pickups",
        Topic::Housebound => "housebound patrons",
        Topic::ElectronicResources => "agreements, licenses, packages and usage of e-resources",
        Topic::Preservation => "preservation trains and processings",
        Topic::StockRotation => "stock rotation plans",
        Topic::RotatingCollections => "rotating collections",
        Topic::CashRegisters => "cash registers",
        Topic::ChargeTypes => "kinds of charge and credit the library made",
        Topic::RestrictionTypes => "kinds of restriction the library made",
        Topic::PatronLists => "lists of patrons",
        Topic::PatronMessages => "messages left on patron records",
        Topic::Tags => "tags given by patrons",
        Topic::Comments => "comments on titles",
        Topic::Ratings => "star ratings",
        Topic::CatalogConcerns => "catalog concerns",
        Topic::ProblemReports => "problems reported in the OPAC",
        Topic::ItemGroups => "item groups",
        Topic::ItemBundles => "item bundles",
        Topic::HoldGroups => "hold groups",
        Topic::VendorExchange => "EDIFACT and file exchange accounts of vendors",
        Topic::VendorSites => "sites and accounts of vendors",
        Topic::VendorIssues => "issues noted about vendors",
        Topic::OrderWatchers => "people told when an order line arrives",
        Topic::Desks => "desks",
        Topic::BranchGroups => "branch groups",
        Topic::OpeningHours => "opening hours",
        Topic::BranchLimits => "values, item types and categories limited to branches",
        Topic::TransferCosts => "float limits and transfer costs",
        Topic::SilencedMessages => "checkouts and check-ins that send no message",
        Topic::Cities => "cities offered for addresses",
        Topic::Quotes => "quotes of the day",
        Topic::Translations => "translations of the library's own descriptions",
        Topic::TableSettings => "columns and order set for Koha's tables",
        Topic::ItemSearchFields => "fields added to the item search",
        Topic::OaiSets => "OAI-PMH sets",
        Topic::OaiHarvest => "OAI-PMH repositories harvested",
        Topic::ServiceAccounts => "keys and accounts of other services",
        Topic::ReportDefinitions => "definitions of the guided reports",
        Topic::PatronFiles => "files attached to patrons",
        Topic::RecordFiles => "files attached to invoices, baskets and other records",
        Topic::PatronPhotos => "patron photographs",
        Topic::MarcTemplates => "MARC modification templates",
        Topic::EditorMacros => "advanced editor macros",
        Topic::ItemTemplates => "item form templates",
        Topic::MatchingRules => "record matching rules",
        Topic::OverlayRules => "record overlay rules",
        Topic::ImportProfiles => "import profiles",
        Topic::ExportProfiles => "CSV export profiles",
        Topic::RecordSources => "record sources the library made",
        Topic::DeletedRecords => "deleted bibliographic records",
        Topic::DeletedItems => "deleted items",
        Topic::DeletedAuthorities => "deleted authorities",
        Topic::DeletedPatrons => "deleted patrons",
        Topic::ResolvedReturnClaims => "resolved claims that an item was returned",
        Topic::ActionLog => "log entries of what the staff did",
        Topic::SentNotices => "notices sent, failed or deleted",
        Topic::Statistics => "statistics events other than local use",
        Topic::Renewals => "renewals, one by one",
        Topic::EndedTransfers => "transfers received or canceled",
        Topic::ImportBatches => "import batches",
        Topic::ReportResults => "stored results of reports",
        Topic::SearchHistory => "searches made",
        Topic::LastBorrowers => "last borrowers of items",
        Topic::PseudonymizedCirculation => "pseudonymized circulation events",
        Topic::PatronConsents => "patron consents",
        Topic::Discharges => "patron discharges",
        Topic::VendorMessages => "EDIFACT messages",
        Topic::LinkClicks => "clicks on OPAC links",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_subject_and_group_has_its_own_name() {
        let topics: BTreeSet<_> = Topic::ALL.iter().map(|topic| topic_text(*topic)).collect();
        assert_eq!(topics.len(), Topic::ALL.len());
        let groups: BTreeSet<_> = Group::ALL.map(|group| group_text(group).0).into();
        assert_eq!(groups.len(), Group::ALL.len());
    }

    #[test]
    fn an_empty_group_says_none() {
        let text = report(&LeftBehind::default());
        assert_eq!(text.lines().count(), Group::ALL.len() + 1);
        assert!(text.contains("\nplugins: none\n"), "{text}");
    }
}
