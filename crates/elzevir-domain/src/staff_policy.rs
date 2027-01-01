// SPDX-License-Identifier: GPL-3.0-or-later
//! How the library guards its staff accounts, as it chose: the `staff` domain of the choice
//! registry, resolved once for every reader (ADR 0021, items 1, 2 and 4;
//! docs/specs/operations/policy-choices.md, item 42).

use std::time::Duration;

use elzevir_data::policy_choice::{ChoiceKey, ChoiceType};
use serde::{Deserialize, Serialize};

use crate::item_fields::ItemFields;
use crate::organization_code::OrganizationCode;
use crate::part_order::PartOrder;
use crate::policy::{Resolved, Source, koha_boolean, koha_whole_number};
use crate::search_order::Sort;

/// The day a week starts on in the calendars (Koha: `CalendarFirstDayOfWeek`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirstWeekday {
    /// Sunday.
    Sunday,
    /// Monday.
    Monday,
    /// Tuesday.
    Tuesday,
    /// Wednesday.
    Wednesday,
    /// Thursday.
    Thursday,
    /// Friday.
    Friday,
    /// Saturday.
    Saturday,
}

impl FirstWeekday {
    /// Every day, Sunday first.
    pub const ALL: [Self; 7] = [
        Self::Sunday,
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
    ];

    /// Koha's name of the day, which the registry and the stored rows use: its number, 0 for
    /// Sunday.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Sunday => "0",
            Self::Monday => "1",
            Self::Tuesday => "2",
            Self::Wednesday => "3",
            Self::Thursday => "4",
            Self::Friday => "5",
            Self::Saturday => "6",
        }
    }

    /// The day Koha names `name`, if any; `const` so the registry's default resolves at
    /// compile time.
    #[must_use]
    pub const fn from_koha(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"0" => Some(Self::Sunday),
            b"1" => Some(Self::Monday),
            b"2" => Some(Self::Tuesday),
            b"3" => Some(Self::Wednesday),
            b"4" => Some(Self::Thursday),
            b"5" => Some(Self::Friday),
            b"6" => Some(Self::Saturday),
            _ => None,
        }
    }

    /// The seven days in the order of a week that starts on this one, each as its number, 0
    /// for Sunday.
    #[must_use]
    pub fn week(self) -> [u8; 7] {
        let mut days = [0, 1, 2, 3, 4, 5, 6];
        days.rotate_left(self as usize);
        days
    }
}

/// The value a new Koha installation has for `CalendarFirstDayOfWeek`, from the registry.
const fn koha_first_weekday() -> FirstWeekday {
    match ChoiceKey::FirstWeekday.info().value {
        ChoiceType::Options { koha_default, .. } => match FirstWeekday::from_koha(koha_default) {
            Some(value) => value,
            None => FirstWeekday::Sunday,
        },
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => FirstWeekday::Sunday,
    }
}

/// Whether the staff sign in with a second factor (docs/specs/operations/second-factor.md,
/// item 1; Koha: `TwoFactorAuthentication`, whose values these are).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecondFactorUse {
    /// Nobody does.
    #[default]
    Disabled,
    /// Whoever turned it on, and the profiles that require it.
    Enabled,
    /// Everybody.
    Enforced,
}

impl SecondFactorUse {
    /// Every answer, in the order of the page.
    pub const ALL: [Self; 3] = [Self::Disabled, Self::Enabled, Self::Enforced];

    /// The name of the answer, which is Koha's.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Enabled => "enabled",
            Self::Enforced => "enforced",
        }
    }

    /// The answer named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|answer| answer.name() == name)
    }
}

/// The most patrons a session offers to go back to, whatever number the library typed: more
/// than a desk goes back to, and few enough to read in a menu.
pub const MOST_LAST_PATRONS: u32 = 50;

/// The institution row of the domain, `staff_settings`: a column per choice, `None` where the
/// library saved nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaffRow {
    /// `staff.accounts.protect_system_accounts` (Koha: `ProtectSuperlibrarianPrivileges`).
    pub protect_system_accounts: Option<bool>,
    /// `staff.accounts.record_sign_ins` (Koha: `AuthSuccessLog`).
    pub record_sign_ins: Option<bool>,
    /// `staff.accounts.wrong_passwords_before_wait` (Koha: `FailedLoginAttempts`).
    pub wrong_passwords_before_wait: Option<u32>,
    /// `staff.accounts.staff_by_institution_only` (Koha: `staffShibOnly`).
    pub staff_by_institution_only: Option<bool>,
    /// `staff.accounts.second_factor` (Koha: `TwoFactorAuthentication`).
    pub second_factor: Option<SecondFactorUse>,
    /// `staff.accounts.second_factor_after_institution`, which Koha does not ask.
    pub second_factor_after_institution: Option<bool>,
    /// `staff.accounts.session_minutes` (Koha: `timeout`).
    pub session_minutes: Option<u32>,
    /// `staff.accounts.ask_branch` (Koha: `ForceLibrarySelection`).
    pub ask_branch: Option<bool>,
    /// `staff.accounts.branch_by_network` (Koha: `StaffLoginLibraryBasedOnIP`).
    pub branch_by_network: Option<bool>,
    /// `staff.accounts.branch_only_from_network` (Koha: `StaffLoginRestrictLibraryByIP`).
    pub branch_only_from_network: Option<bool>,
    /// `staff.accounts.loan_rules_at_session_branch` (Koha: `DefaultToLoggedInLibraryCircRules`).
    pub loan_rules_at_session_branch: Option<bool>,
    /// `staff.accounts.overdue_notices_at_session_branch` (Koha: `DefaultToLoggedInLibraryOverdueTriggers`).
    pub overdue_notices_at_session_branch: Option<bool>,
    /// `staff.accounts.notice_texts_at_session_branch` (Koha: `DefaultToLoggedInLibraryNoticesSlips`).
    pub notice_texts_at_session_branch: Option<bool>,
    /// `staff.accounts.requests_of_own_branches`
    /// (Koha: `IndependentBranchesPatronModifications`).
    pub requests_of_own_branches: Option<bool>,
    /// `staff.accounts.transfers_need_every_branch`
    /// (Koha: `IndependentBranchesTransfers`).
    pub transfers_need_every_branch: Option<bool>,
    /// `staff.accounts.branches_kept_apart`
    /// (Koha: `IndependentBranches`).
    pub branches_kept_apart: Option<bool>,
    /// `staff.interface.desk_sounds` (Koha: `AudioAlerts`).
    pub desk_sounds: Option<bool>,
    /// `staff.interface.first_weekday` (Koha: `CalendarFirstDayOfWeek`).
    pub first_weekday: Option<FirstWeekday>,
    /// `staff.accounts.limited_item_fields` (Koha: `SubfieldsToAllowForRestrictedBatchmod`,
    /// `SubfieldsToAllowForRestrictedEditing`).
    pub limited_item_fields: Option<ItemFields>,
    /// `staff.interface.own_branch_items` (Koha: `FilterSearchResultsByLoggedInBranch`).
    pub own_branch_items: Option<bool>,
    /// `staff.interface.browse_results` (Koha: `BrowseResultSelection`).
    pub browse_results: Option<bool>,
    /// `staff.interface.last_patrons` (Koha: `showLastPatron`, `showLastPatronCount`).
    pub last_patrons: Option<u32>,
    /// `staff.interface.patron_suggestions` (Koha: `PatronAutoComplete`).
    pub patron_suggestions: Option<bool>,
    /// `staff.privacy.hide_patron_contacts` (Koha: `HidePersonalPatronDetailOnCirculation`).
    pub hide_patron_contacts: Option<bool>,
    /// `staff.privacy.staff_see_history` (Koha: `intranetreadinghistory`).
    pub staff_see_history: Option<bool>,
    /// `staff.catalog.staff_search_order` (Koha: `defaultSortField`, `defaultSortOrder`).
    pub staff_search_order: Option<Sort>,
    /// `staff.catalog.part_order` (Koha: `ComponentSortField`, `ComponentSortOrder`).
    pub part_order: Option<PartOrder>,
    /// `staff.catalog.organization_code` (Koha: `MARCOrgCode`).
    pub organization_code: Option<OrganizationCode>,
    /// The version of the row, raised by each change.
    pub row_version: i64,
}

impl StaffRow {
    /// A row where the library saved nothing.
    pub const EMPTY: Self = Self {
        protect_system_accounts: None,
        record_sign_ins: None,
        wrong_passwords_before_wait: None,
        staff_by_institution_only: None,
        second_factor: None,
        second_factor_after_institution: None,
        session_minutes: None,
        ask_branch: None,
        branch_by_network: None,
        branch_only_from_network: None,
        loan_rules_at_session_branch: None,
        overdue_notices_at_session_branch: None,
        notice_texts_at_session_branch: None,
        requests_of_own_branches: None,
        transfers_need_every_branch: None,
        branches_kept_apart: None,
        desk_sounds: None,
        first_weekday: None,
        limited_item_fields: None,
        own_branch_items: None,
        browse_results: None,
        last_patrons: None,
        patron_suggestions: None,
        hide_patron_contacts: None,
        staff_see_history: None,
        staff_search_order: None,
        part_order: None,
        organization_code: None,
        row_version: 0,
    };

    /// The value saved in `column`, with the row's version as its source, or `koha`.
    const fn saved_or<T: Copy>(&self, column: Option<T>, koha: T) -> Resolved<T> {
        match column {
            Some(value) => Resolved {
                value,
                source: Source::Institution {
                    row_version: self.row_version,
                },
            },
            None => Resolved::koha_default(koha),
        }
    }
}

/// Wrong passwords in a row before a wait, where the library set no number
/// (docs/specs/operations/staff-profiles.md, item 22; docs/specs/opac/patron-account.md, item 7).
const USUAL_WRONG_PASSWORDS: u32 = 5;
/// The shortest session a library can ask for with a number that says nothing, as Koha reads
/// an empty `timeout`, in minutes.
const LEAST_SESSION_MINUTES: u32 = 10;

/// The policy of the staff accounts in force, each value with its source. `elzevir.toml` has
/// no key for these choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaffPolicy {
    protect_system_accounts: Resolved<bool>,
    record_sign_ins: Resolved<bool>,
    wrong_passwords_before_wait: Resolved<u32>,
    staff_by_institution_only: Resolved<bool>,
    second_factor: Resolved<SecondFactorUse>,
    second_factor_after_institution: Resolved<bool>,
    session_minutes: Resolved<u32>,
    ask_branch: Resolved<bool>,
    branch_by_network: Resolved<bool>,
    branch_only_from_network: Resolved<bool>,
    loan_rules_at_session_branch: Resolved<bool>,
    overdue_notices_at_session_branch: Resolved<bool>,
    notice_texts_at_session_branch: Resolved<bool>,
    requests_of_own_branches: Resolved<bool>,
    transfers_need_every_branch: Resolved<bool>,
    branches_kept_apart: Resolved<bool>,
    desk_sounds: Resolved<bool>,
    first_weekday: Resolved<FirstWeekday>,
    limited_item_fields: Resolved<ItemFields>,
    own_branch_items: Resolved<bool>,
    browse_results: Resolved<bool>,
    last_patrons: Resolved<u32>,
    patron_suggestions: Resolved<bool>,
    hide_patron_contacts: Resolved<bool>,
    staff_see_history: Resolved<bool>,
    staff_search_order: Resolved<Sort>,
    part_order: Resolved<PartOrder>,
    organization_code: Resolved<OrganizationCode>,
}

impl StaffPolicy {
    /// The row's value, or Koha's default where the library saved nothing.
    #[must_use]
    pub const fn resolve(row: &StaffRow) -> Self {
        Self {
            protect_system_accounts: row.saved_or(
                row.protect_system_accounts,
                koha_boolean(ChoiceKey::ProtectSystemAccounts),
            ),
            record_sign_ins: row
                .saved_or(row.record_sign_ins, koha_boolean(ChoiceKey::RecordSignIns)),
            wrong_passwords_before_wait: row.saved_or(
                row.wrong_passwords_before_wait,
                koha_whole_number(ChoiceKey::WrongPasswordsBeforeWait),
            ),
            session_minutes: row.saved_or(
                row.session_minutes,
                koha_whole_number(ChoiceKey::SessionMinutes),
            ),
            ask_branch: row.saved_or(row.ask_branch, koha_boolean(ChoiceKey::AskBranch)),
            branch_by_network: row.saved_or(
                row.branch_by_network,
                koha_boolean(ChoiceKey::BranchByNetwork),
            ),
            branch_only_from_network: row.saved_or(
                row.branch_only_from_network,
                koha_boolean(ChoiceKey::BranchOnlyFromNetwork),
            ),
            loan_rules_at_session_branch: row.saved_or(
                row.loan_rules_at_session_branch,
                koha_boolean(ChoiceKey::LoanRulesAtSessionBranch),
            ),
            overdue_notices_at_session_branch: row.saved_or(
                row.overdue_notices_at_session_branch,
                koha_boolean(ChoiceKey::OverdueNoticesAtSessionBranch),
            ),
            notice_texts_at_session_branch: row.saved_or(
                row.notice_texts_at_session_branch,
                koha_boolean(ChoiceKey::NoticeTextsAtSessionBranch),
            ),
            requests_of_own_branches: row.saved_or(
                row.requests_of_own_branches,
                koha_boolean(ChoiceKey::RequestsOfOwnBranches),
            ),
            transfers_need_every_branch: row.saved_or(
                row.transfers_need_every_branch,
                koha_boolean(ChoiceKey::TransfersNeedEveryBranch),
            ),
            staff_by_institution_only: row.saved_or(
                row.staff_by_institution_only,
                koha_boolean(ChoiceKey::StaffByInstitutionOnly),
            ),
            second_factor: row.saved_or(row.second_factor, SecondFactorUse::Disabled),
            second_factor_after_institution: row.saved_or(
                row.second_factor_after_institution,
                koha_boolean(ChoiceKey::SecondFactorAfterInstitution),
            ),
            branches_kept_apart: row.saved_or(
                row.branches_kept_apart,
                koha_boolean(ChoiceKey::BranchesKeptApart),
            ),
            desk_sounds: row.saved_or(row.desk_sounds, koha_boolean(ChoiceKey::DeskSounds)),
            first_weekday: row.saved_or(row.first_weekday, koha_first_weekday()),
            limited_item_fields: row.saved_or(row.limited_item_fields, ItemFields::NONE),
            own_branch_items: row.saved_or(
                row.own_branch_items,
                koha_boolean(ChoiceKey::OwnBranchItems),
            ),
            browse_results: row
                .saved_or(row.browse_results, koha_boolean(ChoiceKey::BrowseResults)),
            last_patrons: row.saved_or(row.last_patrons, koha_whole_number(ChoiceKey::LastPatrons)),
            patron_suggestions: row.saved_or(
                row.patron_suggestions,
                koha_boolean(ChoiceKey::PatronSuggestions),
            ),
            hide_patron_contacts: row.saved_or(
                row.hide_patron_contacts,
                koha_boolean(ChoiceKey::HidePatronContacts),
            ),
            staff_see_history: row.saved_or(
                row.staff_see_history,
                koha_boolean(ChoiceKey::StaffSeeHistory),
            ),
            staff_search_order: row.saved_or(row.staff_search_order, Sort::Relevance),
            part_order: row.saved_or(row.part_order, PartOrder::Title),
            organization_code: row.saved_or(row.organization_code, OrganizationCode::KOHA_DEFAULT),
        }
    }

    /// Koha's defaults, with nothing saved.
    #[must_use]
    pub const fn koha_defaults() -> Self {
        Self::resolve(&StaffRow::EMPTY)
    }

    /// Whether only who administers the system changes the accounts that administer it
    /// (Koha: `ProtectSuperlibrarianPrivileges`, on).
    #[must_use]
    pub const fn protect_system_accounts(&self) -> Resolved<bool> {
        self.protect_system_accounts
    }

    /// Whether a staff sign-in that works is recorded (Koha: `AuthSuccessLog`, off).
    #[must_use]
    pub const fn record_sign_ins(&self) -> Resolved<bool> {
        self.record_sign_ins
    }

    /// The number of wrong passwords as the library saved it, zero being the usual five
    /// (Koha: `FailedLoginAttempts`, empty).
    #[must_use]
    pub const fn wrong_passwords_before_wait(&self) -> Resolved<u32> {
        self.wrong_passwords_before_wait
    }

    /// The minutes without use that end a staff session, as the library saved them
    /// (Koha: `timeout`, one day).
    #[must_use]
    pub const fn session_minutes(&self) -> Resolved<u32> {
        self.session_minutes
    }

    /// Whether signing in asks at which branch
    /// (Koha: `ForceLibrarySelection`, off).
    #[must_use]
    pub const fn ask_branch(&self) -> Resolved<bool> {
        self.ask_branch
    }

    /// Whether a session starts at the branch whose network the computer is on
    /// (Koha: `StaffLoginLibraryBasedOnIP`, on).
    #[must_use]
    pub const fn branch_by_network(&self) -> Resolved<bool> {
        self.branch_by_network
    }

    /// Whether a branch with a network is worked at only from it
    /// (Koha: `StaffLoginRestrictLibraryByIP`, off).
    #[must_use]
    pub const fn branch_only_from_network(&self) -> Resolved<bool> {
        self.branch_only_from_network
    }

    /// Whether the loan rules open at the branch the session is at
    /// (Koha: `DefaultToLoggedInLibraryCircRules`, off).
    #[must_use]
    pub const fn loan_rules_at_session_branch(&self) -> Resolved<bool> {
        self.loan_rules_at_session_branch
    }

    /// Whether the overdue notices open at the branch the session is at
    /// (Koha: `DefaultToLoggedInLibraryOverdueTriggers`, off).
    #[must_use]
    pub const fn overdue_notices_at_session_branch(&self) -> Resolved<bool> {
        self.overdue_notices_at_session_branch
    }

    /// Whether the texts of the notices open at the branch the session is at
    /// (Koha: `DefaultToLoggedInLibraryNoticesSlips`, off).
    #[must_use]
    pub const fn notice_texts_at_session_branch(&self) -> Resolved<bool> {
        self.notice_texts_at_session_branch
    }

    /// Whether an account finds only the changes of details asked for at the branches where it works
    /// (Koha: `IndependentBranchesPatronModifications`, off).
    #[must_use]
    pub const fn requests_of_own_branches(&self) -> Resolved<bool> {
        self.requests_of_own_branches
    }

    /// Whether only an account that works at every branch sends an Item to another branch
    /// (Koha: `IndependentBranchesTransfers`, off).
    #[must_use]
    pub const fn transfers_need_every_branch(&self) -> Resolved<bool> {
        self.transfers_need_every_branch
    }

    /// Whether only an account that works at the home branch of an Item changes or deletes it
    /// (Koha: `IndependentBranches`, off).
    #[must_use]
    pub const fn branches_kept_apart(&self) -> Resolved<bool> {
        self.branches_kept_apart
    }

    /// Whether an account linked to a person of the institution's sign-in enters by it alone
    /// (docs/specs/operations/institutional-login.md, item 33; Koha: `staffShibOnly`, off).
    #[must_use]
    pub const fn staff_by_institution_only(&self) -> Resolved<bool> {
        self.staff_by_institution_only
    }

    /// Whether the staff sign in with a second factor
    /// (docs/specs/operations/second-factor.md, item 1; Koha: `TwoFactorAuthentication`, off).
    #[must_use]
    pub const fn second_factor(&self) -> Resolved<SecondFactorUse> {
        self.second_factor
    }

    /// Whether it is asked after the institution's sign-in too (the same, item 13), as Koha
    /// does.
    #[must_use]
    pub const fn second_factor_after_institution(&self) -> Resolved<bool> {
        self.second_factor_after_institution
    }

    /// Whether the accounts that chose nothing hear the sounds of the desk
    /// (docs/specs/interface/account-preferences.md, item 31; Koha: `AudioAlerts`, off).
    #[must_use]
    pub const fn desk_sounds(&self) -> Resolved<bool> {
        self.desk_sounds
    }

    /// The day the calendars start their weeks on, for the accounts that chose nothing
    /// (docs/specs/interface/account-preferences.md, item 31; Koha:
    /// `CalendarFirstDayOfWeek`, Sunday).
    #[must_use]
    pub const fn first_weekday(&self) -> Resolved<FirstWeekday> {
        self.first_weekday
    }

    /// The fields of an Item that an account which changes only some of them may change;
    /// none chosen limits nothing (Koha: `SubfieldsToAllowForRestrictedBatchmod`, empty).
    #[must_use]
    pub const fn limited_item_fields(&self) -> Resolved<ItemFields> {
        self.limited_item_fields
    }

    /// Whether the catalog shows only the Items of the branch the session is at, for the
    /// accounts that chose nothing (docs/specs/catalog/listing.md, item 23b; Koha:
    /// `FilterSearchResultsByLoggedInBranch`, no).
    #[must_use]
    pub const fn own_branch_items(&self) -> Resolved<bool> {
        self.own_branch_items
    }

    /// Whether an open record of the catalog leads to the previous and the next result
    /// (docs/specs/catalog/listing.md, items 51 to 55; Koha: `BrowseResultSelection`, no).
    #[must_use]
    pub const fn browse_results(&self) -> Resolved<bool> {
        self.browse_results
    }

    /// How many of the last patrons opened the session offers to go back to; zero for none
    /// (docs/specs/circulation/lgpd.md, items 66 to 69; Koha: `showLastPatron`, no, and
    /// `showLastPatronCount`).
    #[must_use]
    pub const fn last_patrons(&self) -> Resolved<u32> {
        self.last_patrons
    }

    /// The same, never more than [`MOST_LAST_PATRONS`].
    #[must_use]
    pub const fn last_patrons_kept(&self) -> u32 {
        if self.last_patrons.value > MOST_LAST_PATRONS {
            MOST_LAST_PATRONS
        } else {
            self.last_patrons.value
        }
    }

    /// Whether the search of the Patrons module suggests patrons while someone types
    /// (docs/specs/interface/bar-suggestions.md, item 16; Koha: `PatronAutoComplete`, yes).
    #[must_use]
    pub const fn patron_suggestions(&self) -> Resolved<bool> {
        self.patron_suggestions
    }

    /// Whether the record of a patron opens with the e-mail, telephone and address hidden
    /// (Koha: `HidePersonalPatronDetailOnCirculation`, off).
    #[must_use]
    pub const fn hide_patron_contacts(&self) -> Resolved<bool> {
        self.hide_patron_contacts
    }

    /// Whether staff open the reading history of a patron who keeps one
    /// (Koha: `intranetreadinghistory`, on).
    #[must_use]
    pub const fn staff_see_history(&self) -> Resolved<bool> {
        self.staff_see_history
    }

    /// The order a search of the staff's catalog starts in
    /// (docs/specs/catalog/advanced-search.md, item 10a; Koha: `defaultSortField` and
    /// `defaultSortOrder`, relevance).
    #[must_use]
    pub const fn staff_search_order(&self) -> Resolved<Sort> {
        self.staff_search_order
    }

    /// The order a host's parts are listed in, for the staff and on the OPAC
    /// (docs/specs/catalog/parts-and-host.md, item 20a; Koha: `ComponentSortField` and
    /// `ComponentSortOrder`, title).
    #[must_use]
    pub const fn part_order(&self) -> Resolved<PartOrder> {
        self.part_order
    }

    /// The code the library signs its records with (docs/specs/catalog/authority-export.md,
    /// item 4a; Koha: `MARCOrgCode`, whose `OSt` is nobody's code and stands for none).
    #[must_use]
    pub const fn organization_code(&self) -> Resolved<OrganizationCode> {
        self.organization_code
    }

    /// How many wrong passwords in a row start a wait. Where Koha counts nothing, the usual
    /// number holds: a door that never slows a guess is not offered.
    #[must_use]
    pub const fn wrong_passwords(&self) -> u32 {
        match self.wrong_passwords_before_wait.value {
            0 => USUAL_WRONG_PASSWORDS,
            number => number,
        }
    }

    /// How long a staff session lasts without use.
    ///
    /// Koha: `C4::Auth::_timeout_syspref`, which reads an empty or zero value as ten minutes.
    #[must_use]
    pub const fn session_length(&self) -> Duration {
        Duration::from_mins(match self.session_minutes.value {
            0 => LEAST_SESSION_MINUTES as u64,
            minutes => minutes as u64,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn koha_guards_who_administers_and_records_no_sign_in() {
        let policy = StaffPolicy::koha_defaults();
        assert_eq!(
            policy.protect_system_accounts(),
            Resolved::koha_default(true)
        );
        assert_eq!(policy.record_sign_ins(), Resolved::koha_default(false));
        assert_eq!(policy.desk_sounds(), Resolved::koha_default(false));
        assert_eq!(policy.own_branch_items(), Resolved::koha_default(false));
        assert_eq!(policy.patron_suggestions(), Resolved::koha_default(true));
        assert_eq!(policy.browse_results(), Resolved::koha_default(false));
        assert_eq!(policy.last_patrons(), Resolved::koha_default(0));
        assert_eq!(policy.last_patrons_kept(), 0);
    }

    #[test]
    fn a_week_starts_on_any_day_and_holds_the_seven() {
        for (number, day) in (0_u8..).zip(FirstWeekday::ALL) {
            assert_eq!(FirstWeekday::from_koha(day.koha_name()), Some(day));
            let mut week = day.week();
            assert_eq!(week[0], number);
            week.sort_unstable();
            assert_eq!(week, [0, 1, 2, 3, 4, 5, 6]);
        }
        assert_eq!(FirstWeekday::Monday.week(), [1, 2, 3, 4, 5, 6, 0]);
        assert_eq!(FirstWeekday::from_koha("7"), None);
        let koha = StaffPolicy::koha_defaults().first_weekday();
        assert_eq!(koha, Resolved::koha_default(FirstWeekday::Sunday));
    }

    #[test]
    fn a_number_that_says_nothing_still_guards_the_door() {
        let koha = StaffPolicy::koha_defaults();
        assert_eq!(
            (koha.wrong_passwords(), koha.session_length()),
            (5, Duration::from_hours(24))
        );
        let chosen = |wrong_passwords, minutes| {
            let policy = StaffPolicy::resolve(&StaffRow {
                wrong_passwords_before_wait: Some(wrong_passwords),
                session_minutes: Some(minutes),
                ..StaffRow::EMPTY
            });
            (policy.wrong_passwords(), policy.session_length())
        };
        assert_eq!(chosen(3, 45), (3, Duration::from_mins(45)));
        assert_eq!(chosen(0, 0), (5, Duration::from_mins(10)));
    }

    #[test]
    fn a_saved_value_wins_with_the_rows_version() {
        let policy = StaffPolicy::resolve(&StaffRow {
            protect_system_accounts: Some(false),
            row_version: 3,
            ..StaffRow::EMPTY
        });
        let held = policy.protect_system_accounts();
        assert_eq!(
            (held.value, held.source),
            (false, Source::Institution { row_version: 3 })
        );
        assert_eq!(policy.record_sign_ins(), Resolved::koha_default(false));
    }
}
