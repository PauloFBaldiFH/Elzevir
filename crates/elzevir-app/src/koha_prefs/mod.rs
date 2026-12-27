// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's system preferences as an `elzevir.toml`: the ones with a field go to it, the
//! others that differ from Koha's default go to `[koha_legacy]` for review
//! (docs/specs/migration/koha-preferences.md).

mod order_files;
mod toml_text;

use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;

use elzevir_data::{KOHA_SYSPREFS, KohaSyspref, koha_syspref};
use elzevir_domain::acquisitions::receipt::{ItemStatusChange, ReceiptItemStatuses};
use elzevir_domain::audience::YoungerThanAudience;
use elzevir_domain::notice_email::NoticeEmail;
use elzevir_domain::previous_loan::AskPreviousLoan;
use elzevir_domain::suggestion::FieldUse;
use toml_text::{legacy_entry, legacy_secret, legacy_unknown, toml_text};

use crate::cover_lookup::OutsideSource;
use crate::import::koha_sql::{self, DumpError, DumpProblem, MAX_DATABASE_DUMP_BYTES, Target};
use crate::koha_switch_report::{PreferenceFate, PreferenceLine};

/// Most rows read from `systempreferences`; Koha 26.05 has fewer than a thousand.
const MAX_PREFERENCES: usize = 10_000;

/// One row of `systempreferences`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaPreference {
    /// `variable`, as written in the dump.
    pub name: String,
    /// `value`, empty for `NULL`.
    pub value: String,
}

/// What the importer reads from a Koha dump.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrefsDump {
    /// The rows of `systempreferences`.
    pub preferences: Vec<KohaPreference>,
    /// `categories`, from the lowercase `categorycode` to the name the category gets in
    /// the Elzevir, when the dump has the table (item 4).
    pub categories: Option<BTreeMap<String, String>>,
    /// `branches`, from the lowercase `branchcode` to `branchname`, when the dump has
    /// the table.
    pub branches: Option<BTreeMap<String, String>>,
}

/// The kept columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Column {
    Variable,
    Value,
    Code,
    Name,
}

/// The tables read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Table {
    Preferences,
    Categories,
    Branches,
}

#[derive(Default)]
struct PreferencesTarget {
    dump: PrefsDump,
    /// Names already read, lowercase: the column does not tell case apart.
    seen: BTreeSet<String>,
    declared: bool,
}

/// The text of a cell, trimmed, `None` when empty or `NULL`.
fn cell_text(cell: Option<Vec<u8>>) -> Result<Option<String>, DumpProblem> {
    let Some(bytes) = cell else {
        return Ok(None);
    };
    let text = String::from_utf8(bytes)
        .map_err(|_| DumpProblem::Syntax("a system preference is not UTF-8"))?;
    let text = text.trim();
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

impl PreferencesTarget {
    fn preference(&mut self, cells: Vec<(Column, Option<Vec<u8>>)>) -> Result<(), DumpProblem> {
        if self.dump.preferences.len() == MAX_PREFERENCES {
            return Err(DumpProblem::Limit("system preferences"));
        }
        let mut name = None;
        let mut value = String::new();
        for (column, cell) in cells {
            let text = cell
                .map(String::from_utf8)
                .transpose()
                .map_err(|_| DumpProblem::Syntax("a system preference is not UTF-8"))?;
            match column {
                Column::Variable => name = text,
                Column::Value => value = text.unwrap_or_default(),
                Column::Code | Column::Name => {}
            }
        }
        let name = name
            .filter(|name| !name.is_empty())
            .ok_or(DumpProblem::Identifier("variable"))?;
        if !self.seen.insert(name.to_lowercase()) {
            return Err(DumpProblem::Duplicate("system preference"));
        }
        self.dump.preferences.push(KohaPreference { name, value });
        Ok(())
    }

    /// One row of `categories` or `branches`: its code and the name it gets.
    fn name(
        &mut self,
        table: Table,
        cells: Vec<(Column, Option<Vec<u8>>)>,
    ) -> Result<(), DumpProblem> {
        let mut code = None;
        let mut name = None;
        for (column, cell) in cells {
            match column {
                Column::Code => code = cell_text(cell)?,
                Column::Name => name = cell_text(cell)?,
                Column::Variable | Column::Value => {}
            }
        }
        let Some(code) = code else {
            return Ok(());
        };
        let (names, name) = if table == Table::Categories {
            let name = crate::koha_migration::category_name(name, &code);
            (&mut self.dump.categories, name)
        } else {
            let name = name.unwrap_or_else(|| code.clone());
            (&mut self.dump.branches, name)
        };
        let names = names.get_or_insert_default();
        if names.len() == MAX_PREFERENCES {
            return Err(DumpProblem::Limit("patron categories or branches"));
        }
        names.insert(code.to_lowercase(), name);
        Ok(())
    }
}

impl Target for PreferencesTarget {
    type Table = Table;
    type Column = Column;
    const WHOLE_DATABASE: bool = true;
    const MAX_BYTES: u64 = MAX_DATABASE_DUMP_BYTES;

    fn table(&mut self, name: &str, declared: bool) -> Result<Option<Table>, DumpProblem> {
        let table = match name {
            "systempreferences" => Table::Preferences,
            "categories" => Table::Categories,
            "branches" => Table::Branches,
            _ => return Ok(None),
        };
        if declared {
            match table {
                Table::Preferences => self.declared = true,
                Table::Categories => {
                    self.dump.categories.get_or_insert_default();
                }
                Table::Branches => {
                    self.dump.branches.get_or_insert_default();
                }
            }
        }
        Ok(Some(table))
    }

    fn column(&self, table: Table, name: &str) -> Option<Column> {
        match (table, name) {
            (Table::Preferences, "variable") => Some(Column::Variable),
            (Table::Preferences, "value") => Some(Column::Value),
            (Table::Categories, "categorycode") | (Table::Branches, "branchcode") => {
                Some(Column::Code)
            }
            (Table::Categories, "description") | (Table::Branches, "branchname") => {
                Some(Column::Name)
            }
            _ => None,
        }
    }

    fn has_keys(&self, table: Table, layout: &[Option<Column>]) -> bool {
        let key = if table == Table::Preferences {
            Column::Variable
        } else {
            Column::Code
        };
        layout.contains(&Some(key))
    }

    fn push(
        &mut self,
        table: Table,
        offset: u64,
        cells: Vec<(Column, Option<Vec<u8>>)>,
    ) -> Result<(), DumpError> {
        let done = if table == Table::Preferences {
            self.preference(cells)
        } else {
            self.name(table, cells)
        };
        done.map_err(|problem| DumpError { offset, problem })
    }

    fn finish(&self, _any: bool) -> Result<(), DumpProblem> {
        if self.declared {
            Ok(())
        } else {
            Err(DumpProblem::MissingPreferences)
        }
    }
}

/// Reads `systempreferences` from a Koha dump, the whole database or the table alone,
/// with `categories` and `branches` when it has them (items 1 and 2).
///
/// # Errors
/// A located, value-free grammar or budget failure, a repeated preference, or a dump
/// without the table.
pub fn read_preferences(input: impl BufRead) -> Result<PrefsDump, DumpError> {
    Ok(koha_sql::read(input, PreferencesTarget::default())?.dump)
}

/// What became of the preferences, by name only (item 8).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PrefsReport {
    /// Rows read.
    pub read: usize,
    /// Left out for holding Koha's default.
    pub at_default: usize,
    /// Written to a field: the preference and the field.
    pub placed: Vec<(String, &'static str)>,
    /// Koha 26.05 preferences in `[koha_legacy]`.
    pub legacy: Vec<String>,
    /// Preferences Koha 26.05 does not have, in `[koha_legacy]`.
    pub unknown: Vec<String>,
    /// Passwords and keys not at their default, not copied.
    pub secrets: Vec<String>,
    /// Whether `[oai]` was written turned off, to review and turn on.
    pub oai_to_review: bool,
    /// Whether `[opac]` has options Koha used e-mail for written turned off, to turn on
    /// once `[notices.email]` is set.
    pub opac_to_review: bool,
    /// Whether `[opac]` names Koha's codes, the dump lacking `categories` or `branches`.
    pub opac_codes: bool,
    /// Koha's `LibraryName` as the library's name (appearance.md, item 8).
    pub library_name: Option<crate::appearance::LibraryName>,
    /// Koha's `autoBarcode` as the catalog settings' format, `OFF` included; `None` when
    /// it is empty or not a Koha format (automatic-barcodes.md, item 20).
    pub auto_barcode: Option<elzevir_domain::barcode::AutoBarcode>,
    /// Koha's `NewItemsDefaultLocation`, a `LOC` code, when it is set (items.md, item 47).
    pub new_item_place: Option<String>,
    /// Koha's `OPACAcquisitionDetails` as the catalog's choice, when the dump has it
    /// (docs/specs/acquisitions/orders.md, item 24a).
    pub opac_on_order: Option<bool>,
    /// Who may report a mistake in a record, from Koha's `OpacCatalogConcerns`, when the dump
    /// has it (docs/specs/opac/record-reports.md, item 18).
    pub record_reports: Option<crate::record_reports::WhoReports>,
    /// Who may report a problem in a page, from Koha's `OPACReportProblem`, when the dump has
    /// it (docs/specs/opac/page-problems.md, item 17).
    pub page_problems: Option<crate::record_reports::WhoReports>,
    /// Whether the OPAC has the page of the most used titles, from Koha's `OpacTopissue`,
    /// when the dump has it (docs/specs/opac/showcases-of-use.md, item 11).
    pub popular_titles: Option<bool>,
    /// The next shelf, from Koha's `OPACShelfBrowser` and the three `ShelfBrowserUses…`, when
    /// the dump has the first (docs/specs/opac/next-shelf.md, item 8).
    pub next_shelf: Option<crate::next_shelf::NextShelf>,
    /// Whether the OPAC lists a visitor's searches, from Koha's `EnableOpacSearchHistory`,
    /// when the dump has it (docs/specs/opac/own-searches.md, item 8).
    pub own_searches: Option<bool>,
    /// Koha's `OPACNoResultsFound`, the HTML shown under a search that found nothing, when
    /// it is set (docs/specs/opac/searches-without-result.md, item 26).
    pub no_results: Option<String>,
    /// Koha's page for who signed in or is in the library, when it has a text
    /// (docs/specs/opac/restricted-pages.md, item 10).
    pub restricted_page: Option<crate::koha_migration::KohaRestrictedPage>,
    /// The languages of Koha's OPAC and its forms of dates, times and amounts
    /// (docs/specs/opac/language.md, items 22 to 24).
    pub languages: crate::koha_languages::KohaLanguages,
    /// What search engines and the link resolver were told
    /// (docs/specs/opac/found-by-search-engines.md, item 19).
    pub public_pages: crate::koha_public_pages::KohaPublicPages,
    /// The style, script and icon preferences set in Koha, which are not carried over
    /// (appearance.md, item 9).
    pub appearance_review: Vec<&'static str>,
    /// How many outside cover sources `[covers] sources` lists, when it is written; `0`
    /// when Koha had none on, which turns lookups off (covers.md, item 28).
    pub cover_sources: Option<usize>,
    /// Koha's list preferences Elzevir does not follow, to tell the library
    /// (lists.md, item 37).
    pub lists_review: Vec<ListReview>,
    /// Every preference that differs from Koha's default, in one of the three lists, by
    /// name (items 10 to 12).
    pub lines: Vec<PreferenceLine>,
    /// What Koha hid from the public, which `switch-from-koha` turns into rules
    /// (docs/specs/catalog/opac-visibility.md, item 22).
    pub hiding: crate::koha_opac_rules::KohaHiding,
    /// Whether the overlay rules were in force (`MARCOverlayRules`); `None` when the dump does
    /// not say.
    pub overlays: Option<bool>,
    /// The policy choices of the registry whose Koha preference the dump has, with the
    /// value Koha applied, default included, for the switch to save
    /// (docs/specs/operations/policy-choices.md, item 22).
    pub policy_choices: Vec<(
        crate::circulation_settings::Choice,
        crate::circulation_settings::ChoiceValue,
    )>,
}

impl PrefsReport {
    /// Adds what an import that replaces a record keeps, which Koha has in a table of its
    /// own: `rules`, or nothing kept when `MARCOverlayRules` left them out of force
    /// (docs/specs/catalog/record-matching.md, item 25).
    pub fn keep_fields(&mut self, rules: Option<elzevir_domain::overlay::OverlayRules>) {
        use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue, OptionSet};
        let Some(in_force) = self.overlays else {
            return;
        };
        let rules = rules.filter(|_| in_force).unwrap_or_default();
        for (key, groups) in [
            (ChoiceKey::ImportProtected, rules.protected),
            (ChoiceKey::ImportFills, rules.fills),
            (ChoiceKey::ImportJoins, rules.joins),
            (ChoiceKey::ImportKeepsMissing, rules.keeps_missing),
        ] {
            if let Some(set) = OptionSet::of(groups.names()) {
                self.policy_choices
                    .push((Choice(key), ChoiceValue::OptionSet(set)));
            }
        }
    }

    /// Adds the types of credit Koha numbered, a mark of each type and no preference, when
    /// that Koha numbered credits at all (docs/specs/circulation/receipts.md, item 12). One
    /// that numbered none leaves the types to be chosen with the way.
    pub fn number_credits(&mut self, marked: Option<&[elzevir_domain::account::CreditType]>) {
        use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue, OptionSet};
        use elzevir_domain::receipt_number::ReceiptNumbering;
        let numbers = self.policy_choices.iter().any(|(choice, value)| {
            choice.0 == ChoiceKey::ReceiptNumbering
                && matches!(value, ChoiceValue::Option(way)
                            if way.0 != ReceiptNumbering::Line.koha_name())
        });
        let set = marked
            .filter(|_| numbers)
            .and_then(|marked| OptionSet::of(marked.iter().map(|kind| kind.code())));
        if let Some(set) = set {
            self.policy_choices.push((
                Choice(ChoiceKey::NumberedCredits),
                ChoiceValue::OptionSet(set),
            ));
        }
    }
}

/// A Koha list preference the switch reports without writing a setting
/// (docs/specs/opac/lists.md, item 37).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListReview {
    /// `OpacAllowSharingPrivateLists` was on, but `OPACBaseURL` is no address invitation
    /// links can point at, so the OPAC does not offer it yet.
    SharingWithoutAddress,
    /// `OpacAllowPublicListCreation` was on: patron lists are private here (item 16).
    PatronPublicLists,
    /// `ListOwnershipUponPatronDeletion` was not `delete`: anonymizing deletes a patron's
    /// lists here (item 27).
    OwnershipPassed,
    /// `virtualshelves` was off: lists are always on here.
    ListsOff,
}

/// The `elzevir.toml` text and its report.
#[derive(Debug)]
pub struct PrefsConfig {
    /// The configuration, as TOML.
    pub toml: String,
    /// What went where.
    pub report: PrefsReport,
}

/// One value written to a field.
enum Setting {
    Integer(i64),
    Boolean(bool),
    Text(String),
    Texts(Vec<String>),
    Integers(Vec<i64>),
}

/// One table of the configuration.
struct Section {
    name: &'static str,
    /// A comment above it.
    note: Option<&'static str>,
    settings: Vec<(&'static str, Setting)>,
}

impl Section {
    const fn new(name: &'static str, settings: Vec<(&'static str, Setting)>) -> Self {
        Self {
            name,
            note: None,
            settings,
        }
    }
}

/// The preferences as the importer looks them up: by Koha's own spelling of the name.
struct Values<'a> {
    by_name: BTreeMap<&'a str, &'a str>,
    placed: Vec<(String, &'static str)>,
}

impl<'a> Values<'a> {
    fn new(preferences: &'a [KohaPreference]) -> Self {
        let by_name = preferences
            .iter()
            .map(|preference| {
                let name = known(&preference.name).map_or(preference.name.as_str(), |s| s.name);
                (name, preference.value.as_str())
            })
            .collect();
        Self {
            by_name,
            placed: Vec::new(),
        }
    }

    /// The value of `name`, empty when the dump lacks it.
    fn get(&self, name: &str) -> &'a str {
        self.by_name.get(name).copied().unwrap_or_default()
    }

    /// Whether the dump has `name`.
    fn has(&self, name: &str) -> bool {
        self.by_name.contains_key(name)
    }

    /// Notes that `name` went to its field.
    fn place(&mut self, name: &str) {
        if self.is_placed(name) {
            return;
        }
        if let Some(field) = koha_syspref(name).and_then(|syspref| syspref.field) {
            self.placed.push((name.to_owned(), field));
        }
    }

    /// The value of `name`, trimmed, noted as placed, unless empty.
    fn take(&mut self, name: &str) -> Option<&'a str> {
        let value = self.get(name).trim();
        if value.is_empty() {
            return None;
        }
        self.place(name);
        Some(value)
    }

    fn is_placed(&self, name: &str) -> bool {
        self.placed.iter().any(|(placed, _)| placed == name)
    }
}

/// The Koha 26.05 preference spelled `name` in any case.
fn known(name: &str) -> Option<&'static KohaSyspref> {
    koha_syspref(name).or_else(|| {
        KOHA_SYSPREFS
            .iter()
            .find(|syspref| syspref.name.eq_ignore_ascii_case(name))
    })
}

/// Perl's truth: anything but empty and `0`.
fn is_on(value: &str) -> bool {
    !matches!(value, "" | "0")
}

/// `[circulation.long_overdue]`, when Koha's cron job would run without `--lost`.
///
/// Koha: `misc/cronjobs/longoverdue.pl`, which charges only when the charge value equals
/// the lost value.
fn long_overdue(values: &mut Values) -> Option<Vec<(&'static str, Setting)>> {
    let days = values.get("DefaultLongOverdueDays").trim();
    let lost = values.get("DefaultLongOverdueLostValue");
    let days: u32 = days.parse().ok()?;
    let lost_status: i64 = lost.trim().parse().ok().filter(|status| *status > 0)?;
    let charge = values.get("DefaultLongOverdueChargeValue") == lost;
    values.place("DefaultLongOverdueDays");
    values.place("DefaultLongOverdueLostValue");
    values.place("DefaultLongOverdueChargeValue");
    let mut settings = vec![
        ("days", Setting::Integer(i64::from(days))),
        ("lost_status", Setting::Integer(lost_status)),
        ("charge", Setting::Boolean(charge)),
    ];
    let skipped: Result<Vec<i64>, _> = values
        .get("DefaultLongOverdueSkipLostStatuses")
        .split(',')
        .map(str::trim)
        .filter(|status| !status.is_empty())
        .map(str::parse)
        .collect();
    // A status that is no number is left for review with the other preferences.
    if let Ok(skipped) = skipped {
        values.place("DefaultLongOverdueSkipLostStatuses");
        if !skipped.is_empty() {
            settings.push(("skip_lost_statuses", Setting::Integers(skipped)));
        }
    }
    Some(settings)
}

/// `[privacy]`: when expired patrons are anonymized, and the public page with the library's
/// policy (docs/specs/opac/privacy-policy-consent.md, item 12). A value the field does not
/// take stays for review.
fn privacy(values: &mut Values) -> Vec<(&'static str, Setting)> {
    let mut settings = Vec::new();
    if let Ok(days) = values.get("PatronAnonymizeDelay").trim().parse::<u32>() {
        values.place("PatronAnonymizeDelay");
        let days = Setting::Integer(i64::from(days));
        settings.push(("anonymize_expired_days", days));
    }
    let url = values.get("PrivacyPolicyURL").trim().to_owned();
    if crate::policy_answers::is_policy_url(&url) {
        values.place("PrivacyPolicyURL");
        settings.push(("policy_url", Setting::Text(url)));
    }
    settings
}

/// Koha's preference with the address of the file that gives the formats of OAI-PMH, and
/// says whether the Items go out in each.
pub const OAI_FILE: &str = "OAI-PMH:ConfFile";

/// `[oai]`, turned off for review, when Koha had the repository on.
fn oai(values: &mut Values) -> Option<Vec<(&'static str, Setting)>> {
    if !is_on(values.get("OAI-PMH")) {
        return None;
    }
    values.place("OAI-PMH");
    let mut settings = vec![("enabled", Setting::Boolean(false))];
    if let Some(identifier) = values.take("OAI-PMH:archiveID") {
        settings.push((
            "repository_identifier",
            Setting::Text(identifier.to_owned()),
        ));
    }
    if let Some(base) = values.take("OPACBaseURL") {
        let base = base.trim_end_matches('/');
        settings.push(("base_url", Setting::Text(format!("{base}/oai"))));
    }
    if let Some(name) = values.take("LibraryName") {
        settings.push(("repository_name", Setting::Text(name.to_owned())));
    }
    if let Some(email) = values.take("KohaAdminEmailAddress") {
        settings.push(("admin_email", Setting::Texts(vec![email.to_owned()])));
    }
    if let Ok(count) = values.get("OAI-PMH:MaxCount").trim().parse::<u32>() {
        values.place("OAI-PMH:MaxCount");
        settings.push(("max_count", Setting::Integer(i64::from(count))));
    }
    Some(settings)
}

/// Koha's preference for each outside cover source, in Elzevir's order (covers.md,
/// item 28). `AmazonCoverImages`, for the staff interface, is not read: Elzevir shows the
/// same covers to staff and readers.
const COVER_PREFERENCES: [(&str, OutsideSource); 3] = [
    ("OpenLibraryCovers", OutsideSource::OpenLibrary),
    ("GoogleJackets", OutsideSource::Google),
    ("OPACAmazonCoverImages", OutsideSource::Amazon),
];

/// `[covers] sources`: the sources Koha had on, in Elzevir's order; nothing when the dump
/// has none of the three preferences or Koha had all three on, Elzevir's default.
fn covers(values: &mut Values) -> Option<Vec<String>> {
    if COVER_PREFERENCES
        .iter()
        .all(|(name, _)| values.get(name).trim().is_empty())
    {
        return None;
    }
    let mut sources = Vec::new();
    for (name, source) in COVER_PREFERENCES {
        if is_on(values.get(name).trim()) {
            sources.push(source.as_str().to_owned());
        }
        if !values.get(name).trim().is_empty() {
            values.place(name);
        }
    }
    if sources.len() == COVER_PREFERENCES.len() {
        return None;
    }
    // Koha has no Internet Archive switch: it stays on beside the sources Koha had on,
    // and off with them when Koha had none (covers.md, item 34).
    if !sources.is_empty() {
        sources.push(OutsideSource::InternetArchive.as_str().to_owned());
    }
    Some(sources)
}

/// `[opac]` as Koha had password recovery and self-registration, with what to review.
#[derive(Default)]
struct Opac {
    settings: Vec<(&'static str, Setting)>,
    /// An option Koha sent e-mail for, written turned off.
    mail: bool,
    /// A category or branch written as Koha's code.
    codes: bool,
    /// Whether patrons share their lists, which needs `address`.
    sharing: bool,
}

/// The name of Koha's `code` in `names`; the code itself when the dump lacks the
/// table, `None` when the table lacks the code.
fn named(names: Option<&BTreeMap<String, String>>, code: &str, opac: &mut Opac) -> Option<String> {
    if let Some(names) = names {
        return names.get(&code.to_lowercase()).cloned();
    }
    opac.codes = true;
    Some(code.to_owned())
}

/// Self-registration, when Koha had it on with a category it has (patron-account.md,
/// items 35, 41 and 45).
///
/// Koha: `opac-memberentry.pl`, which offers nothing without a valid
/// `PatronSelfRegistrationDefaultCategory` and splits the branch list on `|`.
fn self_registration(values: &mut Values, dump: &PrefsDump, opac: &mut Opac) {
    if !is_on(values.get("PatronSelfRegistration")) {
        return;
    }
    let code = values.get("PatronSelfRegistrationDefaultCategory").trim();
    let Some(category) = (!code.is_empty())
        .then(|| named(dump.categories.as_ref(), code, opac))
        .flatten()
    else {
        return;
    };
    // A branch Koha does not have offers nothing there either.
    let branches: Vec<String> = values
        .get("PatronSelfRegistrationLibraryList")
        .split('|')
        .map(str::trim)
        .filter(|code| !code.is_empty())
        .filter_map(|code| named(dump.branches.as_ref(), code, opac))
        .collect();
    // The rest are choices the switch saves. Verifying needs the mail server, which Koha's
    // preferences do not hold: until it is set, the OPAC offers no registration.
    opac.mail |= is_on(values.get("PatronSelfRegistrationVerifyByEmail"));
    values.place("PatronSelfRegistrationDefaultCategory");
    opac.settings
        .push(("self_registration_category", Setting::Text(category)));
    if !branches.is_empty() {
        values.place("PatronSelfRegistrationLibraryList");
        opac.settings
            .push(("self_registration_branches", Setting::Texts(branches)));
    }
}

/// `[opac]`: the address of the links that change a password and share a list, and
/// self-registration (patron-account.md, items 28 and 35 to 46; lists.md, item 21).
fn opac(values: &mut Values, dump: &PrefsDump) -> Opac {
    // Both are choices the switch saves; the file has what they need.
    let mut opac = Opac {
        mail: is_on(values.get("OpacResetPassword")),
        ..Opac::default()
    };
    self_registration(values, dump, &mut opac);
    opac.sharing = list_sharing(values);
    if (opac.mail || opac.sharing)
        && let Some(base) = values.take("OPACBaseURL")
    {
        let address = Setting::Text(base.trim_end_matches('/').to_owned());
        opac.settings.insert(0, ("address", address));
    }
    opac
}

/// Whether Koha let patrons share their lists and `OPACBaseURL` is an address the
/// invitation links can point at, which `list_sharing` needs (lists.md, items 21 and 37).
///
/// Koha: `OpacAllowSharingPrivateLists`, whose e-mailed link is built on `OPACBaseURL`
/// (`opac-shareshelf.pl`).
fn list_sharing(values: &Values) -> bool {
    is_on(values.get("OpacAllowSharingPrivateLists"))
        && crate::opac::public_address(values.get("OPACBaseURL")).is_some()
}

/// Koha's list preferences that Elzevir does not follow, by what the library should
/// know (lists.md, item 37). They write no setting; those not at Koha's default stay in
/// `[koha_legacy]` like any other (item 6).
fn lists_review(values: &Values, sharing: bool) -> Vec<ListReview> {
    let mut review = Vec::new();
    if !sharing && is_on(values.get("OpacAllowSharingPrivateLists")) {
        review.push(ListReview::SharingWithoutAddress);
    }
    if is_on(values.get("OpacAllowPublicListCreation")) {
        review.push(ListReview::PatronPublicLists);
    }
    let ownership = values.get("ListOwnershipUponPatronDeletion").trim();
    if !ownership.is_empty() && ownership != "delete" {
        review.push(ListReview::OwnershipPassed);
    }
    if values.get("virtualshelves").trim() == "0" {
        review.push(ListReview::ListsOff);
    }
    review
}

/// The status change `name` gives, when the dump has it and a setting takes its value:
/// empty leaves the status unchanged, and `7=N` (the not-for-loan subfield of Koha's
/// default MARC21 framework) sets `N`, `0` making the Item available
/// (docs/specs/acquisitions/receiving.md, item 16).
fn item_status_change(values: &Values, name: &str) -> Option<ItemStatusChange> {
    if !values.has(name) {
        return None;
    }
    let value = values.get(name).trim();
    if value.is_empty() {
        return Some(ItemStatusChange::Unchanged);
    }
    let number = value.strip_prefix("7=")?.trim().parse::<i64>().ok()?;
    Some(if number == 0 {
        ItemStatusChange::Available
    } else {
        ItemStatusChange::NotForLoan(number)
    })
}

/// `[acquisitions]` (docs/specs/acquisitions/receiving.md, items 16 and 20): only what differs
/// from the defaults. The other settings of Koha are choices of the library.
fn acquisitions(values: &mut Values) -> Vec<(&'static str, Setting)> {
    let mut settings = Vec::new();
    // The Items' status on receiving and on undoing a receipt (receiving.md, items 16
    // and 20); a value no setting takes stays in `[koha_legacy]`.
    let defaults = ReceiptItemStatuses::default();
    for (name, key, default) in [
        (
            "AcqItemSetSubfieldsWhenReceived",
            "received_item_status",
            defaults.received,
        ),
        (
            "AcqItemSetSubfieldsWhenReceiptIsCancelled",
            "undone_receipt_item_status",
            defaults.undone,
        ),
    ] {
        if let Some(change) = item_status_change(values, name) {
            values.place(name);
            match change {
                _ if change == default => {}
                ItemStatusChange::NotForLoan(number) => {
                    settings.push((key, Setting::Integer(number)));
                }
                ItemStatusChange::Unchanged => {
                    settings.push((key, Setting::Text("unchanged".to_owned())));
                }
                ItemStatusChange::Available => {
                    settings.push((key, Setting::Text("available".to_owned())));
                }
            }
        }
    }
    settings
}

/// The catalog settings' format of Koha's `autoBarcode` (automatic-barcodes.md, item 20):
/// `OFF` too, as the switch writes the row whatever the default.
fn koha_auto_barcode(koha: &str) -> Option<elzevir_domain::barcode::AutoBarcode> {
    use elzevir_domain::barcode::AutoBarcode;
    if koha == "OFF" {
        return Some(AutoBarcode::Off);
    }
    auto_barcode(koha).and_then(AutoBarcode::from_name)
}

/// Koha's `NewItemsDefaultLocation`: the `LOC` code, when it is set.
fn new_item_place(values: &Values) -> Option<String> {
    let code = values.get("NewItemsDefaultLocation").trim();
    (!code.is_empty()).then(|| code.to_owned())
}

/// The `[catalog] auto_barcode` of Koha's `autoBarcode` (automatic-barcodes.md, item 19):
/// `None` for `OFF`, the default on both sides, and for a format Koha does not have.
fn auto_barcode(koha: &str) -> Option<&'static str> {
    match koha {
        "incremental" => Some("incremental"),
        "annual" => Some("annual"),
        "hbyymmincr" => Some("branch_year_month"),
        "EAN13" => Some("ean13"),
        _ => None,
    }
}

/// `[notices]`: where answers and returned mail go (notices.md, items 18a and 18b), and the
/// reports to the staff of overdue notices on paper (item 33e) and of holds passed on
/// (holds.md, item 18b.6), and who gets a copy of the notices (item 18d). An address that does
/// not read as one stays in `[koha_legacy]`.
fn notices(values: &mut Values) -> Option<Section> {
    let mut settings = Vec::new();
    for (name, key) in [
        ("ReplytoDefault", "email_reply_to"),
        ("ReturnpathDefault", "email_return_path"),
        ("AddressForFailedOverdueNotices", "overdue_report_to"),
        ("NoticeBcc", "notice_copy_to"),
        ("ExpireReservesAutoFillEmail", "passed_on_report_to"),
    ] {
        let address = values.get(name).trim();
        if elzevir_domain::acquisitions::vendor::Contact::accepts_email(address) {
            values.place(name);
            settings.push((key, Setting::Text(address.to_owned())));
        }
    }
    // The only one that Koha takes as a list (record-reports.md, item 27).
    let catalogers: Vec<&str> = (values.get("CatalogerEmails").split([',', ';']))
        .map(str::trim)
        .filter(|address| !address.is_empty())
        .collect();
    let readable = elzevir_domain::acquisitions::vendor::Contact::accepts_email;
    if !catalogers.is_empty() && catalogers.iter().all(|address| readable(address)) {
        let list = catalogers.join(", ");
        values.place("CatalogerEmails");
        settings.push(("mistakes_to", Setting::Text(list)));
    }
    // Koha writes to its administrator of each problem (page-problems.md, item 17).
    let keeper = values.get("KohaAdminEmailAddress").trim();
    if koha_yes(values.get("OPACReportProblem")) && readable(keeper) {
        settings.push(("problems_to", Setting::Text(keeper.to_owned())));
    }
    (!settings.is_empty()).then(|| Section::new("notices", settings))
}

/// Koha's restricted page, when it has a text.
fn restricted_page(values: &Values) -> Option<crate::koha_migration::KohaRestrictedPage> {
    let html = values.get("RestrictedPageContent");
    (!html.trim().is_empty()).then(|| crate::koha_migration::KohaRestrictedPage {
        title: values.get("RestrictedPageTitle").to_owned(),
        html: html.to_owned(),
    })
}

/// How the search box finds: only what is not the Elzevir's default is written.
fn search_section(values: &mut Values<'_>) -> Option<Section> {
    let mut settings = Vec::new();
    if values.get("QueryAutoTruncate").trim() == "0" {
        values.place("QueryAutoTruncate");
        settings.push(("complete_words", Setting::Boolean(false)));
    }
    let cancelled = "SearchCancelledAndInvalidISBNandISSN";
    if koha_yes(values.get(cancelled)) {
        values.place(cancelled);
        settings.push(("cancelled_numbers", Setting::Boolean(true)));
    }
    (!settings.is_empty()).then(|| Section::new("search", settings))
}

/// The `elzevir.toml` for these preferences (items 4 to 8).
#[must_use]
pub fn prefs_config(dump: &PrefsDump) -> PrefsConfig {
    let preferences = dump.preferences.as_slice();
    let mut values = Values::new(preferences);
    let mut sections = Vec::new();
    if let Some(settings) = long_overdue(&mut values) {
        sections.push(Section::new("circulation.long_overdue", settings));
    }
    sections.extend(search_section(&mut values));
    // `OFF` is the default on both sides; an unknown format stays in `[koha_legacy]`.
    if let Some(format) = auto_barcode(values.get("autoBarcode").trim()) {
        values.place("autoBarcode");
        let settings = vec![("auto_barcode", Setting::Text(format.to_owned()))];
        sections.push(Section::new("catalog", settings));
    }
    sections.extend(order_files::acquisition_sections(&mut values));
    sections.extend(notices(&mut values));
    let privacy = privacy(&mut values);
    if !privacy.is_empty() {
        sections.push(Section::new("privacy", privacy));
    }
    let oai = oai(&mut values);
    let oai_to_review = oai.is_some();
    if let Some(settings) = oai {
        let note = "Koha had OAI-PMH on. The repository now answers at /oai: check these \
                    values, tell the harvesters and set enabled = true.";
        sections.push(Section {
            name: "oai",
            note: Some(note),
            settings,
        });
    }
    let covers = covers(&mut values);
    let cover_sources = covers.as_ref().map(Vec::len);
    if let Some(sources) = covers {
        sections.push(Section::new(
            "covers",
            vec![("sources", Setting::Texts(sources))],
        ));
    }
    let opac = opac(&mut values, dump);
    if !opac.settings.is_empty() {
        let note = opac.mail.then_some(
            "Koha sent e-mail for these. They work once the mail server of [notices.email] \
             is set.",
        );
        sections.push(Section {
            name: "opac",
            note,
            settings: opac.settings,
        });
    }
    let mut report = PrefsReport {
        library_name: crate::appearance::LibraryName::from_koha(values.get("LibraryName")),
        auto_barcode: koha_auto_barcode(values.get("autoBarcode").trim()),
        new_item_place: new_item_place(&values),
        opac_on_order: opac_on_order(&values),
        record_reports: who_reports(&values, "OpacCatalogConcerns"),
        page_problems: page_problems(&values),
        popular_titles: popular_titles(&values),
        next_shelf: next_shelf(&values),
        own_searches: own_searches(&values),
        no_results: Some(values.get(crate::koha_migration::NO_RESULTS))
            .filter(|html| !html.trim().is_empty())
            .map(str::to_owned),
        restricted_page: restricted_page(&values),
        languages: crate::koha_languages::KohaLanguages::read(|name| values.get(name)),
        public_pages: crate::koha_public_pages::KohaPublicPages::read(|name| values.get(name))
            .with_elsewhere(
                (values.has("OPACSearchForTitleIn")).then(|| values.get("OPACSearchForTitleIn")),
            ),
        appearance_review: appearance_review(&values),
        read: preferences.len(),
        oai_to_review,
        opac_to_review: opac.mail,
        opac_codes: opac.codes,
        cover_sources,
        lists_review: lists_review(&values, opac.sharing),
        overlays: (values.has("MARCOverlayRules"))
            .then(|| koha_yes(values.get("MARCOverlayRules"))),
        policy_choices: policy_choices(&values),
        hiding: hiding(&values),
        ..PrefsReport::default()
    };
    let legacy = legacy(&values, &mut report);
    report
        .lines
        .extend(values.placed.iter().map(|(name, field)| PreferenceLine {
            name: name.clone(),
            fate: PreferenceFate::Field((*field).to_owned()),
        }));
    report.lines.sort_by(|a, b| a.name.cmp(&b.name));
    report.placed = values.placed;
    PrefsConfig {
        toml: toml_text(&sections, &legacy),
        report,
    }
}

/// Koha's style, script and icon preferences and their defaults: Elzevir loads none of
/// them, so the library picks its logo and accent instead (appearance.md, item 9).
const APPEARANCE_PREFERENCES: [(&str, &str); 7] = [
    ("OPACUserCSS", ""),
    ("OPACUserJS", ""),
    ("opaclayoutstylesheet", "opac.css"),
    ("OpacFavicon", ""),
    ("IntranetUserCSS", ""),
    ("IntranetUserJS", ""),
    ("IntranetFavicon", ""),
];

/// The preferences of [`APPEARANCE_PREFERENCES`] that differ from their default.
fn appearance_review(values: &Values) -> Vec<&'static str> {
    APPEARANCE_PREFERENCES
        .into_iter()
        .filter(|(name, default)| {
            let value = values.get(name).trim();
            !value.is_empty() && value != *default
        })
        .map(|(name, _)| name)
        .collect()
}

/// What Koha hid from the public (docs/specs/catalog/opac-visibility.md, item 22).
fn hiding(values: &Values) -> crate::koha_opac_rules::KohaHiding {
    let hides_record = "OpacHiddenItemsHidesRecord";
    crate::koha_opac_rules::KohaHiding::read(
        values.get("OpacHiddenItems"),
        is_on(values.get("hidelostitems")),
        values
            .has(hides_record)
            .then(|| is_on(values.get(hides_record))),
        values.get("OpacHiddenItemsExceptions"),
    )
}

/// Whether Koha's OPAC said how many copies were on order, when the dump says it.
fn opac_on_order(values: &Values) -> Option<bool> {
    let name = "OPACAcquisitionDetails";
    values.has(name).then(|| koha_yes(values.get(name)))
}

/// Koha's shelf browser and what it stays within; a preference the dump does not have is as
/// Koha installs it, on.
fn next_shelf(values: &Values) -> Option<crate::next_shelf::NextShelf> {
    use crate::next_shelf::{NextShelf, ShelfPart};
    let on = |name: &str| !values.has(name) || koha_yes(values.get(name));
    values.has("OPACShelfBrowser").then(|| {
        NextShelf::of(
            [
                (ShelfPart::Shown, "OPACShelfBrowser"),
                (ShelfPart::Branch, "ShelfBrowserUsesHomeBranch"),
                (ShelfPart::Location, "ShelfBrowserUsesLocation"),
                (ShelfPart::Collection, "ShelfBrowserUsesCcode"),
            ]
            .into_iter()
            .filter(|(_, name)| on(name))
            .map(|(part, _)| part),
        )
    })
}

/// Whether Koha's OPAC kept the searches of a visit.
fn own_searches(values: &Values) -> Option<bool> {
    let name = "EnableOpacSearchHistory";
    values.has(name).then(|| koha_yes(values.get(name)))
}

/// Whether Koha's OPAC had the page of the most borrowed titles.
fn popular_titles(values: &Values) -> Option<bool> {
    let name = "OpacTopissue";
    values.has(name).then(|| koha_yes(values.get(name)))
}

/// Who could report what is wrong in Koha's OPAC, by its preference `name`: patrons signed
/// in, or nobody.
fn who_reports(values: &Values, name: &str) -> Option<crate::record_reports::WhoReports> {
    use crate::record_reports::WhoReports;
    values.has(name).then(|| {
        if koha_yes(values.get(name)) {
            WhoReports::Patrons
        } else {
            WhoReports::Nobody
        }
    })
}

/// Who could report a problem in a page of Koha's OPAC, which also asks for someone to write
/// to.
///
/// Koha: `opac-reportproblem.pl`
fn page_problems(values: &Values) -> Option<crate::record_reports::WhoReports> {
    let who = who_reports(values, "OPACReportProblem")?;
    Some(if values.get("KohaAdminEmailAddress").trim().is_empty() {
        crate::record_reports::WhoReports::Nobody
    } else {
        who
    })
}

/// The key of the catalog's choice whose Koha preference is `name`, if any.
fn catalog_choice_of(name: &str) -> Option<&'static str> {
    elzevir_data::policy_choice::CatalogChoiceKey::ALL
        .into_iter()
        .map(elzevir_data::policy_choice::CatalogChoiceKey::info)
        .find(|info| info.koha_origin.contains(&name))
        .map(|info| info.key)
}

/// The registry's choice whose Koha preference is `name`, if any.
fn choice_of(name: &str) -> Option<elzevir_data::policy_choice::ChoiceKey> {
    elzevir_data::policy_choice::ChoiceKey::ALL
        .into_iter()
        .find(|choice| choice.info().koha_origin.contains(&name))
}

/// The value Koha applies for a yes-or-no preference: Perl's truth, so empty and `0` are
/// no and anything else is yes.
///
/// Koha: `C4::Context->preference` read in a boolean context, as `CalcDateDue` does.
fn koha_yes(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty() && value != "0"
}

/// The policy choices the dump's preferences give (policy-choices.md, item 22): each
/// choice whose Koha preference the dump has, with the value Koha applied.
fn policy_choices(
    values: &Values,
) -> Vec<(
    crate::circulation_settings::Choice,
    crate::circulation_settings::ChoiceValue,
)> {
    use crate::circulation_settings::Choice;
    elzevir_data::policy_choice::ChoiceKey::ALL
        .into_iter()
        .filter_map(|choice| {
            if choice == elzevir_data::policy_choice::ChoiceKey::LimitedItemFields {
                return Some((Choice(choice), limited_item_fields(values)?));
            }
            let name = choice
                .info()
                .koha_origin
                .iter()
                .find(|name| values.has(name))?;
            Some((Choice(choice), choice_value(choice, name, values)?))
        })
        .collect()
}

/// The field of an Item each subfield of `952` holds, in Koha's own framework.
const ITEM_SUBFIELDS: [(&str, &str); 18] = [
    ("952$a", "home_branch"),
    ("952$b", "holding_branch"),
    ("952$y", "policy"),
    ("952$c", "location"),
    ("952$8", "collection"),
    ("952$o", "call_number"),
    ("952$t", "copy_number"),
    ("952$i", "inventory_number"),
    ("952$g", "price"),
    ("952$v", "replacement_price"),
    ("952$d", "acquired_on"),
    ("952$1", "lost"),
    ("952$4", "damaged"),
    ("952$0", "withdrawn"),
    ("952$7", "not_for_loan"),
    ("952$5", "restricted"),
    ("952$z", "public_note"),
    ("952$x", "staff_note"),
];

/// The fields a limited account changes (docs/specs/catalog/item-batches.md, item 44).
/// Koha has a list for the batch form and another for one Item, and an empty list limits
/// nothing; Elzevir has one list for both, so it takes the fields that every list Koha
/// filled allows. `None`, so that the report says it was not brought, when those lists
/// leave no field Elzevir has: an empty choice would open every field.
///
/// Koha: `tools/batchMod.pl` and `cataloguing/additem.pl`, `split ' '` of each preference.
fn limited_item_fields(values: &Values) -> Option<crate::circulation_settings::ChoiceValue> {
    use crate::circulation_settings::{ChoiceValue, OptionSet};
    let [batch, single] = [
        "SubfieldsToAllowForRestrictedBatchmod",
        "SubfieldsToAllowForRestrictedEditing",
    ];
    if !values.has(batch) && !values.has(single) {
        return None;
    }
    let lists: Vec<Vec<&str>> = [batch, single]
        .into_iter()
        .map(|name| values.get(name).split_whitespace().collect())
        .filter(|list: &Vec<&str>| !list.is_empty())
        .collect();
    if lists.is_empty() {
        return Some(ChoiceValue::OptionSet(OptionSet::EMPTY));
    }
    let fields: Vec<&str> = ITEM_SUBFIELDS
        .iter()
        .filter(|(subfield, _)| lists.iter().all(|list| list.contains(subfield)))
        .map(|(_, field)| *field)
        .collect();
    if fields.is_empty() {
        return None;
    }
    OptionSet::of(fields).map(ChoiceValue::OptionSet)
}

/// Koha's columns, joined by bars, as fields of the patron form
/// (docs/specs/circulation/patron-form.md, item 9). Each field comes from one or more
/// columns, and `takes` says from which of them the preference names whether it is one: any
/// for a required field, every one for a field left out, so a field the library still uses
/// never disappears. A column with no field in Elzevir, such as `sex`, brings nothing, and
/// the surname and the card number are always required.
fn form_fields(
    text: &str,
    takes: impl Fn(&[(&str, bool)]) -> bool,
) -> Option<crate::circulation_settings::ChoiceValue> {
    use crate::circulation_settings::{ChoiceValue, OptionSet};
    use elzevir_domain::patron_form::FormField;
    let named: Vec<&str> = text.split('|').map(str::trim).collect();
    let chosen = FormField::ALL.into_iter().filter(|field| {
        let columns = form_columns(*field);
        let fed: Vec<(&str, bool)> = columns.iter().map(|c| (*c, named.contains(c))).collect();
        !fed.is_empty() && takes(&fed)
    });
    OptionSet::of(chosen.map(FormField::name)).map(ChoiceValue::OptionSet)
}

/// Koha's columns of `borrowers` that make a field of the patron form; none for a field that
/// is an additional one there.
const fn form_columns(field: elzevir_domain::patron_form::FormField) -> &'static [&'static str] {
    use elzevir_domain::patron_form::FormField;
    match field {
        FormField::FirstName => &["firstname"],
        FormField::PreferredName => &["preferred_name"],
        FormField::Cpf | FormField::ExternalId => &[],
        FormField::DateOfBirth => &["dateofbirth"],
        FormField::Email => &["email"],
        FormField::SecondEmail => &["emailpro"],
        FormField::Phone => &["phone", "mobile", "phonepro"],
        FormField::Address => crate::patron_sheet::ADDRESS,
        FormField::StaffNote => &["borrowernotes"],
    }
}

/// The kinds of note of Koha's list of MARC21 fields, joined by commas (docs/specs/catalog/
/// opac-visibility.md, item 32). A field with no kind of its own, which the record in the OPAC
/// never shows among the notes, is left out; a list of nothing else is not brought, and the
/// report says so.
///
/// Koha: `Koha::Biblio::get_marc_notes`, `NotesToHide`
fn hidden_notes(text: &str) -> Option<crate::circulation_settings::ChoiceValue> {
    use crate::circulation_settings::{ChoiceValue, OptionSet};
    let kinds: Vec<&str> = text
        .split(',')
        .flat_map(|tag| crate::marc_mapping::note_kinds(tag.trim()))
        .collect();
    if kinds.is_empty() && !text.trim().is_empty() {
        return None;
    }
    OptionSet::of(kinds).map(ChoiceValue::OptionSet)
}

/// The fields the desk form folds, from Koha's two preferences on the same question
/// (docs/specs/circulation/patron-form.md, item 14): the ones in a section the full form
/// `collapsed` and, when the library chose what its `quick` form shows, the ones it does not
/// show there.
///
/// Koha: `memberentrygen.tt`, the sections of `CollapseFieldsPatronAddForm` joined by commas
/// and the columns of `PatronQuickAddFields` joined by bars.
fn folded_fields(collapsed: &str, quick: &str) -> Option<crate::circulation_settings::ChoiceValue> {
    use crate::circulation_settings::{ChoiceValue, OptionSet};
    use elzevir_domain::patron_form::FormField;
    let sections: Vec<&str> = collapsed.split(',').map(str::trim).collect();
    let shown: Vec<&str> = quick
        .split('|')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    let chosen = FormField::ALL.into_iter().filter(|field| {
        let section = match field {
            FormField::FirstName | FormField::PreferredName | FormField::DateOfBirth => "identity",
            FormField::Email | FormField::SecondEmail | FormField::Phone => "primary_contact",
            FormField::Address => "primary_address",
            FormField::StaffNote => "lib_setup",
            FormField::Cpf | FormField::ExternalId => "additional",
        };
        let left_out = !shown.is_empty()
            && !form_columns(*field)
                .iter()
                .any(|column| shown.contains(column));
        sections.contains(&section) || left_out
    });
    OptionSet::of(chosen.map(FormField::name)).map(ChoiceValue::OptionSet)
}

/// Koha's columns, joined by commas, as the fields a dependent's form copies from the
/// guarantor (docs/specs/circulation/guarantors.md, item 20): any column of a field brings
/// it, and a column with no field in Elzevir, such as the alternate address, nothing.
fn shared_fields(text: &str) -> Option<crate::circulation_settings::ChoiceValue> {
    use crate::circulation_settings::{ChoiceValue, OptionSet};
    use elzevir_domain::guarantor::SharedField;
    let named: Vec<&str> = text.split(',').map(str::trim).collect();
    let chosen = SharedField::ALL.into_iter().filter(|field| {
        let columns: &[&str] = match field {
            SharedField::Surname => &["surname"],
            SharedField::Email => &["email", "emailpro"],
            SharedField::Phone => &["phone", "mobile", "phonepro"],
            SharedField::Address => crate::patron_sheet::ADDRESS,
        };
        columns.iter().any(|column| named.contains(column))
    });
    OptionSet::of(chosen.map(SharedField::name)).map(ChoiceValue::OptionSet)
}

/// The shortest and the longest card number of Koha's `CardnumberLength`, zero for no limit:
/// one number for both, or two around a comma with either left out. Koha sets no limit from
/// one number longer than the column or from any other text (patrons.md, item 57).
///
/// Koha: `Koha::Policy::Patrons::Cardnumber::get_valid_length`.
#[must_use]
pub fn koha_card_length(text: &str) -> (u32, u32) {
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    let number = |text: &str| text.parse::<u32>().unwrap_or(0);
    let Some((before, after)) = text.split_once(',') else {
        let both = if digits(text) { number(text) } else { 0 };
        let both = if both > elzevir_domain::patron::LONGEST_CARD_NUMBER {
            0
        } else {
            both
        };
        return (both, both);
    };
    let start = before
        .rfind(|c: char| !c.is_ascii_digit())
        .map_or(before, |at| before.get(at + 1..).unwrap_or(""));
    let end = after
        .find(|c: char| !c.is_ascii_digit())
        .map_or(after, |at| after.get(..at).unwrap_or(""));
    (number(start), number(end))
}

/// The fields of `StatisticsFields`, whose names Koha joins by bars. Empty is Koha's default.
/// A name that is none of the fields that group Items brings nothing at all, so the report
/// shows what the page would lack (docs/specs/circulation/loan-counts.md, item 6).
///
/// Koha: `C4::Members::Statistics::get_fields`
fn loan_count_fields(text: &str) -> Option<crate::circulation_settings::ChoiceValue> {
    use crate::circulation_settings::{ChoiceValue, OptionSet};
    use elzevir_domain::loan_counts::LoanCountField;
    let text = if text.is_empty() {
        "location|itype|ccode"
    } else {
        text
    };
    let fields: Option<Vec<LoanCountField>> =
        text.split('|').map(LoanCountField::from_koha).collect();
    OptionSet::of(fields?.into_iter().map(LoanCountField::koha_name)).map(ChoiceValue::OptionSet)
}

/// Koha's name of the field of the suggestion form that `choice` is about.
///
/// Koha: `opac-suggestions.tt`, which names the columns of its table.
const fn koha_suggestion_field(
    choice: elzevir_data::policy_choice::ChoiceKey,
) -> Option<&'static str> {
    use elzevir_data::policy_choice::ChoiceKey;
    Some(match choice {
        ChoiceKey::SuggestionAuthor => "author",
        ChoiceKey::SuggestionPublisher => "publishercode",
        ChoiceKey::SuggestionPlace => "place",
        ChoiceKey::SuggestionSeries => "collectiontitle",
        ChoiceKey::SuggestionIsbn => "isbn",
        ChoiceKey::SuggestionYear => "copyrightdate",
        ChoiceKey::SuggestionQuantity => "quantity",
        ChoiceKey::SuggestionFormat => "itemtype",
        ChoiceKey::SuggestionReason => "patronreason",
        ChoiceKey::SuggestionNote => "note",
        ChoiceKey::SuggestionBranch => "branchcode",
        _ => return None,
    })
}

/// The value Koha applies for `choice`, whose preference `name` the dump has: `None` when it
/// is not brought.
#[expect(clippy::too_many_lines, reason = "one arm for each choice")]
fn choice_value(
    choice: elzevir_data::policy_choice::ChoiceKey,
    name: &str,
    values: &Values,
) -> Option<crate::circulation_settings::ChoiceValue> {
    use crate::circulation_settings::{ChoiceValue, OptionName};
    use elzevir_data::policy_choice::ChoiceKey;
    // A preference the dump lacks has Koha's default.
    let read = |name| {
        if values.has(name) {
            values.get(name)
        } else {
            koha_syspref(name).map_or("", |syspref| syspref.default)
        }
    };
    if choice == ChoiceKey::PatronFoldedFields {
        return folded_fields(
            read("CollapseFieldsPatronAddForm"),
            read("PatronQuickAddFields"),
        );
    }
    if choice == ChoiceKey::YoungerThanAudience {
        let value = YoungerThanAudience::from_koha(
            read("AgeRestrictionMarker"),
            koha_yes(read("AgeRestrictionOverride")),
        );
        return Some(ChoiceValue::Option(OptionName(value.name())));
    }
    if choice == ChoiceKey::LastPatrons && !koha_yes(read("showLastPatron")) {
        // Koha's two preferences are one number here: none while the first is off.
        return Some(ChoiceValue::WholeNumber(0));
    }
    if choice == ChoiceKey::LastPatrons {
        return koha_choice_value(choice, read("showLastPatronCount"));
    }
    if choice == ChoiceKey::LastBorrowersDays {
        // Koha's two preferences are one number here: never while the first is off. Koha's 0
        // forgets at the next run, the day after the return; here zero is never
        // (lgpd.md, item 60).
        let on = koha_yes(read("AnonymizeLastBorrower"));
        return match koha_choice_value(choice, read("AnonymizeLastBorrowerDays")) {
            _ if !on => Some(ChoiceValue::WholeNumber(0)),
            Some(ChoiceValue::WholeNumber(0)) => Some(ChoiceValue::WholeNumber(1)),
            days => days,
        };
    }
    if let Some((field, direction, staff)) = match choice {
        ChoiceKey::StaffSearchOrder => Some(("defaultSortField", "defaultSortOrder", true)),
        ChoiceKey::OpacSearchOrder => Some(("OPACdefaultSortField", "OPACdefaultSortOrder", false)),
        _ => None,
    } {
        return crate::koha_addresses::koha_starting_order(read(field), read(direction), staff)
            .map(|order| ChoiceValue::Option(OptionName(order.name())));
    }
    if let Some(field) = koha_suggestion_field(choice) {
        // Koha's two lists as one choice for each field. A field in both is left out by the
        // form, which is what Koha tells the library not to do (suggestions.md, item 4a).
        let named = |list: &str| list.split(',').any(|name| name.trim() == field);
        let field_use = if named(read("OPACSuggestionUnwantedFields")) {
            FieldUse::Hidden
        } else if named(read("OPACSuggestionMandatoryFields")) {
            FieldUse::Required
        } else {
            FieldUse::Optional
        };
        return Some(ChoiceValue::Option(OptionName(field_use.name())));
    }
    if matches!(
        choice,
        ChoiceKey::MaxOpenSuggestions | ChoiceKey::MaxTotalSuggestions
    ) && read(name).trim() == "0"
    {
        // Koha's zero lets nobody suggest, and here zero is no limit: not brought, so the
        // report shows it (suggestions.md, item 4a).
        return None;
    }
    if matches!(
        choice,
        ChoiceKey::StaffIssueCount | ChoiceKey::OpacIssueCount
    ) {
        // Koha takes any number; one that is no count of issues here is not brought, so the
        // report shows it (history-and-alerts.md, item 5).
        return koha_choice_value(choice, read(name)).filter(|value| {
            matches!(value, ChoiceValue::WholeNumber(count)
                if crate::circulation_settings::number_fits(choice, *count))
        });
    }
    if choice == ChoiceKey::OrderColumns {
        // Each of Koha's layouts has the tax columns; one it does not have is not brought.
        return read("OrderPdfFormat")
            .trim()
            .starts_with("pdfformat::layout")
            .then_some(ChoiceValue::Option(OptionName("with_taxes")));
    }
    if choice == ChoiceKey::OrderText {
        // Koha prints the text in its one-page layout only: with another layout the
        // vendors never read it, and Koha installs one in English (orders.md, item 9).
        let printed = read("OrderPdfFormat").trim() == "pdfformat::layout1page";
        let text = if printed { read(name) } else { "" };
        return crate::circulation_settings::text_value(
            elzevir_data::policy_choice::TextFormat::Paragraph,
            text,
        )
        .map(ChoiceValue::Text);
    }
    if choice == ChoiceKey::VisitorSuggestions {
        // Koha hears visitors only with a patron to stand for them (suggestions.md, item 5a).
        let stands = !matches!(read("AnonymousPatron").trim(), "" | "0");
        return Some(ChoiceValue::Boolean(stands && koha_yes(read(name))));
    }
    if choice == ChoiceKey::OrganizationCode {
        // The code Koha installs is nobody's: a library that never changed it has none
        // (authority-export.md, item 4a).
        let code = Some(read("MARCOrgCode").trim()).filter(|code| *code != "OSt");
        return crate::circulation_settings::text_value(
            elzevir_data::policy_choice::TextFormat::OrganizationCode,
            code.unwrap_or_default(),
        )
        .map(ChoiceValue::Text);
    }
    if choice == ChoiceKey::PartOrder {
        let (field, direction) = (read("ComponentSortField"), read("ComponentSortOrder"));
        return crate::koha_addresses::koha_part_order(field, direction)
            .map(|order| ChoiceValue::Option(OptionName(order.name())));
    }
    if choice == ChoiceKey::NoticeEmail {
        return koha_notice_email(
            read("EmailFieldPrimary"),
            read("EmailFieldPrecedence"),
            read("EmailFieldSelection"),
        )
        .map(|value| ChoiceValue::Option(OptionName(value.name())));
    }
    if choice == ChoiceKey::OpacRenewalsFor || choice == ChoiceKey::ApiRenewalsFor {
        use elzevir_domain::rule_branch::RenewalCounted;
        // Koha has two names for no branch, which are one here.
        let counted = RenewalCounted::from_koha(values.get(name))?;
        let named = if choice == ChoiceKey::OpacRenewalsFor {
            counted.koha_opac_name()
        } else {
            counted.koha_api_name()
        };
        return koha_choice_value(choice, named);
    }
    if choice == ChoiceKey::OverdueNoticeOf {
        use elzevir_domain::notice::OverdueNoticeOf;
        // `cron` and the branch of the checkout are one here.
        let of = OverdueNoticeOf::from_koha(values.get(name))?;
        return koha_choice_value(choice, of.koha_name());
    }
    koha_choice_value(choice, values.get(name))
}

/// Koha's three preferences on the address of the notices as one choice (patrons.md, item
/// 80): `None` when they leave neither address of the person, such as the card number alone.
///
/// Koha: `Koha::Patron::notice_email_address` and `first_valid_email_address`.
#[must_use]
pub fn koha_notice_email(primary: &str, precedence: &str, selection: &str) -> Option<NoticeEmail> {
    // The columns that are addresses of the person here, in the order named.
    let ours = |named: &str, by: char| {
        let mut found: Vec<&'static str> = Vec::new();
        for name in named.split(by).map(str::trim) {
            let column = ["email", "emailpro"].into_iter().find(|own| *own == name);
            found.extend(column.filter(|column| !found.contains(column)));
        }
        found
    };
    match primary {
        "email" => Some(NoticeEmail::First),
        "emailpro" => Some(NoticeEmail::Second),
        "B_email" | "cardnumber" => None,
        "MULTI" => match ours(selection, ',').as_slice() {
            [_, _] => Some(NoticeEmail::Both),
            ["email"] => Some(NoticeEmail::First),
            ["emailpro"] => Some(NoticeEmail::Second),
            _ => None,
        },
        // Koha warns of a value it does not know and takes the first valid address.
        _ => match ours(precedence, '|').as_slice() {
            ["email", "emailpro"] => Some(NoticeEmail::FirstThenSecond),
            ["emailpro", "email"] => Some(NoticeEmail::SecondThenFirst),
            ["email"] => Some(NoticeEmail::First),
            ["emailpro"] => Some(NoticeEmail::Second),
            _ => None,
        },
    }
}

/// The lost status `UpdateItemWhenLostFromHoldList` gives, a list of the Item's fields with
/// their values: 0 for an empty one, and `None` for one that names another field, which
/// would be lost without a word (holds-to-pull.md, item 10).
///
/// Koha: `C4::Context->yaml_preference`, in `circ/pendingreserves.pl`.
fn lost_status_named(text: &str) -> Option<u32> {
    let mut status = 0;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') || line == "---" {
            continue;
        }
        let (field, value) = line.split_once(':')?;
        if field.trim() != "itemlost" {
            return None;
        }
        let value = value.trim().trim_matches(['"', '\'']);
        status = value.parse().ok()?;
    }
    Some(status)
}

/// The value Koha applies for `choice` when its preference holds `text`, or `None` when
/// the type cannot take it, such as a negative amount: the report then says it was not
/// brought (policy-choices.md, items 22 and 23).
///
/// Koha: `C4::Context->preference` compared as Perl does, where an empty or zero amount
/// means no limit (`CanBookBeIssued`, `CanBookBeRenewed`, `can_place_holds`, `UpdateFine`).
fn koha_choice_value(
    choice: elzevir_data::policy_choice::ChoiceKey,
    text: &str,
) -> Option<crate::circulation_settings::ChoiceValue> {
    use crate::circulation_settings::{ChoiceValue, MoneyLimit, OptionName};
    use elzevir_data::policy_choice::{ChoiceKey, ChoiceType, koha_amount};
    match choice {
        ChoiceKey::PatronRequiredFields => {
            // Koha fills an empty preferred name in, so requiring it asks nothing.
            let named = text.split('|').map(str::trim);
            let text = named.filter(|name| *name != "preferred_name");
            let text = text.collect::<Vec<_>>().join("|");
            return form_fields(&text, |fed| fed.iter().any(|c| c.1));
        }
        ChoiceKey::PatronHiddenFields => return form_fields(text, |fed| fed.iter().all(|c| c.1)),
        ChoiceKey::DependentPrefillFields => return shared_fields(text),
        ChoiceKey::CardnumberShortest => {
            return Some(ChoiceValue::WholeNumber(koha_card_length(text).0));
        }
        ChoiceKey::CardnumberLongest => {
            return Some(ChoiceValue::WholeNumber(koha_card_length(text).1));
        }
        ChoiceKey::UpdateItemWhenLostFromHoldList => {
            return lost_status_named(text).map(ChoiceValue::WholeNumber);
        }
        ChoiceKey::PolicyConsent => {
            return elzevir_domain::policy_consent::PolicyConsent::from_koha(text)
                .map(|value| ChoiceValue::Option(OptionName(value.name())));
        }
        ChoiceKey::TerminalLendsHeldItems => {
            return elzevir_domain::checkout::TerminalHeldItems::from_koha(text)
                .map(|value| ChoiceValue::Option(OptionName(value.name())));
        }
        ChoiceKey::TerminalAsksToCancel => {
            return elzevir_domain::hold::TerminalCancellation::from_koha(text)
                .map(|value| ChoiceValue::Option(OptionName(value.name())));
        }
        ChoiceKey::LoanCountFields => return loan_count_fields(text),
        ChoiceKey::HiddenNotes => return hidden_notes(text),
        ChoiceKey::CopyLeavesEmpty => {
            return elzevir_domain::subscription_copy::LeftEmpty::from_koha(text)
                .and_then(|empty| crate::circulation_settings::OptionSet::of(empty.names()))
                .map(ChoiceValue::OptionSet);
        }
        // Koha: `acqui/check_uniqueness.pl`: columns of `items`, between bars.
        ChoiceKey::UniqueInventoryNumber => {
            let mut fields = text.split(|c: char| !(c.is_alphanumeric() || c == '_'));
            return Some(ChoiceValue::Boolean(
                fields.any(|name| name == "stocknumber"),
            ));
        }
        ChoiceKey::AskPreviousLoan => {
            return AskPreviousLoan::from_koha(text)
                .map(|value| ChoiceValue::Option(OptionName(value.koha_name())));
        }
        // A portal closed on the day of the switch says nothing about the new one: it is
        // listed, and the library closes the OPAC itself (maintenance.md, item 6).
        ChoiceKey::Maintenance if koha_yes(text) => return None,
        // Koha's 0 closes at the next run, the day after the answer; here zero is never
        // (privacy-policy-consent.md, item 19).
        ChoiceKey::UnsubscribeReflectionDays if text == "0" => {
            return Some(ChoiceValue::WholeNumber(1));
        }
        _ => {}
    }
    match choice.info().value {
        ChoiceType::Boolean { .. } => Some(ChoiceValue::Boolean(koha_yes(text))),
        ChoiceType::MoneyLimit { .. } => koha_amount(text)
            .ok()
            .map(|cents| ChoiceValue::MoneyLimit(MoneyLimit::from_cents(cents))),
        // `cron` sends the result notices only when the daily run is given
        // `--send-notices`, which Koha's packaged run is not: no notice, as `never`
        // (misc/cronjobs/automatic_renewals.pl).
        ChoiceType::Options { .. }
            if choice == ChoiceKey::AutomaticRenewalNotices && text.trim() == "cron" =>
        {
            OptionName::declared("never").map(ChoiceValue::Option)
        }
        // A list with an "off" that Koha leaves empty until someone chooses.
        ChoiceType::Options { koha_default, .. } if text.is_empty() && koha_default == "OFF" => {
            Some(ChoiceValue::Option(OptionName(koha_default)))
        }
        // Koha compares the text with each name (`eq`); a text that is none of them is
        // not brought, so the report shows it rather than guessing.
        ChoiceType::Options { values, .. } => values
            .iter()
            .find(|value| **value == text)
            .map(|value| ChoiceValue::Option(OptionName(value))),
        // The session time has its own way of writing a number (`1d`, `8h`, seconds).
        ChoiceType::WholeNumber { .. } if choice == ChoiceKey::SessionMinutes => {
            elzevir_data::policy_choice::koha_minutes(text).map(ChoiceValue::WholeNumber)
        }
        // Koha reads an empty number as 0 (`|| 0`, and `>` on an empty text); its
        // preference editor keeps the field to digits, so other text is not brought.
        ChoiceType::WholeNumber { .. } if text.trim().is_empty() => {
            Some(ChoiceValue::WholeNumber(0))
        }
        ChoiceType::WholeNumber { .. } => text
            .trim()
            .bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| text.trim().parse().ok())
            .flatten()
            .map(ChoiceValue::WholeNumber),
        // Koha compares starts of addresses as text, so `10.1` also takes `10.10.0.1`; here
        // a number is whole. A pattern that is no start of an address is not brought.
        ChoiceType::Text { format, .. } => {
            crate::circulation_settings::text_value(format, text).map(ChoiceValue::Text)
        }
        // Koha keeps the names joined by commas; a name the choice does not list is not
        // brought.
        ChoiceType::OptionSet { values, .. } => {
            crate::circulation_settings::OptionSet::from_text(text)
                .filter(|set| set.within(values))
                .map(ChoiceValue::OptionSet)
        }
    }
}

/// `[koha_legacy]`: the preferences no field took, counted in `report`.
fn legacy(values: &Values, report: &mut PrefsReport) -> String {
    let mut legacy = String::new();
    for (&name, &value) in &values.by_name {
        if values.is_placed(name) {
            continue;
        }
        let syspref = koha_syspref(name);
        // A policy choice goes to the institution row, never to a file.
        if let Some(choice) = choice_of(name) {
            if syspref.is_some_and(|syspref| syspref.default == value) {
                report.at_default += 1;
            } else {
                let key = choice.key().to_owned();
                report.lines.push(PreferenceLine {
                    name: name.to_owned(),
                    fate: if choice_value(choice, name, values).is_none() {
                        PreferenceFate::FieldRefuses(key)
                    } else {
                        PreferenceFate::Choice(key)
                    },
                });
            }
            continue;
        }
        if let Some(key) = catalog_choice_of(name) {
            if syspref.is_none_or(|syspref| syspref.default != value) {
                report.lines.push(PreferenceLine {
                    name: name.to_owned(),
                    // The dump has where the file is, not what it says of the Items.
                    fate: if name == OAI_FILE {
                        PreferenceFate::FieldRefuses(key.to_owned())
                    } else {
                        PreferenceFate::Choice(key.to_owned())
                    },
                });
            } else {
                report.at_default += 1;
            }
            continue;
        }
        if syspref.is_none_or(|syspref| syspref.default != value) {
            report.lines.push(PreferenceLine {
                name: name.to_owned(),
                fate: crate::koha_languages::refused_by(name, value)
                    .or_else(|| crate::koha_public_pages::refused_by(name, value))
                    .map_or_else(
                        || PreferenceFate::left(syspref),
                        |field| PreferenceFate::FieldRefuses(field.to_owned()),
                    ),
            });
        }
        match syspref {
            Some(syspref) if syspref.default == value => report.at_default += 1,
            Some(syspref) if syspref.secret => {
                report.secrets.push(name.to_owned());
                legacy_secret(&mut legacy, name);
            }
            Some(syspref) => {
                report.legacy.push(name.to_owned());
                legacy_entry(&mut legacy, syspref, value);
            }
            None => {
                report.unknown.push(name.to_owned());
                legacy_unknown(&mut legacy, name, value);
            }
        }
    }
    legacy
}

#[cfg(test)]
mod tests {
    use super::*;

    mod branches;
    mod portal;

    #[test]
    fn a_limited_account_keeps_to_the_fields_both_lists_of_koha_allow() {
        use crate::circulation_settings::ChoiceValue;
        let brought = |batch: &str, single: &str| {
            let dump = preferences(&[
                ("SubfieldsToAllowForRestrictedBatchmod", batch),
                ("SubfieldsToAllowForRestrictedEditing", single),
            ]);
            limited_item_fields(&Values::new(&dump.preferences)).map(|value| match value {
                ChoiceValue::OptionSet(set) => set.names(),
                other => panic!("{other:?}"),
            })
        };
        assert_eq!(brought("", ""), Some(Vec::new()));
        assert_eq!(
            brought("952$c 952$x", ""),
            Some(vec!["staff_note", "location"])
        );
        assert_eq!(
            brought("952$c 952$x", "952$x  952$7"),
            Some(vec!["staff_note"])
        );
        // Nothing in common, or only what Elzevir has no field for: not brought.
        assert_eq!(brought("952$c", "952$x"), None);
        assert_eq!(brought("952$p 995$f", ""), None);
    }

    fn rows(rows: &[(&str, &str)]) -> Vec<KohaPreference> {
        rows.iter()
            .map(|(name, value)| KohaPreference {
                name: (*name).to_owned(),
                value: (*value).to_owned(),
            })
            .collect()
    }

    fn preferences(rows_: &[(&str, &str)]) -> PrefsDump {
        PrefsDump {
            preferences: rows(rows_),
            ..PrefsDump::default()
        }
    }

    fn names(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(code, name)| ((*code).to_owned(), (*name).to_owned()))
            .collect()
    }

    fn table(text: &str) -> toml::Table {
        toml::from_str(text).unwrap()
    }

    /// docs/specs/catalog/cancelled-numbers.md, item 7.
    #[test]
    fn the_search_by_cancelled_numbers_comes_beside_the_words() {
        let config = prefs_config(&preferences(&[
            ("QueryAutoTruncate", "0"),
            ("SearchCancelledAndInvalidISBNandISSN", "1"),
        ]));
        let search = &table(&config.toml)["search"];
        assert_eq!(search["complete_words"], false.into());
        assert_eq!(search["cancelled_numbers"], true.into());
        let off = [("SearchCancelledAndInvalidISBNandISSN", "0")];
        let config = prefs_config(&preferences(&off));
        assert!(!config.toml.contains("[search]"), "{}", config.toml);
    }

    /// Whether the report says that the choice `key` did not take `name`.
    fn refused(config: &PrefsConfig, name: &str, key: &str) -> bool {
        config.report.lines.contains(&PreferenceLine {
            name: name.to_owned(),
            fate: PreferenceFate::FieldRefuses(key.to_owned()),
        })
    }

    #[test]
    fn defaults_are_left_out() {
        let config = prefs_config(&preferences(&[
            ("PreserveSerialNotes", "1"),
            ("makePreviousSerialAvailable", "0"),
            ("RenewSerialAddsSuggestion", "0"),
            ("RoutingSerials", "1"),
            ("RoutingListAddReserves", "0"),
            ("CalculateFundValuesIncludingTax", "1"),
            ("OrderPriceRounding", ""),
            ("AcqCreateItem", "ordering"),
            ("autoBarcode", "OFF"),
            ("QueryAutoTruncate", "1"),
            ("OAI-PMH", "0"),
            ("OAI-PMH:archiveID", "KOHA-OAI-TEST"),
            (
                "1PageOrderPDFText",
                "Order number must appear on all related correspondence, shipping papers and invoices. Notify us immediately if \n you are unable to supply item(s).",
            ),
        ]));
        assert_eq!(config.report.at_default, 13);
        assert!(config.report.placed.is_empty());
        assert_eq!(table(&config.toml), toml::Table::new());
    }

    #[test]
    fn receipt_item_statuses_come_from_the_two_preferences() {
        // Koha's empty default leaves received Items on order, where the Elzevir's
        // default makes them available; undoing keeps them as they are on both sides.
        let config = prefs_config(&preferences(&[
            ("AcqItemSetSubfieldsWhenReceived", ""),
            ("AcqItemSetSubfieldsWhenReceiptIsCancelled", " "),
        ]));
        assert_eq!(
            table(&config.toml)["acquisitions"],
            table("received_item_status = \"unchanged\"").into()
        );
        let config = prefs_config(&preferences(&[
            ("AcqItemSetSubfieldsWhenReceived", "7=0"),
            ("AcqItemSetSubfieldsWhenReceiptIsCancelled", "7=-1"),
        ]));
        assert_eq!(
            table(&config.toml)["acquisitions"],
            table("undone_receipt_item_status = -1").into()
        );
        let config = prefs_config(&preferences(&[
            ("AcqItemSetSubfieldsWhenReceived", "7=5"),
            ("AcqItemSetSubfieldsWhenReceiptIsCancelled", "7=0"),
        ]));
        assert_eq!(
            table(&config.toml)["acquisitions"],
            table("received_item_status = 5\nundone_receipt_item_status = \"available\"").into()
        );
        // Another subfield, or more than one, is for review.
        let config = prefs_config(&preferences(&[
            ("AcqItemSetSubfieldsWhenReceived", "7=0|y=BK"),
            ("AcqItemSetSubfieldsWhenReceiptIsCancelled", "o=1"),
        ]));
        assert!(!table(&config.toml).contains_key("acquisitions"));
        assert_eq!(config.report.legacy.len(), 2);
    }

    #[test]
    fn fields_get_their_values() {
        use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue, OptionName};
        let config = prefs_config(&preferences(&[
            ("DefaultLongOverdueDays", "30"),
            ("DefaultLongOverdueLostValue", "2"),
            ("DefaultLongOverdueSkipLostStatuses", "3, 4"),
            ("DefaultLongOverdueChargeValue", "2"),
            ("PatronAnonymizeDelay", "365"),
            ("QueryAutoTruncate", "0"),
            ("PreserveSerialNotes", "0"),
            ("makePreviousSerialAvailable", "1"),
            ("RenewSerialAddsSuggestion", "1"),
            ("RoutingSerials", "0"),
            ("RoutingListAddReserves", "1"),
            ("SerialsDefaultEmailAddress", " periodicos@example.org "),
            ("SerialsDefaultReplyTo", "respostas@example.org"),
            ("autoBarcode", "incremental"),
            ("StaffSerialIssueDisplayCount", "10"),
            ("OPACSerialIssueDisplayCount", " 100 "),
            ("CalculateFundValuesIncludingTax", "0"),
            ("OrderPriceRounding", "nearest_cent"),
            ("AcqCreateItem", "receiving"),
            ("AcquisitionsDefaultEmailAddress", " compras@example.org"),
            ("AcquisitionsDefaultReplyTo", "aquisicao@example.org"),
            ("ReplytoDefault", " atendimento@example.org"),
            ("ReturnpathDefault", "devolvidos@example.org"),
            ("AddressForFailedOverdueNotices", "avisos@example.org"),
            ("NoticeBcc", "copias@example.org"),
            ("ExpireReservesAutoFillEmail", "reservas@example.org"),
        ]));
        let toml = table(&config.toml);
        assert_eq!(
            toml["circulation"]["long_overdue"],
            table("days = 30\nlost_status = 2\ncharge = true\nskip_lost_statuses = [3, 4]").into()
        );
        assert_eq!(toml["privacy"]["anonymize_expired_days"], 365.into());
        assert_eq!(toml["search"]["complete_words"], false.into());
        assert!(!toml.contains_key("acquisitions"), "{toml:?}");
        for saved in [
            (ChoiceKey::CarryNotes, ChoiceValue::Boolean(false)),
            (ChoiceKey::PreviousIssueLoanable, ChoiceValue::Boolean(true)),
            (ChoiceKey::RenewalAddsSuggestion, ChoiceValue::Boolean(true)),
            (ChoiceKey::RoutingLists, ChoiceValue::Boolean(false)),
            (ChoiceKey::RoutingAddsHolds, ChoiceValue::Boolean(true)),
            (ChoiceKey::StaffIssueCount, ChoiceValue::WholeNumber(10)),
            (ChoiceKey::OpacIssueCount, ChoiceValue::WholeNumber(100)),
            (
                ChoiceKey::ClaimsFrom,
                ChoiceValue::Text("periodicos@example.org".to_owned()),
            ),
            (
                ChoiceKey::ClaimsReplyTo,
                ChoiceValue::Text("respostas@example.org".to_owned()),
            ),
            (
                ChoiceKey::CreateItems,
                ChoiceValue::Option(OptionName("receiving")),
            ),
            (ChoiceKey::FundValuesIncludeTax, ChoiceValue::Boolean(false)),
            (
                ChoiceKey::PriceRounding,
                ChoiceValue::Option(OptionName("nearest_cent")),
            ),
            (
                ChoiceKey::OrdersFrom,
                ChoiceValue::Text("compras@example.org".to_owned()),
            ),
            (
                ChoiceKey::OrdersReplyTo,
                ChoiceValue::Text("aquisicao@example.org".to_owned()),
            ),
        ] {
            let saved = (Choice(saved.0), saved.1);
            assert!(config.report.policy_choices.contains(&saved), "{saved:?}");
        }
        assert_eq!(
            toml["notices"],
            table(
                "email_reply_to = \"atendimento@example.org\"\n\
                 email_return_path = \"devolvidos@example.org\"\n\
                 overdue_report_to = \"avisos@example.org\"\n\
                 notice_copy_to = \"copias@example.org\"\n\
                 passed_on_report_to = \"reservas@example.org\""
            )
            .into()
        );
        assert_eq!(toml["catalog"]["auto_barcode"], "incremental".into());
        assert!(!toml.contains_key("opac"), "{toml:?}");
        assert!(!toml.contains_key("serials"), "{toml:?}");
        assert_eq!(config.report.placed.len(), 12);
        assert!(!toml.contains_key("koha_legacy"));
    }

    /// record-reports.md, item 27: the list moves when every address in it reads as one.
    #[test]
    fn the_catalogers_addresses_move_only_when_all_of_them_read() {
        let config = |list: &str| prefs_config(&preferences(&[("CatalogerEmails", list)]));
        let moved = config(" cat@example.org;acervo@example.org, ");
        assert_eq!(
            table(&moved.toml)["notices"]["mistakes_to"],
            "cat@example.org, acervo@example.org".into()
        );
        assert!(!config("").toml.contains("CatalogerEmails"));
        // One that does not read keeps the whole list for review.
        let left = table(&config("cat@example.org, ninguém").toml);
        assert!(!left.contains_key("notices"));
        assert_eq!(
            left["koha_legacy"]["CatalogerEmails"],
            "cat@example.org, ninguém".into()
        );
    }

    /// policy-choices.md, item 22: a policy choice is saved with the value Koha applied,
    /// default included, and never written to the file.
    #[test]
    fn a_policy_choice_goes_to_the_institution_row_not_to_the_file() {
        use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue};
        use crate::koha_switch_report::PreferenceFate;
        let choice = Choice(ChoiceKey::ReturnBeforeExpiry);
        for (koha, on) in [("1", true), ("0", false), ("", false), ("yes", true)] {
            let config = prefs_config(&preferences(&[("ReturnBeforeExpiry", koha)]));
            assert_eq!(
                config.report.policy_choices,
                [(choice, ChoiceValue::Boolean(on))],
                "{koha:?}"
            );
            assert!(
                !config.toml.contains("ReturnBeforeExpiry"),
                "{}",
                config.toml
            );
            assert!(config.report.legacy.is_empty());
        }
        let on = prefs_config(&preferences(&[("ReturnBeforeExpiry", "1")]));
        assert_eq!(
            on.report
                .lines
                .iter()
                .map(|line| &line.fate)
                .collect::<Vec<_>>(),
            [&PreferenceFate::Choice(
                "circulation.due_date.return_before_expiry".to_owned()
            )]
        );
        let off = prefs_config(&preferences(&[("ReturnBeforeExpiry", "0")]));
        assert!(off.report.lines.is_empty());
        assert_eq!(off.report.at_default, 1);
        // A dump without the preference leaves the choice as it is.
        assert!(
            prefs_config(&preferences(&[]))
                .report
                .policy_choices
                .is_empty()
        );
    }

    /// checkout.md, item 23f: a marker turns the check of the age on, and the other
    /// preference says whether staff may go on.
    #[test]
    fn the_two_preferences_of_the_age_become_one_choice() {
        use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue, OptionName};
        for (dump, expected) in [
            (&[("AgeRestrictionMarker", "")][..], "noblock"),
            (&[("AgeRestrictionOverride", "1")], "noblock"),
            (&[("AgeRestrictionMarker", "FSK|PEGI")], "block"),
            (
                &[
                    ("AgeRestrictionMarker", "FSK|PEGI"),
                    ("AgeRestrictionOverride", "0"),
                ],
                "block",
            ),
            (
                &[
                    ("AgeRestrictionMarker", "FSK|PEGI"),
                    ("AgeRestrictionOverride", "1"),
                ],
                "confirmation",
            ),
        ] {
            assert_eq!(
                prefs_config(&preferences(dump)).report.policy_choices,
                [(
                    Choice(ChoiceKey::YoungerThanAudience),
                    ChoiceValue::Option(OptionName(expected))
                )],
                "{dump:?}"
            );
        }
    }

    /// policy-choices.md, item 29: the loan and enrolment preferences go to the library's
    /// choices, no longer to the file; `cron` sends no notice in Koha's daily run.
    #[test]
    fn the_loan_choices_take_kohas_words() {
        use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue, OptionName};
        let word = |name| ChoiceValue::Option(OptionName(name));
        for (name, koha, choice, value) in [
            (
                "ManualRenewalPeriodBase",
                "now",
                ChoiceKey::RenewalBase,
                word("now"),
            ),
            (
                "AutomaticRenewalPeriodBase",
                "date_due",
                ChoiceKey::AutomaticRenewalBase,
                word("date_due"),
            ),
            (
                "AutoRenewalNotices",
                "preferences",
                ChoiceKey::AutomaticRenewalNotices,
                word("preferences"),
            ),
            (
                "AutoRenewalNotices",
                "never",
                ChoiceKey::AutomaticRenewalNotices,
                word("never"),
            ),
            (
                "AutoRenewalNotices",
                "cron",
                ChoiceKey::AutomaticRenewalNotices,
                word("never"),
            ),
            (
                "AllowPatronToControlAutorenewal",
                "1",
                ChoiceKey::PatronsControlAutomaticRenewal,
                ChoiceValue::Boolean(true),
            ),
            (
                "AudioAlerts",
                "1",
                ChoiceKey::DeskSounds,
                ChoiceValue::Boolean(true),
            ),
            (
                "CalendarFirstDayOfWeek",
                "1",
                ChoiceKey::FirstWeekday,
                word("1"),
            ),
            (
                "FilterSearchResultsByLoggedInBranch",
                "1",
                ChoiceKey::OwnBranchItems,
                ChoiceValue::Boolean(true),
            ),
            (
                "PatronAutoComplete",
                "0",
                ChoiceKey::PatronSuggestions,
                ChoiceValue::Boolean(false),
            ),
            (
                "OnSiteCheckouts",
                "1",
                ChoiceKey::OnSiteCheckouts,
                ChoiceValue::Boolean(true),
            ),
            (
                "RecordLocalUseOnReturn",
                "0",
                ChoiceKey::RecordLocalUse,
                ChoiceValue::Boolean(false),
            ),
            (
                "BorrowerRenewalPeriodBase",
                "combination",
                ChoiceKey::EnrolmentRenewalBase,
                word("combination"),
            ),
        ] {
            let config = prefs_config(&preferences(&[(name, koha)]));
            assert_eq!(
                config.report.policy_choices,
                [(Choice(choice), value)],
                "{name} {koha}"
            );
            assert_eq!(table(&config.toml), toml::Table::new(), "{name} {koha}");
        }
    }

    /// policy-choices.md, item 31: the hold preferences too, and Koha's empty total of
    /// holds is no limit, as zero is.
    #[test]
    fn the_hold_choices_take_kohas_values() {
        use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue};
        for (name, koha, choice, value) in [
            (
                "SuspendHoldsOpac",
                "0",
                ChoiceKey::PatronsSuspendHolds,
                ChoiceValue::Boolean(false),
            ),
            (
                "ExpireReservesMaxPickUpDelay",
                "1",
                ChoiceKey::ExpireWaitingHolds,
                ChoiceValue::Boolean(true),
            ),
            (
                "maxreserves",
                "50",
                ChoiceKey::TotalHoldsLimit,
                ChoiceValue::WholeNumber(50),
            ),
            (
                "maxreserves",
                "",
                ChoiceKey::TotalHoldsLimit,
                ChoiceValue::WholeNumber(0),
            ),
        ] {
            let config = prefs_config(&preferences(&[(name, koha)]));
            assert_eq!(
                config.report.policy_choices,
                [(Choice(choice), value)],
                "{name} {koha}"
            );
            assert_eq!(table(&config.toml), toml::Table::new(), "{name} {koha}");
        }
    }

    /// policy-choices.md, item 23: an amount preference is read as Perl compares it;
    /// a value the type cannot take is not brought, and the report says so.
    /// The computers of the library come as whole numbers of an address; a pattern that is
    /// no start of one lets nobody in (docs/specs/opac/restricted-pages.md, item 12).
    #[test]
    fn the_library_computers_come_only_as_addresses() {
        use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue};
        for (koha, kept) in [
            ("", Some("")),
            ("192.0.2.", Some("192.0.2.0/24")),
            ("192.0.2.7,198.51.100", Some("192.0.2.7 198.51.100.0/24")),
            (".*", None),
            ("192.0.2.7,^10", None),
        ] {
            let config = prefs_config(&preferences(&[("RestrictedPageLocalIPs", koha)]));
            let expected: Vec<_> = kept
                .map(|text| {
                    (
                        Choice(ChoiceKey::LibraryNetworks),
                        ChoiceValue::Text(text.to_owned()),
                    )
                })
                .into_iter()
                .collect();
            assert_eq!(config.report.policy_choices, expected, "{koha:?}");
        }
    }

    #[test]
    fn a_money_choice_reads_koha_amounts_and_refuses_what_is_not_one() {
        use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue, MoneyLimit};
        use crate::koha_switch_report::PreferenceFate;
        use elzevir_domain::catalog::Money;
        let cap = Choice(ChoiceKey::OverdueFineCap);
        for (koha, limit) in [
            ("", MoneyLimit::NoLimit),
            ("0", MoneyLimit::NoLimit),
            ("0.00", MoneyLimit::Above(Money(0))),
            ("20", MoneyLimit::Above(Money(2_000))),
            ("7.5", MoneyLimit::Above(Money(750))),
        ] {
            let config = prefs_config(&preferences(&[("MaxFine", koha)]));
            assert_eq!(
                config.report.policy_choices,
                [(cap, ChoiceValue::MoneyLimit(limit))],
                "{koha:?}"
            );
            assert!(!config.toml.contains("MaxFine"), "{}", config.toml);
        }
        let wrong = prefs_config(&preferences(&[("maxoutstanding", "-3")]));
        assert!(wrong.report.policy_choices.is_empty());
        assert_eq!(
            wrong
                .report
                .lines
                .iter()
                .map(|line| (line.name.as_str(), &line.fate))
                .collect::<Vec<_>>(),
            [(
                "maxoutstanding",
                &PreferenceFate::FieldRefuses("circulation.debt.hold_debt_limit".to_owned())
            )]
        );
        // Koha's own default is counted at the default, not listed.
        let default = prefs_config(&preferences(&[("maxoutstanding", "5")]));
        assert!(default.report.lines.is_empty());
        assert_eq!(default.report.at_default, 1);
    }

    /// loan-counts.md, item 6: the fields come whole or stay in the report, and an empty
    /// preference is Koha's default.
    #[test]
    fn the_fields_of_the_loan_counts_come_whole_or_not_at_all() {
        use crate::circulation_settings::{ChoiceKey, ChoiceValue};
        let read = |text: &str| match koha_choice_value(ChoiceKey::LoanCountFields, text) {
            Some(ChoiceValue::OptionSet(set)) => Some(set.names()),
            Some(other) => panic!("not a set: {other:?}"),
            None => None,
        };
        assert_eq!(read("homebranch|ccode"), Some(vec!["ccode", "homebranch"]));
        assert_eq!(read(""), Some(vec!["location", "itype", "ccode"]));
        assert_eq!(read("location|barcode"), None);
        let config = prefs_config(&preferences(&[("StatisticsFields", "location|barcode")]));
        assert!(config.report.policy_choices.is_empty());
        assert!(
            config
                .report
                .lines
                .iter()
                .any(|line| line.name == "StatisticsFields"),
            "{:?}",
            config.report.lines
        );
    }

    /// patron-form.md, item 9: any column of a field makes it required; only every one of
    /// them leaves it out; the rest has no field here.
    #[test]
    fn koha_two_ways_of_shortening_the_form_become_the_folded_fields() {
        use crate::circulation_settings::ChoiceValue;
        let folded = |prefs: &[(&str, &str)]| {
            let config = prefs_config(&preferences(prefs));
            let found = config
                .report
                .policy_choices
                .iter()
                .find(|(choice, _)| choice.0.key() == "circulation.enrolment.patron_folded_fields")
                .map(|(_, value)| value.clone());
            match found {
                Some(ChoiceValue::OptionSet(set)) => {
                    let mut names = set.names();
                    names.sort_unstable();
                    names
                }
                other => panic!("not a set: {other:?}"),
            }
        };
        let collapsed = "CollapseFieldsPatronAddForm";
        let quick = "PatronQuickAddFields";
        assert_eq!(folded(&[(collapsed, "")]), Vec::<&str>::new());
        assert_eq!(
            folded(&[(collapsed, "primary_address,alt_contact,lib_setup,messaging")]),
            ["address", "staff_note"]
        );
        assert_eq!(
            folded(&[(collapsed, "identity"), (quick, "")]),
            ["date_of_birth", "first_name", "preferred_name"]
        );
        assert_eq!(
            folded(&[(quick, "firstname|mobile|city|sex")]),
            [
                "cpf",
                "date_of_birth",
                "email",
                "external_id",
                "preferred_name",
                "second_email",
                "staff_note"
            ]
        );
        assert_eq!(
            folded(&[
                (collapsed, "primary_address"),
                (
                    quick,
                    "firstname|preferred_name|dateofbirth|email|emailpro|phone|address|borrowernotes"
                )
            ]),
            ["address", "cpf", "external_id"]
        );
    }

    #[test]
    fn the_columns_of_the_patron_form_become_its_fields() {
        use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue};
        let read = |name: &str, columns: &str| {
            let config = prefs_config(&preferences(&[(name, columns)]));
            match config.report.policy_choices.as_slice() {
                [(Choice(choice), ChoiceValue::OptionSet(set))] => {
                    let mut names = set.names();
                    names.sort_unstable();
                    (*choice, names)
                }
                other => panic!("not one set: {other:?}"),
            }
        };
        let (required, hidden) = (
            ChoiceKey::PatronRequiredFields,
            ChoiceKey::PatronHiddenFields,
        );
        assert_eq!(
            read(
                "BorrowerMandatoryField",
                "surname|cardnumber|sex|mobile|dateofbirth|city|preferred_name"
            ),
            (required, vec!["address", "date_of_birth", "phone"])
        );
        assert_eq!(
            read("BorrowerMandatoryField", "surname|cardnumber"),
            (required, vec![])
        );
        assert_eq!(
            read(
                "BorrowerUnwantedField",
                "email|emailpro|phonepro|borrowernotes|altcontactphone|preferred_name"
            ),
            (
                hidden,
                vec!["email", "preferred_name", "second_email", "staff_note"]
            )
        );
        let copied = ChoiceKey::DependentPrefillFields;
        assert_eq!(
            read(
                "PrefillGuaranteeField",
                "phone,email,streetnumber,address,city,state,zipcode,country"
            ),
            (copied, vec!["address", "email", "phone"])
        );
        assert_eq!(
            read(
                "PrefillGuaranteeField",
                "surname,mobile,B_city,altcontactphone"
            ),
            (copied, vec!["phone", "surname"])
        );
        assert_eq!(read("PrefillGuaranteeField", ""), (copied, vec![]));
    }

    /// high-holds.md, part b: a whole number reads empty as 0 and takes only digits; a set
    /// takes Koha's names in any order and refuses a name it does not list.
    /// privacy-policy-consent.md, item 19: Koha's empty is never, and its 0 the next run.
    #[test]
    fn the_days_to_change_ones_mind_read_kohas_zero_as_the_next_day() {
        use crate::circulation_settings::ChoiceValue;
        let choice = elzevir_data::policy_choice::ChoiceKey::UnsubscribeReflectionDays;
        for (koha, days) in [
            ("", Some(0)),
            ("0", Some(1)),
            ("30", Some(30)),
            ("thirty", None),
        ] {
            assert_eq!(
                koha_choice_value(choice, koha),
                days.map(ChoiceValue::WholeNumber),
                "{koha:?}"
            );
        }
    }

    #[test]
    fn the_three_preferences_of_the_notice_address_become_one_choice() {
        use NoticeEmail::{Both, First, FirstThenSecond, Second, SecondThenFirst};
        const ORDER: &str = "email|emailpro|B_email";
        for (primary, precedence, selection, wanted) in [
            ("", ORDER, "", Some(FirstThenSecond)),
            ("", "emailpro | email | B_email", "", Some(SecondThenFirst)),
            ("", "emailpro|B_email", "", Some(Second)),
            ("", "B_email|email", "", Some(First)),
            ("", "B_email", "", None),
            ("phone", ORDER, "", Some(FirstThenSecond)),
            ("email", "emailpro|email", "", Some(First)),
            ("emailpro", ORDER, "email", Some(Second)),
            ("B_email", ORDER, "", None),
            ("cardnumber", ORDER, "", None),
            ("MULTI", ORDER, "email,emailpro", Some(Both)),
            ("MULTI", ORDER, "email,B_email", Some(First)),
            ("MULTI", ORDER, "emailpro", Some(Second)),
            ("MULTI", ORDER, "", None),
        ] {
            assert_eq!(
                koha_notice_email(primary, precedence, selection),
                wanted,
                "{primary:?} {precedence:?} {selection:?}"
            );
        }
    }

    #[test]
    fn the_notice_address_is_read_from_the_three_preferences_together() {
        let choice = |rows: &[(&str, &str)]| {
            prefs_config(&preferences(rows))
                .report
                .policy_choices
                .iter()
                .find(|(choice, _)| choice.0.key() == "circulation.enrolment.notice_email")
                .map(|(_, value)| value.clone())
        };
        let named = |name| {
            Some(crate::circulation_settings::ChoiceValue::Option(
                crate::circulation_settings::OptionName(name),
            ))
        };
        assert_eq!(choice(&[]), None, "a dump without them brings nothing");
        // What Koha installs is the default the registry gives the choice.
        assert_eq!(
            choice(&[("EmailFieldPrecedence", "email|emailpro|B_email")]),
            named("first_then_second")
        );
        assert_eq!(
            choice(&[
                ("EmailFieldPrimary", "MULTI"),
                ("EmailFieldSelection", "email,emailpro")
            ]),
            named("both")
        );
        // The order is not in the dump, so it is Koha's default.
        assert_eq!(
            choice(&[("EmailFieldPrimary", "")]),
            named("first_then_second")
        );
        assert_eq!(choice(&[("EmailFieldPrimary", "cardnumber")]), None);
    }

    #[test]
    fn the_last_patrons_read_kohas_two_preferences() {
        use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue};
        for (on, count, kept) in [("0", "10", 0), ("1", "10", 10), ("1", "0", 0)] {
            let config = prefs_config(&preferences(&[
                ("showLastPatron", on),
                ("showLastPatronCount", count),
            ]));
            assert_eq!(
                config.report.policy_choices,
                [(
                    Choice(ChoiceKey::LastPatrons),
                    ChoiceValue::WholeNumber(kept)
                )],
                "{on} {count}"
            );
        }
    }

    #[test]
    fn the_days_of_the_last_borrowers_read_kohas_two_preferences() {
        use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue};
        for (on, days, kept) in [("0", "30", 0), ("1", "30", 30), ("1", "0", 1), ("1", "", 1)] {
            let config = prefs_config(&preferences(&[
                ("AnonymizeLastBorrower", on),
                ("AnonymizeLastBorrowerDays", days),
            ]));
            assert_eq!(
                config.report.policy_choices,
                [(
                    Choice(ChoiceKey::LastBorrowersDays),
                    ChoiceValue::WholeNumber(kept)
                )],
                "{on} {days}"
            );
        }
    }

    #[test]
    fn the_high_holds_choices_read_kohas_numbers_and_sets() {
        use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue, OptionSet};
        let value = Choice(ChoiceKey::DecreaseLoanHighHoldsValue);
        for (koha, number) in [("", 0), ("0", 0), ("12", 12)] {
            let config = prefs_config(&preferences(&[("decreaseLoanHighHoldsValue", koha)]));
            assert_eq!(
                config.report.policy_choices,
                [(value, ChoiceValue::WholeNumber(number))],
                "{koha:?}"
            );
        }
        for wrong in ["-1", "3 days", "1.5"] {
            let config = prefs_config(&preferences(&[("decreaseLoanHighHoldsDuration", wrong)]));
            assert!(config.report.policy_choices.is_empty(), "{wrong:?}");
        }
        let statuses = Choice(ChoiceKey::DecreaseLoanHighHoldsIgnoreStatuses);
        let config = prefs_config(&preferences(&[(
            "decreaseLoanHighHoldsIgnoreStatuses",
            "withdrawn,damaged",
        )]));
        assert_eq!(
            config.report.policy_choices,
            [(
                statuses,
                ChoiceValue::OptionSet(OptionSet::from_text("damaged,withdrawn").unwrap())
            )]
        );
        let unknown = prefs_config(&preferences(&[(
            "decreaseLoanHighHoldsIgnoreStatuses",
            "damaged,shelved",
        )]));
        assert!(unknown.report.policy_choices.is_empty());
        let control = prefs_config(&preferences(&[("decreaseLoanHighHoldsControl", "dynamic")]));
        assert_eq!(control.report.policy_choices.len(), 1);
    }

    #[test]
    fn every_koha_barcode_format_has_a_setting() {
        use elzevir_domain::barcode::AutoBarcode;
        // automatic-barcodes.md, item 19.
        for (koha, elzevir) in [
            ("incremental", "incremental"),
            ("annual", "annual"),
            ("hbyymmincr", "branch_year_month"),
            ("EAN13", "ean13"),
        ] {
            let config = prefs_config(&preferences(&[("autoBarcode", koha)]));
            let toml = table(&config.toml);
            assert_eq!(toml["catalog"]["auto_barcode"], elzevir.into());
            assert!(!toml.contains_key("koha_legacy"));
        }
        let off = table(&prefs_config(&preferences(&[("autoBarcode", "OFF")])).toml);
        assert!(!off.contains_key("catalog") && !off.contains_key("koha_legacy"));
        let report = |koha: &str| prefs_config(&preferences(&[("autoBarcode", koha)])).report;
        assert_eq!(report("OFF").auto_barcode, Some(AutoBarcode::Off));
        assert_eq!(
            report("hbyymmincr").auto_barcode,
            Some(AutoBarcode::BranchYearMonth)
        );
        assert_eq!(report("yearly").auto_barcode, None);
        assert_eq!(report("").auto_barcode, None);
        let unknown = table(&prefs_config(&preferences(&[("autoBarcode", "yearly")])).toml);
        assert!(!unknown.contains_key("catalog"));
        assert_eq!(unknown["koha_legacy"]["autoBarcode"], "yearly".into());
    }

    #[test]
    fn the_first_location_of_new_items_is_reported_to_the_switch() {
        // docs/specs/catalog/items.md, item 47.
        let place = |koha: &str| {
            let dump = preferences(&[("NewItemsDefaultLocation", koha)]);
            prefs_config(&dump).report.new_item_place
        };
        assert_eq!(place(" PROC "), Some("PROC".to_owned()));
        assert_eq!(place(" "), None);
        assert_eq!(prefs_config(&preferences(&[])).report.new_item_place, None);
    }

    #[test]
    fn a_claims_address_that_is_not_one_stays_for_review() {
        let config = prefs_config(&preferences(&[
            ("SerialsDefaultEmailAddress", "not an address"),
            ("SerialsDefaultReplyTo", "  "),
        ]));
        let toml = table(&config.toml);
        assert!(!toml.contains_key("serials"));
        assert!(refused(
            &config,
            "SerialsDefaultEmailAddress",
            "technical.serials.claims_from"
        ));
        assert!(config.report.placed.is_empty());
        let orders = prefs_config(&preferences(&[(
            "AcquisitionsDefaultReplyTo",
            "not an address",
        )]));
        let toml = table(&orders.toml);
        assert!(!toml.contains_key("acquisitions"));
        assert!(refused(
            &orders,
            "AcquisitionsDefaultReplyTo",
            "technical.acquisitions.orders_reply_to"
        ));
    }

    #[test]
    fn marc_order_mappings_keep_what_lines_and_items_have() {
        let config = prefs_config(&preferences(&[
            (
                "MarcFieldsToOrder",
                "# vendor file\nprice: 947$a|947$c\nquantity: \"969$h\"\nbudget_code: 922$a\n",
            ),
            (
                "MarcItemFieldsToOrder",
                "homebranch: 975$a\nitype: 975$y\nloc: 975$c\nnotforloan: 975$7\n",
            ),
        ]));
        let toml = table(&config.toml);
        assert_eq!(
            toml["acquisitions"]["marc_order"],
            table(
                "price = \"947$a|947$c\"\nquantity = \"969$h\"\nfund = \"922$a\"\n\
                 [items]\nhome_branch = \"975$a\"\npolicy = \"975$y\"\nlocation = \"975$c\""
            )
            .into()
        );
        let placed: Vec<&str> = config
            .report
            .placed
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(placed, ["MarcFieldsToOrder"]);
        // `notforloan` has no column here, so the whole mapping stays for review too.
        assert!(
            toml["koha_legacy"]["MarcItemFieldsToOrder"]
                .as_str()
                .unwrap()
                .contains("notforloan")
        );
        let config = prefs_config(&preferences(&[(
            "MarcFieldsToOrder",
            "price:\n  - 947$a\n",
        )]));
        let toml = table(&config.toml);
        assert!(!toml.contains_key("acquisitions"));
        assert!(config.report.placed.is_empty());
    }

    #[test]
    fn an_issue_count_outside_one_to_one_hundred_stays_for_review() {
        let config = prefs_config(&preferences(&[
            ("StaffSerialIssueDisplayCount", "0"),
            ("OPACSerialIssueDisplayCount", "101"),
        ]));
        let toml = table(&config.toml);
        assert!(!toml.contains_key("serials") && !toml.contains_key("opac"));
        assert!(refused(
            &config,
            "StaffSerialIssueDisplayCount",
            "technical.serials.staff_issue_count"
        ));
        assert!(refused(
            &config,
            "OPACSerialIssueDisplayCount",
            "technical.serials.opac_issue_count"
        ));
        // Koha's default is the Elzevir's too, so nothing is written.
        let config = prefs_config(&preferences(&[("StaffSerialIssueDisplayCount", "3")]));
        assert_eq!(table(&config.toml), toml::Table::new());
        assert!(config.report.placed.is_empty());
    }

    #[test]
    fn cover_sources_are_those_koha_had_on_in_elzevirs_order() {
        let config = prefs_config(&preferences(&[
            ("OPACAmazonCoverImages", "1"),
            ("GoogleJackets", "0"),
            ("OpenLibraryCovers", "1"),
            ("AmazonCoverImages", "1"),
        ]));
        let toml = table(&config.toml);
        assert_eq!(
            toml["covers"]["sources"],
            toml::Value::Array(vec![
                "open_library".into(),
                "amazon".into(),
                "internet_archive".into()
            ])
        );
        assert_eq!(config.report.placed.len(), 3);
        assert_eq!(config.report.cover_sources, Some(3));
        // The staff interface's own Amazon switch goes to review, not to sources.
        assert_eq!(config.report.legacy, ["AmazonCoverImages"]);
        // None on: written empty, and reported.
        let config = prefs_config(&preferences(&[
            ("OpenLibraryCovers", "0"),
            ("GoogleJackets", "0"),
            ("OPACAmazonCoverImages", "0"),
        ]));
        assert_eq!(
            table(&config.toml)["covers"]["sources"],
            toml::Value::Array(Vec::new())
        );
        assert_eq!(config.report.cover_sources, Some(0));
        // All three on is the default, left out.
        let config = prefs_config(&preferences(&[
            ("OpenLibraryCovers", "1"),
            ("GoogleJackets", "1"),
            ("OPACAmazonCoverImages", "1"),
        ]));
        assert!(!table(&config.toml).contains_key("covers"));
        assert_eq!(config.report.cover_sources, None);
        assert_eq!(config.report.placed.len(), 3);
    }

    #[test]
    fn koha_charges_only_at_the_same_lost_value() {
        let config = prefs_config(&preferences(&[
            ("DefaultLongOverdueDays", "30"),
            ("DefaultLongOverdueLostValue", "1"),
            ("DefaultLongOverdueChargeValue", "2"),
        ]));
        assert_eq!(
            table(&config.toml)["circulation"]["long_overdue"]["charge"],
            false.into()
        );
    }

    #[test]
    fn half_of_the_long_overdue_pair_is_left_for_review() {
        let config = prefs_config(&preferences(&[
            ("DefaultLongOverdueDays", "30"),
            ("DefaultLongOverdueLostValue", ""),
            ("PatronAnonymizeDelay", "a year"),
        ]));
        let toml = table(&config.toml);
        assert!(!toml.contains_key("circulation"));
        assert!(!toml.contains_key("privacy"));
        assert_eq!(
            toml["koha_legacy"],
            table("DefaultLongOverdueDays = \"30\"\nPatronAnonymizeDelay = \"a year\"").into()
        );
        assert_eq!(
            config.report.legacy,
            ["DefaultLongOverdueDays", "PatronAnonymizeDelay"]
        );
        assert!(config.toml.contains(
            "# Koha default: \"\"; its field, [privacy] anonymize_expired_days, does not take this value\n"
        ));
    }

    #[test]
    fn the_address_of_the_privacy_policy_comes_and_any_other_text_is_left_for_review() {
        let address = [("PrivacyPolicyURL", " https://example.org/privacy ")];
        let config = prefs_config(&preferences(&address));
        assert_eq!(
            table(&config.toml)["privacy"],
            table("policy_url = \"https://example.org/privacy\"").into()
        );
        for wrong in ["example.org/privacy", "javascript:alert(1)"] {
            let config = prefs_config(&preferences(&[("PrivacyPolicyURL", wrong)]));
            assert!(!table(&config.toml).contains_key("privacy"), "{wrong}");
            assert_eq!(config.report.legacy, ["PrivacyPolicyURL"], "{wrong}");
        }
    }

    #[test]
    fn oai_is_written_turned_off() {
        let config = prefs_config(&preferences(&[
            ("OAI-PMH", "1"),
            ("OAI-PMH:archiveID", "biblioteca"),
            ("OAI-PMH:MaxCount", "100"),
            ("LibraryName", "Biblioteca Pública"),
            ("KohaAdminEmailAddress", "biblioteca@example.org"),
            ("OPACBaseURL", "https://opac.example.org/"),
        ]));
        let expected = table(
            "enabled = false\nrepository_identifier = \"biblioteca\"\n\
             base_url = \"https://opac.example.org/oai\"\nrepository_name = \"Biblioteca Pública\"\n\
             admin_email = [\"biblioteca@example.org\"]\nmax_count = 100",
        );
        assert_eq!(table(&config.toml)["oai"], expected.into());
        assert!(config.report.oai_to_review);
        assert_eq!(config.report.placed.len(), 6);
    }

    #[test]
    fn the_file_of_the_formats_is_left_for_the_library_to_decide() {
        let key = "catalog.portal.harvest_items";
        for (value, fate) in [
            (
                "/etc/koha/oai.yaml",
                Some(PreferenceFate::FieldRefuses(key.to_owned())),
            ),
            ("", None),
        ] {
            let preferences = [KohaPreference {
                name: OAI_FILE.to_owned(),
                value: value.to_owned(),
            }];
            let mut report = PrefsReport::default();
            legacy(&Values::new(&preferences), &mut report);
            assert_eq!(report.lines.into_iter().map(|line| line.fate).next(), fate);
        }
    }

    #[test]
    fn without_oai_its_values_are_reviewed() {
        let config = prefs_config(&preferences(&[("LibraryName", "Biblioteca")]));
        assert_eq!(
            table(&config.toml)["koha_legacy"]["LibraryName"],
            "Biblioteca".into()
        );
        assert_eq!(
            config
                .report
                .library_name
                .as_ref()
                .map(crate::appearance::LibraryName::as_str),
            Some("Biblioteca")
        );
    }

    #[test]
    fn styles_and_scripts_are_named_for_review_without_their_values() {
        let config = prefs_config(&preferences(&[
            ("opacusercss", "#logo { background: url(x.png) }"),
            ("OPACUserJS", ""),
            ("opaclayoutstylesheet", "opac.css"),
            ("IntranetFavicon", "https://example.org/icon.ico"),
            ("LibraryName", "<p>Biblioteca</p><br/>Exemplo"),
            ("OPACNoResultsFound", "<p>Pergunte no balcão</p>"),
            ("RestrictedPageTitle", "Bases de dados"),
            ("RestrictedPageContent", "<p>Peça a senha</p>"),
        ]));
        assert_eq!(
            config.report.no_results.as_deref(),
            Some("<p>Pergunte no balcão</p>")
        );
        assert_eq!(
            config.report.restricted_page,
            Some(crate::koha_migration::KohaRestrictedPage {
                title: "Bases de dados".to_owned(),
                html: "<p>Peça a senha</p>".to_owned(),
            })
        );
        assert_eq!(
            config.report.appearance_review,
            ["OPACUserCSS", "IntranetFavicon"]
        );
        assert_eq!(
            config
                .report
                .library_name
                .as_ref()
                .map(crate::appearance::LibraryName::as_str),
            Some("Biblioteca Exemplo")
        );
        assert_eq!(prefs_config(&preferences(&[])).report.library_name, None);
    }

    #[test]
    fn unknown_names_secrets_and_case() {
        let config = prefs_config(&preferences(&[
            ("LocalPreference", "x"),
            ("SMSSendPassword", "hunter2"),
            ("opacuserjs", "alert(\"oi\");\n\\"),
            ("queryautotruncate", "0"),
        ]));
        let toml = table(&config.toml);
        assert_eq!(toml["koha_legacy"]["LocalPreference"], "x".into());
        assert_eq!(
            toml["koha_legacy"]["OPACUserJS"],
            "alert(\"oi\");\n\\".into()
        );
        assert_eq!(toml["search"]["complete_words"], false.into());
        assert!(!config.toml.contains("hunter2"));
        assert!(
            config
                .toml
                .contains("# SMSSendPassword: a password or a key, not copied\n")
        );
        assert_eq!(config.report.unknown, ["LocalPreference"]);
        assert_eq!(config.report.secrets, ["SMSSendPassword"]);
        assert_eq!(config.report.legacy, ["OPACUserJS"]);
    }

    #[test]
    fn self_registration_names_koha_codes() {
        use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue};
        let mut dump = preferences(&[
            ("PatronSelfRegistration", "1"),
            ("PatronSelfRegistrationDefaultCategory", "temp"),
            ("PatronSelfRegistrationLibraryList", "CPL|GONE| mpl"),
            ("PatronSelfRegistrationExpireTemporaryAccountsDelay", "30"),
            ("OPACBaseURL", "https://opac.example.org/"),
        ]);
        dump.categories = Some(names(&[("temp", "Waiting")]));
        dump.branches = Some(names(&[("cpl", "Centerville"), ("mpl", "Midway")]));
        let config = prefs_config(&dump);
        let expected = table(
            "self_registration_category = \"Waiting\"\n\
             self_registration_branches = [\"Centerville\", \"Midway\"]",
        );
        assert_eq!(table(&config.toml)["opac"], expected.into());
        assert!(!config.report.opac_to_review && !config.report.opac_codes);
        assert_eq!(config.report.placed.len(), 2, "the address is not needed");
        for saved in [
            (
                Choice(ChoiceKey::SelfRegistration),
                ChoiceValue::Boolean(true),
            ),
            (
                Choice(ChoiceKey::SelfRegistrationWaitingDays),
                ChoiceValue::WholeNumber(30),
            ),
        ] {
            assert!(config.report.policy_choices.contains(&saved), "{saved:?}");
        }
        assert_eq!(
            table(&config.toml)["koha_legacy"]["OPACBaseURL"],
            "https://opac.example.org/".into()
        );
    }

    /// The choices of the patron's account go to the library's own row, not to the file
    /// (policy-choices.md, item 36).
    #[test]
    fn what_patrons_do_in_their_account_is_saved_as_choices() {
        use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue};
        let config = prefs_config(&preferences(&[
            ("OPACPatronDetails", "0"),
            ("OpacPasswordChange", "0"),
            ("AutoApprovePatronProfileSettings", "1"),
        ]));
        assert!(!table(&config.toml).contains_key("opac"));
        let mut saved = config.report.policy_choices.clone();
        saved.sort_by_key(|(choice, _)| *choice);
        let mut expected = vec![
            (
                Choice(ChoiceKey::PatronDetails),
                ChoiceValue::Boolean(false),
            ),
            (
                Choice(ChoiceKey::ApproveDetails),
                ChoiceValue::Boolean(true),
            ),
            (
                Choice(ChoiceKey::PasswordChange),
                ChoiceValue::Boolean(false),
            ),
        ];
        expected.sort_by_key(|(choice, _)| *choice);
        assert_eq!(saved, expected);
    }

    /// An OPAC that Koha kept closed does not open closed here (maintenance.md, item 6).
    #[test]
    fn a_closed_opac_is_listed_and_not_brought() {
        use crate::circulation_settings::ChoiceKey;
        assert_eq!(koha_choice_value(ChoiceKey::Maintenance, "1"), None);
        assert_eq!(
            koha_choice_value(ChoiceKey::Maintenance, "0"),
            Some(crate::circulation_settings::ChoiceValue::Boolean(false))
        );
        let config = prefs_config(&preferences(&[("OpacMaintenance", "1")]));
        assert!(config.report.policy_choices.is_empty());
    }
}
