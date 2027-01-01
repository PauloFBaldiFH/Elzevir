// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's electronic resources, read for the switch
//! (docs/specs/acquisitions/electronic-resources.md, section 11): the agreements with the
//! licences they are under, the packages with their titles, and the reports of usage as they
//! were sent. What Koha says and has no field here goes to a note, never away in silence.

mod agreements;
mod packages;

use std::collections::{BTreeMap, HashSet};

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::interlibrary::fitted;
use super::transfer_limits::preference;
use super::{KohaPlan, number, text};
use crate::authority_duplicates::folded;
use crate::online_collection::agreements::{AgreementDetails, PersonRole, RelationKind};
use crate::online_collection::packages::PackageDetails;
use crate::online_collection::platforms::PlatformDetails;
use crate::online_collection::titles::KeyedTitle;

/// Rows of one command.
pub const ONLINE_ROWS_PER_COMMAND: usize = 500;

/// An agreement of Koha, which keeps its number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaAgreement {
    /// `agreement_id`.
    pub number: i64,
    /// `vendor_id`.
    pub vendor: Option<u64>,
    /// The logins of the staff who look after it.
    pub people: Vec<(String, PersonRole)>,
    /// The rest, with neither vendor, people, nor related agreements.
    pub details: AgreementDetails,
}

/// What an agreement of Koha is to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaRelation {
    /// The agreement it is said of.
    pub of: i64,
    /// The other one.
    pub to: i64,
    /// What it is to the other.
    pub kind: RelationKind,
}

/// A package of Koha, which keeps its number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaPackage {
    /// `package_id`.
    pub number: i64,
    /// `vendor_id`.
    pub vendor: Option<u64>,
    /// The rest, with the agreements by their numbers and without the vendor.
    pub details: PackageDetails,
}

/// Where the usage of Koha came from, which stands here as a platform out of use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaPlatform {
    /// `erm_usage_data_provider_id`.
    pub number: i64,
    /// What it is.
    pub details: PlatformDetails,
}

/// A title that Koha ties to a record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaTitleTie {
    /// The package.
    pub package: i64,
    /// The key of the title in the package.
    pub key: String,
    /// Which of the titles with that key.
    pub place: u32,
    /// `biblio_id`.
    pub biblionumber: u64,
}

/// What one command brings: agreements before what names them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KohaOnlineBatch {
    /// Agreements.
    Agreements(Vec<KohaAgreement>),
    /// What they are to one another.
    Relations(Vec<KohaRelation>),
    /// Platforms.
    Platforms(Vec<KohaPlatform>),
    /// Packages.
    Packages(Vec<KohaPackage>),
    /// The records of titles that came already.
    Ties(Vec<KohaTitleTie>),
}

impl KohaOnlineBatch {
    /// How many things it brings.
    #[must_use]
    pub const fn len(&self) -> usize {
        match self {
            Self::Agreements(some) => some.len(),
            Self::Relations(some) => some.len(),
            Self::Platforms(some) => some.len(),
            Self::Packages(some) => some.len(),
            Self::Ties(some) => some.len(),
        }
    }

    /// Whether it brings nothing.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// What the writes did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KohaOnlineMigrated {
    /// Agreements added.
    pub agreements: usize,
    /// Relations between them added.
    pub relations: usize,
    /// Platforms added.
    pub platforms: usize,
    /// Packages added.
    pub packages: usize,
    /// Titles tied to the record Koha says.
    pub tied: usize,
    /// Titles whose record did not come.
    pub without_record: usize,
    /// Agreements and packages whose vendor did not come, which name none.
    pub without_vendor: usize,
}

impl KohaOnlineMigrated {
    /// Adds what another write did.
    pub const fn add(&mut self, other: Self) {
        self.agreements += other.agreements;
        self.relations += other.relations;
        self.platforms += other.platforms;
        self.packages += other.packages;
        self.tied += other.tied;
        self.without_record += other.without_record;
        self.without_vendor += other.without_vendor;
    }
}

/// A document of an agreement of Koha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaAgreementFile {
    /// The agreement.
    pub agreement: i64,
    /// `file_name`.
    pub name: String,
    /// `file_description`, and what Koha says beside it.
    pub description: String,
    /// `uploaded_on`, read as UTC, for the dump does not say its zone.
    pub added_at: Option<Timestamp>,
    /// `file_content`.
    pub bytes: Vec<u8>,
}

/// The titles of a package of Koha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaPackageTitles {
    /// The package.
    pub package: i64,
    /// Its titles.
    pub titles: Vec<KeyedTitle>,
    /// Those that Koha ties to a record.
    pub ties: Vec<KohaTitleTie>,
}

/// A report of usage, as it was sent to Koha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaCounterFile {
    /// The platform.
    pub platform: i64,
    /// `filename`.
    pub name: String,
    /// `date_uploaded`.
    pub on: Option<Date>,
    /// `file_content`.
    pub bytes: Vec<u8>,
}

/// The electronic resources of a Koha, and what reading them found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaOnline {
    /// Whether the module is on after the switch: `ERMModule` is.
    pub used: bool,
    /// The agreements.
    pub agreements: Vec<KohaAgreement>,
    /// What they are to one another, each pair once.
    pub relations: Vec<KohaRelation>,
    /// Their documents.
    pub files: Vec<KohaAgreementFile>,
    /// The platforms.
    pub platforms: Vec<KohaPlatform>,
    /// The packages.
    pub packages: Vec<KohaPackage>,
    /// Their titles.
    pub titles: Vec<KohaPackageTitles>,
    /// The reports of usage, in the order they were sent.
    pub usage: Vec<KohaCounterFile>,
    /// What stayed behind, or came another way.
    pub left: KohaOnlineLeft,
}

/// What of the electronic resources stayed in Koha, or came another way.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaOnlineLeft {
    /// The names of the licences of no agreement.
    pub licenses: Vec<String>,
    /// Words of the library's own lists, which came in a note.
    pub own_words: usize,
    /// People of an agreement who have no account here.
    pub people: usize,
    /// Agreements with two periods that share a day.
    pub overlaps: usize,
    /// Lines past the most an agreement takes.
    pub past_the_most: usize,
    /// Titles in no package.
    pub titles_in_no_package: usize,
    /// Titles with a day, an address, or a moving wall that is none.
    pub odd_titles: usize,
    /// The names of the providers of usage without an address on the web.
    pub providers: Vec<String>,
    /// Documents and reports without their bytes, or past what the switch reads.
    pub unread: usize,
    /// Texts longer than here, cut.
    pub cut: usize,
}

impl KohaOnline {
    /// Whether there is nothing to bring.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.agreements.is_empty() && self.packages.is_empty() && self.platforms.is_empty()
    }

    /// The commands that bring the agreements, the platforms, and the packages, in order.
    pub fn batches(&self) -> impl Iterator<Item = KohaOnlineBatch> {
        let agreements = self.agreements.chunks(ONLINE_ROWS_PER_COMMAND);
        let relations = self.relations.chunks(ONLINE_ROWS_PER_COMMAND);
        let platforms = self.platforms.chunks(ONLINE_ROWS_PER_COMMAND);
        let packages = self.packages.chunks(ONLINE_ROWS_PER_COMMAND);
        agreements
            .map(|some| KohaOnlineBatch::Agreements(some.to_vec()))
            .chain(relations.map(|some| KohaOnlineBatch::Relations(some.to_vec())))
            .chain(platforms.map(|some| KohaOnlineBatch::Platforms(some.to_vec())))
            .chain(packages.map(|some| KohaOnlineBatch::Packages(some.to_vec())))
    }
}

/// Reads them into the plan, after the staff, whom the agreements name.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let mut online = KohaOnline {
        used: preference(tables, "ERMModule").as_deref() == Some("1"),
        ..KohaOnline::default()
    };
    let source = Source { tables };
    let logins = (plan.staff_accounts.accounts.iter())
        .map(|staff| (staff.borrowernumber, staff.login.clone()))
        .collect();
    agreements::read(&source, &logins, &mut online);
    packages::read(&source, &mut online);
    plan.online = online;
}

/// The tables of the dump.
struct Source<'a> {
    tables: &'a BTreeMap<Table, Vec<Row>>,
}

impl Source<'_> {
    fn rows(&self, table: Table) -> &[Row] {
        self.tables.get(&table).map_or(&[][..], Vec::as_slice)
    }

    /// The word of the library for `code` in one of its lists, or the code.
    fn word(&self, category: &str, code: &str) -> String {
        self.rows(Table::AuthorisedValues)
            .iter()
            .find(|row| {
                text(row, "category").as_deref() == Some(category)
                    && text(row, "authorised_value").as_deref() == Some(code)
            })
            .and_then(|row| text(row, "lib"))
            .unwrap_or_else(|| code.to_owned())
    }
}

/// The number of a row, as the store keeps numbers.
fn id(row: &Row, column: &str) -> Option<i64> {
    i64::try_from(number(text(row, column).as_deref())?).ok()
}

/// `name`, told from those already in `taken` by the number of Koha.
fn distinct(name: String, number: i64, most: usize, taken: &mut HashSet<String>) -> String {
    if taken.insert(folded(&name)) {
        return name;
    }
    let end = format!(" ({number})");
    let kept = most.saturating_sub(end.chars().count());
    let name: String = name.chars().take(kept).chain(end.chars()).collect();
    taken.insert(folded(&name));
    name
}

#[cfg(test)]
mod tests;
