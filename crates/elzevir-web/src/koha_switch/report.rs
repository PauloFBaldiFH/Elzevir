// SPDX-License-Identifier: GPL-3.0-or-later
//! The report before the switch from Koha in words, the same on the page and on the
//! terminal (docs/specs/migration/before-the-switch.md, items 5 to 8), and the lines of
//! what stays in Koha (docs/specs/migration/koha-left-behind.md, items 15 and 16).

use std::fmt::Write as _;

use elzevir_app::circulation_settings::{Policies, in_force};
use elzevir_app::file_keys::FILE_KEYS;
use elzevir_app::koha_left_behind::{
    Destination, Group, LeftLine, NoSource, NoticeCounterpart, SavedReport,
};
use elzevir_app::koha_migration::{OverdueLeftover, PatronMark};
use elzevir_app::koha_spelling::CodeKind;
use elzevir_app::koha_switch_report::losses::CirculationLeft;
use elzevir_app::koha_switch_report::notices::SwitchNotice;
use elzevir_app::koha_switch_report::preview::{
    EXAMPLES, GAPS, GapState, PreviewGroup, PreviewLine, SwitchPreview,
};
use elzevir_app::reports::model::EntityId;
use elzevir_app::reports::ready::Ready;
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_web_templates::{I18n, SwitchRow};

use super::{preference_row, rule_row};
use crate::circulation_choices::value_text;
use crate::library_configuration::unset_text;

/// What holds in Elzevir while nobody answers for `field`, a policy choice by its key or
/// `[section] name` of elzevir.toml: its default, never the value Koha had
/// (docs/specs/migration/koha-preferences.md, item 11a).
#[must_use]
pub fn held_meanwhile(t: &I18n, field: &str) -> Option<String> {
    if let Some(choice) = ChoiceKey::from_key(field) {
        let value = in_force(&Policies::koha_defaults(), choice).value;
        return Some(value_text(t, choice, Some(value)));
    }
    let (section, name) = field.strip_prefix('[')?.split_once("] ")?;
    let path = format!("{section}.{name}");
    FILE_KEYS
        .iter()
        .find(|key| key.path == path)
        .map(|key| unset_text(t, key))
}

/// The key of a group of what stays in Koha, in the texts.
const fn left_group_key(group: Group) -> &'static str {
    match group {
        Group::FinishFirst => "koha-left-group-finish-first",
        Group::SetUpAgain => "koha-left-group-set-up-again",
        Group::WorksDifferently => "koha-left-group-works-differently",
        Group::NotInVersion => "koha-left-group-not-in-version",
        Group::SqlReports => "koha-left-group-sql-reports",
        Group::Notices => "koha-left-group-notices",
        Group::ValueLists => "koha-left-group-value-lists",
        Group::AdditionalFields => "koha-left-group-additional-fields",
        Group::Attachments => "koha-left-group-attachments",
        Group::Cataloguing => "koha-left-group-cataloguing",
        Group::Plugins => "koha-left-group-plugins",
        Group::OtherTables => "koha-left-group-other-tables",
        Group::Columns => "koha-left-group-columns",
        Group::History => "koha-left-group-history",
    }
}

const fn group_key(group: PreviewGroup) -> &'static str {
    match group {
        PreviewGroup::Notices => "koha-notice-group",
        PreviewGroup::Left(group) => left_group_key(group),
        PreviewGroup::RulesNotBrought => "koha-before-group-rules-not-brought",
        PreviewGroup::RulesWithoutEffect => "koha-before-group-rules-without-effect",
        PreviewGroup::OverdueRules => "koha-before-group-overdue-rules",
        PreviewGroup::PreferencesUnknown => "koha-before-group-preferences-unknown",
        PreviewGroup::PreferencesWithoutEffect => "koha-before-group-preferences-without-effect",
        PreviewGroup::PreferencesNotBrought => "koha-before-group-preferences-not-brought",
    }
}

/// The name of a group.
#[must_use]
pub fn group_name(t: &I18n, group: PreviewGroup) -> String {
    t.get(group_key(group))
}

/// What the library does about a group.
#[must_use]
pub fn group_advice(t: &I18n, group: PreviewGroup) -> String {
    t.get(&format!("{}-do", group_key(group)))
}

/// The key of a counted subject: its name, in lower case with hyphens.
fn topic_key(name: &str) -> String {
    let mut key = String::from("koha-left-topic");
    for letter in name.chars() {
        if letter.is_ascii_uppercase() {
            key.push('-');
        }
        key.push(letter.to_ascii_lowercase());
    }
    key
}

/// Where a saved report goes, in words.
fn goes(t: &I18n, destination: &Destination) -> String {
    match destination {
        Destination::Ready(name) => {
            let title = Ready::by_name(name).map_or_else(|| name.clone(), |is| t.get(is.title));
            t.get_with("koha-left-goes-ready", "title", &title)
        }
        Destination::Assemble { entities, without } => {
            let labels: Vec<String> = entities
                .iter()
                .map(|name| {
                    let entity = EntityId::ALL
                        .into_iter()
                        .map(EntityId::entity)
                        .find(|entity| entity.name == name);
                    entity.map_or_else(|| name.clone(), |entity| t.get(entity.label))
                })
                .collect();
            let key = if without.is_empty() {
                "koha-left-goes-assemble"
            } else {
                "koha-left-goes-assemble-without"
            };
            t.get_texts(
                key,
                &[
                    ("entities", &labels.join(", ")),
                    ("tables", &without.join(", ")),
                ],
            )
        }
        Destination::NoSource(NoSource::MarcRecord) => t.get("koha-left-goes-marc"),
        Destination::NoSource(NoSource::SignIns) => t.get("koha-left-goes-sign-ins"),
        Destination::NoSource(NoSource::Tables(tables)) => {
            t.get_with("koha-left-goes-tables", "tables", &tables.join(", "))
        }
        Destination::NoSource(NoSource::Unread) => t.get("koha-left-goes-unread"),
    }
}

/// The saved reports with their texts, for the terminal of whoever has the dump
/// (koha-left-behind.md, item 22). Neither the page nor the library has the texts.
#[must_use]
pub fn saved_texts(t: &I18n, reports: &[SavedReport]) -> String {
    let mut text = t.get("koha-left-texts");
    text.push('\n');
    if reports.is_empty() {
        text.push_str(&t.get("koha-left-texts-none"));
        text.push('\n');
    }
    for report in reports {
        // Writing to a String cannot fail.
        writeln!(text, "\n== {}", left_line(t, &report.line)).unwrap_or_default();
        for line in report.sql.lines() {
            // What is not a letter could change the terminal.
            let line: String = line
                .chars()
                .map(|letter| match letter {
                    '\t' => ' ',
                    letter if letter.is_control() => '\u{fffd}',
                    letter => letter,
                })
                .collect();
            writeln!(text, "{line}").unwrap_or_default();
        }
    }
    text
}

/// A saved report of Koha: its name and number, when it last ran and where it goes.
fn report_line(
    t: &I18n,
    (name, number): (&str, u64),
    last_run: Option<jiff::civil::Date>,
    destination: Option<&Destination>,
) -> String {
    let report = if number == 0 {
        t.get_with("koha-left-report-name", "name", name)
    } else {
        t.get_texts(
            "koha-left-report-numbered",
            &[("name", name), ("number", &number.to_string())],
        )
    };
    let line = match last_run {
        Some(day) => t.get_texts(
            "koha-left-report-run",
            &[("report", &report), ("day", &day.to_string())],
        ),
        None => t.get_with("koha-left-report-never", "report", &report),
    };
    match destination {
        Some(destination) => t.get_texts(
            "koha-left-goes",
            &[("line", &line), ("destination", &goes(t, destination))],
        ),
        None => line,
    }
}

/// One line of what stays in Koha, with counts and names of settings only.
#[must_use]
pub fn left_line(t: &I18n, line: &LeftLine) -> String {
    match line {
        LeftLine::Counted { topic, count } => {
            let subject = t.get(&topic_key(topic.name()));
            t.get_count_and_texts(
                "koha-left-counted",
                ("count", *count),
                &[("subject", &subject)],
            )
        }
        LeftLine::Report {
            name,
            last_run,
            number,
            destination,
        } => report_line(t, (name, *number), *last_run, destination.as_ref()),
        LeftLine::Notice {
            module,
            code,
            texts,
            counterpart,
        } => {
            let key = match counterpart {
                NoticeCounterpart::Editable => "koha-left-notice-editable",
                NoticeCounterpart::Written => "koha-left-notice-written",
                NoticeCounterpart::None => "koha-left-notice-none",
            };
            t.get_count_and_texts(
                key,
                ("count", *texts),
                &[("module", module), ("code", code)],
            )
        }
        LeftLine::ValueList { category, values } => t.get_count_and_texts(
            "koha-left-value-list",
            ("count", *values),
            &[("category", category)],
        ),
        LeftLine::AdditionalField {
            table,
            name,
            values,
        } => t.get_count_and_texts(
            "koha-left-field",
            ("count", *values),
            &[("table", table), ("name", name)],
        ),
        LeftLine::Framework {
            code,
            name,
            required,
        } => {
            let framework = if code.is_empty() {
                t.get("koha-left-framework-default")
            } else {
                format!("{code} \"{name}\"")
            };
            if required.is_empty() {
                t.get_with("koha-left-framework-free", "framework", &framework)
            } else {
                t.get_texts(
                    "koha-left-framework",
                    &[("framework", &framework), ("fields", &required.join(", "))],
                )
            }
        }
        LeftLine::Plugin { class } => class.clone(),
        LeftLine::Column {
            table,
            column,
            rows,
        } => t.get_count_and_texts(
            "koha-left-column",
            ("count", *rows),
            &[("table", table), ("column", column)],
        ),
        LeftLine::ReturnClaimsOn => t.get("koha-left-return-claims-on"),
        LeftLine::OtherTable { table, rows } => {
            t.get_count_and_texts("koha-left-table", ("count", *rows), &[("table", table)])
        }
    }
}

const fn overdue_key(why: OverdueLeftover) -> &'static str {
    match why {
        OverdueLeftover::Incomplete => "koha-before-overdue-incomplete",
        OverdueLeftover::NoCategory => "koha-before-overdue-no-category",
        OverdueLeftover::UnknownBranch => "koha-before-overdue-unknown-branch",
        OverdueLeftover::UnknownCategory => "koha-before-overdue-unknown-category",
        OverdueLeftover::CategoryWithoutNotices => "koha-before-overdue-category-without-notices",
        OverdueLeftover::NoFirstDelay => "koha-before-overdue-no-first-delay",
        OverdueLeftover::NoLevel => "koha-before-overdue-no-level",
        OverdueLeftover::Days => "koha-before-overdue-days",
        OverdueLeftover::AlreadyThere => "koha-before-overdue-already-there",
    }
}

/// What the switch changes for patrons and Items, in plain words (koha-cutover.md, item 11c).
#[must_use]
pub fn notice_line(t: &I18n, notice: &SwitchNotice) -> String {
    // A part with nothing to say leaves its spaces behind.
    let words = notice_words(t, notice);
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[expect(clippy::too_many_lines, reason = "one arm for each change")]
fn notice_words(t: &I18n, notice: &SwitchNotice) -> String {
    let listed = |names: &[String]| names.join(", ");
    match notice {
        SwitchNotice::TimeZone { name, chosen } => {
            let key = if *chosen {
                "koha-notice-time-zone"
            } else {
                "koha-notice-time-zone-of-the-computer"
            };
            let unnamed = t.get("koha-notice-time-zone-unnamed");
            t.get_with(key, "zone", name.as_deref().unwrap_or(&unnamed))
        }
        SwitchNotice::LiftedByPayment { types, patrons } => t.get_count_and_texts(
            "koha-notice-lifted-by-payment",
            ("count", *patrons),
            &[("types", &listed(types))],
        ),
        SwitchNotice::DebtsNotCounted { kinds, patrons } => t.get_count_and_texts(
            "koha-notice-debts-not-counted",
            ("count", *patrons),
            &[("kinds", &listed(kinds))],
        ),
        SwitchNotice::SummedTypes { name, under } => t.get_texts(
            "koha-notice-summed-types",
            &[("name", name), ("under", &listed(under))],
        ),
        SwitchNotice::HoldsOfType { to_item, any } => t.get_numbers(
            "koha-notice-holds-of-type",
            &[
                ("count", to_item.saturating_add(*any)),
                ("one", *to_item),
                ("any", *any),
            ],
        ),
        SwitchNotice::HoldsAlwaysLast { holds } => {
            t.get_numbers("koha-notice-holds-always-last", &[("count", *holds)])
        }
        SwitchNotice::BranchesWithoutPickup { branches } => t.get_count_and_texts(
            "koha-notice-branches-without-pickup",
            ("count", u64::try_from(branches.len()).unwrap_or(u64::MAX)),
            &[("branches", &listed(branches))],
        ),
        SwitchNotice::AnonymizationOff {
            days,
            locked_first,
            patrons,
        } => {
            let key = if *locked_first {
                "koha-notice-anonymization-off"
            } else {
                "koha-notice-anonymization-off-never-locked"
            };
            t.get_numbers(key, &[("days", u64::from(*days)), ("count", *patrons)])
        }
        SwitchNotice::LongOverdueOff { days, loans } => t.get_numbers(
            "koha-notice-long-overdue-off",
            &[("days", u64::from(*days)), ("count", *loans)],
        ),
        SwitchNotice::NotForLoanType {
            code: _,
            name,
            marked,
            own_status,
        } => t.get_numbers_and_texts(
            "koha-notice-not-for-loan-type",
            &[("count", *marked), ("own", *own_status)],
            &[("name", name)],
        ),
        SwitchNotice::ItemsWithoutPlace {
            without_branch,
            without_type,
        } => t.get_numbers(
            "koha-notice-items-without-place",
            &[
                ("count", without_branch.saturating_add(*without_type)),
                ("branch", *without_branch),
                ("type", *without_type),
            ],
        ),
        SwitchNotice::MarkedPatrons { mark, patrons } => {
            let key = match mark {
                PatronMark::CardLost => "koha-notice-card-lost",
                PatronMark::AddressWrong => "koha-notice-address-wrong",
                PatronMark::CountsUseOnly => "koha-notice-counts-use-only",
            };
            t.get_numbers(key, &[("count", *patrons)])
        }
        SwitchNotice::LockedAccounts { staff, patrons } => t.get_numbers(
            "koha-notice-locked-accounts",
            &[("staff", *staff), ("patrons", *patrons)],
        ),
        SwitchNotice::RecordsLeft { records } => {
            t.get_numbers("koha-notice-records-left", &[("count", *records)])
        }
        SwitchNotice::ItemsRefused { items } => {
            t.get_numbers("koha-notice-items-refused", &[("count", *items)])
        }
        SwitchNotice::PatronsLeft(left) => t.get_numbers(
            "koha-notice-patrons-left",
            &[
                ("count", left.total()),
                ("card", left.without_card),
                ("name", left.without_name),
                ("place", left.unknown_place),
                ("taken", left.card_taken),
            ],
        ),
        SwitchNotice::LoansLeft(left) => {
            t.get_numbers("koha-notice-loans-left", &circulation_left(left))
        }
        SwitchNotice::HoldsLeft(left) => {
            t.get_numbers("koha-notice-holds-left", &circulation_left(left))
        }
        SwitchNotice::HoldGroups { partial, unformed } => t.get_numbers(
            "koha-notice-hold-groups",
            &[("partial", *partial), ("unformed", *unformed)],
        ),
        SwitchNotice::CategoriesSeparated { names } => {
            t.get_with("koha-notice-categories-separated", "names", &listed(names))
        }
        SwitchNotice::CategoriesJoined { names } => {
            t.get_with("koha-notice-categories-joined", "names", &listed(names))
        }
        SwitchNotice::AccountLinesLeft {
            unreadable,
            of_nobody,
        } => t.get_numbers(
            "koha-notice-account-lines-left",
            &[("unreadable", *unreadable), ("nobody", *of_nobody)],
        ),
        SwitchNotice::ChargesAsManual { kinds, lines } => t.get_count_and_texts(
            "koha-notice-charges-as-manual",
            ("count", *lines),
            &[("kinds", &listed(kinds))],
        ),
        SwitchNotice::FinesOff { values } => {
            t.get_numbers("koha-notice-fines-off", &[("count", *values)])
        }
        SwitchNotice::OverdueByPhone { notices } => {
            t.get_numbers("koha-notice-overdue-by-phone", &[("count", *notices)])
        }
        SwitchNotice::StaffToSetUp {
            without_login,
            without_password,
        } => t.get_numbers(
            "koha-notice-staff-to-set-up",
            &[("login", *without_login), ("password", *without_password)],
        ),
        SwitchNotice::ProfilesToConfirm { profiles } => t.get_with(
            "koha-notice-profiles-to-confirm",
            "profiles",
            &listed(profiles),
        ),
        SwitchNotice::CodesRespelled { kind, values } => {
            let kind = match kind {
                CodeKind::Branch => "branch",
                CodeKind::Category => "category",
                CodeKind::ItemType => "item_type",
                CodeKind::Location => "location",
                CodeKind::Collection => "collection",
            };
            t.get_numbers_and_texts(
                "koha-notice-codes-respelled",
                &[("count", *values)],
                &[("kind", kind)],
            )
        }
    }
}

const fn circulation_left(left: &CirculationLeft) -> [(&'static str, u64); 5] {
    [
        ("count", left.total()),
        ("patron", left.patron),
        ("item", left.item),
        ("branch", left.branch),
        ("other", left.incomplete),
    ]
}

/// What a mark of Koha says as the reason of a restriction, which the staff and the patron
/// read (koha-patrons.md, item 15b).
#[must_use]
pub fn mark_reason(t: &I18n, mark: PatronMark) -> String {
    t.get(match mark {
        PatronMark::CardLost => "koha-mark-card-lost",
        PatronMark::AddressWrong => "koha-mark-address-wrong",
        PatronMark::CountsUseOnly => "koha-mark-counts-use-only",
    })
}

/// The changes for patrons and Items, for the terminal of the switch, in the language of the
/// library: the page shows the same.
#[must_use]
pub fn notices(t: &I18n, notices: &[SwitchNotice]) -> String {
    let mut lines = vec![format!("== {}", t.get("koha-notice-group"))];
    if notices.is_empty() {
        lines.push(t.get("koha-notice-none"));
    }
    lines.extend(
        notices
            .iter()
            .map(|notice| format!("  - {}", notice_line(t, notice))),
    );
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// One line of the report.
#[must_use]
pub fn line(t: &I18n, line: PreviewLine<'_>) -> String {
    let named = |row: SwitchRow| {
        let key = if row.value.is_empty() {
            "koha-before-line"
        } else {
            "koha-before-valued"
        };
        t.get_texts(
            key,
            &[
                ("name", &row.name),
                ("value", &row.value),
                ("reason", &row.reason),
            ],
        )
    };
    match line {
        PreviewLine::Notice(notice) => notice_line(t, notice),
        PreviewLine::Left(line) => left_line(t, line),
        PreviewLine::Preference(line) => named(preference_row(t, line)),
        PreviewLine::Rule(line) => named(rule_row(t, line)),
        PreviewLine::OverdueRule(id, why) => t.get_texts(
            "koha-before-line",
            &[
                (
                    "name",
                    &t.get_with("koha-before-overdue-rule", "id", &id.to_string()),
                ),
                ("reason", &t.get(overdue_key(why))),
            ],
        ),
    }
}

/// A group with lines, as the report shows it.
pub(crate) struct Shown {
    pub(crate) group: PreviewGroup,
    pub(crate) total: usize,
    pub(crate) examples: Vec<String>,
}

/// The groups with lines, each with its first three, and the names of those without one
/// (item 6).
pub(crate) fn groups(t: &I18n, preview: &SwitchPreview) -> (Vec<Shown>, Vec<String>) {
    let mut shown = Vec::new();
    let mut empty = Vec::new();
    for group in PreviewGroup::ALL {
        let lines = preview.lines(group);
        if lines.is_empty() {
            empty.push(group_name(t, group));
            continue;
        }
        // Each of these is read before the acceptance, not an example of the others.
        let few = if group == PreviewGroup::Notices {
            lines.len()
        } else {
            EXAMPLES
        };
        shown.push(Shown {
            group,
            total: lines.len(),
            examples: lines
                .iter()
                .take(few)
                .map(|shown| line(t, *shown))
                .collect(),
        });
    }
    (shown, empty)
}

/// A point of the rehearsal in words: its number and subject, where it stands, and why
/// when it is not resolved (item 7).
pub(crate) fn gaps(t: &I18n) -> Vec<(String, String, Option<String>)> {
    GAPS.iter()
        .map(|(number, state)| {
            let subject = t.get(&format!("koha-before-gap-{number}"));
            let (key, note) = match state {
                GapState::Resolved => ("koha-before-gap-resolved", None),
                GapState::Accepted => ("koha-before-gap-accepted", Some(())),
                GapState::Pending => ("koha-before-gap-pending", Some(())),
            };
            (
                format!("G{number}. {subject}"),
                t.get(key),
                note.map(|()| t.get(&format!("koha-before-gap-{number}-note"))),
            )
        })
        .collect()
}

/// The whole report for the terminal, with every line of every group at the end when
/// `annex` asks for it (items 2 and 3).
#[must_use]
pub fn report(t: &I18n, preview: &SwitchPreview, annex: bool) -> String {
    let (shown, empty) = groups(t, preview);
    let mut lines = vec![
        t.get("koha-before-title"),
        t.get_with("koha-before-copy", "copy", preview.dump.short()),
        t.get("koha-before-intro"),
        String::new(),
    ];
    for group in &shown {
        lines.push(heading(t, group.group, group.total));
        lines.extend(
            group
                .examples
                .iter()
                .map(|example| format!("  - {example}")),
        );
        let more = group.total.saturating_sub(group.examples.len());
        if more > 0 {
            lines.push(format!(
                "  {}",
                t.get_numbers("koha-before-more", &[("count", number(more))])
            ));
        }
        lines.push(format!("  {}", group_advice(t, group.group)));
        lines.push(String::new());
    }
    if !empty.is_empty() {
        lines.push(t.get_with("koha-before-empty", "groups", &empty.join("; ")));
        lines.push(String::new());
    }
    lines.push(t.get("koha-before-gaps"));
    for (point, state, note) in gaps(t) {
        let mut text = format!("  {point}: {state}");
        if let Some(note) = note {
            // Writing to a String cannot fail.
            write!(text, ". {note}").unwrap_or_default();
        }
        lines.push(text);
    }
    if annex {
        lines.push(String::new());
        lines.push(t.get("koha-before-annex"));
        for group in shown {
            lines.push(heading(t, group.group, group.total));
            lines.extend(
                preview
                    .lines(group.group)
                    .into_iter()
                    .map(|shown| format!("  - {}", line(t, shown))),
            );
        }
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

pub(crate) fn heading(t: &I18n, group: PreviewGroup, total: usize) -> String {
    t.get_count_and_texts(
        "koha-before-group",
        ("count", number(total)),
        &[("group", &group_name(t, group))],
    )
}

pub(crate) fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use elzevir_app::koha_left_behind::Topic;
    use elzevir_app::koha_switch_report::{PreferenceFate, PreferenceLine};

    use super::*;

    /// docs/specs/migration/koha-preferences.md, item 11a: what holds is said, and it is
    /// Elzevir's own, for a policy choice and for a key of the file.
    #[test]
    fn a_value_refused_says_what_holds_in_its_place() {
        let refused = |field: &str| {
            line(
                &I18n::english().unwrap(),
                PreviewLine::Preference(&PreferenceLine {
                    name: "Fictional".to_owned(),
                    fate: PreferenceFate::FieldRefuses(field.to_owned()),
                }),
            )
        };
        let debt = refused("circulation.debt.hold_debt_limit");
        assert!(
            debt.ends_with("Until the library sets it, this holds: 5.00."),
            "{debt}"
        );
        // A choice is never written to the file.
        assert!(!debt.contains("koha_legacy"), "{debt}");
        let days = refused("[privacy] anonymize_expired_days");
        assert!(days.contains("[koha_legacy]"), "{days}");
        assert!(
            days.contains("Until the library sets it, this holds: "),
            "{days}"
        );
        // A place that names no single setting says nothing it does not know.
        let other = refused("[acquisitions.marc_order]");
        assert!(!other.contains("this holds"), "{other}");
    }

    #[test]
    fn every_subject_group_and_reason_has_its_own_text_in_both_languages() {
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            let topics: BTreeSet<String> = Topic::ALL
                .iter()
                .map(|topic| {
                    let key = topic_key(topic.name());
                    assert!(t.has(&key), "{key}");
                    t.get(&key)
                })
                .collect();
            assert_eq!(topics.len(), Topic::ALL.len());
            let groups: BTreeSet<String> = PreviewGroup::ALL
                .into_iter()
                .map(|group| {
                    assert!(t.has(&format!("{}-do", group_key(group))));
                    group_name(&t, group)
                })
                .collect();
            assert_eq!(groups.len(), PreviewGroup::ALL.len());
            for (number, state) in GAPS {
                assert!(t.has(&format!("koha-before-gap-{number}")));
                assert_eq!(
                    t.has(&format!("koha-before-gap-{number}-note")),
                    state != GapState::Resolved,
                    "G{number}"
                );
            }
        }
    }
}
