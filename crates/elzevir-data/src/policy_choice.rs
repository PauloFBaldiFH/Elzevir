// SPDX-License-Identifier: GPL-3.0-or-later
//! The types of the choice registry (ADR 0021, item 6;
//! docs/specs/operations/policy-choices.md).
//!
//! A policy choice is a value that changes the result of an operation and that the library,
//! not the server operator, decides. The registry, `data/elzevir/policy-choices.json`,
//! declares each one; `cargo xtask codegen` turns it into one enumeration per domain
//! ([`ChoiceKey`] for circulation, the OPAC and the staff, [`CatalogChoiceKey`] for the catalog) and its
//! [`ChoiceInfo`]. These types are written by hand; the table is generated.

use crate::RuleScope;
pub use crate::generated::policy_choices::{CatalogChoiceKey, ChoiceKey};

/// What a stored value does in this version, for circulation rules and policy choices
/// alike (decision D3 of the v7.5 audit: values are kept whatever the effect).
///
/// `P` says why a value has no effect yet and `M` names the module a hidden value belongs
/// to: circulation rules use their own reasons, policy choices name the roadmap item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclaredEffect<P, M> {
    /// The value changes the result of an operation.
    Decides,
    /// Text shown with the value: it decides nothing and promises nothing.
    Note,
    /// A legitimate value kept but not applied yet.
    StoredWithoutEffect(P),
    /// A value of a module this version does not have: kept, not shown, not editable.
    Hidden(M),
}

/// The declared effect of a policy choice. A choice without effect names the roadmap item
/// that gives it one, or that brings its module, such as `W2-20`.
pub type ChoiceEffect = DeclaredEffect<&'static str, &'static str>;

/// The domain a choice belongs to, which is the settings row that stores it (ADR 0021,
/// item 4). Later groups add their domains with their rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChoiceDomain {
    /// Circulation: the row `circulation_settings`.
    Circulation,
    /// The catalog: the row `catalog_settings`.
    Catalog,
    /// The OPAC and the patron's account in it: the row `opac_account_settings`.
    Opac,
    /// The staff accounts: the row `staff_settings`.
    Staff,
    /// The technical services, such as acquisitions: the row `technical_settings`.
    Technical,
}

/// The type of a choice's value, with the value Koha installs.
///
/// The type decides the column's `CHECK`, the validation and the screen's control. Every
/// value the Koha preference accepts has a value of the type (ADR 0021, item 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceType {
    /// Yes or no; Koha's `YesNo` preferences, stored as `0` and `1`.
    Boolean {
        /// The value of a new Koha installation.
        koha_default: bool,
    },
    /// An amount of money above which something stops, or no limit at all; Koha's amount
    /// preferences, where empty and zero both mean no limit. Stored in cents: `0` is the
    /// library's explicit "no limit", any other value the amount.
    MoneyLimit {
        /// The value of a new Koha installation, in cents; `None` is no limit.
        koha_default_cents: Option<i64>,
    },
    /// One of a closed list of values; Koha's `Choice` preferences, stored as the value's
    /// name, which is Koha's.
    Options {
        /// Every value, in the order the screen offers them.
        values: &'static [&'static str],
        /// The value of a new Koha installation.
        koha_default: &'static str,
    },
    /// A whole number of something, such as days or holds; Koha's `integer` preferences,
    /// where empty is read as 0. Stored as the number.
    WholeNumber {
        /// The value of a new Koha installation, empty read as 0.
        koha_default: u32,
    },
    /// Any of a closed list of values; Koha's `multiple` preferences, stored as the
    /// values' names joined by commas, in the list's order.
    OptionSet {
        /// Every value, in the order the screen offers them; at most 24.
        values: &'static [&'static str],
        /// The values of a new Koha installation.
        koha_default: &'static [&'static str],
    },
    /// A text the library writes, in a form the server reads; Koha's free preferences.
    /// Stored as the text, and empty when the library says nothing there.
    Text {
        /// What the text says, which decides how it is read.
        format: TextFormat,
        /// The value of a new Koha installation.
        koha_default: &'static str,
    },
}

/// What a text choice says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFormat {
    /// Addresses of the computers of a network, each whole, with its fixed bits, or its first
    /// numbers.
    Networks,
    /// The code an organization signs its records with.
    OrganizationCode,
    /// One e-mail address.
    Email,
    /// Sentences of the library's own, in one or more lines.
    Paragraph,
    /// What somebody chooses one of, one in each line.
    Lines,
    /// Names of servers of the library, reached by `https`.
    Sites,
    /// The tag of a MARC field with subfields.
    MarcField,
    /// The address of a page about a term, with `{TERM}` where its name goes.
    TermPage,
}

impl ChoiceType {
    /// The factory value as text, the same in every version while the value is the same:
    /// `1` or `0`, cents or nothing for no limit, the value's name, the number, or the
    /// names joined by commas. A text is itself.
    #[must_use]
    pub fn factory_text(self) -> String {
        match self {
            Self::Boolean { koha_default } => u8::from(koha_default).to_string(),
            Self::MoneyLimit { koha_default_cents } => {
                koha_default_cents.map_or_else(String::new, |cents| cents.to_string())
            }
            Self::Options { koha_default, .. } | Self::Text { koha_default, .. } => {
                koha_default.to_owned()
            }
            Self::WholeNumber { koha_default } => koha_default.to_string(),
            Self::OptionSet { koha_default, .. } => koha_default.join(","),
        }
    }
}

/// Reads a Koha amount preference as Koha uses it: Perl reads the text in a boolean
/// context first, where only empty and `0` are false, so those two mean no limit (`None`);
/// any other number is a limit, read to the cent with a third decimal rounded half up, so
/// `0.00` is a limit of zero (`Some(0)`). A comma stands for the point, as a library whose
/// language writes `20,00` typed it; Perl stops at the comma and reads 20. `Err` for a value a
/// library would not mean as an amount, such as a negative one or text, which the switch
/// reports as not brought.
///
/// # Errors
/// The text, when it is not an amount.
pub fn koha_amount(text: &str) -> Result<Option<i64>, &str> {
    if text.is_empty() || text == "0" {
        return Ok(None);
    }
    let trimmed = text.trim();
    let (whole, fraction) = trimmed.split_once(['.', ',']).unwrap_or((trimmed, ""));
    let digits = |part: &str| part.chars().all(|c| c.is_ascii_digit());
    if whole.len() > 12
        || !digits(whole)
        || !digits(fraction)
        || (whole.is_empty() && fraction.is_empty())
    {
        return Err(text);
    }
    let units: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().map_err(|_| text)?
    };
    let mut tenths = fraction.bytes().map(|b| i64::from(b - b'0'));
    let cents = tenths.next().unwrap_or(0) * 10 + tenths.next().unwrap_or(0);
    let round_up = i64::from(tenths.next().unwrap_or(0) >= 5);
    Ok(Some(units * 100 + cents + round_up))
}

/// Reads Koha's `timeout` in whole minutes, rounded up: seconds, or days with `d` and hours
/// with `h` after the number; empty and `0` are ten minutes. `None` for any other text,
/// which Koha reads as ten minutes with a warning and the switch reports as not brought.
///
/// Koha: `C4::Auth::_timeout_syspref`.
#[must_use]
pub fn koha_minutes(text: &str) -> Option<u32> {
    if text.is_empty() || text == "0" {
        return Some(10);
    }
    let (number, minutes) = match text.strip_suffix(['d', 'D']) {
        Some(days) => (days, 24 * 60),
        None => match text.strip_suffix(['h', 'H']) {
            Some(hours) => (hours, 60),
            None => (text, 0),
        },
    };
    if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let number: u32 = number.parse().ok()?;
    if minutes == 0 {
        Some(number.div_ceil(60))
    } else {
        number.checked_mul(minutes)
    }
}

/// When a saved value takes effect, for the screen to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// The next operations; what was already recorded does not change.
    NextOperations,
}

/// Whether changing the choice needs a reason and an impact preview (ADR 0021, item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sensitivity {
    /// No reason required.
    Ordinary,
    /// The choice moves money: a reason and an impact preview are required.
    Money,
    /// The choice blocks patrons: a reason and an impact preview are required.
    PatronBlock,
}

/// The staff permission that may change a choice
/// (docs/specs/operations/staff-profiles.md, items 41 and 43d).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoicePermission {
    /// The circulation policy.
    CirculationPolicy,
    /// The policy of money and patron blocks.
    MoneyPolicy,
    /// The privacy policy.
    PrivacyPolicy,
    /// The policy of the catalog.
    CatalogPolicy,
    /// The administration of the system, for what guards the accounts that hold it.
    System,
}

/// A channel through which an operation reaches the library's policy (ADR 0021, item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Channel {
    /// The staff desk.
    Desk,
    /// The patron's account in the OPAC.
    Opac,
    /// The REST API at `/api/v1`.
    Api,
    /// SIP2 terminals: self-check and automated returns.
    Sip2,
    /// The periodic run: automatic renewal, fines and notices.
    PeriodicRun,
    /// The staff screens of the catalog.
    Catalog,
    /// The OAI-PMH server, where other catalogs harvest this one.
    Harvest,
}

/// Everything the registry declares about one choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChoiceInfo {
    /// The stable key, `domain.group.name`, used in code, audit entries and migration.
    pub key: &'static str,
    /// The domain, which is the settings row that stores the choice.
    pub domain: ChoiceDomain,
    /// The column of that row, which is the key's last part.
    pub column: &'static str,
    /// The type of the value, with Koha's default.
    pub value: ChoiceType,
    /// The levels allowed an exception (branch, patron category); empty for most choices
    /// (ADR 0021, item 5).
    pub exceptions: &'static [RuleScope],
    /// The Koha preferences the choice comes from; empty when [`Self::koha_job`] says it, or
    /// [`Self::no_koha_origin`] why there is none.
    pub koha_origin: &'static [&'static str],
    /// The option of a Koha scheduled job the choice comes from, when it is no preference.
    pub koha_job: Option<&'static str>,
    /// Fluent ID of the reason why Koha has no preference for the choice, whose default is
    /// then Elzevir's own (docs/specs/operations/policy-choices.md, item 32).
    pub no_koha_origin: Option<&'static str>,
    /// What the value does in this version.
    pub effect: ChoiceEffect,
    /// When a saved value takes effect.
    pub moment: Moment,
    /// Fluent ID of the group the screen shows the choice in.
    pub group: &'static str,
    /// Fluent ID of the question the choice answers.
    pub question: &'static str,
    /// Fluent ID of the words that find the choice in the task search.
    pub search_words: &'static str,
    /// The staff permission that may change it.
    pub permission: ChoicePermission,
    /// Whether a change needs a reason and an impact preview.
    pub sensitivity: Sensitivity,
    /// The channels whose operations the value decides.
    pub consumers: &'static [Channel],
}

impl ChoiceKey {
    /// The stable key, such as `circulation.due_date.return_before_expiry`.
    #[must_use]
    pub const fn key(self) -> &'static str {
        self.info().key
    }
}

impl CatalogChoiceKey {
    /// The stable key, such as `catalog.bin.bin_days`.
    #[must_use]
    pub const fn key(self) -> &'static str {
        self.info().key
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The catalog's choices are of the catalog's row, and the others of the rows that the
    /// page of the policy choices shows.
    #[test]
    fn each_enumeration_holds_the_choices_of_its_domain() {
        for choice in CatalogChoiceKey::ALL {
            assert_eq!(CatalogChoiceKey::from_key(choice.key()), Some(choice));
            assert_eq!(ChoiceKey::from_key(choice.key()), None);
            assert_eq!(choice.info().domain, ChoiceDomain::Catalog);
        }
        for choice in ChoiceKey::ALL {
            assert_ne!(choice.info().domain, ChoiceDomain::Catalog);
        }
    }

    /// Koha's names of an option set that are no option here.
    const NO_OPTION: [&str; 7] = [
        "surname",
        "cardnumber",
        "streetnumber",
        "city",
        "state",
        "zipcode",
        "country",
    ];

    #[test]
    fn a_time_is_read_as_koha_reads_it() {
        for (text, minutes) in [
            ("1d", Some(1440)),
            ("2D", Some(2880)),
            ("8h", Some(480)),
            ("600", Some(10)),
            ("90", Some(2)),
            ("", Some(10)),
            ("0", Some(10)),
            ("d", None),
            ("1 day", None),
            ("-5", None),
            ("9999999d", None),
        ] {
            assert_eq!(koha_minutes(text), minutes, "{text:?}");
        }
    }

    #[test]
    fn every_key_round_trips_and_names_its_column() {
        for choice in ChoiceKey::ALL {
            assert_eq!(ChoiceKey::from_key(choice.key()), Some(choice));
            assert!(
                choice
                    .key()
                    .ends_with(&format!(".{}", choice.info().column))
            );
        }
        assert_eq!(ChoiceKey::from_key("circulation.due_date"), None);
        assert_eq!(ChoiceKey::from_key(""), None);
    }

    /// A change that needs a reason, because it moves money or blocks patrons, needs the
    /// permission for them as well, and no other change does.
    #[test]
    fn money_and_blocks_need_their_own_permission() {
        for choice in ChoiceKey::ALL {
            let info = choice.info();
            assert_eq!(
                info.permission == ChoicePermission::MoneyPolicy,
                info.sensitivity != Sensitivity::Ordinary,
                "{}",
                choice.key()
            );
        }
        for choice in CatalogChoiceKey::ALL {
            assert_eq!(choice.info().permission, ChoicePermission::CatalogPolicy);
        }
    }

    #[test]
    fn keys_are_unique_and_sorted() {
        let keys: Vec<_> = ChoiceKey::ALL.iter().map(|choice| choice.key()).collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(keys, sorted);
    }

    /// Every Koha origin is a preference of the pinned inventory, and the registry's
    /// default is the value a new Koha installation has. A choice without an origin says why.
    #[test]
    fn origins_are_koha_preferences_with_the_same_default() {
        for choice in ChoiceKey::ALL {
            assert_eq!(
                choice.info().koha_origin.is_empty(),
                choice.info().koha_job.is_some() || choice.info().no_koha_origin.is_some(),
                "{}",
                choice.key()
            );
            for name in choice.info().koha_origin {
                let preference = crate::koha_syspref(name).unwrap();
                match choice.info().value {
                    // Koha lists the fields; the barcode, the one it installs, is always
                    // unique here (`koha_defaults`, quality-rules.md, item 34).
                    ChoiceType::Boolean { koha_default } if *name == "UniqueItemFields" => {
                        assert!(!koha_default, "{}", choice.key());
                    }
                    ChoiceType::Boolean { koha_default } => assert_eq!(
                        preference.default,
                        if koha_default { "1" } else { "0" },
                        "{}",
                        choice.key()
                    ),
                    ChoiceType::MoneyLimit { koha_default_cents } => assert_eq!(
                        koha_amount(preference.default),
                        Ok(koha_default_cents),
                        "{}",
                        choice.key()
                    ),
                    // Koha installs an English sentence for its own layout of the order, where
                    // empty is no sentence (`koha_defaults`, orders.md, item 9).
                    ChoiceType::Text { koha_default, .. } if *name == "1PageOrderPDFText" => {
                        assert_eq!(koha_default, "", "{}", choice.key());
                    }
                    ChoiceType::Text { koha_default, .. } => {
                        assert_eq!(preference.default, koha_default, "{}", choice.key());
                    }
                    ChoiceType::Options {
                        values,
                        koha_default,
                    } => {
                        // One choice for several preferences has names of its own: `xtask` checks
                        // Koha's text of each, and the switch's reader that they give this.
                        // Koha may also install an empty value that the registry names, which
                        // the code generator checks (`koha_empty`), or a "no" (`0`) that is one
                        // of the names (`koha_off`).
                        // Koha names a notice's layout where the choice says what it shows
                        // (`koha_defaults`).
                        let one = choice.info().koha_origin.len() == 1
                            && choice.key() != "technical.printing.order_columns";
                        let off = preference.default == "0" && !values.contains(&"0");
                        if one && !off && (!preference.default.is_empty() || values.contains(&"")) {
                            assert_eq!(preference.default, koha_default, "{}", choice.key());
                        }
                        assert!(values.contains(&koha_default), "{}", choice.key());
                    }
                    // Koha has a yes or no beside the number, off at first, which is zero here
                    // (`koha_defaults`, lgpd.md, item 69).
                    ChoiceType::WholeNumber { koha_default }
                        if choice.key() == "staff.interface.last_patrons" =>
                    {
                        assert_eq!(koha_default, 0);
                    }
                    ChoiceType::WholeNumber { koha_default } => assert_eq!(
                        preference.default.parse::<u32>().unwrap_or_else(|_| {
                            // Text that is no number is a time; empty is zero.
                            let time = Some(preference.default).filter(|text| !text.is_empty());
                            time.and_then(koha_minutes).unwrap_or(0)
                        }),
                        koha_default,
                        "{}",
                        choice.key()
                    ),
                    // Koha has codes for the formats, and this has names (`koha_defaults`,
                    // article-copies.md): its photocopy is the copy on paper.
                    ChoiceType::OptionSet { koha_default, .. }
                        if *name == "ArticleRequestsSupportedFormats" =>
                    {
                        assert_eq!(preference.default, "PHOTOCOPY");
                        assert_eq!(koha_default, ["paper"]);
                    }
                    ChoiceType::OptionSet {
                        values,
                        koha_default,
                    } => {
                        // One preference for each option: the code generator checks them
                        // (`koha_each`).
                        if choice.info().koha_origin.len() > 1 {
                            continue;
                        }
                        // Koha separates a set by commas or by bars. Its patron form also names
                        // two fields that are always required here, and the fields a dependent
                        // copies name the parts of the address, one field here: no options.
                        let (options, always): (Vec<&str>, Vec<&str>) = preference
                            .default
                            .split([',', '|'])
                            .filter(|value| !value.is_empty())
                            .partition(|value| values.contains(value));
                        assert_eq!(options, koha_default, "{}", choice.key());
                        assert!(
                            always.iter().all(|value| NO_OPTION.contains(value)),
                            "{}: {always:?}",
                            choice.key()
                        );
                        assert!(
                            koha_default.iter().all(|value| values.contains(value)),
                            "{}",
                            choice.key()
                        );
                    }
                }
            }
        }
    }

    /// The triage of Koha's preferences and the registry agree: a preference is a policy
    /// choice exactly when a choice names it as its origin (policy-choices.md, item 22).
    #[test]
    fn the_triage_names_every_origin_as_a_policy_choice() {
        use crate::{KOHA_SYSPREFS, SysprefDestination};
        let origins: Vec<&str> = ChoiceKey::ALL
            .iter()
            .map(|choice| choice.info())
            .chain(CatalogChoiceKey::ALL.iter().map(|choice| choice.info()))
            .flat_map(|info| info.koha_origin.iter().copied())
            .collect();
        for syspref in KOHA_SYSPREFS {
            assert_eq!(
                syspref.destination == SysprefDestination::Choice,
                origins.contains(&syspref.name),
                "{}",
                syspref.name
            );
        }
    }

    /// Exceptions by level are turned on choice by choice (ADR 0021, item 5; decision F-03).
    #[test]
    fn only_these_choices_allow_an_exception() {
        use crate::RuleScope::{Branch, PatronCategory};
        let allowed: Vec<_> = ChoiceKey::ALL
            .into_iter()
            .filter(|choice| !choice.info().exceptions.is_empty())
            .map(|choice| (choice, choice.info().exceptions))
            .collect();
        assert_eq!(
            allowed,
            [
                (ChoiceKey::ChargeFinesOnClosedDays, &[Branch][..]),
                (ChoiceKey::FinesCalendar, &[Branch]),
                (ChoiceKey::SuspensionsCalendar, &[Branch]),
                (ChoiceKey::CheckoutDebtLimit, &[Branch, PatronCategory]),
            ]
        );
    }

    /// Perl reads these preferences as true or false first: empty and `0` are no limit,
    /// and `0.00` is a limit of zero.
    #[test]
    fn koha_amounts_read_as_perl_compares_them() {
        assert_eq!(koha_amount(""), Ok(None));
        assert_eq!(koha_amount("0"), Ok(None));
        assert_eq!(koha_amount("0.00"), Ok(Some(0)));
        assert_eq!(koha_amount("00"), Ok(Some(0)));
        assert_eq!(koha_amount("5"), Ok(Some(500)));
        assert_eq!(koha_amount(" 100 "), Ok(Some(10_000)));
        assert_eq!(koha_amount("2.5"), Ok(Some(250)));
        assert_eq!(koha_amount(".75"), Ok(Some(75)));
        assert_eq!(koha_amount("0.005"), Ok(Some(1)));
        assert_eq!(koha_amount("-1"), Err("-1"));
        assert_eq!(koha_amount("5,00"), Ok(Some(500)));
        assert_eq!(koha_amount("0,00"), Ok(Some(0)));
        assert_eq!(koha_amount("20,5"), Ok(Some(2_050)));
        assert_eq!(koha_amount("1.234,50"), Err("1.234,50"));
        assert_eq!(koha_amount("R$ 20"), Err("R$ 20"));
        assert_eq!(koha_amount(","), Err(","));
        assert_eq!(koha_amount("."), Err("."));
        assert_eq!(koha_amount(" "), Err(" "));
        assert_eq!(koha_amount("1234567890123"), Err("1234567890123"));
    }

    #[test]
    fn return_before_expiry_is_declared_as_decision_d1_says() {
        let info = ChoiceKey::ReturnBeforeExpiry.info();
        assert_eq!(info.key, "circulation.due_date.return_before_expiry");
        assert_eq!(info.domain, ChoiceDomain::Circulation);
        assert_eq!(info.column, "return_before_expiry");
        assert_eq!(
            info.value,
            ChoiceType::Boolean {
                koha_default: false
            }
        );
        assert_eq!(info.koha_origin, ["ReturnBeforeExpiry"]);
        assert_eq!(info.effect, ChoiceEffect::Decides);
        assert_eq!(
            info.consumers,
            [
                Channel::Desk,
                Channel::Opac,
                Channel::Api,
                Channel::Sip2,
                Channel::PeriodicRun
            ]
        );
    }
}
