// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalog of a whole Koha database dump, for `switch-from-koha`
//! (docs/specs/migration/koha-cutover.md, items 7 and 8).

use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;

use elzevir_marc::{Field, Record, Subfield, Tag};

use crate::import::authority::koha::{self, KohaAuthorityRow};
use crate::import::authority::koha_headings::{Followed, KohaHeadings};
use crate::import::independent::source_digest;
use crate::koha_spelling::{CodeKind, Spellings};

use super::completed::{self, Completed, ItemLeftover, Types, record_type, value};
use super::{
    CatalogRows, Cells, Column, DumpError, DumpProblem, MAX_DATABASE_DUMP_BYTES, MetadataRecord,
    Table, Target, UnreadableRecord,
};

/// Most rows of `itemtypes`.
const MAX_ITEM_TYPES: usize = 10_000;
/// Most characters of an item type code or description kept.
const MAX_ITEM_TYPE_CHARS: usize = 256;
const ITEM_TAG: Tag = Tag::new(*b"952");
const BIBLIO_TAG: Tag = Tag::new(*b"999");
const RECORD_TYPE_TAG: Tag = Tag::new(*b"942");
/// The preference that says whose item type counts, the Item's or its record's.
const ITEM_LEVEL_TYPES: &[u8] = b"item-level_itypes";

/// The records and item types of a whole Koha database.
pub struct DatabaseCatalog {
    pub(in crate::import) records: Vec<MetadataRecord>,
    /// Records whose MARCXML cannot be read, set aside with their Items.
    pub unreadable: Vec<UnreadableRecord>,
    /// `auth_header`, the standalone authorities (authority-merge.md, item 36).
    pub authorities: Vec<KohaAuthorityRow>,
    /// `itemtypes`: each code and its description.
    pub item_types: BTreeMap<String, String>,
    /// What the Items got from other tables, and those left behind (koha-cutover.md, items
    /// 4a, 8b and 8c).
    pub completed: Completed,
}

impl std::fmt::Debug for DatabaseCatalog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DatabaseCatalog")
            .field("records", &self.records.len())
            .field("authorities", &self.authorities.len())
            .field("unreadable", &self.unreadable)
            .field("item_types", &self.item_types)
            .field("completed", &self.completed)
            .finish()
    }
}

impl DatabaseCatalog {
    /// How many bibliographic records the dump has.
    #[must_use]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Whether the dump has no bibliographic record.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// The item type codes the Items have, each once: their own (`952$y`), or that of their
    /// record (`942$c`) when they have none.
    #[must_use]
    pub fn item_type_codes(&self) -> BTreeSet<String> {
        let mut codes = BTreeSet::new();
        for record in &self.records {
            let by_default = record_type(&record.record.fields);
            for field in &record.record.fields {
                if let Field::Data { tag, subfields, .. } = field
                    && *tag == ITEM_TAG
                {
                    let code = value(subfields, b'y').or(by_default);
                    codes.extend(code.map(str::to_owned));
                }
            }
        }
        codes
    }

    /// What following `$9` to the authority records `headings` would do to the readable
    /// records' fields, and in how many records it links one (authority-merge.md, item 44).
    #[must_use]
    pub fn follow_headings(&self, headings: &KohaHeadings) -> (Followed, usize) {
        let mut total = Followed::default();
        let mut records = 0;
        for record in &self.records {
            let mut copy = record.record.clone();
            let followed = headings.follow(&mut copy);
            records += usize::from(followed.linked > 0);
            total.add(&followed);
        }
        (total, records)
    }

    /// SQL keys of the readable records in writer order, for the cutover receipt.
    pub fn biblionumbers(&self) -> impl Iterator<Item = u64> + '_ {
        self.records.iter().map(|record| record.biblionumber)
    }

    /// Each record's Koha numbers and the Item values the verifier compares, in import
    /// order and then the records set aside as unreadable: the `biblionumber` (first
    /// `999 $c`) and, for each `952`, `$9`, `$p`, `$a`, `$b` and `$y`
    /// (verificacao-do-koha.md, items 7, 8 and 10).
    #[must_use]
    pub fn koha_records(&self) -> Vec<KohaCatalogRecord> {
        let mut left: BTreeMap<u64, Vec<&KohaCatalogItem>> = BTreeMap::new();
        for (biblionumber, item) in &self.completed.left {
            left.entry(*biblionumber).or_default().push(item);
        }
        self.records
            .iter()
            .map(|record| {
                let mut entry = KohaCatalogRecord {
                    original_sha256: Some(source_digest(&record.xml)),
                    ..KohaCatalogRecord::default()
                };
                for field in &record.record.fields {
                    let Field::Data { tag, subfields, .. } = field else {
                        continue;
                    };
                    if *tag == BIBLIO_TAG && entry.biblionumber.is_none() {
                        entry.biblionumber = value(subfields, b'c').map(str::to_owned);
                    } else if *tag == ITEM_TAG {
                        entry.items.push(KohaCatalogItem::of(subfields));
                    }
                }
                let left = left.get(&record.biblionumber).into_iter().flatten();
                entry.items.extend(left.map(|item| (*item).clone()));
                entry
            })
            .chain(self.unreadable.iter().map(|record| {
                KohaCatalogRecord {
                    biblionumber: Some(record.biblionumber.to_string()),
                    original_sha256: None,
                    items: record
                        .itemnumbers
                        .iter()
                        .map(|number| KohaCatalogItem {
                            itemnumber: Some(number.to_string()),
                            ..KohaCatalogItem::default()
                        })
                        .collect(),
                }
            }))
            .collect()
    }
}

/// A record of the dump by its Koha numbers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaCatalogRecord {
    /// `biblionumber`, as `999 $c` carries it.
    pub biblionumber: Option<String>,
    /// SHA-256 of the original MARCXML cell. Absent for records set aside as unreadable.
    pub original_sha256: Option<String>,
    /// Its Items, in `952` order.
    pub items: Vec<KohaCatalogItem>,
}

/// An Item of the dump, as its `952` carries it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaCatalogItem {
    /// `itemnumber` (`$9`).
    pub itemnumber: Option<String>,
    /// `barcode` (`$p`).
    pub barcode: Option<String>,
    /// `homebranch` (`$a`).
    pub home: Option<String>,
    /// `holdingbranch` (`$b`).
    pub holding: Option<String>,
    /// `itype` (`$y`).
    pub item_type: Option<String>,
    /// Why it stays behind while its record comes.
    pub left: Option<ItemLeftover>,
}

impl KohaCatalogItem {
    /// The Item of a `952`.
    pub(super) fn of(subfields: &[Subfield]) -> Self {
        let value = |code| value(subfields, code).map(str::to_owned);
        Self {
            itemnumber: value(b'9'),
            barcode: value(b'p'),
            home: value(b'a'),
            holding: value(b'b'),
            item_type: value(b'y'),
            left: None,
        }
    }
}

/// Reads `biblio_metadata`, `items` and `itemtypes` from a whole Koha database dump,
/// skipping the other tables without keeping their values (item 8).
///
/// A record whose MARCXML cannot be read is set aside in
/// [`DatabaseCatalog::unreadable`] with its Items, and the rest goes on.
///
/// # Errors
/// A located, value-free grammar, budget or inventory failure, or a dump without
/// `biblio_metadata`.
pub fn read_database_catalog(input: impl BufRead) -> Result<DatabaseCatalog, DumpError> {
    let target = super::read(input, DatabaseTarget::default())?;
    let mut unreadable = Vec::new();
    let mut records = super::assemble::records(target.rows, Some(&mut unreadable))?;
    if target.types_of_records {
        for record in &mut records {
            give_record_type(&mut record.record);
        }
    }
    let types = Types {
        names: &target.item_types,
        not_for_loan: &target.not_for_loan,
    };
    let mut completed = completed::complete(&mut records, &target.spellings, &types);
    completed.unreadable = u64::try_from(unreadable.len()).unwrap_or(u64::MAX);
    Ok(DatabaseCatalog {
        completed,
        records,
        unreadable,
        item_types: target.item_types,
        authorities: target.authorities,
    })
}

/// Gives every Item the item type of its record (`942 $c`), the one Koha follows while
/// `item-level_itypes` is off (koha-cutover.md, item 8d). A record without a type leaves its
/// Items as they are.
///
/// Koha: `Koha::Schema::Result::Item::effective_itemtype`.
fn give_record_type(record: &mut Record) {
    let of_record = record.fields.iter().find_map(|field| match field {
        Field::Data { tag, subfields, .. } if *tag == RECORD_TYPE_TAG => subfields
            .iter()
            .find(|subfield| subfield.code == b'c')
            .map(|subfield| subfield.value.trim_ascii().to_vec())
            .filter(|value| !value.is_empty()),
        _ => None,
    });
    let Some(of_record) = of_record else {
        return;
    };
    for field in &mut record.fields {
        if let Field::Data { tag, subfields, .. } = field
            && *tag == ITEM_TAG
        {
            subfields.retain(|subfield| subfield.code != b'y');
            subfields.push(Subfield {
                code: b'y',
                value: of_record.clone(),
            });
        }
    }
}

impl DatabaseTarget {
    /// Reads whose item type counts; every other preference goes by.
    fn push_preference(&mut self, cells: &Cells) {
        let value_of = |column| {
            cells
                .iter()
                .find(|(name, _)| *name == column)
                .and_then(|(_, value)| value.as_deref())
                .unwrap_or_default()
        };
        if value_of(Column::Variable).eq_ignore_ascii_case(ITEM_LEVEL_TYPES) {
            // What Perl takes for no.
            self.types_of_records = matches!(value_of(Column::Value), b"" | b"0");
        }
    }

    /// Keeps one `auth_header` row, up to [`koha::MAX_ROWS`] (authority-merge.md, item 43).
    fn push_authority(&mut self, offset: u64, cells: Cells) -> Result<(), DumpError> {
        let error = |problem| DumpError { offset, problem };
        if self.authorities.len() == koha::MAX_ROWS {
            return Err(error(DumpProblem::Limit("authorities")));
        }
        let mut authid = None;
        let mut xml = None;
        for (column, value) in cells {
            match column {
                Column::AuthId => authid = value.as_deref().and_then(super::positive),
                Column::AuthXml => xml = value,
                _ => {}
            }
        }
        let authid = authid.ok_or_else(|| error(DumpProblem::Identifier("authid")))?;
        self.authorities.push(KohaAuthorityRow { authid, xml });
        Ok(())
    }
}

#[derive(Default)]
struct DatabaseTarget {
    rows: CatalogRows,
    item_types: BTreeMap<String, String>,
    /// The types of `itemtypes.notforloan`.
    not_for_loan: BTreeSet<String>,
    /// How the tables of branches, types and authorised values write each code.
    spellings: Spellings,
    declares_metadata: bool,
    authorities: Vec<KohaAuthorityRow>,
    /// `item-level_itypes` is off: the item type of the record counts for its Items.
    types_of_records: bool,
}

impl Target for DatabaseTarget {
    type Table = Table;
    type Column = Column;
    const WHOLE_DATABASE: bool = true;
    const MAX_BYTES: u64 = MAX_DATABASE_DUMP_BYTES;

    fn table(&mut self, name: &str, declared: bool) -> Result<Option<Table>, DumpProblem> {
        let table = Table::from_name(name);
        self.declares_metadata |= declared && table == Table::Metadata;
        Ok(Some(table).filter(|table| *table != Table::Ignored))
    }

    fn column(&self, table: Table, name: &str) -> Option<Column> {
        Some(table.column(name)).filter(|column| *column != Column::Ignored)
    }

    fn has_keys(&self, table: Table, layout: &[Option<Column>]) -> bool {
        let layout: Vec<Column> = layout
            .iter()
            .map(|column| column.unwrap_or(Column::Ignored))
            .collect();
        table.has_keys(&layout)
    }

    fn push(&mut self, table: Table, offset: u64, cells: Cells) -> Result<(), DumpError> {
        if table == Table::Authorities {
            return self.push_authority(offset, cells);
        }
        if table == Table::CourseItems {
            return self.rows.push_course(offset, &cells);
        }
        if matches!(table, Table::Branches | Table::AuthorisedValues) {
            self.declare(table, &cells);
            return Ok(());
        }
        if table == Table::Preferences {
            self.push_preference(&cells);
            return Ok(());
        }
        if table != Table::ItemTypes {
            return self.rows.push(table, offset, cells);
        }
        self.push_item_type(offset, cells)
    }

    fn finish(&self, _any: bool) -> Result<(), DumpProblem> {
        if self.declares_metadata {
            Ok(())
        } else {
            Err(DumpProblem::MissingCatalog)
        }
    }
}

impl DatabaseTarget {
    /// Notes how a branch, a location or a collection is written in its own table.
    fn declare(&mut self, table: Table, cells: &Cells) {
        let cell = |wanted| {
            cells
                .iter()
                .find(|(column, _)| *column == wanted)
                .and_then(|(_, value)| std::str::from_utf8(value.as_deref()?).ok())
        };
        let Some(code) = cell(Column::Code) else {
            return;
        };
        if table == Table::Branches {
            self.spellings.declare(CodeKind::Branch, code);
        } else if let Some(category) = cell(Column::Category) {
            self.spellings.declare_value(category, code);
        }
    }

    /// Keeps one row of `itemtypes`.
    fn push_item_type(&mut self, offset: u64, cells: Cells) -> Result<(), DumpError> {
        let error = |problem| DumpError { offset, problem };
        if self.item_types.len() == MAX_ITEM_TYPES {
            return Err(error(DumpProblem::Limit("item types")));
        }
        let mut code = None;
        let mut description = None;
        let mut not_for_loan = false;
        for (column, value) in cells {
            let text = value.and_then(|value| String::from_utf8(value).ok());
            match column {
                Column::ItemType => code = text,
                Column::Description => description = text,
                Column::NotForLoan => {
                    not_for_loan = text.is_some_and(|text| !matches!(text.trim(), "" | "0"));
                }
                _ => {}
            }
        }
        let code = code
            .map(|code| code.trim().to_owned())
            .filter(|code| !code.is_empty() && code.chars().count() <= MAX_ITEM_TYPE_CHARS)
            .ok_or_else(|| error(DumpProblem::Identifier("itemtype")))?;
        let description: String = description
            .map(|description| description.trim().to_owned())
            .filter(|description| !description.is_empty())
            .unwrap_or_else(|| code.clone())
            .chars()
            .take(MAX_ITEM_TYPE_CHARS)
            .collect();
        self.spellings.declare(CodeKind::ItemType, &code);
        if not_for_loan {
            self.not_for_loan.insert(code.clone());
        }
        if self.item_types.insert(code, description).is_some() {
            return Err(error(DumpProblem::Duplicate("itemtype")));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = "<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nam a2200000 a 4500</leader><datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">Livro</subfield></datafield><datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield code=\"c\">1</subfield><subfield code=\"d\">1</subfield></datafield></record>";

    fn dump() -> String {
        format!(
            "CREATE DATABASE `koha_library`;\nUSE `koha_library`;\n\
             CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);\n\
             INSERT INTO `borrowers` VALUES (1,'Fictícia');\n\
             CREATE TABLE `issues` (`issue_id` int);\n\
             CREATE TABLE `systempreferences` (`variable` text, `value` text);\n\
             CREATE TABLE `itemtypes` (`itemtype` varchar(10), `description` text, `rentalcharge` decimal(28,6));\n\
             INSERT INTO `itemtypes` VALUES ('LIV','Livros',0.000000),('DVD',NULL,0.000000);\n\
             CREATE TABLE `biblio_metadata` (`id` int, `biblionumber` int, `format` text, `schema` text, `metadata` longtext);\n\
             INSERT INTO `biblio_metadata` VALUES (1,1,'marcxml','MARC21','{XML}');\n\
             CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` text, `homebranch` text, `holdingbranch` text, `itype` text);\n\
             INSERT INTO `items` VALUES (10,1,'0001','BR1','BR1','LIV');\n"
        )
    }

    #[test]
    fn the_catalog_of_a_whole_database_is_read_and_the_rest_skipped() {
        let catalog = read_database_catalog(dump().as_bytes()).unwrap();
        assert_eq!(catalog.len(), 1);
        assert_eq!(
            catalog.item_types,
            BTreeMap::from([
                ("DVD".to_owned(), "DVD".to_owned()),
                ("LIV".to_owned(), "Livros".to_owned())
            ])
        );
        assert_eq!(
            catalog.item_type_codes(),
            BTreeSet::from(["LIV".to_owned()])
        );
        assert_eq!(
            catalog.koha_records(),
            vec![KohaCatalogRecord {
                biblionumber: Some("1".to_owned()),
                original_sha256: Some(source_digest(XML.as_bytes())),
                items: vec![KohaCatalogItem {
                    itemnumber: Some("10".to_owned()),
                    barcode: Some("0001".to_owned()),
                    home: Some("BR1".to_owned()),
                    holding: Some("BR1".to_owned()),
                    item_type: Some("LIV".to_owned()),
                    left: None,
                }],
            }]
        );
        // The partial-dump reader still refuses a whole database.
        assert!(super::super::prepare(dump().as_bytes()).is_err());
    }

    /// The first `952` of the dump, as `code` and value.
    fn first_item(dump: &str) -> Vec<(char, String)> {
        let catalog = read_database_catalog(dump.as_bytes()).unwrap();
        let fields = &catalog.records[0].record.fields;
        let Some(Field::Data { subfields, .. }) = fields.iter().find(|f| f.tag() == ITEM_TAG)
        else {
            return Vec::new();
        };
        let mut read: Vec<(char, String)> = (subfields.iter())
            .map(|s| {
                (
                    char::from(s.code),
                    String::from_utf8(s.value.clone()).unwrap(),
                )
            })
            .collect();
        read.sort();
        read
    }

    /// docs/specs/circulation/course-reserves.md, item 29.
    #[test]
    fn an_item_of_a_course_is_read_with_its_own_values() {
        let course = "CREATE TABLE `course_items` (`ci_id` int, `itemnumber` int, `itype` text, \
             `itype_enabled` int, `itype_storage` text, `homebranch_enabled` int, \
             `homebranch_storage` text, `holdingbranch_enabled` int, \
             `holdingbranch_storage` text, `enabled` enum('yes','no'));\n\
             INSERT INTO `course_items` VALUES (1,10,'LIV',1,'DVD',1,'BR2',1,'BR2','yes'),\
             (2,NULL,NULL,0,NULL,0,NULL,0,NULL,'yes');\n";
        let item = |home: &str, item_type: Option<&str>| {
            let mut item = vec![
                ('9', "10".to_owned()),
                ('a', home.to_owned()),
                ('b', "BR1".to_owned()),
                ('p', "0001".to_owned()),
            ];
            item.extend(item_type.map(|code| ('y', code.to_owned())));
            item
        };
        let with = |course: &str| format!("{course}{}", dump());
        assert_eq!(first_item(&with(course)), item("BR2", Some("DVD")));
        // The branch where the Item is today stays, and the course that is off changes nothing.
        let off = with(course).replace("'BR2','yes'", "'BR2','no'");
        assert_eq!(first_item(&off), item("BR1", Some("LIV")));
        // What was empty is empty again, but for the home branch, which no Item is without.
        // The type is then the record's.
        let empty = with(course)
            .replace("1,'DVD',1,'BR2',1", "1,NULL,1,NULL,1")
            .replace(
                "<datafield tag=\"999\"",
                "<datafield tag=\"942\" ind1=\" \" ind2=\" \"><subfield code=\"c\">LIV</subfield>\
                 </datafield><datafield tag=\"999\"",
            );
        assert_eq!(first_item(&empty), item("BR1", None));
        // An Item the record already carries is the same one, and gets its own values too.
        let embedded = with(course).replace(
            "<datafield tag=\"999\"",
            "<datafield tag=\"952\" ind1=\" \" ind2=\" \"><subfield code=\"a\">BR1</subfield>\
             <subfield code=\"b\">BR1</subfield><subfield code=\"p\">0001</subfield>\
             <subfield code=\"y\">LIV</subfield><subfield code=\"9\">10</subfield></datafield>\
             <datafield tag=\"999\"",
        );
        assert_eq!(first_item(&embedded), item("BR2", Some("DVD")));
    }

    /// docs/specs/migration/koha-cutover.md, item 8d.
    #[test]
    fn an_item_follows_the_type_of_its_record_only_when_koha_did() {
        let typed = |preference: &str, record_type: &str| {
            let sql = dump()
                .replace(
                    "<datafield tag=\"999\"",
                    &format!("{record_type}<datafield tag=\"999\""),
                )
                .replace(
                    "(`variable` text, `value` text);\n",
                    &format!(
                        "(`variable` text, `value` text);\n\
                     INSERT INTO `systempreferences` VALUES ('LibraryName','x'){preference};\n"
                    ),
                );
            let item = first_item(&sql);
            item.into_iter()
                .filter(|(code, _)| *code == 'y')
                .map(|(_, value)| value)
                .collect::<Vec<_>>()
        };
        let magazine = "<datafield tag=\"942\" ind1=\" \" ind2=\" \">\
            <subfield code=\"c\">REV</subfield></datafield>";
        assert_eq!(typed(",('item-level_itypes','0')", magazine), ["REV"]);
        assert_eq!(typed(",('item-level_itypes','')", magazine), ["REV"]);
        assert_eq!(typed(",('item-level_itypes','1')", magazine), ["LIV"]);
        assert_eq!(typed("", magazine), ["LIV"]);
        // A record without a type says nothing of its Items.
        assert_eq!(typed(",('item-level_itypes','0')", ""), ["LIV"]);
    }

    #[test]
    fn a_database_without_records_or_with_a_repeated_type_is_refused() {
        let without = "CREATE TABLE `borrowers` (`borrowernumber` int);\n";
        assert_eq!(
            read_database_catalog(without.as_bytes())
                .unwrap_err()
                .problem,
            DumpProblem::MissingCatalog
        );
        let repeated = dump().replace("('DVD',NULL", "('LIV',NULL");
        assert_eq!(
            read_database_catalog(repeated.as_bytes())
                .unwrap_err()
                .problem,
            DumpProblem::Duplicate("itemtype")
        );
    }

    /// A dump whose record 2 is not XML and whose record 3 contradicts its `999 $c`.
    fn with_unreadable(whole_database: bool) -> String {
        let broken = XML.replace("</record>", "");
        let conflicting = XML.replace(
            ">1</subfield><subfield code=\"d\">",
            ">9</subfield><subfield code=\"d\">",
        );
        let rows = format!(
            "CREATE TABLE `biblio_metadata` (`id` int, `biblionumber` int, `format` text, `schema` text, `metadata` longtext);\n\
             INSERT INTO `biblio_metadata` VALUES (1,1,'marcxml','MARC21','{XML}'),(2,2,'marcxml','MARC21','{broken}'),(3,3,'marcxml','MARC21','{conflicting}');\n\
             CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` text, `homebranch` text, `holdingbranch` text, `itype` text);\n\
             INSERT INTO `items` VALUES (20,2,'0020','BR1','BR1','LIV'),(10,1,'0001','BR1','BR1','LIV'),(21,2,'0021','BR1','BR1','LIV'),(30,3,'0030','BR1','BR1','LIV');\n"
        );
        if whole_database {
            format!(
                "CREATE TABLE `borrowers` (`borrowernumber` int);\n\
                 CREATE TABLE `itemtypes` (`itemtype` varchar(10), `description` text);\n{rows}"
            )
        } else {
            rows
        }
    }

    #[test]
    fn an_unreadable_record_is_set_aside_with_its_items_and_the_rest_goes_on() {
        let catalog = read_database_catalog(with_unreadable(true).as_bytes()).unwrap();
        assert_eq!(catalog.len(), 1);
        assert_eq!(
            catalog.unreadable,
            vec![
                UnreadableRecord {
                    biblionumber: 2,
                    problem: DumpProblem::Metadata,
                    itemnumbers: vec![20, 21],
                },
                UnreadableRecord {
                    biblionumber: 3,
                    problem: DumpProblem::Conflict("biblionumber / MARC 999 $c"),
                    itemnumbers: vec![30],
                },
            ]
        );
        let records = catalog.koha_records();
        let numbers: Vec<_> = records
            .iter()
            .map(|record| {
                (
                    record.biblionumber.as_deref(),
                    record.original_sha256.is_none(),
                    record.items.len(),
                )
            })
            .collect();
        assert_eq!(
            numbers,
            vec![
                (Some("1"), false, 1),
                (Some("2"), true, 2),
                (Some("3"), true, 1)
            ]
        );
        assert_eq!(
            records[1].items[1],
            KohaCatalogItem {
                itemnumber: Some("21".to_owned()),
                ..KohaCatalogItem::default()
            }
        );
    }

    #[test]
    fn the_import_still_refuses_a_dump_with_an_unreadable_record() {
        let Err(refused) = super::super::with_originals(with_unreadable(false).as_bytes()) else {
            panic!("the import reads the unreadable record");
        };
        assert_eq!(refused.problem, DumpProblem::Metadata);
    }

    #[test]
    fn a_repeated_biblionumber_is_refused_even_when_unreadable() {
        let repeated = with_unreadable(true).replace("(3,3,", "(3,2,");
        assert_eq!(
            read_database_catalog(repeated.as_bytes())
                .unwrap_err()
                .problem,
            DumpProblem::Duplicate("bibliographic key")
        );
    }
}
