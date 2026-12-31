// SPDX-License-Identifier: GPL-3.0-or-later
//! What the pages of the online collection say.

use elzevir_app::online_collection::agreements::{
    AgreementCommand, AgreementRefusal, ListKind, MAX_AT_ONCE,
};
use elzevir_app::online_collection::packages::{MAX_AGREEMENTS, PackageCommand, PackageRefusal};
use elzevir_app::online_collection::platforms::{PlatformCommand, PlatformRefusal};
use elzevir_app::online_collection::titles::{TitleCommand, TitlesRefusal};
use elzevir_app::online_collection::{BadText, OnlineCommand, TextField};
use elzevir_domain::acquisitions::agreement::{AgreementWarning, MAX_PERIODS, PeriodRefusal};
use elzevir_web_templates::{I18n, OnlineOption};
use jiff::civil::Date;

/// The first choice of a filter.
pub(super) fn any(t: &I18n) -> OnlineOption {
    OnlineOption {
        value: String::new(),
        label: t.get("online-any"),
    }
}

/// A day as the library writes it.
pub(super) fn day(t: &I18n, day: Date) -> String {
    crate::patrons::shown(t, day)
}

pub(super) fn yes_or_no(t: &I18n, yes: bool) -> String {
    t.get(if yes { "online-yes" } else { "online-no" })
}

/// What an agreement warns of (item 13).
pub(super) fn warning(t: &I18n, warning: AgreementWarning) -> String {
    let when = day(t, warning.day());
    let dated = |key: &str, days: i32| {
        let left = t.get_numbers(
            "online-days-left",
            &[("days", u64::from(days.unsigned_abs()))],
        );
        t.get_texts(key, &[("day", &when), ("left", &left)])
    };
    match warning {
        AgreementWarning::Notice { days, .. } => dated("online-warns-notice", days),
        AgreementWarning::Ending { days, .. } => dated("online-warns-ending", days),
        AgreementWarning::NoticePassed { .. } => {
            t.get_with("online-warns-notice-passed", "day", &when)
        }
        AgreementWarning::Ended { .. } => t.get_with("online-warns-ended", "day", &when),
    }
}

/// A field whose value could not be read.
pub(super) fn unread(t: &I18n, label: &str) -> String {
    t.get_with("online-refused-unread", "field", &t.get(label))
}

fn bad_text(t: &I18n, bad: BadText) -> String {
    let field = t.get(match bad.field {
        TextField::Name => "online-name",
        TextField::PublicName => "online-public-name",
        TextField::Description => "online-description",
        TextField::ClosedBecause => "online-closed-because",
        TextField::Note => "online-note",
        TextField::Address => "online-address",
        TextField::PaperAt => "online-terms-paper",
    });
    t.get_texts(
        "online-refused-text",
        &[("field", &field), ("most", &bad.most.to_string())],
    )
}

fn period(t: &I18n, refusal: PeriodRefusal) -> String {
    let one = |key: &str, number: usize| t.get_with(key, "number", &number.to_string());
    match refusal {
        PeriodRefusal::EndsBeforeStart(number) => one("online-refused-period-days", number),
        PeriodRefusal::NoticeAfterEnd(number) => one("online-refused-period-notice", number),
        PeriodRefusal::Overlap(first, second) => t.get_texts(
            "online-refused-period-overlap",
            &[
                ("first", &first.to_string()),
                ("second", &second.to_string()),
            ],
        ),
        PeriodRefusal::TooMany => {
            t.get_with("online-refused-many", "most", &MAX_PERIODS.to_string())
        }
    }
}

/// Why an agreement was not changed.
pub(super) fn said_of_agreement(t: &I18n, refusal: &AgreementRefusal) -> String {
    let one = |key: &str, number: usize| t.get_with(key, "number", &number.to_string());
    match refusal {
        AgreementRefusal::Unknown => t.get("online-refused-agreement-unknown"),
        AgreementRefusal::Stale => t.get("online-refused-stale"),
        AgreementRefusal::NoName => t.get("online-refused-name"),
        AgreementRefusal::Text(bad) => bad_text(t, *bad),
        AgreementRefusal::ReasonNotClosed => t.get("online-refused-reason"),
        AgreementRefusal::Periods(refusal) => period(t, *refusal),
        AgreementRefusal::TermsNoName(number) => one("online-refused-terms-name", *number),
        AgreementRefusal::TermsDays(number) => one("online-refused-terms-days", *number),
        AgreementRefusal::TermsAtOnce(number) => t.get_texts(
            "online-refused-terms-at-once",
            &[
                ("number", &number.to_string()),
                ("most", &MAX_AT_ONCE.to_string()),
            ],
        ),
        AgreementRefusal::TermsAddress(number) => one("online-refused-terms-address", *number),
        AgreementRefusal::TwoControlling(first, second) => t.get_texts(
            "online-refused-two-controlling",
            &[("first", first), ("second", second)],
        ),
        AgreementRefusal::TooMany(kind, most) => {
            let key = match kind {
                ListKind::Terms => "online-refused-many-terms",
                ListKind::People => "online-refused-many-people",
                ListKind::Related => "online-refused-many-related",
            };
            t.get_with(key, "most", &most.to_string())
        }
        AgreementRefusal::PersonTwice => t.get("online-refused-person-twice"),
        AgreementRefusal::UnknownPerson => t.get("online-refused-person"),
        AgreementRefusal::UnknownVendor => t.get("online-refused-vendor"),
        AgreementRefusal::ContractOfAnother => t.get("online-refused-contract"),
        AgreementRefusal::RelatedTwice => t.get("online-refused-agreement-twice"),
        AgreementRefusal::RelatedToItself => t.get("online-refused-itself"),
        AgreementRefusal::UnknownRelated => t.get("online-refused-related-unknown"),
        AgreementRefusal::HasPackages(packages) => {
            t.get_numbers("online-refused-has-packages", &[("count", *packages)])
        }
        AgreementRefusal::HasDocuments(documents) => {
            t.get_numbers("online-refused-has-documents", &[("count", *documents)])
        }
    }
}

/// Why a platform was not changed.
pub(super) fn said_of_platform(t: &I18n, refusal: &PlatformRefusal) -> String {
    match refusal {
        PlatformRefusal::Unknown => t.get("online-refused-platform-unknown"),
        PlatformRefusal::Stale => t.get("online-refused-stale"),
        PlatformRefusal::NoName => t.get("online-refused-name"),
        PlatformRefusal::Text(bad) => bad_text(t, *bad),
        PlatformRefusal::Address => t.get("online-refused-address"),
        PlatformRefusal::Repeated(name) => {
            t.get_with("online-refused-platform-repeated", "name", name)
        }
        PlatformRefusal::UnknownVendor => t.get("online-refused-vendor"),
        PlatformRefusal::HasPackages(packages) => {
            t.get_numbers("online-refused-platform-packages", &[("count", *packages)])
        }
        PlatformRefusal::HasUsage(months) => {
            t.get_numbers("online-refused-platform-usage", &[("count", *months)])
        }
    }
}

/// Why a package was not changed.
pub(super) fn said_of_package(t: &I18n, refusal: &PackageRefusal) -> String {
    match refusal {
        PackageRefusal::Unknown => t.get("online-refused-package-unknown"),
        PackageRefusal::HasTitles(count) => {
            t.get_numbers("online-refused-has-titles", &[("count", *count)])
        }
        PackageRefusal::Stale => t.get("online-refused-stale"),
        PackageRefusal::NoName => t.get("online-refused-name"),
        PackageRefusal::Text(bad) => bad_text(t, *bad),
        PackageRefusal::Repeated(name) => {
            t.get_with("online-refused-package-repeated", "name", name)
        }
        PackageRefusal::UnknownPlatform => t.get("online-refused-platform-unknown"),
        PackageRefusal::PlatformOutOfUse(name) => {
            t.get_with("online-refused-platform-out-of-use", "name", name)
        }
        PackageRefusal::UnknownVendor => t.get("online-refused-vendor"),
        PackageRefusal::UnknownAgreement => t.get("online-refused-agreement-unknown"),
        PackageRefusal::AgreementTwice => t.get("online-refused-agreement-twice"),
        PackageRefusal::TooManyAgreements => {
            let most = MAX_AGREEMENTS.to_string();
            t.get_with("online-refused-many-agreements", "most", &most)
        }
        PackageRefusal::ForNobody => t.get("online-refused-for-nobody"),
        PackageRefusal::UnknownAudience => t.get("online-refused-audience-unknown"),
        PackageRefusal::AgreementsDenied => t.get("online-refused-agreements-denied"),
    }
}

/// Why a list of titles was not changed.
pub(super) fn said_of_titles(t: &I18n, refusal: &TitlesRefusal) -> String {
    match refusal {
        TitlesRefusal::UnknownPackage => t.get("online-refused-package-unknown"),
        TitlesRefusal::UnknownList | TitlesRefusal::NotNow(_) | TitlesRefusal::TooManyRows => {
            t.get("online-refused-file-changed")
        }
        TitlesRefusal::UnknownTitle => t.get("online-refused-title-unknown"),
        TitlesRefusal::UnknownInstance => t.get("online-refused-record"),
        TitlesRefusal::AnotherMidway(_) => t.get("online-refused-file-midway"),
        TitlesRefusal::ManyLeave { gone, of } => t.get_numbers(
            "online-refused-many-leave",
            &[("count", *gone), ("of", *of)],
        ),
    }
}

/// What a command of a list of titles did, for the History.
fn logged_titles(t: &I18n, command: &TitleCommand) -> String {
    match command {
        TitleCommand::Begin { file, total, .. } => {
            t.get_numbers_and_texts("trail-online-file", &[("count", *total)], &[("file", file)])
        }
        TitleCommand::Read { .. } | TitleCommand::Apply { .. } => t.get("trail-online-file-used"),
        TitleCommand::Discard { .. } => t.get("trail-online-file-discarded"),
        TitleCommand::Tie {
            instance: Some(instance),
            title,
        } => t.get_texts(
            "trail-online-title-tied",
            &[
                ("title", &title.0.to_string()),
                ("record", &instance.0.to_string()),
            ],
        ),
        TitleCommand::Tie {
            instance: None,
            title,
        } => t.get_with(
            "trail-online-title-no-record",
            "title",
            &title.0.to_string(),
        ),
        TitleCommand::LookAgain { .. } => t.get("trail-online-looked"),
    }
}

/// What a command did, for the History.
pub(super) fn logged(t: &I18n, command: &OnlineCommand) -> String {
    let named = |key: &str, name: &str| t.get_with(key, "name", name.trim());
    match command {
        OnlineCommand::Agreement(AgreementCommand::Add(details)) => {
            named("trail-online-added", &details.name)
        }
        OnlineCommand::Agreement(AgreementCommand::Change { details, .. }) => t.get_texts(
            "trail-online-agreement-changed",
            &[
                ("name", details.name.trim()),
                (
                    "state",
                    &t.get(&format!("online-state-{}", details.state.name())),
                ),
            ],
        ),
        OnlineCommand::Platform(PlatformCommand::Add(details)) => {
            named("trail-online-added", &details.name)
        }
        OnlineCommand::Platform(PlatformCommand::Change { details, .. }) => {
            named(changed(details.in_use), &details.name)
        }
        OnlineCommand::Package(PackageCommand::Add(details)) => {
            named("trail-online-added", &details.name)
        }
        OnlineCommand::Package(PackageCommand::Change { details, .. }) => {
            named(changed(details.in_use), &details.name)
        }
        OnlineCommand::Titles(command) => logged_titles(t, command),
        OnlineCommand::Usage(command) => super::usage_words::logged(t, command),
        OnlineCommand::Cost(command) => super::costs::logged(t, command),
        OnlineCommand::Agreement(AgreementCommand::Delete { .. })
        | OnlineCommand::Platform(PlatformCommand::Delete { .. })
        | OnlineCommand::Package(PackageCommand::Delete { .. }) => t.get("trail-online-deleted"),
        // It shows in no History.
        OnlineCommand::Refresh { .. } => String::new(),
    }
}

const fn changed(in_use: bool) -> &'static str {
    if in_use {
        "trail-online-changed"
    } else {
        "trail-online-out-of-use"
    }
}
