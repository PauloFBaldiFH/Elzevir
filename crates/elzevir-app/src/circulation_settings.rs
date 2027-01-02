// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation choices the institution saves: one row, `circulation_settings`, written
//! only through these commands (ADR 0021, item 4; docs/specs/operations/policy-choices.md,
//! items 12 to 16).

use elzevir_data::RuleScope;
use std::collections::BTreeSet;

/// The registry's key of a choice, for the stores that write a column per choice.
pub use elzevir_data::policy_choice::ChoiceKey;
use elzevir_data::policy_choice::{
    ChoiceDomain, ChoicePermission, ChoiceType, Sensitivity, TextFormat,
};
use elzevir_domain::account::{CreditType, DebitType};
use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::totals::PriceRounding;
use elzevir_domain::article_copies::{CopyField, CopyFormat, CopyLink};
use elzevir_domain::audience::YoungerThanAudience;
use elzevir_domain::barcode_filter::BarcodeFilter;
use elzevir_domain::category_move::OnCategoryChange;
use elzevir_domain::checkout::LostItemCheckout;
use elzevir_domain::checkout::OverduesBlockCheckout;
use elzevir_domain::checkout::TerminalHeldItems;
use elzevir_domain::circulation::RenewalBase;
use elzevir_domain::due_date::ConsiderLibraryHours;
use elzevir_domain::expired_patron::OwnAction;
use elzevir_domain::fine::FinesCalendar;
use elzevir_domain::guarantor::{SharedField, SharedFields};
use elzevir_domain::high_holds::{HighHoldsControl, IgnoredStatus, IgnoredStatuses};
use elzevir_domain::hold::{HoldPickup, TerminalCancellation};
use elzevir_domain::hold_days::RequiredHoldDays;
use elzevir_domain::hold_end::HoldEndUnit;
use elzevir_domain::hold_fee::{HoldFeeMoment, TitleHoldFee};
use elzevir_domain::hold_pickup::MovableStatus;
use elzevir_domain::holds_to_pull::{PullBy, PullLoss};
use elzevir_domain::interlibrary_terms::{MAX_ANSWER_CHARS, MAX_ANSWERS, answer_lines};
use elzevir_domain::kept_for::KeptFor;
use elzevir_domain::loan_counts::LoanCountField;
use elzevir_domain::notice::{OverdueNoticeOf, OverdueRestrictionEnd};
use elzevir_domain::notice_email::NoticeEmail;
use elzevir_domain::opac_policy::{ItemPlace, LibraryNetworks, SignInWith};
use elzevir_domain::opac_policy::{OpacPolicy, OpacRow};
use elzevir_domain::organization_code::OrganizationCode;
use elzevir_domain::part_order::PartOrder;
use elzevir_domain::patron::EnrolmentRenewalBase;
use elzevir_domain::patron_activity::Activity;
use elzevir_domain::patron_form::{FormField, FormFields};
use elzevir_domain::player_sites::PlayerSites;
pub use elzevir_domain::policy::MoneyLimit;
use elzevir_domain::policy::{CirculationPolicy, CirculationRow, Resolved, Source};
pub use elzevir_domain::policy::{LevelValue, PolicyLevel};
use elzevir_domain::policy_consent::PolicyConsent;
use elzevir_domain::previous_loan::AskPreviousLoan;
use elzevir_domain::receipt_number::ReceiptNumbering;
use elzevir_domain::registration_mail::RegistrationMail;
use elzevir_domain::renewal::OverduesBlockRenewing;
use elzevir_domain::return_claim::ClaimCharge;
use elzevir_domain::rule_branch::{
    HoldRules, ItemBranch, LoanRules, RenewalCounted, ReturnAt, ReturnRules,
};
use elzevir_domain::search_order::Sort;
use elzevir_domain::self_service::OwnDeviceLoans;
use elzevir_domain::serial::history::IssueCount;
use elzevir_domain::staff_policy::{FirstWeekday, SecondFactorUse, StaffPolicy, StaffRow};
use elzevir_domain::suggestion::{FieldUse, SuggestionMail};
use elzevir_domain::suspension::SuspensionsCalendar;
use elzevir_domain::symbology::CardCode;
use elzevir_domain::technical_policy::{
    CallNumberFrom, OrderColumns, TechnicalPolicy, TechnicalRow,
};
use elzevir_domain::withdrawal::WithdrawalBlock;
use elzevir_domain::work_network::WorkNetwork;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::library_profiles::ProfileChange;
use crate::staff::Permission;

/// A choice of the registry, logged by its stable key so that the audit entry reads the
/// same after the registry grows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Choice(pub ChoiceKey);

impl Serialize for Choice {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0.key())
    }
}

impl<'de> Deserialize<'de> for Choice {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let key = String::deserialize(deserializer)?;
        ChoiceKey::from_key(&key)
            .map(Self)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown policy choice `{key}`")))
    }
}

/// A value of a choice, of the type its registry entry declares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChoiceValue {
    /// Yes or no.
    Boolean(bool),
    /// An amount above which something stops, or no limit.
    MoneyLimit(MoneyLimit),
    /// One of a closed list of values, by its name.
    Option(OptionName),
    /// A whole number of something, such as days or holds.
    WholeNumber(u32),
    /// Any of a closed list of values, none included.
    OptionSet(OptionSet),
    /// A text, as [`text_value`] writes it.
    Text(String),
}

/// The text a person or Koha wrote for a choice of `format`, written the one way it is kept,
/// or `None` when it cannot be read. An empty text is a value: nothing there.
#[must_use]
pub fn text_value(format: TextFormat, text: &str) -> Option<String> {
    match format {
        TextFormat::Networks => WorkNetwork::parse(text)
            .ok()
            .map(|networks| networks.map(|n| n.to_string()).unwrap_or_default()),
        TextFormat::OrganizationCode => {
            OrganizationCode::read(text).map(|code| code.as_str().to_owned())
        }
        TextFormat::Email => mail_address(text),
        TextFormat::Paragraph => paragraph(text),
        TextFormat::Lines => answers(text),
        TextFormat::MarcField => marc_field(text),
        TextFormat::TermPage => term_page(text),
        TextFormat::Sites => PlayerSites::parse(text).map(|sites| sites.to_string()),
    }
}

/// The tag of a field with subfields; empty for none.
fn marc_field(text: &str) -> Option<String> {
    let tag = text.trim();
    (tag.is_empty() || crate::marc_mapping::WarningField::read(tag).is_some())
        .then(|| tag.to_owned())
}

/// Most characters of the address of a page.
const MAX_TERM_PAGE: usize = 500;

/// The address of a page about a term of the ontology: `http` or `https`, with `{TERM}` and
/// `{LANG}` where the term and the language of the interface go; empty for none.
///
/// `None` with another name in braces: Koha's `{FIELD}` and `{MARC}` are a MARC tag and a
/// flavour of MARC, which no field of the form has.
fn term_page(text: &str) -> Option<String> {
    let address = text.trim();
    if address.is_empty() {
        return Some(String::new());
    }
    let filled = address.replace("{TERM}", "t").replace("{LANG}", "l");
    let host = filled
        .strip_prefix("https://")
        .or_else(|| filled.strip_prefix("http://"))?;
    let odd = |c: char| c.is_whitespace() || c.is_control() || "{}<>\"\\".contains(c);
    (address.chars().count() <= MAX_TERM_PAGE
        && host.starts_with(|c: char| c.is_alphanumeric())
        && !filled.contains(odd))
    .then(|| address.to_owned())
}

/// Most characters of a paragraph the library writes.
const MAX_PARAGRAPH: usize = 2_000;

/// A text in one or more lines as it is kept: line ends as one character and nothing around
/// it; `None` past [`MAX_PARAGRAPH`] or with another control character.
fn paragraph(text: &str) -> Option<String> {
    let kept = text.replace("\r\n", "\n").trim().to_owned();
    let read = |c: char| c == '\n' || !c.is_control();
    (kept.chars().count() <= MAX_PARAGRAPH && kept.chars().all(read)).then_some(kept)
}

/// What somebody chooses one of, one in each line, without the empty ones; `None` when they
/// are too many, one is too long, or one is there twice.
fn answers(text: &str) -> Option<String> {
    let lines: Vec<&str> = answer_lines(text).collect();
    let read = |line: &&str| {
        line.chars().count() <= MAX_ANSWER_CHARS && !line.chars().any(char::is_control)
    };
    let once: BTreeSet<&&str> = lines.iter().collect();
    (lines.len() <= MAX_ANSWERS && once.len() == lines.len() && lines.iter().all(read))
        .then(|| lines.join("\n"))
}

/// One e-mail address as it is kept, alone or after a name, as in
/// `Purchases <purchases@library.example>`; empty for none, and `None` when it is neither.
fn mail_address(text: &str) -> Option<String> {
    let checked = |address: &str| {
        crate::patrons::checked_email(Some(address))
            .ok()
            .map(Option::unwrap_or_default)
            // One address, and nothing a header of the message would read as more.
            .filter(|address| {
                address.matches('@').count() <= 1
                    && !address
                        .chars()
                        .any(|c| c.is_whitespace() || c.is_control() || "()<>[]:;\\,\"".contains(c))
            })
    };
    let Some((name, rest)) = text.trim().split_once('<') else {
        return checked(text);
    };
    let (name, address) = (name.trim(), rest.strip_suffix('>')?);
    // What a name would need quotes for is refused, so it reads the same in every message.
    let plain = |c: char| !c.is_control() && !"()<>[]:;@\\,\"".contains(c);
    let address = checked(address).filter(|address| !address.is_empty())?;
    if name.is_empty() {
        return Some(address);
    }
    let named = format!("{name} <{address}>");
    (name.chars().all(plain) && named.chars().count() <= MAX_MAIL_ADDRESS).then_some(named)
}

/// Most characters of an address with its name, what the columns of the choices hold.
const MAX_MAIL_ADDRESS: usize = 254;

impl ChoiceValue {
    /// Whether the value is of the type `choice` declares, for a list one of its values, and
    /// for a text one that is read.
    #[must_use]
    pub fn fits(&self, choice: ChoiceKey) -> bool {
        match (self, choice.info().value) {
            (Self::Boolean(_), ChoiceType::Boolean { .. })
            | (Self::MoneyLimit(_), ChoiceType::MoneyLimit { .. })
            | (Self::WholeNumber(_), ChoiceType::WholeNumber { .. }) => true,
            (Self::Option(name), ChoiceType::Options { values, .. }) => values.contains(&name.0),
            (Self::OptionSet(set), ChoiceType::OptionSet { values, .. }) => set.within(values),
            (Self::Text(text), ChoiceType::Text { format, .. }) => {
                text_value(format, text).as_ref() == Some(text)
            }
            _ => false,
        }
    }
}

/// The name of a value of a list choice, one of those the registry declares, so it stays
/// `Copy` and is logged by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OptionName(pub &'static str);

impl OptionName {
    /// The registry's own name for `name`, when some list choice declares it.
    #[must_use]
    pub fn declared(name: &str) -> Option<Self> {
        ChoiceKey::ALL
            .iter()
            .filter_map(|choice| match choice.info().value {
                ChoiceType::Options { values, .. } => Some(values),
                _ => None,
            })
            .flat_map(|values| values.iter())
            .find(|value| **value == name)
            .map(|value| Self(value))
    }
}

impl Serialize for OptionName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for OptionName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::declared(&name)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown choice value `{name}`")))
    }
}

/// Some of the values of the set choices, none included: each the registry's own name, so
/// the set stays `Copy`. It is kept as places among every name the set choices of the
/// registry declare, and logged as the names.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct OptionSet([u128; 2]);

impl OptionSet {
    /// No value.
    pub const EMPTY: Self = Self([0; 2]);

    /// Every name the set choices of the registry declare, each once, in the registry's
    /// order. A test keeps them within the 256 places of the set.
    fn declared() -> Vec<&'static str> {
        let mut names: Vec<&'static str> = Vec::new();
        for choice in ChoiceKey::ALL {
            if let ChoiceType::OptionSet { values, .. } = choice.info().value {
                for value in values {
                    if !names.contains(value) {
                        names.push(value);
                    }
                }
            }
        }
        names
    }

    /// The set of `names`, or `None` when one is not declared by any set choice.
    pub fn of<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        let declared = Self::declared();
        names.into_iter().try_fold(Self::EMPTY, |set, name| {
            let place = declared.iter().position(|value| *value == name)?;
            set.with(place)
        })
    }

    /// The same set and the name at `place`, or `None` past the last place.
    fn with(mut self, place: usize) -> Option<Self> {
        let half = self.0.get_mut(place / 128)?;
        *half |= 1_u128 << (place % 128);
        Some(self)
    }

    /// Whether it has the name at `place`.
    fn has(self, place: usize) -> bool {
        self.0
            .get(place / 128)
            .is_some_and(|half| half & (1_u128 << (place % 128)) != 0)
    }

    /// The set of Koha's text, names joined by commas and empty for none, or `None` when a
    /// name is not declared.
    #[must_use]
    pub fn from_text(text: &str) -> Option<Self> {
        Self::of(text.split(',').filter(|name| !name.is_empty()))
    }

    /// The names of the set, in the registry's order.
    #[must_use]
    pub fn names(self) -> Vec<&'static str> {
        Self::declared()
            .into_iter()
            .enumerate()
            .filter(|(place, _)| self.has(*place))
            .map(|(_, name)| name)
            .collect()
    }

    /// The names of the set in the order of `values`, joined by commas, as Koha keeps them.
    #[must_use]
    pub fn text(self, values: &[&str]) -> String {
        let names = self.names();
        values
            .iter()
            .filter(|value| names.contains(value))
            .copied()
            .collect::<Vec<_>>()
            .join(",")
    }

    /// Whether every name of the set is one of `values`.
    #[must_use]
    pub fn within(self, values: &[&str]) -> bool {
        self.names().iter().all(|name| values.contains(name))
    }
}

impl Serialize for OptionSet {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.names())
    }
}

impl<'de> Deserialize<'de> for OptionSet {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let names = Vec::<String>::deserialize(deserializer)?;
        Self::of(names.iter().map(String::as_str))
            .ok_or_else(|| serde::de::Error::custom("unknown choice value in a set"))
    }
}

/// The most characters a reason for a change keeps (item 23).
pub const REASON_MAX_CHARS: usize = 500;

/// Whether `reason` is a reason: some text that is not only blanks, within the limit.
fn is_reason(reason: Option<&str>) -> bool {
    reason.is_some_and(|reason| {
        !reason.trim().is_empty() && reason.chars().count() <= REASON_MAX_CHARS
    })
}

/// The staff permission that may change `choice`, as the registry names it.
#[must_use]
pub const fn choice_permission(choice: ChoiceKey) -> Permission {
    match choice.info().permission {
        ChoicePermission::CirculationPolicy => Permission::CirculationPolicy,
        ChoicePermission::MoneyPolicy => Permission::MoneyPolicy,
        ChoicePermission::PrivacyPolicy => Permission::PrivacyPolicy,
        ChoicePermission::CatalogPolicy => Permission::CatalogPolicy,
        ChoicePermission::System => Permission::System,
    }
}

/// A change to the circulation choices (items 13 to 15).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CirculationSettingsCommand {
    /// Saves one choice, at the version of the row the person read.
    Save {
        /// The choice.
        choice: Choice,
        /// Its new value.
        value: ChoiceValue,
        /// The version of the row the person edited.
        row_version: i64,
        /// Why, required for a choice that moves money or blocks patrons (item 23).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// Empties one choice, so the file or Koha's default applies again.
    Reset {
        /// The choice.
        choice: Choice,
        /// The version of the row the person edited.
        row_version: i64,
        /// Why, required for a choice that moves money or blocks patrons (item 23).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// The switch from Koha: the values Koha had, saved whatever the version.
    MigrateKoha {
        /// The choices and their values.
        values: Vec<(Choice, ChoiceValue)>,
    },
    /// Saves what `elzevir.toml` sets for some choices, all changed with one permission, at
    /// the version of the row the person read (item 30).
    TakeFile {
        /// The choices and the file's values.
        values: Vec<(Choice, ChoiceValue)>,
        /// The version of the row the person read.
        row_version: i64,
    },
    /// Saves the exception of a choice for a branch or a patron category, or replaces the one
    /// it has, at the version of the row the person read (item 110).
    SaveException {
        /// The choice.
        choice: Choice,
        /// Whom the exception is for.
        level: PolicyLevel,
        /// Its value.
        value: ChoiceValue,
        /// The version of the row the person edited.
        row_version: i64,
        /// Why, required for a choice that moves money or blocks patrons (item 23).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// Removes the exception of a choice, so what the library has decides again.
    RemoveException {
        /// The choice.
        choice: Choice,
        /// Whom the exception was for.
        level: PolicyLevel,
        /// The version of the row the person edited.
        row_version: i64,
        /// Why, required for a choice that moves money or blocks patrons (item 23).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// Applies the profile of a kind of library, over the values the person read
    /// (docs/specs/operations/library-profiles.md, items 9 to 15).
    ApplyProfile {
        /// The profile.
        #[serde(with = "crate::library_profiles::key")]
        profile: crate::library_profiles::Applied,
        /// The answers it changes.
        changes: Vec<ProfileChange>,
        /// Whether the installation applies it to a new library.
        origin: bool,
        /// Why.
        reason: String,
        /// When.
        at: jiff::Timestamp,
    },
    /// Undoes the last application of a profile (items 16 to 18).
    UndoProfile {
        /// The application.
        application: i64,
        /// The profile it applied.
        #[serde(with = "crate::library_profiles::key")]
        profile: crate::library_profiles::Applied,
        /// The answers that go back, each from what the application left.
        changes: Vec<ProfileChange>,
        /// Why.
        reason: String,
        /// When.
        at: jiff::Timestamp,
    },
    /// A change to the register of desk exception reasons, which the block matrix uses
    /// (docs/specs/circulation/desk-exceptions.md, item 4). It leaves the row's version.
    ExceptionReason(crate::desk_exceptions::ExceptionReasonChange),
}

impl CirculationSettingsCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Save { .. } => "circulation_settings.save",
            Self::Reset { .. } => "circulation_settings.reset",
            Self::MigrateKoha { .. } => "circulation_settings.migrate_koha",
            Self::TakeFile { .. } => "circulation_settings.take_file",
            Self::SaveException { .. } => "circulation_settings.save_exception",
            Self::RemoveException { .. } => "circulation_settings.remove_exception",
            Self::ApplyProfile { .. } => "circulation_settings.apply_profile",
            Self::UndoProfile { .. } => "circulation_settings.undo_profile",
            Self::ExceptionReason(change) => change.kind(),
        }
    }

    /// The answers a profile changes, applied or undone.
    #[must_use]
    pub fn profile_changes(&self) -> Option<&[ProfileChange]> {
        match self {
            Self::ApplyProfile { changes, .. } | Self::UndoProfile { changes, .. } => Some(changes),
            _ => None,
        }
    }

    /// Whether `granted` lets a person send the command. A profile needs the permission of
    /// each answer it changes (library-profiles.md, item 13).
    #[must_use]
    pub fn allowed(&self, granted: &BTreeSet<Permission>) -> bool {
        match self.profile_changes() {
            Some(changes) => changes
                .iter()
                .flat_map(ProfileChange::needs)
                .chain([Permission::CirculationPolicy])
                .all(|needed| granted.contains(&needed)),
            None => granted.contains(&self.permission()),
        }
    }

    /// The permission the command needs: the one the registry names for the choice, and
    /// for the reasons of a desk exception the one that keeps the block matrix
    /// (docs/specs/operations/staff-profiles.md, item 43d).
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::Save { choice, .. }
            | Self::Reset { choice, .. }
            | Self::SaveException { choice, .. }
            | Self::RemoveException { choice, .. } => choice_permission(choice.0),
            // `check` keeps the values to one permission.
            Self::TakeFile { values, .. } => match values.as_slice() {
                [(choice, _), ..] => choice_permission(choice.0),
                [] => Permission::CirculationPolicy,
            },
            Self::ExceptionReason(_) => Permission::MoneyPolicy,
            // `allowed` asks for each answer's too.
            Self::ApplyProfile { .. } | Self::UndoProfile { .. } => Permission::CirculationPolicy,
            // The switch sends it with no staff member.
            Self::MigrateKoha { .. } => Permission::System,
        }
    }

    /// The reason the command gives, if any.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Save { reason, .. }
            | Self::Reset { reason, .. }
            | Self::SaveException { reason, .. }
            | Self::RemoveException { reason, .. } => reason.as_deref(),
            Self::ApplyProfile { reason, .. } | Self::UndoProfile { reason, .. } => Some(reason),
            Self::MigrateKoha { .. } | Self::TakeFile { .. } | Self::ExceptionReason(_) => None,
        }
    }

    /// The first choice that this command cannot write: a value of another type, a money limit below zero, or a change of a money or
    /// patron-block choice without a reason (items 14 and 23).
    ///
    /// # Errors
    /// [`CirculationSettingsRefusal`] naming that choice.
    pub fn check(&self) -> Result<(), CirculationSettingsRefusal> {
        let check = |choice: Choice, value: Option<ChoiceValue>| match value {
            Some(value) if !value.fits(choice.0) => {
                Err(CirculationSettingsRefusal::WrongType(choice))
            }
            Some(ChoiceValue::MoneyLimit(MoneyLimit::Above(amount))) if amount.0 < 0 => {
                Err(CirculationSettingsRefusal::NegativeAmount(choice))
            }
            Some(ChoiceValue::WholeNumber(number)) if !number_fits(choice.0, number) => {
                Err(CirculationSettingsRefusal::IssueCount(choice))
            }
            _ => Ok(()),
        };
        // The switch from Koha carries Koha's values, not a person's decision.
        let reasoned = |choice: Choice| match choice.0.info().sensitivity {
            Sensitivity::Ordinary => Ok(()),
            Sensitivity::Money | Sensitivity::PatronBlock if is_reason(self.reason()) => Ok(()),
            Sensitivity::Money | Sensitivity::PatronBlock => {
                Err(CirculationSettingsRefusal::ReasonRequired(choice))
            }
        };
        let too_long = self
            .reason()
            .is_some_and(|reason| reason.chars().count() > REASON_MAX_CHARS);
        if too_long
            && let Self::Save { choice, .. }
            | Self::Reset { choice, .. }
            | Self::SaveException { choice, .. }
            | Self::RemoveException { choice, .. } = self
        {
            return Err(CirculationSettingsRefusal::ReasonRequired(*choice));
        }
        match self {
            Self::Save { choice, value, .. } => {
                check(*choice, Some(value.clone()))?;
                if matches!(value, ChoiceValue::WholeNumber(number) if *number > most(choice.0)) {
                    return Err(CirculationSettingsRefusal::AboveMost(*choice));
                }
                reasoned(*choice)
            }
            Self::Reset { choice, .. } => {
                check(*choice, None)?;
                reasoned(*choice)
            }
            Self::SaveException {
                choice,
                level,
                value,
                ..
            } => {
                check(*choice, Some(value.clone()))?;
                allowed(*choice, *level)?;
                reasoned(*choice)
            }
            Self::RemoveException { choice, level, .. } => {
                allowed(*choice, *level)?;
                reasoned(*choice)
            }
            Self::MigrateKoha { values } => values
                .iter()
                .try_for_each(|(choice, value)| check(*choice, Some(value.clone()))),
            Self::TakeFile { values, .. } => values.iter().try_for_each(|(choice, value)| {
                check(*choice, Some(value.clone()))?;
                if choice_permission(choice.0) != self.permission() {
                    return Err(CirculationSettingsRefusal::OtherPermission(*choice));
                }
                if values.first().map(|(first, _)| domain(first.0)) != Some(domain(choice.0)) {
                    return Err(CirculationSettingsRefusal::OtherRow(*choice));
                }
                reasoned(*choice)
            }),
            Self::ApplyProfile {
                changes, origin, ..
            } => {
                if changes.is_empty() && !origin {
                    return Err(CirculationSettingsRefusal::NothingInProfile);
                }
                self.check_profile(changes, *origin, &check)
            }
            Self::UndoProfile { changes, .. } => self.check_profile(changes, false, &check),
            Self::ExceptionReason(change) => change
                .clone()
                .checked()
                .map(drop)
                .map_err(CirculationSettingsRefusal::ExceptionReason),
        }
    }
}

/// Refuses an exception the registry does not allow for `choice` (ADR 0021, item 5).
fn allowed(choice: Choice, level: PolicyLevel) -> Result<(), CirculationSettingsRefusal> {
    if allows(choice.0, level) {
        Ok(())
    } else {
        Err(CirculationSettingsRefusal::NoException(choice))
    }
}

/// Whether the registry allows `choice` an exception for a level such as `level`.
#[must_use]
pub fn allows(choice: ChoiceKey, level: PolicyLevel) -> bool {
    let scope = match level {
        PolicyLevel::Branch(_) => RuleScope::Branch,
        PolicyLevel::Category(_) => RuleScope::PatronCategory,
    };
    choice.info().exceptions.contains(&scope)
}

/// The value of an exception of `choice` as the policy takes it; `None` when the choice has
/// no exceptions or the value is of another type.
#[must_use]
pub fn level_value(choice: ChoiceKey, value: ChoiceValue) -> Option<LevelValue> {
    Some(match (choice, value) {
        (ChoiceKey::CheckoutDebtLimit, ChoiceValue::MoneyLimit(limit)) => {
            LevelValue::CheckoutDebtLimit(limit)
        }
        (ChoiceKey::FinesCalendar, ChoiceValue::Option(name)) => {
            LevelValue::FinesCalendar(FinesCalendar::from_koha(name.0)?)
        }
        (ChoiceKey::ChargeFinesOnClosedDays, ChoiceValue::Boolean(on)) => {
            LevelValue::ChargeFinesOnClosedDays(on)
        }
        (ChoiceKey::SuspensionsCalendar, ChoiceValue::Option(name)) => {
            LevelValue::SuspensionsCalendar(SuspensionsCalendar::from_koha(name.0)?)
        }
        _ => return None,
    })
}

/// An exception the library saved, as the screen of the choices shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceException {
    /// The choice.
    pub choice: ChoiceKey,
    /// Whom it is for.
    pub level: PolicyLevel,
    /// Its value.
    pub value: ChoiceValue,
    /// The version of the row that saved it.
    pub row_version: i64,
}

impl CirculationSettingsCommand {
    /// The first thing a profile cannot write: a value that is not of its choice, and a
    /// change of a person without the reason, asked once for them all (library-profiles.md,
    /// item 14). A rule goes through the checks of the rules when it is written.
    fn check_profile(
        &self,
        changes: &[ProfileChange],
        origin: bool,
        check: &impl Fn(Choice, Option<ChoiceValue>) -> Result<(), CirculationSettingsRefusal>,
    ) -> Result<(), CirculationSettingsRefusal> {
        for change in changes {
            if let ProfileChange::Choice { choice, after, .. } = change {
                check(*choice, after.clone())?;
            }
        }
        let given = is_reason(self.reason())
            && self
                .reason()
                .is_some_and(|reason| reason.chars().count() <= REASON_MAX_CHARS);
        if origin || given {
            Ok(())
        } else {
            Err(CirculationSettingsRefusal::ProfileReason)
        }
    }
}

/// Why a change to the circulation choices was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CirculationSettingsRefusal {
    /// Someone saved the choices since they were read (item 13).
    #[error("the circulation choices changed meanwhile")]
    Stale,
    /// Values taken from the file together, where this choice is kept in another row than
    /// the first, so one version cannot answer for both.
    #[error("{} is kept in another row", .0.0.key())]
    OtherRow(Choice),
    /// The value is not of the choice's type.
    #[error("the value does not fit {}", .0.0.key())]
    WrongType(Choice),
    /// A money limit below zero.
    #[error("the amount of {} is below zero", .0.0.key())]
    NegativeAmount(Choice),
    /// A count of issues that is not one to a hundred
    /// (docs/specs/serials/history-and-alerts.md, item 5).
    #[error("{} is not one to a hundred", .0.0.key())]
    IssueCount(Choice),
    /// A number above [`most`] of the choice.
    #[error("{} takes at most {}", .0.0.key(), most(.0.0))]
    AboveMost(Choice),
    /// The choice moves money or blocks patrons, and the change gives no reason, or one
    /// longer than [`REASON_MAX_CHARS`].
    #[error("changing {} needs a reason", .0.0.key())]
    ReasonRequired(Choice),
    /// Values taken from the file together, where this choice is changed with another
    /// permission than the first.
    #[error("{} is changed with another permission", .0.0.key())]
    OtherPermission(Choice),
    /// The choice has no exceptions for branches, or for patron categories.
    #[error("{} has no exception at that level", .0.0.key())]
    NoException(Choice),
    /// The branch or the patron category of the exception is not there, or the exception to
    /// remove is not.
    #[error("nothing there for an exception of {}", .0.0.key())]
    ExceptionGone(Choice),
    /// A profile that changes nothing (library-profiles.md, item 14).
    #[error("the profile changes nothing")]
    NothingInProfile,
    /// A profile applied or undone without a reason, or with one longer than
    /// [`REASON_MAX_CHARS`].
    #[error("a profile needs a reason")]
    ProfileReason,
    /// The application is not the last one, was undone, or was made by the installation
    /// (library-profiles.md, item 16).
    #[error("this application of a profile cannot be undone")]
    NotUndoable,
    /// A value of the profile the rules do not take.
    #[error("the rule {} was refused", .0.koha_name())]
    ProfileRule(elzevir_data::RuleKind),
    /// Entering by the institution's sign-in alone, with no account marked as emergency access
    /// that lets the library back in (docs/specs/operations/institutional-login.md, item 34).
    #[error("no account is an emergency access")]
    NoEmergencyAccess,
    /// A change to the register of desk exception reasons was refused.
    #[error(transparent)]
    ExceptionReason(crate::desk_exceptions::ExceptionReasonRefusal),
}

/// Whether `choice` takes `number`: a count of issues goes from one to a hundred
/// (docs/specs/serials/history-and-alerts.md, item 5), the calls of other systems are kept for
/// a month at least (docs/specs/operations/staff-api.md, item 29), and any other whole number
/// does.
#[must_use]
pub fn number_fits(choice: ChoiceKey, number: u32) -> bool {
    match choice {
        ChoiceKey::StaffIssueCount | ChoiceKey::OpacIssueCount => {
            IssueCount::typed(number).is_some()
        }
        // What another system did is not forgotten within a month.
        ChoiceKey::StaffApiCallDays => number >= 30,
        // A file of nothing is no file.
        ChoiceKey::SentFileMegabytes => number >= 1,
        _ => true,
    }
}

/// The largest number a person may type for `choice`, which guards against a digit too many
/// and, for the wrong passwords, against a door that never slows a guess
/// (policy-choices.md, item 20c). What the switch from Koha or the file brings is not
/// measured by it.
#[must_use]
pub const fn most(choice: ChoiceKey) -> u32 {
    use ChoiceKey as K;
    match choice {
        K::WrongPasswordsBeforeWait => 20,
        K::CardnumberShortest | K::CardnumberLongest => 32,
        K::LastPatrons => 50,
        K::StaffIssueCount | K::OpacIssueCount | K::LastBorrowers => 100,
        // Months: five years.
        K::ConsentMonths => 60,
        // Years of age.
        K::PatronAgeRestriction | K::PatronSelfRegistrationAgeRestriction => 130,
        K::CourseEndNoticeDays | K::OfflineOldestDays | K::OnlineNoticeDays => 365,
        // Ten years.
        K::SentEmbargoMonths => 120,
        // What the repository keeps in one file, in megabytes.
        K::SentFileMegabytes => 1_024,
        // Two years.
        K::StaffApiCallDays => 730,
        // How many of something one patron or one Item has.
        K::ClaimReturnedWarningThreshold
        | K::HoldsPerItem
        | K::DecreaseLoanHighHoldsValue
        | K::TotalHoldsLimit
        | K::MaxOpenSuggestions
        | K::MaxTotalSuggestions
        | K::PrintNoticesMaxLines => 1_000,
        // A week, in minutes.
        K::SessionMinutes => 10_080,
        // The number of a status of the library's own list.
        K::ClaimReturnedLostValue
        | K::UpdateItemLostStatusWhenPaid
        | K::UpdateItemLostStatusWhenWriteoff
        | K::UpdateItemWhenLostFromHoldList => 99_999,
        // The others count days: ten years.
        _ => 3_650,
    }
}

/// The circulation choices failed or were refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CirculationSettingsError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] CirculationSettingsRefusal),
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("circulation choices unavailable: {0}")]
    Unavailable(String),
}

/// What saving a value would touch, read before it is saved (ADR 0021, item 6;
/// policy-choices.md, item 19). The choices apply to the next operations, so a preview
/// counts what the next operations will meet; what was recorded does not change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Impact {
    /// The time a service in progress lasts without activity: no service is counted, since
    /// each lives in its own session and is written nowhere
    /// (docs/specs/operations/policy-choices.md, item 32).
    NextServices,
    /// How long results of reports are kept: how many there are, and how many would no longer
    /// be kept with the value previewed (docs/specs/operations/reports.md, "Kept results",
    /// item 5).
    KeptReports {
        /// Kept today, with the value in force.
        now: u64,
        /// Of those, over with the value previewed.
        over: u64,
    },
    /// Entering by the institution's sign-in alone: how many of those linked to a person there
    /// have a password kept here, which stops opening
    /// (docs/specs/operations/institutional-login.md, item 33).
    PasswordsNoLongerOpen {
        /// How many accounts or patrons.
        passwords: u64,
    },
    /// The second factor of the staff: how many enabled accounts would be asked for a code, and
    /// how many of them have to turn it on first (docs/specs/operations/second-factor.md,
    /// item 3).
    SecondFactorAsked {
        /// Asked for a code.
        accounts: u64,
        /// Of those, without a second factor yet.
        without: u64,
    },
    /// `ReturnBeforeExpiry` turned on: the open loans due after their patron's enrolment
    /// ends, whose next renewal will stop at that end.
    LoansPastEnrolment {
        /// How many loans.
        loans: u64,
        /// Of how many patrons.
        patrons: u64,
    },
    /// `ReturnBeforeExpiry` turned off: the open loans due on their patron's enrolment
    /// end, whose next renewal will run its whole period.
    LoansAtEnrolmentEnd {
        /// How many loans.
        loans: u64,
        /// Of how many patrons.
        patrons: u64,
    },
    /// A debt limit: the patrons whose debt, as that limit measures it, is above the limit
    /// in force now and above the value previewed.
    PatronsOverLimit {
        /// How many now.
        now: u64,
        /// How many with the value previewed.
        after: u64,
    },
    /// The overdue fine cap: the patrons whose overdue fines already reach the cap in
    /// force now and the value previewed, whose fines would not grow.
    PatronsAtFineCap {
        /// How many now.
        now: u64,
        /// How many with the value previewed.
        after: u64,
    },
    /// The notice that an enrolment is about to end: the patrons whose enrolment ends that
    /// many days from today, and how many of them the run would tell
    /// (docs/specs/circulation/expiry-notices.md, item 8).
    PatronsToTell {
        /// The last day of the enrolment the run would look at.
        day: jiff::civil::Date,
        /// How many patrons' enrolment ends on it.
        ending: u64,
        /// How many of them get the notice.
        told: u64,
    },
    /// The reminder of a hold waiting for pickup: the holds whose last day is that many days
    /// from today, their patrons, and how many of these the run would tell
    /// (docs/specs/circulation/hold-reminder.md, item 10).
    HoldsToRemind {
        /// The last day the run would look at.
        day: jiff::civil::Date,
        /// How many holds have it.
        holds: u64,
        /// How many patrons they are of.
        patrons: u64,
        /// How many of them get the reminder.
        told: u64,
    },
    /// The message to the library that a hold was placed: the branches, and how many of them
    /// have no e-mail address to receive it
    /// (docs/specs/circulation/renewal-and-hold-placed-notices.md, item 5).
    BranchesWithoutEmail {
        /// How many branches.
        branches: u64,
        /// How many of them have no address.
        without: u64,
    },
    /// The limit of lines of a printed overdue notice: the ones waiting to be printed, and
    /// how many of them list more Items than that
    /// (docs/specs/circulation/notices.md, item 33c).
    PrintsShortened {
        /// How many wait to be printed.
        waiting: u64,
        /// How many of them would be cut.
        shortened: u64,
    },
    /// The warning that an enrolment is about to end: the patrons who have it now and with
    /// the value previewed (docs/specs/circulation/expiry-notices.md, item 15).
    EnrolmentsEnding {
        /// How many now.
        now: u64,
        /// How many with the value previewed.
        after: u64,
    },
    /// Restricting a patron whose notice failed: the patrons who asked for notices by e-mail
    /// or on the phone and whose record has no address for one of them, so that their next
    /// notice restricts them (docs/specs/circulation/notices.md, item 17d).
    PatronsWithoutAddress {
        /// How many patrons.
        patrons: u64,
    },
    /// Asking for the consent to the privacy policy: the patrons who can sign in and have
    /// not accepted it (docs/specs/opac/privacy-policy-consent.md, item 3).
    PatronsToAccept {
        /// How many patrons.
        patrons: u64,
    },
    /// The days to change one's mind: the accounts the next daily run would close with the
    /// value previewed (docs/specs/opac/privacy-policy-consent.md, item 14).
    AccountsToClose {
        /// How many accounts.
        accounts: u64,
    },
    /// The term of a claim of a returned Item: the open claims the next run gives up
    /// (docs/specs/circulation/return-claims.md, item 12).
    ClaimsToGiveUp {
        /// How many claims.
        claims: u64,
    },
    /// The days a settled claim is kept: those the next run erases (item 16).
    ClaimsToForget {
        /// How many claims.
        claims: u64,
    },
    /// The names of who returned an Item last that the next daily run lets go of, with the
    /// number or the period previewed (docs/specs/circulation/lgpd.md, item 60).
    LastBorrowersToForget {
        /// How many names.
        names: u64,
    },
    /// Asking for another password after one the staff set: the patrons who still use the one
    /// the staff set, so that their next page of the account asks
    /// (docs/specs/opac/patron-account.md, item 89).
    StaffPasswords {
        /// How many patrons.
        patrons: u64,
    },
    /// Changing the category of who grew past its ages by itself: the patrons the first run
    /// changes (docs/specs/circulation/category-ages.md, item 16).
    PatronsToMove {
        /// How many patrons.
        patrons: u64,
    },
    /// A patron moving their hold to another pickup branch: how many of the holds there are
    /// now their patrons may move, now and with the value previewed
    /// (docs/specs/opac/patron-account.md, item 25b).
    HoldsThatMayMove {
        /// With the value in force.
        now: u64,
        /// With the value previewed.
        after: u64,
        /// Every hold.
        holds: u64,
    },
    /// The holds for each Item above which a queue is long: the titles whose queue is, now
    /// and with the value previewed (docs/specs/circulation/holds.md, item 61).
    LongQueues {
        /// How many now.
        now: u64,
        /// How many with the value previewed.
        after: u64,
    },
    /// Showing the catalog only to who signed in: the patrons who can sign in, and those
    /// without a password, who could no longer read it (docs/specs/opac/closed-catalog.md,
    /// item 11).
    PatronsWhoSignIn {
        /// How many have a password.
        patrons: u64,
        /// How many have none.
        others: u64,
    },
    /// Drawing the code of the card in another kind: how many card numbers it cannot carry
    /// (docs/specs/opac/virtual-card.md, item 7).
    CardsWithoutCode {
        /// The patrons whose number does not fit.
        patrons: u64,
        /// Every patron with a card.
        all: u64,
    },
    /// Taking the e-mail or the ID number at the sign-in: the patrons it would serve
    /// (docs/specs/opac/patron-account.md, item 5a).
    MoreWaysToSignIn {
        /// With e-mail: how many patrons have an address nobody else has, and how many only
        /// addresses that others have too.
        emails: Option<(u64, u64)>,
        /// With ID number: how many patrons have one.
        id_numbers: Option<u64>,
    },
    /// The library choosing the pickup branch of the holds patrons place: how many they have
    /// placed that are not over yet, and how many of them for a branch other than their own
    /// (docs/specs/circulation/holds.md, item 5a).
    HoldsPickedUpElsewhere {
        /// How many holds.
        holds: u64,
        /// How many are for another branch.
        elsewhere: u64,
    },
    /// Open baskets that name no moment for their Items, which would be made at the new one
    /// (docs/specs/acquisitions/orders.md, item 3).
    BasketsWithoutMoment {
        /// How many.
        baskets: u64,
    },
    /// Items that already have the inventory number of another one, which stay so
    /// (docs/specs/catalog/quality-rules.md, item 36).
    SharedInventoryNumbers {
        /// The Items that share their inventory number with another one.
        items: u64,
    },
    /// Who and what still brings new authorities in (docs/specs/catalog/quality-rules.md,
    /// item 38).
    NewHeadings,
    /// Routing lists that staff and patrons would no longer see, kept as they are
    /// (docs/specs/serials/routing-lists.md, item 7).
    RoutingListsHidden {
        /// How many.
        lists: u64,
    },
    /// Funds of active budgets, whose sums would change
    /// (docs/specs/acquisitions/budgets.md, item 19).
    FundsInUse {
        /// How many.
        funds: u64,
    },
    /// Purchase suggestions that wait for the library, whose patrons would no longer see them
    /// (docs/specs/acquisitions/suggestions.md, item 4).
    WaitingSuggestions {
        /// How many.
        suggestions: u64,
    },
    /// Patrons who already have that many pending suggestions (item 4a of the same).
    PatronsAtSuggestionLimit {
        /// How many.
        patrons: u64,
    },
    /// Purchase suggestions whose titles the OPAC would show.
    SuggestedTitles {
        /// How many.
        titles: u64,
    },
    /// The computers that read the pages only for who signed in without signing in
    /// (docs/specs/opac/restricted-pages.md, item 9).
    RestrictedPages {
        /// How many pages are only for who signed in.
        pages: u64,
        /// Whether no computer would read them so.
        nowhere: bool,
    },
    /// Ending the accounts of the OPAC, or the renewals or the holds in them: the patrons who
    /// can sign in now and would lose it (docs/specs/opac/closed-catalog.md, item 11).
    PatronsWithPassword {
        /// How many patrons.
        patrons: u64,
    },
    /// Overdue loans and renewals: the open loans whose renewal the overdues refuse now and
    /// with the value previewed, at the time of the preview.
    LoansNotRenewing {
        /// How many now.
        now: u64,
        /// How many with the value previewed.
        after: u64,
    },
}

/// The last change of one choice, read from its History, to show and to undo
/// (policy-choices.md, item 20).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastChange {
    /// Its place in the log.
    pub seq: i64,
    /// When, `YYYY-MM-DDTHH:MM:SSZ` in UTC, when the log kept it.
    pub at: Option<String>,
    /// The staff login that made it, when there was one.
    pub actor: Option<String>,
    /// The saved value before it; `None` when the column was empty.
    pub before: Option<ChoiceValue>,
    /// The saved value it left; `None` when it emptied the column.
    pub after: Option<ChoiceValue>,
    /// The reason it gave, if any.
    pub reason: Option<String>,
}

/// One logged command of the row's History, oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggedChange {
    /// Its place in the log.
    pub seq: i64,
    /// When, if kept.
    pub at: Option<String>,
    /// The staff login, if any.
    pub actor: Option<String>,
    /// The command as logged.
    pub command: CirculationSettingsCommand,
}

/// What the installation saves for `choice` where Elzevir does not start as Koha does, before
/// anybody changes it (policy-choices.md, item 20a). The migrations write it, so the log has
/// no entry of it.
#[must_use]
pub const fn installed(choice: ChoiceKey) -> Option<ChoiceValue> {
    match choice {
        ChoiceKey::StaffSeeHistory => Some(ChoiceValue::Boolean(false)),
        ChoiceKey::SessionMinutes => Some(ChoiceValue::WholeNumber(480)),
        ChoiceKey::OrganizationCode => Some(ChoiceValue::Text(String::new())),
        _ => None,
    }
}

/// The last change of `choice` in `logged` (oldest first), with the value it replaced.
#[must_use]
pub fn last_change(logged: &[LoggedChange], choice: ChoiceKey) -> Option<LastChange> {
    let mut saved = installed(choice);
    let mut last = None;
    for entry in logged {
        let after = match &entry.command {
            CirculationSettingsCommand::Save {
                choice: Choice(key),
                value,
                ..
            } if *key == choice => Some(value.clone()),
            CirculationSettingsCommand::Reset {
                choice: Choice(key),
                ..
            } if *key == choice => None,
            CirculationSettingsCommand::MigrateKoha { values }
            | CirculationSettingsCommand::TakeFile { values, .. } => {
                match values.iter().find(|(Choice(key), _)| *key == choice) {
                    Some((_, value)) => Some(value.clone()),
                    None => continue,
                }
            }
            command => {
                let changes = command.profile_changes().unwrap_or_default();
                let found = changes.iter().find_map(|change| match change {
                    ProfileChange::Choice {
                        choice: Choice(key),
                        after,
                        ..
                    } if *key == choice => Some(after.clone()),
                    _ => None,
                });
                match found {
                    Some(after) => after,
                    None => continue,
                }
            }
        };
        last = Some(LastChange {
            seq: entry.seq,
            at: entry.at.clone(),
            actor: entry.actor.clone(),
            before: saved,
            after: after.clone(),
            reason: entry.command.reason().map(str::to_owned),
        });
        saved = after;
    }
    last
}

/// The row a choice is kept in.
const fn domain(choice: ChoiceKey) -> ChoiceDomain {
    choice.info().domain
}

/// The institution's rows, one for each domain of the registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyRows {
    /// `circulation_settings`.
    pub circulation: CirculationRow,
    /// `opac_account_settings`.
    pub opac: OpacRow,
    /// `staff_settings`.
    pub staff: StaffRow,
    /// `technical_settings`.
    pub technical: TechnicalRow,
}

impl PolicyRows {
    /// Rows where the library saved nothing.
    pub const EMPTY: Self = Self {
        circulation: CirculationRow::EMPTY,
        opac: OpacRow::EMPTY,
        staff: StaffRow::EMPTY,
        technical: TechnicalRow::EMPTY,
    };

    /// The version of the row that keeps `choice`, which a change of it compares.
    #[must_use]
    pub const fn version(&self, choice: ChoiceKey) -> i64 {
        match domain(choice) {
            ChoiceDomain::Circulation => self.circulation.row_version,
            ChoiceDomain::Opac => self.opac.row_version,
            // The catalog's choices have an enumeration of their own, and none is here.
            ChoiceDomain::Catalog => 0,
            ChoiceDomain::Staff => self.staff.row_version,
            ChoiceDomain::Technical => self.technical.row_version,
        }
    }
}

/// The policy of every domain, each resolved from its row, the file and Koha's defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Policies {
    /// Circulation.
    pub circulation: CirculationPolicy,
    /// The patron's account in the OPAC.
    pub opac: OpacPolicy,
    /// The staff accounts.
    pub staff: StaffPolicy,
    /// The technical services.
    pub technical: TechnicalPolicy,
}

impl Policies {
    /// Koha's defaults.
    #[must_use]
    pub fn koha_defaults() -> Self {
        Self {
            circulation: CirculationPolicy::koha_defaults(),
            opac: OpacPolicy::koha_defaults(),
            staff: StaffPolicy::koha_defaults(),
            technical: TechnicalPolicy::koha_defaults(),
        }
    }
}

/// A count of issues in force as a value of a choice.
fn issues(count: Resolved<IssueCount>) -> Resolved<ChoiceValue> {
    Resolved {
        value: ChoiceValue::WholeNumber(u32::from(count.value.get())),
        source: count.source,
    }
}

/// A text in force as a value of a choice.
fn written(text: &Resolved<String>) -> Resolved<ChoiceValue> {
    Resolved {
        value: ChoiceValue::Text(text.value.clone()),
        source: text.source,
    }
}

/// The value of `choice` in force under `policies`, with its source (item 17). Each choice
/// names its getter, so a new one does not compile without it.
#[must_use]
#[expect(clippy::too_many_lines, reason = "one arm for each choice")]
pub fn in_force(policies: &Policies, choice: ChoiceKey) -> Resolved<ChoiceValue> {
    let policy = &policies.circulation;
    match choice {
        ChoiceKey::CreateItems => named_by(policies.technical.create_items(), ItemsMade::as_str),
        ChoiceKey::FundValuesIncludeTax => boolean(policies.technical.fund_values_include_tax()),
        ChoiceKey::PriceRounding => {
            named_by(policies.technical.price_rounding(), PriceRounding::name)
        }
        ChoiceKey::OrdersFrom => written(policies.technical.orders_from()),
        ChoiceKey::OrdersReplyTo => written(policies.technical.orders_reply_to()),
        ChoiceKey::OrderColumns => named_by(policies.technical.order_columns(), OrderColumns::name),
        ChoiceKey::OrderText => written(policies.technical.order_text()),
        ChoiceKey::UniqueInventoryNumber => boolean(policies.technical.unique_inventory_number()),
        ChoiceKey::ExistingHeadingsOnly => boolean(policies.technical.existing_headings_only()),
        ChoiceKey::ConsiderHeadingUse => boolean(policies.technical.consider_heading_use()),
        ChoiceKey::ShowHeadingUse => boolean(policies.technical.show_heading_use()),
        ChoiceKey::AuthorityHierarchy => boolean(policies.technical.authority_hierarchy()),
        ChoiceKey::RelatedTermsInSearch => boolean(policies.technical.related_terms_in_search()),
        ChoiceKey::ContentWarningField => written(policies.technical.content_warning_field()),
        ChoiceKey::CallNumberFrom => {
            named_by(policies.technical.call_number_from(), CallNumberFrom::name)
        }
        ChoiceKey::KohaItemPrices => boolean(policies.technical.koha_item_prices()),
        ChoiceKey::FieldHelpAddress => written(policies.technical.field_help_address()),
        ChoiceKey::PlayerSites => sites(policies.technical.player_sites()),
        ChoiceKey::ImportProtected
        | ChoiceKey::ImportFills
        | ChoiceKey::ImportJoins
        | ChoiceKey::ImportKeepsMissing => {
            let [protected, fills, joins, keeps_missing] = policies.technical.overlay_answers();
            let groups = match choice {
                ChoiceKey::ImportProtected => protected,
                ChoiceKey::ImportFills => fills,
                ChoiceKey::ImportJoins => joins,
                _ => keeps_missing,
            };
            set_of(groups.value.names(), groups.source)
        }
        ChoiceKey::OnlineNoticeDays => whole(policies.technical.online_notice_days()),
        ChoiceKey::StaffApiCallDays => whole(policies.technical.staff_api_call_days()),
        ChoiceKey::CopyLeavesEmpty => {
            let empty = policies.technical.copy_leaves_empty();
            set_of(empty.value.names(), empty.source)
        }
        ChoiceKey::CarryNotes => boolean(policies.technical.carry_notes()),
        ChoiceKey::PreviousIssueLoanable => boolean(policies.technical.previous_issue_loanable()),
        ChoiceKey::RenewalAddsSuggestion => boolean(policies.technical.renewal_adds_suggestion()),
        ChoiceKey::RoutingLists => boolean(policies.technical.routing_lists()),
        ChoiceKey::RoutingAddsHolds => boolean(policies.technical.routing_adds_holds()),
        ChoiceKey::StaffIssueCount => issues(policies.technical.staff_issue_count()),
        ChoiceKey::OpacIssueCount => issues(policies.technical.opac_issue_count()),
        ChoiceKey::ClaimsFrom => written(policies.technical.claims_from()),
        ChoiceKey::ClaimsReplyTo => written(policies.technical.claims_reply_to()),
        ChoiceKey::PatronDetails => boolean(policies.opac.patron_details()),
        ChoiceKey::PasswordReset => boolean(policies.opac.password_reset()),
        ChoiceKey::ListSharing => boolean(policies.opac.list_sharing()),
        ChoiceKey::SelfRegistration => boolean(policies.opac.self_registration()),
        ChoiceKey::SelfRegistrationVerify => boolean(policies.opac.self_registration_verify()),
        ChoiceKey::SelfRegistrationWaitingDays => {
            whole(policies.opac.self_registration_waiting_days())
        }
        ChoiceKey::SelfRegistrationUniqueEmail => {
            boolean(policies.opac.self_registration_unique_email())
        }
        ChoiceKey::RegistrationMail => {
            named_by(policies.opac.registration_mail(), RegistrationMail::name)
        }
        ChoiceKey::RegistrationMailAddress => written(policies.opac.registration_mail_address()),
        ChoiceKey::ApproveDetails => boolean(policies.opac.approve_details()),
        ChoiceKey::PasswordChange => boolean(policies.opac.password_change()),
        ChoiceKey::Maintenance => boolean(policies.opac.maintenance()),
        ChoiceKey::PublicCatalog => boolean(policies.opac.public_catalog()),
        ChoiceKey::PublicReadingLists => boolean(policies.opac.public_reading_lists()),
        ChoiceKey::ReadingListInstructors => boolean(policies.opac.reading_list_instructors()),
        ChoiceKey::PatronAccounts => boolean(policies.opac.patron_accounts()),
        ChoiceKey::Renewals => boolean(policies.opac.renewals()),
        ChoiceKey::HoldRequests => boolean(policies.opac.hold_requests()),
        ChoiceKey::SentWorkKinds => written(policies.opac.sent_work_kinds()),
        ChoiceKey::SentEmbargoMonths => whole(policies.opac.sent_embargo_months()),
        ChoiceKey::SentFileMegabytes => whole(policies.opac.sent_file_megabytes()),
        ChoiceKey::SentOnlyPdf => boolean(policies.opac.sent_only_pdf()),
        ChoiceKey::SentDeclaration => written(policies.opac.sent_declaration()),
        ChoiceKey::ApprovedAtOnce => boolean(policies.opac.approved_at_once()),
        ChoiceKey::OverLimitWaits => boolean(policies.opac.over_limit_waits()),
        ChoiceKey::RequestMails => {
            let mails = policies.opac.request_mails();
            set_of(mails.value.names(), mails.source)
        }
        ChoiceKey::RequestMailAddress => written(policies.opac.request_mail_address()),
        ChoiceKey::LoanTerms => written(policies.opac.loan_terms()),
        ChoiceKey::LoanTermsAnswers => written(policies.opac.loan_terms_answers()),
        ChoiceKey::CopyTerms => written(policies.opac.copy_terms()),
        ChoiceKey::CopyTermsAnswers => written(policies.opac.copy_terms_answers()),
        ChoiceKey::StatusNames => written(policies.opac.status_names()),
        ChoiceKey::CopiesWanted => {
            let chosen = policies.opac.copies_wanted();
            set_of(chosen.value.iter().map(CopyField::as_str), chosen.source)
        }
        ChoiceKey::CopiesWantedOfTitle => {
            let chosen = policies.opac.copies_wanted_of_title();
            set_of(chosen.value.iter().map(CopyField::as_str), chosen.source)
        }
        ChoiceKey::CopiesWantedOfItem => {
            let chosen = policies.opac.copies_wanted_of_item();
            set_of(chosen.value.iter().map(CopyField::as_str), chosen.source)
        }
        ChoiceKey::CopiesFormats => {
            let chosen = policies.opac.copies_formats();
            set_of(chosen.value.iter().map(CopyFormat::as_str), chosen.source)
        }
        ChoiceKey::CopiesFollowHost => boolean(policies.opac.copies_follow_host()),
        ChoiceKey::CopiesLink => named_by(policies.opac.copies_link(), CopyLink::as_str),
        ChoiceKey::OthersSuggestions => boolean(policies.opac.others_suggestions()),
        ChoiceKey::VisitorSuggestions => boolean(policies.opac.visitor_suggestions()),
        ChoiceKey::PurchaseSuggestions => boolean(policies.opac.purchase_suggestions()),
        ChoiceKey::MaxOpenSuggestions => whole(policies.opac.max_open_suggestions()),
        ChoiceKey::MaxTotalSuggestions => whole(policies.opac.max_total_suggestions()),
        ChoiceKey::SuggestionPeriodDays => whole(policies.opac.suggestion_period_days()),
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
        | ChoiceKey::SuggestionBranch => {
            let field = policies.opac.suggestion_field(choice);
            named_by(
                field.unwrap_or(Resolved::koha_default(FieldUse::Optional)),
                FieldUse::name,
            )
        }
        ChoiceKey::NewSuggestionMail => {
            named_by(policies.opac.new_suggestion_mail(), SuggestionMail::name)
        }
        ChoiceKey::SuggestionMailAddress => written(policies.opac.suggestion_mail_address()),
        ChoiceKey::VirtualCard => boolean(policies.opac.virtual_card()),
        ChoiceKey::VirtualCardCode => {
            named_by(policies.opac.virtual_card_code(), CardCode::koha_name)
        }
        ChoiceKey::Savings => {
            let pages = policies.opac.savings();
            set_of(pages.value.names(), pages.source)
        }
        ChoiceKey::LibraryNetworks => networks(policies.opac.library_networks()),
        ChoiceKey::HiddenRecordsNetworks => networks(policies.opac.hidden_records_networks()),
        ChoiceKey::AuthorInformation => {
            let facts = policies.opac.author_information();
            set_of(facts.value.names(), facts.source)
        }
        ChoiceKey::HiddenNotes => {
            let hidden = policies.opac.hidden_notes();
            set_of(hidden.value.names(), hidden.source)
        }
        ChoiceKey::CopiesShow => named_by(policies.opac.copies_show(), ItemPlace::name),
        ChoiceKey::BranchFacets => named_by(policies.opac.branch_facets(), ItemPlace::name),
        ChoiceKey::ResultsShow => named_by(policies.opac.results_show(), ItemPlace::column),
        ChoiceKey::PlaceLooksAt => named_by(policies.opac.place_looks_at(), ItemPlace::column),
        ChoiceKey::OwnBranchFirst => boolean(policies.opac.own_branch_first()),
        ChoiceKey::BranchPages => boolean(policies.opac.branch_pages()),
        ChoiceKey::NewsOfAnyBranch => boolean(policies.opac.news_of_any_branch()),
        ChoiceKey::SignInWith => named_by(policies.opac.sign_in_with(), SignInWith::name),
        ChoiceKey::ProtectSystemAccounts => boolean(policies.staff.protect_system_accounts()),
        ChoiceKey::RecordSignIns => boolean(policies.staff.record_sign_ins()),
        ChoiceKey::WrongPasswordsBeforeWait => whole(policies.staff.wrong_passwords_before_wait()),
        ChoiceKey::StaffByInstitutionOnly => boolean(policies.staff.staff_by_institution_only()),
        ChoiceKey::SecondFactor => named_by(policies.staff.second_factor(), SecondFactorUse::name),
        ChoiceKey::SecondFactorAfterInstitution => {
            boolean(policies.staff.second_factor_after_institution())
        }
        ChoiceKey::PatronsByInstitutionOnly => boolean(policies.opac.patrons_by_institution_only()),
        ChoiceKey::SessionMinutes => whole(policies.staff.session_minutes()),
        ChoiceKey::AskBranch => boolean(policies.staff.ask_branch()),
        ChoiceKey::BranchByNetwork => boolean(policies.staff.branch_by_network()),
        ChoiceKey::BranchOnlyFromNetwork => boolean(policies.staff.branch_only_from_network()),
        ChoiceKey::LoanRulesAtSessionBranch => {
            boolean(policies.staff.loan_rules_at_session_branch())
        }
        ChoiceKey::OverdueNoticesAtSessionBranch => {
            boolean(policies.staff.overdue_notices_at_session_branch())
        }
        ChoiceKey::NoticeTextsAtSessionBranch => {
            boolean(policies.staff.notice_texts_at_session_branch())
        }
        ChoiceKey::RequestsOfOwnBranches => boolean(policies.staff.requests_of_own_branches()),
        ChoiceKey::TransfersNeedEveryBranch => {
            boolean(policies.staff.transfers_need_every_branch())
        }
        ChoiceKey::BranchesKeptApart => boolean(policies.staff.branches_kept_apart()),
        ChoiceKey::DeskSounds => boolean(policies.staff.desk_sounds()),
        ChoiceKey::OwnBranchItems => boolean(policies.staff.own_branch_items()),
        ChoiceKey::BrowseResults => boolean(policies.staff.browse_results()),
        ChoiceKey::LastPatrons => whole(policies.staff.last_patrons()),
        ChoiceKey::PatronSuggestions => boolean(policies.staff.patron_suggestions()),
        ChoiceKey::HidePatronContacts => boolean(policies.staff.hide_patron_contacts()),
        ChoiceKey::StaffSeeHistory => boolean(policies.staff.staff_see_history()),
        ChoiceKey::OrganizationCode => {
            let code = policies.staff.organization_code();
            Resolved {
                value: ChoiceValue::Text(code.value.as_str().to_owned()),
                source: code.source,
            }
        }
        ChoiceKey::PartOrder => named_by(policies.staff.part_order(), PartOrder::name),
        ChoiceKey::StaffSearchOrder => named_by(policies.staff.staff_search_order(), Sort::name),
        ChoiceKey::OpacSearchOrder => named_by(policies.opac.opac_search_order(), Sort::name),
        ChoiceKey::FirstWeekday => {
            named_by(policies.staff.first_weekday(), FirstWeekday::koha_name)
        }
        ChoiceKey::LimitedItemFields => {
            let resolved = policies.staff.limited_item_fields();
            Resolved {
                value: ChoiceValue::OptionSet(
                    OptionSet::of(resolved.value.names()).unwrap_or(OptionSet::EMPTY),
                ),
                source: resolved.source,
            }
        }
        ChoiceKey::ReturnBeforeExpiry => boolean(policy.return_before_expiry()),
        ChoiceKey::RequirePaymentMethod => boolean(policy.require_payment_method()),
        ChoiceKey::AllowFineOverride => boolean(policy.allow_fine_override()),
        ChoiceKey::AllFinesNeedOverride => boolean(policy.all_fines_need_override()),
        ChoiceKey::CheckoutDebtLimit => money(policy.checkout_debt_limit()),
        ChoiceKey::RenewalDebtLimit => money(policy.renewal_debt_limit()),
        ChoiceKey::HoldDebtLimit => money(policy.hold_debt_limit()),
        ChoiceKey::OverdueFineCap => money(policy.overdue_fine_cap()),
        ChoiceKey::AllowTooManyOverride => boolean(policy.allow_too_many_override()),
        ChoiceKey::AllowHoldPolicyOverride => boolean(policy.allow_hold_policy_override()),
        ChoiceKey::AllowRenewalLimitOverride => boolean(policy.allow_renewal_limit_override()),
        ChoiceKey::AllowRenewalDebtOverride => boolean(policy.allow_renewal_debt_override()),
        ChoiceKey::AllowRenewalOnHoldOverride => boolean(policy.allow_renewal_on_hold_override()),
        ChoiceKey::RenewalExceptionPassesRest => boolean(policy.renewal_exception_passes_rest()),
        ChoiceKey::AllowNotForLoanOverride => boolean(policy.allow_not_for_loan_override()),
        ChoiceKey::LostItemCheckout => {
            named_by(policy.lost_item_checkout(), LostItemCheckout::koha_name)
        }
        ChoiceKey::AskPreviousLoan => {
            named_by(policy.ask_previous_loan(), AskPreviousLoan::koha_name)
        }
        ChoiceKey::PreviousLoanDays => whole(policy.previous_loan_days()),
        ChoiceKey::YoungerThanAudience => {
            named_by(policy.younger_than_audience(), YoungerThanAudience::name)
        }
        ChoiceKey::TerminalLendsHeldItems => {
            named_by(policy.terminal_lends_held_items(), TerminalHeldItems::name)
        }
        ChoiceKey::OwnDeviceWithDebt => boolean(policy.own_device_with_debt()),
        ChoiceKey::OwnDeviceLoans => named_by(policy.own_device_loans(), OwnDeviceLoans::name),
        ChoiceKey::TerminalLendsLentItems => boolean(policy.terminal_lends_lent_items()),
        ChoiceKey::TerminalAsksToCancel => {
            named_by(policy.terminal_asks_to_cancel(), TerminalCancellation::name)
        }
        ChoiceKey::TerminalTellsMessages => boolean(policy.terminal_tells_messages()),
        ChoiceKey::TerminalTellsLocation => boolean(policy.terminal_tells_location()),
        ChoiceKey::OverduesBlockCheckout => named_by(
            policy.overdues_block_checkout(),
            OverduesBlockCheckout::koha_name,
        ),
        ChoiceKey::AutoReturnCheckedOut => boolean(policy.auto_return_checked_out()),
        ChoiceKey::ChargeLostItems => boolean(policy.charge_lost_items()),
        ChoiceKey::ForgiveLostItemFine => boolean(policy.forgive_lost_item_fine()),
        ChoiceKey::LostRefundDays => whole(policy.lost_refund_days()),
        ChoiceKey::PaidLostRefundDays => whole(policy.paid_lost_refund_days()),
        ChoiceKey::AllowSeveralCopies => boolean(policy.allow_several_copies()),
        ChoiceKey::FillHoldsAtCheckin => boolean(policy.fill_holds_at_checkin()),
        ChoiceKey::HoldsOnDamagedItems => boolean(policy.holds_on_damaged_items()),
        ChoiceKey::HoldsOnOwnLoans => boolean(policy.holds_on_own_loans()),
        ChoiceKey::PickupWhereOnShelf => boolean(policy.pickup_where_on_shelf()),
        ChoiceKey::PickupSkipsClosedDays => boolean(policy.pickup_skips_closed_days()),
        ChoiceKey::ExpireHoldsOnClosedDays => boolean(policy.expire_holds_on_closed_days()),
        ChoiceKey::DebtBlocksAutomaticRenewal => boolean(policy.debt_blocks_automatic_renewal()),
        ChoiceKey::RenewWhenCopiesFillHolds => boolean(policy.renew_when_copies_fill_holds()),
        ChoiceKey::AllowHeldItemCheckout => boolean(policy.allow_held_item_checkout()),
        ChoiceKey::BarcodeFilter => named_by(policy.barcode_filter(), BarcodeFilter::koha_name),
        ChoiceKey::DefaultPickup => named_by(policy.default_pickup(), HoldPickup::koha_name),
        ChoiceKey::DefaultEnd => boolean(policy.default_hold_end()),
        ChoiceKey::DefaultEndAfter => whole(policy.default_hold_end_after()),
        ChoiceKey::DefaultEndUnit => {
            named_by(policy.default_hold_end_unit(), HoldEndUnit::koha_name)
        }
        ChoiceKey::LaterDay => boolean(policy.holds_for_later_day()),
        ChoiceKey::TerminalHoldsWait => boolean(policy.terminal_holds_wait()),
        ChoiceKey::PassExpiredHoldOn => boolean(policy.pass_expired_hold_on()),
        ChoiceKey::PrintSlipWhenSetAside => boolean(policy.print_slip_when_set_aside()),
        ChoiceKey::SeveralTitles => boolean(policy.several_titles()),
        ChoiceKey::HoldFeeMode => named_by(policy.hold_fee_mode(), HoldFeeMoment::koha_name),
        ChoiceKey::RentalSkipsClosedDays => boolean(policy.rental_skips_closed_days()),
        ChoiceKey::ConfirmRentalFee => boolean(policy.confirm_rental_fee()),
        ChoiceKey::ListAsksDebtOnce => boolean(policy.list_asks_debt_once()),
        ChoiceKey::TitleHoldFee => named_by(policy.title_hold_fee(), TitleHoldFee::koha_name),
        ChoiceKey::HoldsPerItem => whole(policy.holds_per_item()),
        ChoiceKey::OnSiteCountsInLimit => boolean(policy.on_site_counts_in_limit()),
        ChoiceKey::SwitchOnSite => boolean(policy.switch_on_site()),
        ChoiceKey::OnSiteWhenBlocked => boolean(policy.on_site_when_blocked()),
        ChoiceKey::KeepOnSite => boolean(policy.keep_on_site()),
        ChoiceKey::LoanRulesOf => named_by(policy.loan_rules_of(), LoanRules::koha_name),
        ChoiceKey::ItemBranch => named_by(policy.item_branch(), ItemBranch::koha_name),
        ChoiceKey::HoldRulesOf => named_by(policy.hold_rules_of(), HoldRules::koha_name),
        ChoiceKey::OverdueNoticeOf => {
            named_by(policy.overdue_notice_of(), OverdueNoticeOf::koha_name)
        }
        ChoiceKey::LateAfterDays => whole(policy.transfer_late_after_days()),
        ChoiceKey::PullShuffled => boolean(policy.pull_shuffled()),
        ChoiceKey::PullSkipsClosed => boolean(policy.pull_skips_closed()),
        ChoiceKey::SendWhenCancelled => boolean(policy.send_when_cancelled()),
        ChoiceKey::PullBy => pull_by(policy.pull_by()),
        ChoiceKey::HoldOtherBranches => boolean(policy.hold_other_branches()),
        ChoiceKey::ReturnRulesOf => named_by(policy.return_rules_of(), ReturnRules::koha_name),
        ChoiceKey::ReturnAt => named_by(policy.return_at(), ReturnAt::koha_name),
        ChoiceKey::SendBackAtOnce => boolean(policy.send_back_at_once()),
        ChoiceKey::LossRulesOf => named_by(policy.loss_rules_of(), LoanRules::koha_name),
        ChoiceKey::RefundRulesOf => {
            named_by(policy.refund_rules_of(), ReturnRules::koha_refund_name)
        }
        ChoiceKey::OpacRenewalsFor => {
            named_by(policy.opac_renewals_for(), RenewalCounted::koha_opac_name)
        }
        ChoiceKey::ApiRenewalsFor => {
            named_by(policy.api_renewals_for(), RenewalCounted::koha_api_name)
        }
        ChoiceKey::SeveralItems => boolean(policy.several_items()),
        ChoiceKey::CourseEndNoticeDays => whole(policy.course_end_notice_days()),
        ChoiceKey::ConsentMonths => whole(policy.consent_months()),
        ChoiceKey::PastVisitDays => whole(policy.past_visit_days()),
        ChoiceKey::OfflineOldestDays => whole(policy.offline_oldest_days()),
        ChoiceKey::OfflinePayments => boolean(policy.offline_payments()),
        ChoiceKey::OpeningHours => {
            named_by(policy.opening_hours(), ConsiderLibraryHours::koha_name)
        }
        ChoiceKey::HoldByVolume => boolean(policy.hold_by_volume()),
        ChoiceKey::ItemLimits => boolean(policy.item_limits()),
        ChoiceKey::HoldItemInKit => boolean(policy.hold_item_in_kit()),
        ChoiceKey::RecallGoesFirst => boolean(policy.recall_goes_first()),
        ChoiceKey::DifferenceClosedAlone => money(policy.difference_closed_alone()),
        ChoiceKey::RequireCashSession => boolean(policy.require_cash_session()),
        ChoiceKey::ReceiptNumbering => {
            named_by(policy.receipt_numbering(), ReceiptNumbering::koha_name)
        }
        ChoiceKey::NumberedCredits => {
            let resolved = policy.numbered_credits();
            set_of(resolved.value.iter().map(CreditType::code), resolved.source)
        }
        ChoiceKey::DebtsNotCounted => {
            let resolved = policy.debts_not_counted();
            set_of(resolved.value.iter().map(DebitType::code), resolved.source)
        }
        ChoiceKey::OpenReceiptAfterPayment => boolean(policy.open_receipt_after_payment()),
        ChoiceKey::PatronNotes => boolean(policy.patron_hold_notes()),
        ChoiceKey::PatronsChoosePickup => boolean(policy.patrons_choose_pickup()),
        ChoiceKey::PatronsChooseLaterDay => boolean(policy.patrons_choose_later_day()),
        ChoiceKey::RequiredDays => named_by(policy.required_hold_days(), RequiredHoldDays::name),
        ChoiceKey::CountDaysAhead => whole(policy.count_holds_days_ahead()),
        ChoiceKey::LaterDayBlocksRenewal => boolean(policy.later_day_blocks_renewal()),
        ChoiceKey::ExpiredPatronMayNot => {
            let resolved = policy.expired_patron_may_not();
            set_of(
                resolved.value.iter().map(OwnAction::koha_name),
                resolved.source,
            )
        }
        ChoiceKey::CreditsLowerRenewalDebt => boolean(policy.credits_lower_renewal_debt()),
        ChoiceKey::RenewWhenFineIsPaid => boolean(policy.renew_when_fine_is_paid()),
        ChoiceKey::StaffSetAutomaticRenewal => boolean(policy.staff_set_automatic_renewal()),
        ChoiceKey::BlockWithdrawingWhen => {
            let resolved = policy.block_withdrawing_when();
            set_of(
                resolved.value.iter().map(WithdrawalBlock::koha_name),
                resolved.source,
            )
        }
        ChoiceKey::OverdueRestrictionEnd => named_by(
            policy.overdue_restriction_end(),
            OverdueRestrictionEnd::koha_name,
        ),
        ChoiceKey::AutoUseCredits => boolean(policy.auto_use_credits()),
        ChoiceKey::RestrictionBlocksRenewing => boolean(policy.restriction_blocks_renewing()),
        ChoiceKey::BlockWithdrawnReturns => boolean(policy.block_withdrawn_returns()),
        ChoiceKey::BlockLostReturns => boolean(policy.block_lost_returns()),
        ChoiceKey::OverduesBlockRenewing => named_by(
            policy.overdues_block_renewing(),
            OverduesBlockRenewing::koha_name,
        ),
        ChoiceKey::FinesCalendar => named_by(policy.fines_calendar(), FinesCalendar::koha_name),
        ChoiceKey::FinesIncludeGracePeriod => boolean(policy.fines_include_grace_period()),
        ChoiceKey::ChargeFinesOnClosedDays => boolean(policy.charge_fines_on_closed_days()),
        ChoiceKey::SuspensionsCalendar => named_by(
            policy.suspensions_calendar(),
            SuspensionsCalendar::koha_name,
        ),
        ChoiceKey::CumulativeRestrictionPeriods => boolean(policy.cumulative_restriction_periods()),
        ChoiceKey::OverdueNoticeCalendar => boolean(policy.overdue_notice_calendar()),
        ChoiceKey::DecreaseLoanHighHolds => boolean(policy.decrease_loan_high_holds()),
        ChoiceKey::DecreaseLoanHighHoldsControl => named_by(
            policy.decrease_loan_high_holds_control(),
            HighHoldsControl::koha_name,
        ),
        ChoiceKey::DecreaseLoanHighHoldsValue => whole(policy.decrease_loan_high_holds_value()),
        ChoiceKey::ItemBarcodeFallbackSearch => boolean(policy.item_barcode_fallback_search()),
        ChoiceKey::MembershipExpiryDaysNotice => whole(policy.membership_expiry_days_notice()),
        ChoiceKey::HoldReminderDays => whole(policy.hold_reminder_days()),
        ChoiceKey::HoldForSuggester => boolean(policy.hold_for_suggester()),
        ChoiceKey::WelcomeEmail => boolean(policy.welcome_email()),
        ChoiceKey::PasswordChangeEmail => boolean(policy.password_change_email()),
        ChoiceKey::PaymentReceiptEmail => boolean(policy.payment_receipt_email()),
        ChoiceKey::NotifyBorrowerDeparture => whole(policy.notify_borrower_departure()),
        ChoiceKey::CardnumberShortest => whole(policy.cardnumber_shortest()),
        ChoiceKey::CardnumberLongest => whole(policy.cardnumber_longest()),
        ChoiceKey::PatronAgeRestriction => whole(policy.patron_age_restriction()),
        ChoiceKey::PatronSelfRegistrationAgeRestriction => {
            whole(policy.patron_self_registration_age_restriction())
        }
        ChoiceKey::ShowPatronFirstName => boolean(policy.show_patron_first_name()),
        ChoiceKey::NoticeEmail => named_by(policy.notice_email(), NoticeEmail::name),
        ChoiceKey::CopyToGuarantors => boolean(policy.copy_to_guarantors()),
        ChoiceKey::TellWaitingHoldsAtCheckin => boolean(policy.tell_waiting_holds_at_checkin()),
        ChoiceKey::TellDebtAtCheckin => boolean(policy.tell_debt_at_checkin()),
        ChoiceKey::ConfirmParts => boolean(policy.confirm_parts()),
        ChoiceKey::FeeOnCategoryChange => boolean(policy.fee_on_category_change()),
        ChoiceKey::CategoryChangeByAge => boolean(policy.category_change_by_age()),
        ChoiceKey::PatronRequiredFields => form_fields(policy.patron_required_fields()),
        ChoiceKey::PatronHiddenFields => form_fields(policy.patron_hidden_fields()),
        ChoiceKey::ServiceIdle => {
            let resolved = policy.service_idle();
            named(resolved.value.name(), resolved.source)
        }
        ChoiceKey::RenewalNotice => boolean(policy.renewal_notice()),
        ChoiceKey::HoldPlacedPatronEmail => boolean(policy.hold_placed_patron_email()),
        ChoiceKey::HoldPlacedLibraryEmail => boolean(policy.hold_placed_library_email()),
        ChoiceKey::ClaimReturnedChargeFee => claim_charge(policy.return_claim_charge()),
        ChoiceKey::ClaimReturnedLostValue => whole(policy.claim_returned_lost_value()),
        ChoiceKey::ClaimReturnedTermDays => whole(policy.claim_returned_term_days()),
        ChoiceKey::ClaimReturnedWarningThreshold => {
            whole(policy.claim_returned_warning_threshold())
        }
        ChoiceKey::CleanUpReturnClaimsDays => whole(policy.clean_up_return_claims_days()),
        ChoiceKey::CanMarkHoldsToPullAsLost => pull_loss(policy.can_mark_holds_to_pull_as_lost()),
        ChoiceKey::UpdateItemWhenLostFromHoldList => {
            whole(policy.update_item_when_lost_from_hold_list())
        }
        ChoiceKey::UpdateItemLostStatusWhenPaid => {
            whole(policy.update_item_lost_status_when_paid())
        }
        ChoiceKey::UpdateItemLostStatusWhenWriteoff => {
            whole(policy.update_item_lost_status_when_writeoff())
        }
        ChoiceKey::PrintNoticesMaxLines => whole(policy.print_notices_max_lines()),
        ChoiceKey::EmailOverduesNoEmail => boolean(policy.email_overdues_no_email()),
        ChoiceKey::UseDischarge => boolean(policy.use_discharge()),
        ChoiceKey::DischargeOnDateAtOnce => boolean(policy.discharge_on_date_at_once()),
        ChoiceKey::UpdateExpiryDateOnCategoryChange => named_by(
            policy.update_expiry_date_on_category_change(),
            OnCategoryChange::koha_name,
        ),
        ChoiceKey::UpdateMessagingPrefsOnCategoryChange => named_by(
            policy.update_messaging_prefs_on_category_change(),
            OnCategoryChange::koha_name,
        ),
        ChoiceKey::PatronFoldedFields => form_fields(policy.patron_folded_fields()),
        ChoiceKey::DependentPrefillFields => shared_fields(policy.dependent_prefill_fields()),
        ChoiceKey::RestrictFailedNotices => boolean(policy.restrict_failed_notices()),
        ChoiceKey::PatronLoanNotes => boolean(policy.patron_loan_notes()),
        ChoiceKey::AnyEdition => boolean(policy.any_edition()),
        ChoiceKey::AnyEditionFeeEach => boolean(policy.any_edition_fee_each()),
        ChoiceKey::PolicyConsent => named_by(policy.policy_consent(), PolicyConsent::name),
        ChoiceKey::KeptPatronReports => named_by(policy.kept_patron_reports(), KeptFor::name),
        ChoiceKey::KeptReports => named_by(policy.kept_reports(), KeptFor::name),
        ChoiceKey::UnsubscribeReflectionDays => whole(policy.unsubscribe_reflection_days()),
        ChoiceKey::LastBorrowers => whole(policy.last_borrowers()),
        ChoiceKey::LastBorrowersDays => whole(policy.last_borrowers_days()),
        ChoiceKey::PatronActivity => {
            let resolved = policy.patron_activity();
            set_of(
                resolved.value.iter().map(Activity::koha_name),
                resolved.source,
            )
        }
        ChoiceKey::ChangeStaffPassword => boolean(policy.change_staff_password()),
        ChoiceKey::LoanCountFields => {
            let resolved = policy.loan_count_fields();
            set_of(
                resolved.value.iter().map(LoanCountField::koha_name),
                resolved.source,
            )
        }
        ChoiceKey::PatronChangesPickup => {
            let resolved = policy.patron_changes_pickup();
            set_of(
                resolved.value.iter().map(MovableStatus::koha_name),
                resolved.source,
            )
        }
        ChoiceKey::RenewalBase => named_by(policy.renewal_base(), RenewalBase::koha_name),
        ChoiceKey::AutomaticRenewalBase => {
            named_by(policy.automatic_renewal_base(), RenewalBase::koha_name)
        }
        ChoiceKey::AutomaticRenewalNotices => {
            let resolved = policy.automatic_renewal_notices();
            // Koha's names: a patron's own choice of notices, or no notice.
            let name = if resolved.value {
                "preferences"
            } else {
                "never"
            };
            named(name, resolved.source)
        }
        ChoiceKey::PatronsControlAutomaticRenewal => {
            boolean(policy.patrons_control_automatic_renewal())
        }
        ChoiceKey::OnSiteCheckouts => boolean(policy.on_site_checkouts()),
        ChoiceKey::PatronsSuspendHolds => boolean(policy.patrons_suspend_holds()),
        ChoiceKey::ExpireWaitingHolds => boolean(policy.expire_waiting_holds()),
        ChoiceKey::TotalHoldsLimit => whole(policy.total_holds_limit()),
        ChoiceKey::RecordLocalUse => boolean(policy.record_local_use()),
        ChoiceKey::EnrolmentRenewalBase => named_by(
            policy.enrolment_renewal_base(),
            EnrolmentRenewalBase::koha_name,
        ),
        ChoiceKey::DecreaseLoanHighHoldsDuration => {
            whole(policy.decrease_loan_high_holds_duration())
        }
        ChoiceKey::DecreaseLoanHighHoldsIgnoreStatuses => {
            ignored_statuses(policy.decrease_loan_high_holds_ignore_statuses())
        }
    }
}

/// The value of a choice that names sites of the library.
fn sites(resolved: &Resolved<PlayerSites>) -> Resolved<ChoiceValue> {
    Resolved {
        value: ChoiceValue::Text(resolved.value.to_string()),
        source: resolved.source,
    }
}

/// The value of a choice that names computers by their networks.
fn networks(resolved: &Resolved<LibraryNetworks>) -> Resolved<ChoiceValue> {
    Resolved {
        value: ChoiceValue::Text(resolved.value.to_string()),
        source: resolved.source,
    }
}

/// The value of a set choice, from the names of its values. The registry declares each of
/// them, which a test keeps true.
fn set_of(names: impl Iterator<Item = &'static str>, source: Source) -> Resolved<ChoiceValue> {
    Resolved {
        value: ChoiceValue::OptionSet(OptionSet::of(names).unwrap_or(OptionSet::EMPTY)),
        source,
    }
}

/// The Item statuses that high holds ignore as a set choice, with its source.
fn ignored_statuses(resolved: Resolved<IgnoredStatuses>) -> Resolved<ChoiceValue> {
    set_of(
        resolved.value.iter().map(IgnoredStatus::koha_name),
        resolved.source,
    )
}

/// The fields a dependent takes from the guarantor as a set choice, with its source.
fn shared_fields(resolved: Resolved<SharedFields>) -> Resolved<ChoiceValue> {
    set_of(
        resolved.value.iter().map(SharedField::name),
        resolved.source,
    )
}

/// What the staff may say of an Item not on the shelf, as an option, with its source.
const fn pull_loss(resolved: Resolved<PullLoss>) -> Resolved<ChoiceValue> {
    Resolved {
        value: ChoiceValue::Option(OptionName(resolved.value.koha_name())),
        source: resolved.source,
    }
}

/// Which branches pull for a hold, as an option, with its source.
const fn pull_by(resolved: Resolved<PullBy>) -> Resolved<ChoiceValue> {
    named(resolved.value.name(), resolved.source)
}

/// Whether a claim charges the patron as a choice, with its source.
const fn claim_charge(resolved: Resolved<ClaimCharge>) -> Resolved<ChoiceValue> {
    named(resolved.value.koha_name(), resolved.source)
}

/// Fields of the patron form as a set choice, with its source.
fn form_fields(resolved: Resolved<FormFields>) -> Resolved<ChoiceValue> {
    set_of(resolved.value.iter().map(FormField::name), resolved.source)
}

const fn whole(resolved: Resolved<u32>) -> Resolved<ChoiceValue> {
    Resolved {
        value: ChoiceValue::WholeNumber(resolved.value),
        source: resolved.source,
    }
}

/// What `elzevir.toml` sets for `choice`, with its key, whatever the library saved
/// (item 30): `file` is the policies resolved with empty rows
/// ([`CirculationSettingsStore::file_policies`]).
#[must_use]
pub fn in_file(file: &Policies, choice: ChoiceKey) -> Option<(ChoiceValue, &'static str)> {
    let resolved = in_force(file, choice);
    match resolved.source {
        Source::File(key) => Some((resolved.value, key)),
        Source::KohaDefault | Source::Institution { .. } | Source::Exception { .. } => None,
    }
}

/// A value of a list choice, by Koha's name, with its source.
const fn named(name: &'static str, source: Source) -> Resolved<ChoiceValue> {
    Resolved {
        value: ChoiceValue::Option(OptionName(name)),
        source,
    }
}

/// A value of a list choice, by the name `name` gives it, with its source.
fn named_by<T>(resolved: Resolved<T>, name: fn(T) -> &'static str) -> Resolved<ChoiceValue> {
    named(name(resolved.value), resolved.source)
}

const fn boolean(resolved: Resolved<bool>) -> Resolved<ChoiceValue> {
    Resolved {
        value: ChoiceValue::Boolean(resolved.value),
        source: resolved.source,
    }
}

const fn money(resolved: Resolved<MoneyLimit>) -> Resolved<ChoiceValue> {
    Resolved {
        value: ChoiceValue::MoneyLimit(resolved.value),
        source: resolved.source,
    }
}

/// The circulation choices, read and changed.
pub trait CirculationSettingsStore: Send + Sync {
    /// The row as saved, with its version.
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn circulation_row(&self) -> Result<CirculationRow, CirculationSettingsError>;

    /// The policy in force now, from the same resolution the operations use, to show each
    /// value with its source (item 17).
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn policy_in_force(&self) -> Result<CirculationPolicy, CirculationSettingsError>;

    /// The rows of every domain as saved, read together.
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn rows(&self) -> Result<PolicyRows, CirculationSettingsError>;

    /// The policies `rows` give over the file and Koha's defaults.
    fn resolved(&self, rows: &PolicyRows) -> Policies;

    /// The policies in force now, of every domain.
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn policies_in_force(&self) -> Result<Policies, CirculationSettingsError> {
        Ok(self.resolved(&self.rows()?))
    }

    /// The policies the file and Koha's defaults alone give, as if the library had saved
    /// nothing, to show the file's values (item 30).
    fn file_policies(&self) -> Policies;

    /// What saving `value` for `choice` would touch at `at`, in the library's time zone,
    /// when the choice has a preview.
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn impact(
        &self,
        choice: ChoiceKey,
        value: ChoiceValue,
        at: &jiff::Zoned,
    ) -> Result<Option<Impact>, CirculationSettingsError>;

    /// Every exception by level, by choice, then the branches before the categories, each by
    /// name (item 109).
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn exceptions(&self) -> Result<Vec<ChoiceException>, CirculationSettingsError>;

    /// What saving `value` as the exception of `choice` for `level` would touch, when the
    /// choice has a preview (item 112).
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn exception_impact(
        &self,
        choice: ChoiceKey,
        level: PolicyLevel,
        value: ChoiceValue,
    ) -> Result<Option<Impact>, CirculationSettingsError>;

    /// Every reason of the register of desk exception reasons, retired ones too, by name
    /// (desk-exceptions.md, item 4).
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn exception_reasons(
        &self,
    ) -> Result<Vec<crate::desk_exceptions::ExceptionReason>, CirculationSettingsError>;

    /// The row's changes, oldest first.
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn changes(&self) -> Result<Vec<LoggedChange>, CirculationSettingsError>;

    /// Every profile of a kind of library applied, oldest first (library-profiles.md,
    /// item 15).
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn profile_applications(
        &self,
    ) -> Result<Vec<crate::library_profiles::ProfileApplication>, CirculationSettingsError>;

    /// The overdue fines still owed (library-profiles.md, item 31).
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn open_fines(&self) -> Result<crate::library_profiles::OpenFines, CirculationSettingsError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`CirculationSettingsError`] when it is refused or storage fails.
    fn change(
        &self,
        actor: crate::staff::StaffId,
        command: CirculationSettingsCommand,
    ) -> Result<(), CirculationSettingsError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every choice the registry allows an exception has a value the policy takes, and no
    /// other has.
    #[test]
    fn the_choices_with_exceptions_are_those_the_policy_takes() {
        let defaults = CirculationPolicy::koha_defaults();
        let policies = Policies {
            circulation: defaults,
            opac: OpacPolicy::resolve(
                &elzevir_domain::opac_policy::OpacFile::default(),
                &OpacRow::EMPTY,
            ),
            staff: StaffPolicy::resolve(&StaffRow::EMPTY),
            technical: TechnicalPolicy::koha_defaults(),
        };
        for choice in ChoiceKey::ALL {
            let value = in_force(&policies, choice).value;
            assert_eq!(
                level_value(choice, value).is_some(),
                !choice.info().exceptions.is_empty(),
                "{}",
                choice.key()
            );
        }
    }

    #[test]
    fn an_exception_needs_a_level_the_choice_allows_and_a_reason() {
        use elzevir_domain::catalog::BranchId;
        use elzevir_domain::patron::PatronCategoryId;
        let calendar = Choice(ChoiceKey::FinesCalendar);
        let ignore = ChoiceValue::Option(OptionName::declared("ignoreCalendar").unwrap());
        let ask = |choice, level, value: &ChoiceValue, reason: Option<&str>| {
            CirculationSettingsCommand::SaveException {
                choice,
                level,
                value: value.clone(),
                row_version: 1,
                reason: reason.map(str::to_owned),
            }
            .check()
        };
        let branch = PolicyLevel::Branch(BranchId(1));
        let category = PolicyLevel::Category(PatronCategoryId(1));
        assert_eq!(ask(calendar, branch, &ignore, Some("board")), Ok(()));
        assert_eq!(
            ask(calendar, category, &ignore, Some("board")),
            Err(CirculationSettingsRefusal::NoException(calendar))
        );
        let debt = Choice(ChoiceKey::CheckoutDebtLimit);
        let limit = ChoiceValue::MoneyLimit(MoneyLimit::NoLimit);
        assert_eq!(ask(debt, category, &limit, Some("board")), Ok(()));
        assert_eq!(
            ask(debt, category, &limit, None),
            Err(CirculationSettingsRefusal::ReasonRequired(debt))
        );
        assert_eq!(
            ask(debt, branch, &ignore, Some("board")),
            Err(CirculationSettingsRefusal::WrongType(debt))
        );
        let base = Choice(ChoiceKey::ReturnBeforeExpiry);
        assert_eq!(
            ask(base, branch, &ChoiceValue::Boolean(true), None),
            Err(CirculationSettingsRefusal::NoException(base))
        );
    }

    #[test]
    fn a_choice_is_logged_by_its_stable_key() {
        let command = CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::ReturnBeforeExpiry),
            value: ChoiceValue::Boolean(true),
            row_version: 3,
            reason: None,
        };
        let json = serde_json::to_string(&command).unwrap();
        assert_eq!(
            json,
            r#"{"Save":{"choice":"circulation.due_date.return_before_expiry","value":{"boolean":true},"row_version":3}}"#
        );
        assert_eq!(
            serde_json::from_str::<CirculationSettingsCommand>(&json).unwrap(),
            command
        );
        assert!(serde_json::from_str::<Choice>(r#""circulation.due_date.unknown""#).is_err());
    }

    fn logged(seq: i64, command: CirculationSettingsCommand) -> LoggedChange {
        LoggedChange {
            seq,
            at: None,
            actor: Some("adm".to_owned()),
            command,
        }
    }

    #[test]
    fn the_last_change_names_the_value_it_replaced() {
        let choice = Choice(ChoiceKey::ReturnBeforeExpiry);
        let on = ChoiceValue::Boolean(true);
        assert_eq!(last_change(&[], ChoiceKey::ReturnBeforeExpiry), None);
        let history = [
            logged(
                3,
                CirculationSettingsCommand::MigrateKoha {
                    values: vec![(choice, ChoiceValue::Boolean(false))],
                },
            ),
            logged(
                7,
                CirculationSettingsCommand::Save {
                    choice,
                    value: on.clone(),
                    row_version: 2,
                    reason: None,
                },
            ),
        ];
        let last = last_change(&history, ChoiceKey::ReturnBeforeExpiry).unwrap();
        assert_eq!(
            (last.seq, last.before, last.after),
            (7, Some(ChoiceValue::Boolean(false)), Some(on.clone()))
        );
        let reset = [
            history[1].clone(),
            logged(
                9,
                CirculationSettingsCommand::Reset {
                    choice,
                    row_version: 3,
                    reason: Some("back to Koha".to_owned()),
                },
            ),
        ];
        let last = last_change(&reset, ChoiceKey::ReturnBeforeExpiry).unwrap();
        assert_eq!(
            (last.seq, last.before, last.after),
            (9, Some(on.clone()), None)
        );
        assert_eq!(last.reason.as_deref(), Some("back to Koha"));
    }

    #[test]
    fn a_number_goes_up_to_the_most_of_its_choice() {
        for choice in ChoiceKey::ALL {
            if !matches!(choice.info().value, ChoiceType::WholeNumber { .. }) {
                continue;
            }
            let save = |number| {
                let command = CirculationSettingsCommand::Save {
                    choice: Choice(choice),
                    value: ChoiceValue::WholeNumber(number),
                    row_version: 1,
                    reason: Some("teste".to_owned()),
                };
                command.check()
            };
            assert_eq!(save(most(choice)), Ok(()), "{}", choice.key());
            let above = save(most(choice) + 1).unwrap_err();
            assert!(
                matches!(
                    above,
                    CirculationSettingsRefusal::AboveMost(_)
                        | CirculationSettingsRefusal::IssueCount(_)
                ),
                "{above:?}"
            );
            // What Koha had comes whole.
            let brought = CirculationSettingsCommand::MigrateKoha {
                values: vec![(Choice(choice), ChoiceValue::WholeNumber(100))],
            };
            assert_eq!(brought.check(), Ok(()));
        }
    }

    #[test]
    fn every_circulation_choice_takes_a_value_of_its_type() {
        for choice in ChoiceKey::ALL {
            let value = match choice.info().value {
                ChoiceType::Boolean { koha_default } => ChoiceValue::Boolean(!koha_default),
                ChoiceType::MoneyLimit { .. } => ChoiceValue::MoneyLimit(MoneyLimit::NoLimit),
                ChoiceType::Options { values, .. } => {
                    ChoiceValue::Option(OptionName(values[values.len() - 1]))
                }
                ChoiceType::WholeNumber { koha_default } => {
                    ChoiceValue::WholeNumber(koha_default + 1)
                }
                ChoiceType::Text { format, .. } => ChoiceValue::Text(
                    match format {
                        TextFormat::Networks => "10.1.0.0/16",
                        TextFormat::Email => "biblioteca@example.org",
                        TextFormat::OrganizationCode
                        | TextFormat::Paragraph
                        | TextFormat::Lines => "BR-FiC",
                        TextFormat::MarcField => "590",
                        TextFormat::TermPage => "https://help.example/{TERM}",
                        TextFormat::Sites => "media.example",
                    }
                    .to_owned(),
                ),
                ChoiceType::OptionSet { values, .. } => {
                    ChoiceValue::OptionSet(OptionSet::of(values.iter().copied()).unwrap())
                }
            };
            let command = CirculationSettingsCommand::MigrateKoha {
                values: vec![(Choice(choice), value)],
            };
            assert_eq!(command.check(), Ok(()), "{}", choice.key());
        }
    }

    /// Koha's default of every choice is what the resolution gives with nothing saved.
    #[test]
    fn every_choice_starts_at_the_registry_default() {
        let policy = Policies::koha_defaults();
        for choice in ChoiceKey::ALL {
            let expected = match choice.info().value {
                ChoiceType::Boolean { koha_default } => ChoiceValue::Boolean(koha_default),
                ChoiceType::MoneyLimit { koha_default_cents } => {
                    ChoiceValue::MoneyLimit(MoneyLimit::from_cents(koha_default_cents))
                }
                ChoiceType::Options { koha_default, .. } => {
                    ChoiceValue::Option(OptionName(koha_default))
                }
                ChoiceType::WholeNumber { koha_default } => ChoiceValue::WholeNumber(koha_default),
                ChoiceType::Text { koha_default, .. } => ChoiceValue::Text(koha_default.to_owned()),
                ChoiceType::OptionSet { koha_default, .. } => {
                    ChoiceValue::OptionSet(OptionSet::of(koha_default.iter().copied()).unwrap())
                }
            };
            assert_eq!(
                in_force(&policy, choice).value,
                expected,
                "{}",
                choice.key()
            );
        }
    }

    /// Every name of the set choices fits the 256 places of a set, and every Item status
    /// the domain knows is a declared name, so a status in force is never dropped.
    #[test]
    fn a_set_keeps_its_names_and_logs_them() {
        assert!(OptionSet::declared().len() <= 256);
        for status in IgnoredStatus::ALL {
            assert!(OptionSet::of([status.koha_name()]).is_some(), "{status:?}");
        }
        for field in FormField::ALL {
            assert!(OptionSet::of([field.name()]).is_some(), "{field:?}");
        }
        for field in SharedField::ALL {
            assert!(OptionSet::of([field.name()]).is_some(), "{field:?}");
        }
        for status in WithdrawalBlock::ALL {
            assert!(OptionSet::of([status.koha_name()]).is_some(), "{status:?}");
        }
        let set = OptionSet::from_text("notforloan,damaged").unwrap();
        assert_eq!(set.names(), ["damaged", "notforloan"]);
        assert_eq!(
            set.text(&["notforloan", "withdrawn", "damaged"]),
            "notforloan,damaged"
        );
        assert_eq!(OptionSet::from_text(""), Some(OptionSet::EMPTY));
        assert_eq!(OptionSet::from_text("damaged,shelved"), None);
        let value = ChoiceValue::OptionSet(set);
        let json = serde_json::to_string(&value).unwrap();
        assert_eq!(json, r#"{"option_set":["damaged","notforloan"]}"#);
        assert_eq!(serde_json::from_str::<ChoiceValue>(&json).unwrap(), value);
        assert!(serde_json::from_str::<ChoiceValue>(r#"{"option_set":["shelved"]}"#).is_err());
        assert!(value.fits(ChoiceKey::DecreaseLoanHighHoldsIgnoreStatuses));
        assert!(!value.fits(ChoiceKey::DecreaseLoanHighHoldsValue));
        assert_eq!(
            serde_json::to_string(&ChoiceValue::WholeNumber(3)).unwrap(),
            r#"{"whole_number":3}"#
        );
    }

    fn save(
        choice: ChoiceKey,
        value: ChoiceValue,
        reason: Option<&str>,
    ) -> CirculationSettingsCommand {
        CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value,
            row_version: 1,
            reason: reason.map(str::to_owned),
        }
    }

    /// A money or patron-block choice needs a reason; a limit is zero or more (item 23).
    #[test]
    fn a_mail_address_may_have_a_name_and_nothing_that_needs_quotes() {
        let read = |text: &str| text_value(TextFormat::Email, text);
        let same = |text: &str| assert_eq!(read(text).as_deref(), Some(text));
        same("");
        same("purchases@library.example");
        same("Aquisição e doações <compras@library.example>");
        assert_eq!(
            read(" <purchases@library.example>").as_deref(),
            Some("purchases@library.example")
        );
        for wrong in [
            "Purchases <>",
            "Purchases <purchases>",
            "Purchases <purchases@library.example> x",
            "a@library.example, b@library.example",
            "One, Two <purchases@library.example>",
            "a\r\nBcc: x <purchases@library.example>",
        ] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_paragraph_keeps_its_lines_and_nothing_around_them() {
        let read = |text: &str| text_value(TextFormat::Paragraph, text);
        assert_eq!(read(" One.\r\nTwo.\n").as_deref(), Some("One.\nTwo."));
        assert_eq!(read("").as_deref(), Some(""));
        assert_eq!(
            read(&"a".repeat(MAX_PARAGRAPH)).map(|t| t.len()),
            Some(2_000)
        );
        assert_eq!(read(&"a".repeat(MAX_PARAGRAPH + 1)), None);
        assert_eq!(read("a\u{7}b"), None);
    }

    #[test]
    fn a_field_and_the_page_of_a_term_are_read_or_refused() {
        let field = |text: &str| text_value(TextFormat::MarcField, text);
        assert_eq!(field(" 584 ").as_deref(), Some("584"));
        assert_eq!(field("").as_deref(), Some(""));
        for wrong in ["008", "58", "5x4", "584$a"] {
            assert_eq!(field(wrong), None, "{wrong}");
        }
        let page = |text: &str| text_value(TextFormat::TermPage, text);
        for read in [
            "",
            "https://help.example/{LANG}/{TERM}.html",
            "http://10.1.0.5/fields",
        ] {
            assert_eq!(page(read).as_deref(), Some(read));
        }
        for wrong in [
            "help.example/{TERM}",
            "javascript:alert(1)",
            "https://",
            "https://help.example/ {TERM}",
            // Koha's names of a MARC tag and of a flavour of MARC.
            "https://help.example/{MARC}/field.php?{FIELD}",
        ] {
            assert_eq!(page(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn answers_are_one_in_each_line_and_none_twice() {
        let read = |text: &str| text_value(TextFormat::Lines, text);
        assert_eq!(read(" Yes \r\n\r\nNo\n").as_deref(), Some("Yes\nNo"));
        assert_eq!(read(" \n").as_deref(), Some(""));
        assert_eq!(read("Yes\nYes"), None);
        assert_eq!(read(&"a".repeat(MAX_ANSWER_CHARS + 1)), None);
        let many: Vec<String> = (0..=MAX_ANSWERS).map(|n| n.to_string()).collect();
        assert_eq!(read(&many.join("\n")), None);
    }

    #[test]
    fn money_choices_need_a_reason_and_an_amount_above_zero() {
        use elzevir_domain::catalog::Money;
        let cap = ChoiceKey::OverdueFineCap;
        let limit = |cents| ChoiceValue::MoneyLimit(MoneyLimit::Above(Money(cents)));
        let refused = |reason| CirculationSettingsRefusal::ReasonRequired(Choice(reason));
        assert_eq!(save(cap, limit(2_000), None).check(), Err(refused(cap)));
        assert_eq!(
            save(cap, limit(2_000), Some("  ")).check(),
            Err(refused(cap))
        );
        let long = "x".repeat(REASON_MAX_CHARS + 1);
        assert_eq!(
            save(cap, limit(2_000), Some(&long)).check(),
            Err(refused(cap))
        );
        assert_eq!(
            save(cap, limit(2_000), Some("board decision")).check(),
            Ok(())
        );
        assert_eq!(
            save(cap, limit(-1), Some("below")).check(),
            Err(CirculationSettingsRefusal::NegativeAmount(Choice(cap)))
        );
        // A limit of zero is a limit: no debt, or no fine (Koha's `0.00`).
        assert_eq!(save(cap, limit(0), Some("zero")).check(), Ok(()));
        assert_eq!(
            save(cap, ChoiceValue::Boolean(true), Some("r")).check(),
            Err(CirculationSettingsRefusal::WrongType(Choice(cap)))
        );
        let reset = CirculationSettingsCommand::Reset {
            choice: Choice(ChoiceKey::HoldDebtLimit),
            row_version: 1,
            reason: None,
        };
        assert_eq!(
            reset.check(),
            Err(CirculationSettingsRefusal::ReasonRequired(Choice(
                ChoiceKey::HoldDebtLimit
            )))
        );
        // An ordinary choice needs none, and the switch from Koha gives none.
        assert_eq!(
            save(
                ChoiceKey::ReturnBeforeExpiry,
                ChoiceValue::Boolean(true),
                None
            )
            .check(),
            Ok(())
        );
        let switch = CirculationSettingsCommand::MigrateKoha {
            values: vec![(Choice(cap), limit(2_000))],
        };
        assert_eq!(switch.check(), Ok(()));
        let json = serde_json::to_string(&save(
            cap,
            ChoiceValue::MoneyLimit(MoneyLimit::NoLimit),
            Some("r"),
        ))
        .unwrap();
        assert_eq!(
            json,
            r#"{"Save":{"choice":"circulation.debt.overdue_fine_cap","value":{"money_limit":"no_limit"},"row_version":1,"reason":"r"}}"#
        );
    }
}
