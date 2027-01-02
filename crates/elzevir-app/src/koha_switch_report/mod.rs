// SPDX-License-Identifier: GPL-3.0-or-later
//! What the switch from Koha applied, stored without effect and did not bring, preference
//! by preference and rule by rule (docs/specs/migration/koha-preferences.md, items 10 to
//! 12; docs/specs/migration/koha-cutover.md, item 11a).

use elzevir_data::{KohaSyspref, RuleKind, SysprefDestination};
use elzevir_domain::catalog::{BranchId, PolicyId};
use elzevir_domain::circulation_rules::{
    AbsentModule, CirculationRule, PendingRule, RuleEffect, RuleScopeKey, rule_effect,
};
use elzevir_domain::patron::PatronCategoryId;
use elzevir_domain::suspension::{SuspensionReach, suspension_reach};
use serde::{Deserialize, Serialize};

use crate::koha_migration::{KohaPlan, KohaRule, RuleLeftover};
use crate::koha_opac_rules::KohaHiding;

pub mod losses;
pub mod notices;
pub mod preview;

/// Most lines of one list on a page.
pub const LINES_PER_PAGE: usize = 50;

/// The three lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Outcome {
    /// The value has its effect in Elzevir.
    Applied,
    /// The value is kept, but nothing reads it yet.
    StoredWithoutEffect,
    /// Elzevir will not use the value.
    NotBrought,
}

impl Outcome {
    /// The three, in the order the report gives them.
    pub const ALL: [Self; 3] = [Self::Applied, Self::StoredWithoutEffect, Self::NotBrought];
}

/// A step of the switch that reads a preference besides `import-koha-prefs`
/// (koha-preferences.md, item 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SwitchStep {
    /// Branch transfer limits (transfers.md, item 14).
    TransferLimits,
    /// The order of the branches that pull for holds (holds-to-pull.md, item 29).
    PullOrder,
    /// Guarantors (guarantors.md, item 15).
    Guarantors,
    /// Local cover images (covers.md).
    Covers,
    /// Label templates and their classification source.
    LabelTemplates,
    /// Authority records, for the agency of records without `003`.
    AuthorityRecords,
    /// The library's name (appearance.md, item 8).
    Appearance,
    /// The languages of the OPAC and the forms of dates, times and amounts
    /// (docs/specs/opac/language.md, items 22 to 24).
    Languages,
    /// The language of the notices of each patron (language.md, items 26 and 27).
    NoticeLanguages,
    /// The module of the cash registers (cash-register.md, item 45).
    CashRegisters,
    /// The point of sale and its module (sales.md, item 25).
    Sales,
    /// The rotations and their module (rotation.md, item 25).
    Rotation,
    /// The copies of articles (docs/specs/circulation/article-copies.md, item 27).
    ArticleCopies,
    /// Home delivery and its module (docs/specs/circulation/home-delivery.md, item 18).
    HomeDelivery,
    /// The EDIFACT accounts and their module (docs/specs/acquisitions/edifact.md, item 106).
    Edi,
    /// The desks inside the branches (docs/specs/circulation/branch-desks.md, item 16).
    Desks,
    /// The interlibrary loans and their module (interlibrary-loan.md, item 92).
    InterlibraryLoan,
    /// The recalls and the days a recalled book waits (koha-circulation.md, items 24 to 29).
    Recalls,
    /// The Items kept in a kit (koha-circulation.md, items 35 to 37).
    Kits,
    /// The bookings and their module (koha-circulation.md, items 30 to 34).
    Bookings,
    /// The module of the course reserves (course-reserves.md, item 30a).
    CourseReserves,
    /// Where the new Items of each branch start (items.md, item 47).
    NewItems,
    /// The fine values of the circulation rules (koha-cutover.md, item 7c).
    FineValues,
    /// The circulation rule for any branch, category and item type (item 7c).
    GeneralRule,
    /// The rules of what the public does not see (opac-visibility.md, item 22).
    PublicVisibility,
    /// What each patron category says (account.md, item 25a; holds.md, item 4.10).
    PatronCategories,
    /// What an Item gets at the desk, and what its status stops (lost-items.md, items 2a and
    /// 2b; renewal.md, item 9b).
    ItemStatuses,
    /// What a lost Item of each type costs (lost-items.md, item 4a).
    LostItemCharges,
    /// The bins of the sorters (sip2.md, item 52).
    SortBins,
    /// What each staff account may do (staff-profiles.md, item 41).
    StaffAccounts,
    /// Whose item type counts, the Item's or its record's (koha-cutover.md, item 8d).
    RecordTypes,
}

/// The preferences a step of the switch reads, and the step.
const READ_BY_THE_SWITCH: &[(&str, SwitchStep)] = &[
    ("UseBranchTransferLimits", SwitchStep::TransferLimits),
    ("BranchTransferLimitsType", SwitchStep::TransferLimits),
    ("StaticHoldsQueueWeight", SwitchStep::PullOrder),
    ("ChildNeedsGuarantor", SwitchStep::Guarantors),
    ("borrowerRelationship", SwitchStep::Guarantors),
    ("NoIssuesChargeGuarantees", SwitchStep::Guarantors),
    (
        "NoIssuesChargeGuarantorsWithGuarantees",
        SwitchStep::Guarantors,
    ),
    ("LocalCoverImages", SwitchStep::Covers),
    ("OPACLocalCoverImages", SwitchStep::Covers),
    ("DefaultClassificationSource", SwitchStep::LabelTemplates),
    ("MARCOrgCode", SwitchStep::AuthorityRecords),
    ("LibraryName", SwitchStep::Appearance),
    ("OpacMetaDescription", SwitchStep::Appearance),
    ("OpacMetaRobots", SwitchStep::Appearance),
    ("OPACShowOpenURL", SwitchStep::Appearance),
    ("OpenURLResolverURL", SwitchStep::Appearance),
    ("OpenURLText", SwitchStep::Appearance),
    ("OPACSearchForTitleIn", SwitchStep::Appearance),
    ("OPACLanguages", SwitchStep::Languages),
    ("opaclanguagesdisplay", SwitchStep::Languages),
    ("OpacLangSelectorMode", SwitchStep::Languages),
    ("dateformat", SwitchStep::Languages),
    ("TimeFormat", SwitchStep::Languages),
    ("CurrencyFormat", SwitchStep::Languages),
    ("TranslateNotices", SwitchStep::NoticeLanguages),
    ("UseCashRegisters", SwitchStep::CashRegisters),
    ("EnablePointOfSale", SwitchStep::Sales),
    ("StockRotation", SwitchStep::Rotation),
    ("HouseboundModule", SwitchStep::HomeDelivery),
    ("EDIFACT", SwitchStep::Edi),
    ("EdifactLSQ", SwitchStep::Edi),
    ("EdifactLSL", SwitchStep::Edi),
    ("UseCourseReserves", SwitchStep::CourseReserves),
    ("UseRecalls", SwitchStep::Recalls),
    ("EnableBooking", SwitchStep::Bookings),
    ("BundleNotLoanValue", SwitchStep::Kits),
    ("BundleLostValue", SwitchStep::Kits),
    ("RecallsMaxPickUpDelay", SwitchStep::Recalls),
    ("ILLModule", SwitchStep::InterlibraryLoan),
    ("ArticleRequests", SwitchStep::ArticleCopies),
    ("UseCirculationDesks", SwitchStep::Desks),
    ("ILLPartnerCode", SwitchStep::InterlibraryLoan),
    ("ILLHiddenRequestStatuses", SwitchStep::InterlibraryLoan),
    ("ILLModuleDisclaimerByType", SwitchStep::InterlibraryLoan),
    ("NewItemsDefaultLocation", SwitchStep::NewItems),
    ("finesMode", SwitchStep::FineValues),
    ("useDaysMode", SwitchStep::GeneralRule),
    ("ReservesMaxPickUpDelay", SwitchStep::GeneralRule),
    (
        "ExpireReservesMaxPickUpDelayCharge",
        SwitchStep::GeneralRule,
    ),
    ("hidelostitems", SwitchStep::PublicVisibility),
    ("OpacHiddenItemsHidesRecord", SwitchStep::PublicVisibility),
    ("OpacHiddenItemsExceptions", SwitchStep::PublicVisibility),
    (
        "DefaultLongOverduePatronCategories",
        SwitchStep::PatronCategories,
    ),
    (
        "DefaultLongOverdueSkipPatronCategories",
        SwitchStep::PatronCategories,
    ),
    (
        "OPACHoldsIfAvailableAtPickupExceptions",
        SwitchStep::PatronCategories,
    ),
    ("UpdateNotForLoanStatusOnCheckin", SwitchStep::ItemStatuses),
    ("UpdateNotForLoanStatusOnCheckout", SwitchStep::ItemStatuses),
    ("SkipHoldTrapOnNotForLoanValue", SwitchStep::ItemStatuses),
    ("Reference_NFL_Statuses", SwitchStep::ItemStatuses),
    ("UpdateItemLocationOnCheckin", SwitchStep::ItemStatuses),
    ("UpdateItemLocationOnCheckout", SwitchStep::ItemStatuses),
    ("ItemsDeniedRenewal", SwitchStep::ItemStatuses),
    ("useDefaultReplacementCost", SwitchStep::LostItemCharges),
    ("ProcessingFeeNote", SwitchStep::LostItemCharges),
    ("SIP2SortBinMapping", SwitchStep::SortBins),
    ("SpecifyDueDate", SwitchStep::StaffAccounts),
    ("item-level_itypes", SwitchStep::RecordTypes),
];

/// What became of one preference that differs from Koha's default, with its reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PreferenceFate {
    /// Applied: written to this field of `elzevir.toml`.
    Field(String),
    /// Applied: read by this step of the switch.
    Step(SwitchStep),
    /// Applied: saved as this policy choice, by its key (policy-choices.md, item 22).
    Choice(String),
    /// Stored without effect: written to this field turned off, for the library to decide
    /// (koha-preferences.md, item 4a).
    TurnedOff(String),
    /// Stored without effect: its field or its planned choice does not exist yet.
    NoFieldYet,
    /// Stored without effect: it becomes the default of a circulation rule.
    BecomesRule,
    /// Stored without effect: a module this version does not have.
    LaterModule,
    /// Stored without effect: where it goes is still to be decided.
    ToDecide,
    /// Not brought: a password or a key, whose value is never written.
    Secret,
    /// Not brought: this field does not take the value.
    FieldRefuses(String),
    /// Not brought whole: no rule of Elzevir says these columns of Koha's items; the
    /// others came (opac-visibility.md, item 23).
    ColumnsLeft(Vec<String>),
    /// Not brought: its text is not what Koha's own reader could use.
    Unreadable,
    /// Not brought: Koha 26.05 has no preference of this name.
    NotInVersion,
    /// Not brought: Elzevir behaves one fixed way.
    Fixed,
    /// Not brought: Elzevir's interface does it its own way.
    Interface,
    /// Not brought: the platform takes care of it.
    Platform,
    /// Not brought: the library authorizes a computer for it (self-service.md, item 17).
    AddStation,
}

impl PreferenceFate {
    /// The list the preference is in.
    #[must_use]
    pub const fn outcome(&self) -> Outcome {
        match self {
            Self::Field(_) | Self::Step(_) | Self::Choice(_) => Outcome::Applied,
            Self::TurnedOff(_)
            | Self::NoFieldYet
            | Self::BecomesRule
            | Self::LaterModule
            | Self::ToDecide => Outcome::StoredWithoutEffect,
            Self::Secret
            | Self::FieldRefuses(_)
            | Self::ColumnsLeft(_)
            | Self::Unreadable
            | Self::NotInVersion
            | Self::Fixed
            | Self::Interface
            | Self::Platform
            | Self::AddStation => Outcome::NotBrought,
        }
    }

    /// The fate of a preference no field took and that differs from Koha's default:
    /// `None` is a name Koha 26.05 does not have (item 10).
    #[must_use]
    pub fn left(syspref: Option<&KohaSyspref>) -> Self {
        let Some(syspref) = syspref else {
            return Self::NotInVersion;
        };
        if syspref.secret {
            return Self::Secret;
        }
        if let Some(field) = syspref.field {
            return Self::FieldRefuses(field.to_owned());
        }
        // Both are off in a new Koha, so one that is left here is on.
        if matches!(syspref.name, "WebBasedSelfCheck" | "SelfCheckInModule") {
            return Self::AddStation;
        }
        match syspref.destination {
            SysprefDestination::Config => Self::NoFieldYet,
            SysprefDestination::Rule => Self::BecomesRule,
            SysprefDestination::OutsideVersion => Self::LaterModule,
            // The switch saves every policy choice it reads, so none should be left here.
            SysprefDestination::ToDecide | SysprefDestination::Choice => Self::ToDecide,
            SysprefDestination::Fixed => Self::Fixed,
            SysprefDestination::Interface => Self::Interface,
            SysprefDestination::Platform => Self::Platform,
        }
    }
}

/// One preference in the report, by name only (koha-preferences.md, item 11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreferenceLine {
    /// The name, as written in the dump.
    pub name: String,
    /// What became of it.
    pub fate: PreferenceFate,
}

/// What became of one Koha circulation rule (koha-cutover.md, item 11a).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleFate {
    /// Applied: a kind that decides.
    Decides,
    /// Applied: the note of a rule line.
    Note,
    /// Applied: a suspension that also covers loans by the hour, which never suspend here
    /// (docs/specs/circulation/suspension.md, item 2a).
    SuspendsByTheDay,
    /// Stored without effect: a suspension of loans by the hour only.
    NeverSuspends,
    /// Stored without effect: a limit of loans of an item type that counted the types under
    /// it, and that no Item has itself (koha-cutover.md, item 7g).
    SummedTypes,
    /// Stored without effect: a kind marked "stored, no effect yet".
    Pending(PendingRule),
    /// Stored without effect: a kind of a module this version does not have.
    Hidden(AbsentModule),
    /// Not brought, for this reason.
    Left(RuleLeftover),
}

impl RuleFate {
    /// The list the rule is in.
    #[must_use]
    pub const fn outcome(self) -> Outcome {
        match self {
            Self::Decides | Self::Note | Self::SuspendsByTheDay => Outcome::Applied,
            Self::NeverSuspends | Self::SummedTypes | Self::Pending(_) | Self::Hidden(_) => {
                Outcome::StoredWithoutEffect
            }
            Self::Left(_) => Outcome::NotBrought,
        }
    }
}

/// One Koha circulation rule in the report. A rule left out while the dump was read has
/// only its `id`: its other columns are not kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleLine {
    /// `id`.
    pub id: u64,
    /// The rule as Koha had it, when it was read.
    pub rule: Option<KohaRule>,
    /// What became of it.
    pub fate: RuleFate,
}

/// The whole report of one switch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchReport {
    /// The preferences that differ from Koha's default, sorted by name.
    pub preferences: Vec<PreferenceLine>,
    /// The circulation rules, sorted by `id`.
    pub rules: Vec<RuleLine>,
    /// What changes for patrons and Items, with how many (koha-cutover.md, item 11c). A
    /// report recorded before it existed has none.
    #[serde(default)]
    pub notices: Vec<notices::SwitchNotice>,
    /// How the switch started (before-the-switch.md, item 18).
    #[serde(default)]
    pub start: preview::SwitchStart,
}

/// One line of a list, preference or rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportLine<'a> {
    /// A preference.
    Preference(&'a PreferenceLine),
    /// A circulation rule.
    Rule(&'a RuleLine),
}

impl SwitchReport {
    /// The lines of one list: preferences by name, then rules by `id`.
    pub fn lines(&self, outcome: Outcome) -> impl Iterator<Item = ReportLine<'_>> {
        let preferences = self
            .preferences
            .iter()
            .filter(move |line| line.fate.outcome() == outcome)
            .map(ReportLine::Preference);
        let rules = self
            .rules
            .iter()
            .filter(move |line| line.fate.outcome() == outcome)
            .map(ReportLine::Rule);
        preferences.chain(rules)
    }

    /// How many lines each list has, in the order of [`Outcome::ALL`].
    #[must_use]
    pub fn counts(&self) -> [usize; 3] {
        Outcome::ALL.map(|outcome| self.lines(outcome).count())
    }

    /// Marks as applied the preferences a step of the switch reads, which
    /// `import-koha-prefs` alone leaves in `[koha_legacy]` (koha-preferences.md, item 10).
    /// `hiding` says how much of `OpacHiddenItems` becomes rules (opac-visibility.md,
    /// item 23).
    pub fn read_by_the_switch(&mut self, hiding: &KohaHiding, plan: &KohaPlan) {
        let resolver =
            (self.preferences.iter()).any(|line| line.name.eq_ignore_ascii_case("OPACShowOpenURL"));
        for line in &mut self.preferences {
            let refused = matches!(&line.fate, PreferenceFate::FieldRefuses(field)
                if (crate::koha_languages::FIELDS.iter())
                    .chain(&crate::koha_public_pages::FIELDS)
                    .any(|(_, known)| known == field));
            // The address and the words of a resolver Koha did not show bring nothing.
            let unused = !resolver
                && ["OpenURLResolverURL", "OpenURLText"]
                    .iter()
                    .any(|name| line.name.eq_ignore_ascii_case(name));
            if refused || unused || line.fate.outcome() == Outcome::Applied {
                continue;
            }
            // A fee left out of the rules must not appear as applied in preferences.
            if line
                .name
                .eq_ignore_ascii_case("ExpireReservesMaxPickUpDelayCharge")
                && plan
                    .oversized_fees
                    .iter()
                    .any(|rule| rule.name == RuleKind::ExpireReservesCharge.koha_name())
            {
                line.fate = PreferenceFate::FieldRefuses(
                    RuleKind::ExpireReservesCharge.koha_name().to_owned(),
                );
                continue;
            }
            if line.name.eq_ignore_ascii_case("OpacHiddenItems") {
                line.fate = hiding.fate();
            }
            if let Some((_, step)) = READ_BY_THE_SWITCH
                .iter()
                .find(|(name, _)| line.name.eq_ignore_ascii_case(name))
            {
                line.fate = PreferenceFate::Step(*step);
            }
        }
    }

    /// Adds the circulation rules: those read and offered to the writer, those the reading
    /// left out and those the writer left out (koha-cutover.md, items 7a and 11a).
    pub fn add_rules(&mut self, plan: &KohaPlan, left_at_writing: &[(u64, RuleLeftover)]) {
        let left_out = |rule: &KohaRule| left_at_writing.iter().find(|(id, _)| *id == rule.id);
        let suspensions =
            suspension_fates(plan.rules.iter().filter(|rule| left_out(rule).is_none()));
        let mut lines: Vec<RuleLine> = plan
            .rules
            .iter()
            .map(|rule| {
                let written = || {
                    if plan.differences.summed_rules.contains(&rule.id) {
                        return RuleFate::SummedTypes;
                    }
                    let suspends = suspensions.iter().find(|(id, _)| *id == rule.id);
                    suspends.map_or_else(|| kind_fate(&rule.name), |(_, fate)| *fate)
                };
                let fate = left_out(rule).map_or_else(written, |(_, why)| RuleFate::Left(*why));
                RuleLine {
                    id: rule.id,
                    rule: Some(rule.clone()),
                    fate,
                }
            })
            .collect();
        lines.extend(plan.fines_off.iter().map(|rule| RuleLine {
            id: rule.id,
            rule: Some(rule.clone()),
            fate: RuleFate::Left(RuleLeftover::FinesOff),
        }));
        lines.extend(plan.oversized_fees.iter().map(|rule| RuleLine {
            id: rule.id,
            rule: Some(rule.clone()),
            fate: RuleFate::Left(RuleLeftover::AmountOutOfRange),
        }));
        lines.extend(plan.rules_left.iter().map(|(id, why)| RuleLine {
            id: *id,
            rule: None,
            fate: RuleFate::Left(*why),
        }));
        lines.sort_by_key(|line| line.id);
        self.rules = lines;
    }
}

/// The latest report the audit log keeps (koha-cutover.md, item 11a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedSwitch {
    /// When the switch recorded it, `YYYY-MM-DDTHH:MM:SSZ` in UTC.
    pub at: Option<String>,
    /// The staff login that ran it; `None` from the command line.
    pub actor: Option<String>,
    /// The three lists.
    pub report: SwitchReport,
}

/// The report could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("cannot read the switch report: {0}")]
pub struct SwitchReportError(pub String);

/// Reads the switch report back (koha-cutover.md, item 11a).
pub trait SwitchReportReader: Send + Sync {
    /// The latest report recorded, if a switch from Koha wrote this library.
    ///
    /// # Errors
    /// The storage failed, or the recorded entry is not a report.
    fn latest_switch_report(&self) -> Result<Option<RecordedSwitch>, SwitchReportError>;
}

/// The suspension rules among `written` that do nothing for some loan, or for any, because it is
/// by the hour (docs/specs/circulation/suspension.md, item 2a), by `id`.
fn suspension_fates<'a>(written: impl Iterator<Item = &'a KohaRule>) -> Vec<(u64, RuleFate)> {
    // The rules resolve by numbers; here a code's is its place in the list of its kind.
    let (mut branches, mut categories, mut types) = (Vec::new(), Vec::new(), Vec::new());
    let mut rules = Vec::new();
    for rule in written {
        let Some(kind @ (RuleKind::Finedays | RuleKind::Lengthunit)) =
            RuleKind::from_koha_name(&rule.name)
        else {
            continue;
        };
        let scope = RuleScopeKey {
            branch: place(&mut branches, rule.branch.as_deref()).map(BranchId),
            category: place(&mut categories, rule.category.as_deref()).map(PatronCategoryId),
            policy: place(&mut types, rule.item_type.as_deref()).map(PolicyId),
        };
        let value = rule.value.clone();
        rules.push((rule.id, CirculationRule { kind, scope, value }));
    }
    let (ids, rules): (Vec<u64>, Vec<CirculationRule>) = rules.into_iter().unzip();
    ids.into_iter()
        .zip(&rules)
        .filter(|(_, rule)| rule.kind == RuleKind::Finedays)
        .filter_map(|(id, rule)| match suspension_reach(&rules, rule) {
            SuspensionReach::AsWritten => None,
            SuspensionReach::NotByTheHour => Some((id, RuleFate::SuspendsByTheDay)),
            SuspensionReach::NoLoan => Some((id, RuleFate::NeverSuspends)),
        })
        .collect()
}

/// The place of `code` in `codes`, where it is put when it is new.
fn place<'a>(codes: &mut Vec<&'a str>, code: Option<&'a str>) -> Option<i64> {
    let code = code?;
    let known = codes.iter().position(|known| *known == code);
    let place = known.unwrap_or_else(|| {
        codes.push(code);
        codes.len() - 1
    });
    i64::try_from(place).ok()
}

/// The fate of a rule written, by the declared effect of its kind (rules.md, items 16 to
/// 19). A name with no kind cannot reach here: reading leaves it out as unknown.
fn kind_fate(name: &str) -> RuleFate {
    match RuleKind::from_koha_name(name).map(rule_effect) {
        Some(RuleEffect::Decides) => RuleFate::Decides,
        Some(RuleEffect::Note) => RuleFate::Note,
        Some(RuleEffect::StoredWithoutEffect(pending)) => RuleFate::Pending(pending),
        Some(RuleEffect::Hidden(module)) => RuleFate::Hidden(module),
        None => RuleFate::Left(RuleLeftover::UnknownKind),
    }
}

#[cfg(test)]
mod tests;
