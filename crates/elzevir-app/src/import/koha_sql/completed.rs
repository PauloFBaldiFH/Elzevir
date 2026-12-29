// SPDX-License-Identifier: GPL-3.0-or-later
//! What the Items of a whole Koha database get before they are mapped, because Koha reads
//! it somewhere else than on the Item (docs/specs/migration/koha-cutover.md, items 4a, 8b
//! and 8c): the code as its table writes it, the home branch from where the Item is, and
//! the "not for loan" of its type. An Item that has no branch or no type at all stays
//! behind alone, and not its whole record.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_marc::{Field, Subfield, Tag};

use super::MetadataRecord;
use super::database::KohaCatalogItem;
use crate::koha_spelling::{CodeKind, Respelled, Spellings};

const ITEM_TAG: Tag = Tag::new(*b"952");
const TYPE_TAG: Tag = Tag::new(*b"942");

/// Why an Item of the dump cannot be an Item here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ItemLeftover {
    /// Neither `homebranch` nor `holdingbranch`.
    NoBranch,
    /// No `itype`, and its record has no type either.
    NoType,
}

/// An Item type Koha never lends (`itemtypes.notforloan`), and its Items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotForLoanType {
    /// `itemtype`.
    pub code: String,
    /// `description`.
    pub name: String,
    /// The Items that got the status "not for loan".
    pub marked: u64,
    /// The Items that already had a status of their own and kept it.
    pub own_status: u64,
}

/// What was completed, and what could not be.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Completed {
    /// The Items left behind, each with its record.
    pub left: Vec<(u64, KohaCatalogItem)>,
    /// Items without `homebranch`, which took `holdingbranch` for it.
    pub home_from_holding: u64,
    /// The types never lent, in the order of their codes, also those without Items.
    pub not_for_loan: Vec<NotForLoanType>,
    /// The values of the Items written in another way than their table writes them.
    pub respelled: Respelled,
    /// The `biblionumber` of each record that comes.
    pub records: BTreeSet<u64>,
    /// The `itemnumber` of each Item that comes.
    pub items: BTreeSet<u64>,
    /// How many records stay behind because their MARCXML cannot be read.
    pub unreadable: u64,
}

/// What the other tables of the dump say of the types.
pub(super) struct Types<'a> {
    pub(super) names: &'a BTreeMap<String, String>,
    pub(super) not_for_loan: &'a BTreeSet<String>,
}

/// The value of the first `code`, trimmed, when it says something.
pub(super) fn value(subfields: &[Subfield], code: u8) -> Option<&str> {
    subfields
        .iter()
        .filter(|subfield| subfield.code == code)
        .filter_map(|subfield| std::str::from_utf8(&subfield.value).ok())
        .map(str::trim)
        .find(|value| !value.is_empty())
}

fn set(subfields: &mut Vec<Subfield>, code: u8, value: &str) {
    let value = value.as_bytes().to_vec();
    if let Some(subfield) = subfields.iter_mut().find(|subfield| subfield.code == code) {
        subfield.value = value;
    } else {
        subfields.push(Subfield { code, value });
    }
}

/// The type an Item without its own has (`942$c`).
///
/// Koha: `Koha::Item::effective_itemtype`
pub(super) fn record_type(fields: &[Field]) -> Option<&str> {
    fields.iter().find_map(|field| match field {
        Field::Data { tag, subfields, .. } if *tag == TYPE_TAG => value(subfields, b'c'),
        _ => None,
    })
}

/// Completes the Items of `records`.
pub(super) fn complete(
    records: &mut [MetadataRecord],
    spellings: &Spellings,
    types: &Types<'_>,
) -> Completed {
    let mut done = Completed::default();
    let mut counts: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    for record in records {
        let biblionumber = record.biblionumber;
        let fields = &mut record.record.fields;
        for field in fields.iter_mut() {
            if let Field::Data { tag, subfields, .. } = field
                && *tag == TYPE_TAG
            {
                respell(subfields, b'c', CodeKind::ItemType, spellings, None);
            }
        }
        let by_default = record_type(fields).map(str::to_owned);
        done.records.insert(biblionumber);
        fields.retain_mut(|field| {
            let Field::Data { tag, subfields, .. } = field else {
                return true;
            };
            if *tag != ITEM_TAG {
                return true;
            }
            for (code, kind) in [
                (b'a', CodeKind::Branch),
                (b'b', CodeKind::Branch),
                (b'y', CodeKind::ItemType),
                (b'c', CodeKind::Location),
                (b'8', CodeKind::Collection),
            ] {
                respell(subfields, code, kind, spellings, Some(&mut done.respelled));
            }
            if value(subfields, b'a').is_none()
                && let Some(holding) = value(subfields, b'b').map(str::to_owned)
            {
                set(subfields, b'a', &holding);
                done.home_from_holding += 1;
            }
            let kind = value(subfields, b'y').or(by_default.as_deref());
            let left = match (value(subfields, b'a'), kind) {
                (None, _) => Some(ItemLeftover::NoBranch),
                (_, None) => Some(ItemLeftover::NoType),
                _ => None,
            };
            if let Some(why) = left {
                let item = KohaCatalogItem {
                    left: Some(why),
                    ..KohaCatalogItem::of(subfields)
                };
                done.left.push((biblionumber, item));
                return false;
            }
            done.items
                .extend(value(subfields, b'9').and_then(|number| number.parse::<u64>().ok()));
            let kind = value(subfields, b'y').or(by_default.as_deref());
            if let Some(kind) = kind.and_then(|kind| types.not_for_loan.get(kind)) {
                let (marked, own) = counts.entry(kind).or_default();
                if value(subfields, b'7').is_none_or(|status| status.parse() == Ok(0_i64)) {
                    set(subfields, b'7', "1");
                    *marked += 1;
                } else {
                    *own += 1;
                }
            }
            true
        });
    }
    done.not_for_loan = types
        .not_for_loan
        .iter()
        .map(|code| {
            let (marked, own_status) = counts.get(code.as_str()).copied().unwrap_or_default();
            NotForLoanType {
                name: types.names.get(code).unwrap_or(code).clone(),
                code: code.clone(),
                marked,
                own_status,
            }
        })
        .collect();
    done
}

/// Writes the code of the subfield as its table does, counted in `respelled`.
fn respell(
    subfields: &mut Vec<Subfield>,
    code: u8,
    kind: CodeKind,
    spellings: &Spellings,
    respelled: Option<&mut Respelled>,
) {
    let Some(declared) =
        value(subfields, code).and_then(|written| spellings.corrected(kind, written))
    else {
        return;
    };
    set(subfields, code, declared);
    if let Some(respelled) = respelled {
        *respelled.entry(kind).or_default() += 1;
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::super::{DatabaseCatalog, read_database_catalog};
    use super::*;

    /// A record of the type `kind`, as `biblio_metadata` keeps it.
    fn record(sql: &mut String, number: u64, kind: Option<&str>) {
        let kind = kind.map_or_else(String::new, |kind| {
            format!(
                "<datafield tag=\"942\" ind1=\" \" ind2=\" \"><subfield code=\"c\">{kind}</subfield></datafield>"
            )
        });
        writeln!(
            sql,
            "INSERT INTO `biblio_metadata` VALUES ({number},{number},'<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nam a2200000 a 4500</leader><datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">Livro {number}</subfield></datafield>{kind}<datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield code=\"c\">{number}</subfield></datafield></record>');"
        )
        .unwrap();
    }

    /// A Koha with three types, one of them never lent, and two branches.
    fn library() -> String {
        "CREATE TABLE `authorised_values` (`category` varchar(32), `authorised_value` varchar(80));\n\
         INSERT INTO `authorised_values` VALUES ('LOC','GER'),('CCODE','FIC'),('LOST','1');\n\
         CREATE TABLE `biblio_metadata` (`id` int, `biblionumber` int, `metadata` longtext);\n\
         CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` varchar(20), \
         `homebranch` varchar(10), `holdingbranch` varchar(10), `itype` varchar(10), \
         `notforloan` tinyint, `location` varchar(80), `ccode` varchar(80));\n\
         CREATE TABLE `itemtypes` (`itemtype` varchar(10), `description` longtext, `notforloan` smallint);\n\
         INSERT INTO `itemtypes` VALUES ('LIV','Livros',NULL),('MAP','Mapas',0),('REF','Referência',1);\n\
         CREATE TABLE `branches` (`branchcode` varchar(10));\n\
         INSERT INTO `branches` VALUES ('CTR'),('NRT');\n"
            .to_owned()
    }

    fn read(sql: &str) -> DatabaseCatalog {
        read_database_catalog(sql.as_bytes()).unwrap()
    }

    /// The Items that come, as `number branch type status location collection`.
    fn items(catalog: &DatabaseCatalog) -> Vec<String> {
        catalog
            .records
            .iter()
            .flat_map(|record| &record.record.fields)
            .filter_map(|field| match field {
                Field::Data { tag, subfields, .. } if *tag == ITEM_TAG => Some(
                    (*b"9ay7c8")
                        .map(|code| value(subfields, code).unwrap_or("-"))
                        .join(" "),
                ),
                _ => None,
            })
            .collect()
    }

    /// The eleven records of the audit (finding KOH-4): each of them used to stay behind
    /// with every Item, loan and hold it had.
    #[test]
    fn an_item_with_a_problem_stays_behind_alone() {
        let mut sql = library();
        for (number, kind) in [
            (1, Some("LIV")),
            (2, None),
            (3, Some("MAP")),
            (4, Some("MAP")),
            (5, Some("LIV")),
            (9, Some("MAP")),
            (10, Some("liv")),
            (11, Some("LIV")),
        ] {
            record(&mut sql, number, kind);
        }
        sql.push_str(
            "INSERT INTO `items` VALUES \
             (10,1,'B10','CTR','CTR','LIV',0,NULL,NULL),\
             (20,2,'B20','CTR','CTR',NULL,0,NULL,NULL),\
             (21,2,'B21','CTR','CTR','LIV',0,NULL,NULL),\
             (30,3,'B30','CTR','CTR',NULL,0,NULL,NULL),\
             (40,4,'B40','CTR','CTR','LIV',0,NULL,NULL),\
             (50,5,'B50',NULL,NULL,'LIV',0,NULL,NULL),\
             (51,5,'B51',NULL,'NRT','LIV',0,NULL,NULL),\
             (90,9,'B90','CTR','CTR','LIV',0,NULL,NULL),\
             (91,9,'B91','CTR','CTR',NULL,0,NULL,NULL),\
             (100,10,'B100','CTR','CTR',NULL,0,NULL,NULL),\
             (110,11,'B110','ctr','CTR','liv',0,'ger','Fic');\n",
        );
        let catalog = read(&sql);
        assert_eq!(catalog.len(), 8);
        assert_eq!(
            items(&catalog),
            [
                "10 CTR LIV 0 - -",
                "21 CTR LIV 0 - -",
                "30 CTR - 0 - -",
                "40 CTR LIV 0 - -",
                "51 NRT LIV 0 - -",
                "90 CTR LIV 0 - -",
                "91 CTR - 0 - -",
                "100 CTR - 0 - -",
                "110 CTR LIV 0 GER FIC",
            ]
        );
        // An Item without a type of its own has its record's, which is made too.
        assert_eq!(
            catalog.item_type_codes().into_iter().collect::<Vec<_>>(),
            ["LIV", "MAP"]
        );
        let left: Vec<_> = catalog
            .completed
            .left
            .iter()
            .map(|(biblio, item)| (*biblio, item.itemnumber.as_deref(), item.left))
            .collect();
        assert_eq!(
            left,
            [
                (2, Some("20"), Some(ItemLeftover::NoType)),
                (5, Some("50"), Some(ItemLeftover::NoBranch)),
            ]
        );
        assert_eq!(catalog.completed.home_from_holding, 1);
        assert_eq!(
            catalog.completed.respelled,
            Respelled::from([
                (CodeKind::Branch, 1),
                (CodeKind::ItemType, 1),
                (CodeKind::Location, 1),
                (CodeKind::Collection, 1),
            ])
        );
        // The check after the switch still finds them, each with the reason.
        let checked = catalog.koha_records();
        let of = |number: &str| {
            checked
                .iter()
                .find(|record| record.biblionumber.as_deref() == Some(number))
                .unwrap()
        };
        assert_eq!(of("2").items.len(), 2);
        assert_eq!(of("2").items[1].left, Some(ItemLeftover::NoType));
        assert_eq!(of("1").items[0].left, None);
    }

    /// Koha: `Koha::Item::effective_itemtype` and `C4::Circulation::CanBookBeIssued`.
    #[test]
    fn an_item_of_a_type_never_lent_says_so_unless_it_has_its_own_status() {
        let mut sql = library();
        record(&mut sql, 1, Some("REF"));
        sql.push_str(
            "INSERT INTO `items` VALUES \
             (10,1,'B10','CTR','CTR','REF',0,NULL,NULL),\
             (11,1,'B11','CTR','CTR','ref',NULL,NULL,NULL),\
             (12,1,'B12','CTR','CTR',NULL,0,NULL,NULL),\
             (13,1,'B13','CTR','CTR','REF',2,NULL,NULL),\
             (14,1,'B14','CTR','CTR','REF',-1,NULL,NULL),\
             (15,1,'B15','CTR','CTR','LIV',0,NULL,NULL);\n",
        );
        let catalog = read(&sql);
        assert_eq!(
            items(&catalog),
            [
                "10 CTR REF 1 - -",
                "11 CTR REF 1 - -",
                "12 CTR - 1 - -",
                "13 CTR REF 2 - -",
                "14 CTR REF -1 - -",
                "15 CTR LIV 0 - -",
            ]
        );
        assert_eq!(
            catalog.completed.not_for_loan,
            [NotForLoanType {
                code: "REF".to_owned(),
                name: "Referência".to_owned(),
                marked: 3,
                own_status: 2,
            }]
        );
    }

    #[test]
    fn a_dump_without_the_other_tables_completes_nothing() {
        let mut sql =
            "CREATE TABLE `biblio_metadata` (`id` int, `biblionumber` int, `metadata` longtext);\n\
             CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `homebranch` varchar(10), \
             `itype` varchar(10));\n"
                .to_owned();
        record(&mut sql, 1, None);
        sql.push_str("INSERT INTO `items` VALUES (10,1,'CTR','LIV');\n");
        let catalog = read(&sql);
        assert_eq!(items(&catalog), ["10 CTR LIV - - -"]);
        assert_eq!(
            catalog.completed,
            Completed {
                records: BTreeSet::from([1]),
                items: BTreeSet::from([10]),
                ..Completed::default()
            }
        );
    }
}
