// SPDX-License-Identifier: GPL-3.0-or-later
//! The packages of Koha with their titles, and the reports of usage as they were sent
//! (docs/specs/acquisitions/electronic-resources.md, items 66 to 69).

use std::collections::{BTreeMap, HashSet};

use elzevir_domain::acquisitions::kbart::{ListedTitle, PartialDay, read_list};

use super::{KohaCounterFile, KohaOnline, KohaPackage, KohaPackageTitles, KohaPlatform};
use super::{KohaTitleTie, Source, distinct, fitted, id};
use crate::koha_migration::dump::{Row, Table};
use crate::koha_migration::{date, number, text};
use crate::online_collection::agreements::AgreementId;
use crate::online_collection::packages::{
    MAX_AGREEMENTS, PackageChoice, PackageContent, PackageDetails,
};
use crate::online_collection::platforms::{MAX_PLATFORM_NAME, PlatformDetails};
use crate::online_collection::titles::keyed;
use crate::online_collection::{MAX_NAME_CHARS, MAX_NOTE_CHARS, MAX_TEXT_CHARS, is_address};

/// The columns of `erm_eholdings_titles` as KBART calls them, for the reader of the file.
///
/// Koha: `Koha::BackgroundJob::ImportKBARTFile`, where `title_id` becomes `external_id`.
const COLUMNS: &[(&str, &str)] = &[
    ("publication_title", "publication_title"),
    ("print_identifier", "print_identifier"),
    ("online_identifier", "online_identifier"),
    ("date_first_issue_online", "date_first_issue_online"),
    ("num_first_vol_online", "num_first_vol_online"),
    ("num_first_issue_online", "num_first_issue_online"),
    ("date_last_issue_online", "date_last_issue_online"),
    ("num_last_vol_online", "num_last_vol_online"),
    ("num_last_issue_online", "num_last_issue_online"),
    ("title_url", "title_url"),
    ("first_author", "first_author"),
    ("external_id", "title_id"),
    ("embargo_info", "embargo_info"),
    ("coverage_depth", "coverage_depth"),
    ("notes", "notes"),
    ("publisher_name", "publisher_name"),
    ("publication_type", "publication_type"),
    ("monograph_edition", "monograph_edition"),
    ("access_type", "access_type"),
];

/// The kinds of `ERM_TITLE_PUBLICATION_TYPE` that are a book each.
const BOOKS: &[&str] = &[
    "audiobook",
    "book",
    "ebook",
    "proceedings",
    "report",
    "thesisdissertation",
];

pub(super) fn read(source: &Source<'_>, online: &mut KohaOnline) {
    packages(source, online);
    titles(source, online);
    usage(source, online);
}

fn packages(source: &Source<'_>, online: &mut KohaOnline) {
    let there: HashSet<i64> = online.agreements.iter().map(|one| one.number).collect();
    let mut under: BTreeMap<i64, Vec<AgreementId>> = BTreeMap::new();
    for row in source.rows(Table::OnlinePackageAgreements) {
        if let (Some(package), Some(agreement)) = (id(row, "package_id"), id(row, "agreement_id"))
            && there.contains(&agreement)
        {
            under
                .entry(package)
                .or_default()
                .push(AgreementId(agreement));
        }
    }
    let mut taken = HashSet::new();
    for row in source.rows(Table::OnlinePackages) {
        let Some(package) = id(row, "package_id") else {
            continue;
        };
        let mut agreements = under.remove(&package).unwrap_or_default();
        online.left.past_the_most += agreements.len().saturating_sub(MAX_AGREEMENTS);
        agreements.truncate(MAX_AGREEMENTS);
        let mut lines: Vec<String> = text(row, "notes").into_iter().collect();
        // Whoever keeps the list of titles outside, and the number the package has there.
        lines.extend(
            ["provider", "external_id"]
                .into_iter()
                .filter_map(|column| Some(format!("{column}: {}", text(row, column)?))),
        );
        let content = match text(row, "content_type").as_deref() {
            Some("EJournal") => PackageContent::Journals,
            Some("EBook") => PackageContent::Books,
            Some("AggregatedFullText" | "MixedContent") => PackageContent::Both,
            Some("AbstractAndIndex" | "OnlineReference") => PackageContent::Database,
            None => PackageContent::Other,
            Some(code) => {
                if !matches!(code, "Print" | "StreamingMedia" | "Unknown") {
                    online.left.own_words += 1;
                    lines.push(source.word("ERM_PACKAGE_CONTENT_TYPE", code));
                }
                PackageContent::Other
            }
        };
        let choice = match text(row, "package_type").as_deref() {
            // One the library put together itself.
            Some("local") => PackageChoice::TitleByTitle,
            Some("complete") | None => PackageChoice::Whole,
            Some(code) => {
                online.left.own_words += 1;
                lines.push(source.word("ERM_PACKAGE_TYPE", code));
                PackageChoice::Whole
            }
        };
        let cut = &mut online.left.cut;
        let name = text(row, "name").unwrap_or_else(|| format!("Koha {package}"));
        let name = fitted(&name, MAX_NAME_CHARS, false, cut);
        online.packages.push(KohaPackage {
            number: package,
            vendor: number(text(row, "vendor_id").as_deref()),
            details: PackageDetails {
                name: distinct(name, package, MAX_NAME_CHARS, &mut taken),
                agreements: Some(agreements),
                content,
                choice,
                note: fitted(&lines.join("\n"), MAX_TEXT_CHARS, true, cut),
                in_use: true,
                ..PackageDetails::default()
            },
        });
    }
}

/// The titles of each package. A title that Koha has in two packages is one in each.
fn titles(source: &Source<'_>, online: &mut KohaOnline) {
    let rows: BTreeMap<i64, &Row> = (source.rows(Table::OnlineTitles).iter())
        .filter_map(|row| Some((id(row, "title_id")?, row)))
        .collect();
    let mut of_packages: BTreeMap<i64, Vec<(i64, &Row)>> = BTreeMap::new();
    let mut placed = HashSet::new();
    for row in source.rows(Table::OnlineTitlePackages) {
        if let (Some(title), Some(package)) = (id(row, "title_id"), id(row, "package_id"))
            && rows.contains_key(&title)
        {
            placed.insert(title);
            of_packages.entry(package).or_default().push((title, row));
        }
    }
    online.left.titles_in_no_package = rows.len() - placed.len();
    for package in &online.packages {
        let mut read = Vec::new();
        let mut records: BTreeMap<String, Vec<(ListedTitle, u64)>> = BTreeMap::new();
        for (number_there, held) in of_packages.remove(&package.number).unwrap_or_default() {
            let Some(row) = rows.get(&number_there) else {
                continue;
            };
            let title =
                title(row, held, &mut online.left.odd_titles).unwrap_or_else(|| ListedTitle {
                    title: format!("Koha {number_there}"),
                    ..ListedTitle::default()
                });
            if let Some(biblio) = number(text(row, "biblio_id").as_deref()) {
                let of_name = records.entry(title.title.clone()).or_default();
                of_name.push((title.clone(), biblio));
            }
            read.push(title);
        }
        if read.is_empty() {
            continue;
        }
        let titles = keyed(read);
        let ties = (titles.iter())
            .filter_map(|one| {
                let of_name = records.get(&one.title.title)?;
                let (_, biblionumber) = of_name.iter().find(|(title, _)| *title == one.title)?;
                Some(KohaTitleTie {
                    package: package.number,
                    key: one.key.clone(),
                    place: one.place,
                    biblionumber: *biblionumber,
                })
            })
            .collect();
        online.titles.push(KohaPackageTitles {
            package: package.number,
            titles,
            ties,
        });
    }
}

/// A title read as a row of the file it would come from; `None` for one without a name.
fn title(row: &Row, held: &Row, odd: &mut usize) -> Option<ListedTitle> {
    let names: Vec<&str> = COLUMNS.iter().map(|(_, name)| *name).collect();
    let fields: Vec<String> = (COLUMNS.iter())
        .map(|(column, _)| {
            let value = text(row, column).unwrap_or_default();
            let value = if *column == "publication_type" && BOOKS.contains(&value.as_str()) {
                "monograph".to_owned()
            } else {
                value.replace(char::is_control, " ")
            };
            // The reader takes one pair of quotes off.
            format!("\"{}\"", value.replace('"', "\"\""))
        })
        .collect();
    let file = format!("{}\n{}", names.join("\t"), fields.join("\t"));
    let list = read_list(&file).ok()?;
    *odd += usize::from(!list.problems.is_empty());
    let mut title = list.titles.into_iter().next()?;
    // The days of the title in the package, for one typed there and not in the title.
    if title.first.day.is_none() && title.last.day.is_none() {
        let day = |column| date(text(held, column).as_deref()).map(PartialDay::Day);
        title.first.day = day("started_on");
        title.last.day = day("ended_on");
    }
    Some(title)
}

/// Where the usage came from, as platforms out of use, and the reports that were sent. What
/// Koha made of them is not read: it keeps a corrected month beside the first one and sums
/// both.
///
/// Koha: `Koha::ERM::EUsage::CounterFile::store`.
fn usage(source: &Source<'_>, online: &mut KohaOnline) {
    let mut taken = HashSet::new();
    let mut there = HashSet::new();
    for row in source.rows(Table::OnlineUsageProviders) {
        let Some(provider) = id(row, "erm_usage_data_provider_id") else {
            continue;
        };
        let name = text(row, "name").unwrap_or_else(|| format!("Koha {provider}"));
        let Some(address) = text(row, "service_url").filter(|address| is_address(address)) else {
            online.left.providers.push(name);
            continue;
        };
        there.insert(provider);
        let cut = &mut online.left.cut;
        let name = fitted(&name, MAX_PLATFORM_NAME, false, cut);
        let note = text(row, "description").unwrap_or_default();
        online.platforms.push(KohaPlatform {
            number: provider,
            details: PlatformDetails {
                name: distinct(name, provider, MAX_PLATFORM_NAME, &mut taken),
                address,
                note: fitted(&note, MAX_NOTE_CHARS, true, cut),
                // Its address is of the service that counts, not of where one reads.
                in_use: false,
                ..PlatformDetails::default()
            },
        });
    }
    let mut files: Vec<(i64, &Row)> = (source.rows(Table::OnlineCounterFiles).iter())
        .filter_map(|row| Some((id(row, "erm_counter_files_id")?, row)))
        .collect();
    files.sort_by_key(|(file, _)| *file);
    for (file, row) in files {
        let platform = id(row, "usage_data_provider_id").filter(|one| there.contains(one));
        let Some(platform) = platform else {
            continue;
        };
        let bytes = (row.iter())
            .find(|(column, _)| *column == "file_content")
            .and_then(|(_, value)| value.clone())
            .filter(|bytes| !bytes.is_empty());
        let Some(bytes) = bytes else {
            online.left.unread += 1;
            continue;
        };
        online.usage.push(KohaCounterFile {
            platform,
            name: text(row, "filename").unwrap_or_else(|| file.to_string()),
            on: date(text(row, "date_uploaded").as_deref()),
            bytes,
        });
    }
}
