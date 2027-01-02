// SPDX-License-Identifier: GPL-3.0-or-later
//! Lines from a MARC file (docs/specs/acquisitions/orders.md, item 15): the fields and
//! subfields of each record that give its line's fund, quantity and prices and its Items'
//! columns, as the library maps them in `[acquisitions.marc_order]` (Koha:
//! `MarcFieldsToOrder`, `MarcItemFieldsToOrder`).
//!
//! Values are read as text, as Koha puts them in its form: the page offers them to staff,
//! and the form's own rules read them when the lines are made.

use std::fmt;
use std::str::FromStr;

use elzevir_domain::acquisitions::amount::{Amount, DecimalMark};
use elzevir_marc::{Field, Record, Tag};
use serde::{Deserialize, Deserializer};

/// The most copies one record's Items may ask for: a line's largest quantity
/// (docs/specs/acquisitions/orders.md, item 10).
pub const MOST_COPIES: usize = 1_000;

/// One subfield of a data field: `947$a`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// The field's tag, `010` to `999`.
    pub tag: Tag,
    /// The subfield's code.
    pub code: u8,
}

/// Where a value is read: one place or several joined by `|` (`947$a|947$c`). When more
/// than one holds a value, the last one listed wins, as in Koha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Places(Vec<Place>);

/// A mapping that is not one or more fields and subfields.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a field and subfield such as 947$a, or several joined by |")]
pub struct PlacesRefused(String);

impl FromStr for Places {
    type Err = PlacesRefused;

    /// Koha: `_get_syspref_mappings` splits on `|` and then on `$`; Koha skips a part it
    /// cannot split, Elzevir refuses the setting.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let refused = || PlacesRefused(text.to_owned());
        let places = text
            .split('|')
            .map(|part| place(part.trim()).ok_or_else(refused))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self(places))
    }
}

impl FromStr for Place {
    type Err = PlacesRefused;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        place(text.trim()).ok_or_else(|| PlacesRefused(text.to_owned()))
    }
}

impl fmt::Display for Place {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}${}", self.tag, char::from(self.code))
    }
}

/// What the first field of `place` in `record` has in the first subfield of it.
#[must_use]
pub fn first_value(record: &Record, place: Place) -> Option<String> {
    value_at(record, place, 0)
}

fn place(text: &str) -> Option<Place> {
    let (tag, code) = text.split_once('$')?;
    let tag: [u8; 3] = tag.as_bytes().try_into().ok()?;
    let [code] = code.as_bytes() else {
        return None;
    };
    let tag = Tag::new(tag);
    let usable = tag.as_bytes().iter().all(u8::is_ascii_alphanumeric)
        && !tag.is_control()
        && code.is_ascii_alphanumeric();
    usable.then_some(Place { tag, code: *code })
}

impl fmt::Display for Places {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, place) in self.0.iter().enumerate() {
            if index > 0 {
                formatter.write_str("|")?;
            }
            place.fmt(formatter)?;
        }
        Ok(())
    }
}

impl<'de> Deserialize<'de> for Places {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// What the library maps (`[acquisitions.marc_order]`). Nothing mapped reads nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarcOrderMapping {
    /// The list price of one copy (Koha: `price`).
    pub price: Option<Places>,
    /// The replacement price (Koha: `replacementprice`).
    pub replacement_price: Option<Places>,
    /// How many copies (Koha: `quantity`).
    pub quantity: Option<Places>,
    /// The fund's code (Koha: `budget_code`).
    pub fund: Option<Places>,
    /// The discount, in percent (Koha: `discount`).
    pub discount: Option<Places>,
    /// The Items' columns, one occurrence of the fields per Item
    /// (`[acquisitions.marc_order.items]`; Koha: `MarcItemFieldsToOrder`).
    #[serde(default)]
    pub items: ItemMapping,
}

/// Where each Item's columns are read (Koha: `MarcItemFieldsToOrder`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemMapping {
    /// The home branch's code (Koha: `homebranch`).
    pub home_branch: Option<Places>,
    /// The holding branch's code (Koha: `holdingbranch`).
    pub holding_branch: Option<Places>,
    /// The circulation policy's code (Koha: `itype`).
    pub policy: Option<Places>,
    /// The shelving location's code (Koha: `loc`).
    pub location: Option<Places>,
    /// The collection's code (Koha: `ccode`).
    pub collection: Option<Places>,
    /// The call number (Koha: `itemcallnumber`).
    pub call_number: Option<Places>,
    /// The barcode (Koha: `barcode`).
    pub barcode: Option<Places>,
    /// The copy number (Koha: `copyno`).
    pub copy_number: Option<Places>,
    /// The Item's price (Koha: `price`).
    pub price: Option<Places>,
    /// How many Items these fields make (Koha: `quantity`).
    pub quantity: Option<Places>,
    /// The fund's code for these Items (Koha: `budget_code`).
    pub fund: Option<Places>,
}

/// A line's price as the file gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilePrice {
    /// The mapped value, as written: the form reads it as the library writes numbers.
    Mapped(String),
    /// Found in `345$c` or `020$c` when no price is mapped or the mapped one is empty
    /// (Koha: `GetMarcPrice`, `MungeMarcPrice`).
    Found(Amount),
}

/// What the file gives for the line, from the first occurrence of the mapped fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordOrder {
    /// The list price.
    pub price: Option<FilePrice>,
    /// The replacement price.
    pub replacement_price: Option<String>,
    /// How many copies.
    pub quantity: Option<String>,
    /// The fund's code.
    pub fund: Option<String>,
    /// The discount.
    pub discount: Option<String>,
}

/// What the file gives for one Item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemOrder {
    /// The home branch's code.
    pub home_branch: Option<String>,
    /// The holding branch's code.
    pub holding_branch: Option<String>,
    /// The circulation policy's code.
    pub policy: Option<String>,
    /// The shelving location's code.
    pub location: Option<String>,
    /// The collection's code.
    pub collection: Option<String>,
    /// The call number.
    pub call_number: Option<String>,
    /// The barcode.
    pub barcode: Option<String>,
    /// The copy number.
    pub copy_number: Option<String>,
    /// The Item's price.
    pub price: Option<String>,
    /// The fund's code, the record's where the Item's fields name none.
    pub fund: Option<String>,
}

/// What one record of the file gives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileOrder {
    /// The line's values.
    pub record: RecordOrder,
    /// One entry per Item, each occurrence repeated by its quantity.
    pub items: Vec<ItemOrder>,
}

/// Why a record's mapped values could not be read; the record makes no line.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FileOrderProblem {
    /// The mapped fields do not occur the same number of times, so their occurrences
    /// cannot be paired (Koha: "Invalid number of fields detected on field").
    #[error("field {tag} does not occur as many times as the other mapped fields")]
    Uneven {
        /// The first mapped tag whose count differs.
        tag: Tag,
    },
    /// An Item's quantity is not a whole number from 1.
    #[error("an Item quantity of `{value}` is not a whole number from 1")]
    ItemQuantity {
        /// The value read.
        value: String,
    },
    /// The Items ask for more copies than a line may have.
    #[error("the Items ask for {copies} copies, more than {MOST_COPIES}")]
    TooManyCopies {
        /// The copies asked for.
        copies: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineValue {
    Price,
    Replacement,
    Quantity,
    Fund,
    Discount,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemValue {
    HomeBranch,
    HoldingBranch,
    Policy,
    Location,
    Collection,
    CallNumber,
    Barcode,
    CopyNumber,
    Price,
    Quantity,
    Fund,
}

impl MarcOrderMapping {
    fn line_places(&self) -> Vec<(LineValue, &Places)> {
        mapped([
            (LineValue::Price, &self.price),
            (LineValue::Replacement, &self.replacement_price),
            (LineValue::Quantity, &self.quantity),
            (LineValue::Fund, &self.fund),
            (LineValue::Discount, &self.discount),
        ])
    }
}

impl ItemMapping {
    fn item_places(&self) -> Vec<(ItemValue, &Places)> {
        mapped([
            (ItemValue::HomeBranch, &self.home_branch),
            (ItemValue::HoldingBranch, &self.holding_branch),
            (ItemValue::Policy, &self.policy),
            (ItemValue::Location, &self.location),
            (ItemValue::Collection, &self.collection),
            (ItemValue::CallNumber, &self.call_number),
            (ItemValue::Barcode, &self.barcode),
            (ItemValue::CopyNumber, &self.copy_number),
            (ItemValue::Price, &self.price),
            (ItemValue::Quantity, &self.quantity),
            (ItemValue::Fund, &self.fund),
        ])
    }
}

fn mapped<K, const N: usize>(pairs: [(K, &Option<Places>); N]) -> Vec<(K, &Places)> {
    pairs
        .into_iter()
        .filter_map(|(key, places)| places.as_ref().map(|places| (key, places)))
        .collect()
}

/// What `record` gives for its line and Items under `mapping`.
///
/// Koha: `Koha::MarcOrder::import_biblios_list` with `_get_syspref_mappings`. A value
/// Perl reads as false (empty or `0`) counts as absent; the price falls back to the
/// record's own price.
///
/// # Errors
/// [`FileOrderProblem`] when the occurrences cannot be paired or the Items' quantities
/// are not usable.
pub fn read(record: &Record, mapping: &MarcOrderMapping) -> Result<FileOrder, FileOrderProblem> {
    let line = occurrences(record, &mapping.line_places())?;
    let first = line.into_iter().next().unwrap_or_default();
    let take = |wanted: LineValue| {
        first
            .iter()
            .find(|(key, _)| *key == wanted)
            .map(|(_, value)| value.clone())
            .filter(|value| perl_true(value))
    };
    let order = RecordOrder {
        price: take(LineValue::Price)
            .map(FilePrice::Mapped)
            .or_else(|| record_price(record).map(FilePrice::Found)),
        replacement_price: take(LineValue::Replacement),
        quantity: take(LineValue::Quantity),
        fund: take(LineValue::Fund),
        discount: take(LineValue::Discount),
    };
    let items = items(record, &mapping.items, order.fund.as_deref())?;
    Ok(FileOrder {
        record: order,
        items,
    })
}

fn items(
    record: &Record,
    mapping: &ItemMapping,
    record_fund: Option<&str>,
) -> Result<Vec<ItemOrder>, FileOrderProblem> {
    let mut items = Vec::new();
    for occurrence in occurrences(record, &mapping.item_places())? {
        let take = |wanted: ItemValue| {
            occurrence
                .iter()
                .find(|(key, _)| *key == wanted)
                .map(|(_, value)| value.clone())
                .filter(|value| perl_true(value))
        };
        let copies = match take(ItemValue::Quantity) {
            None => 1,
            Some(value) => value
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|copies| *copies >= 1)
                .ok_or(FileOrderProblem::ItemQuantity { value })?,
        };
        let total = items.len().saturating_add(copies);
        if total > MOST_COPIES {
            return Err(FileOrderProblem::TooManyCopies { copies: total });
        }
        let item = ItemOrder {
            home_branch: take(ItemValue::HomeBranch),
            holding_branch: take(ItemValue::HoldingBranch),
            policy: take(ItemValue::Policy),
            location: take(ItemValue::Location),
            collection: take(ItemValue::Collection),
            call_number: take(ItemValue::CallNumber),
            barcode: take(ItemValue::Barcode),
            copy_number: take(ItemValue::CopyNumber),
            price: take(ItemValue::Price),
            fund: take(ItemValue::Fund).or_else(|| record_fund.map(str::to_owned)),
        };
        items.extend(std::iter::repeat_n(item, copies));
    }
    Ok(items)
}

/// Perl's truth of a string: neither empty nor `0`.
fn perl_true(value: &str) -> bool {
    !value.is_empty() && value != "0"
}

/// The values of each occurrence of the mapped fields: the first occurrence of every
/// mapped tag, then the second, and so on.
///
/// Koha: `_get_syspref_mappings` and `_verify_number_of_fields`. A tag the record lacks
/// is fine; tags it has must occur equally often. In each occurrence, a place's first
/// subfield with the code gives the value, and a later place listed overrides an earlier.
fn occurrences<K: Copy>(
    record: &Record,
    pairs: &[(K, &Places)],
) -> Result<Vec<Vec<(K, String)>>, FileOrderProblem> {
    let mut tags: Vec<Tag> = Vec::new();
    for place in pairs.iter().flat_map(|(_, places)| places.0.iter()) {
        if !tags.contains(&place.tag) {
            tags.push(place.tag);
        }
    }
    let mut count = None;
    for tag in &tags {
        let found = record
            .fields
            .iter()
            .filter(|field| field.tag() == *tag)
            .count();
        if found == 0 {
            continue;
        }
        match count {
            None => count = Some(found),
            Some(expected) if expected != found => {
                return Err(FileOrderProblem::Uneven { tag: *tag });
            }
            Some(_) => {}
        }
    }
    let occurrences = (0..count.unwrap_or(0))
        .map(|index| {
            pairs
                .iter()
                .filter_map(|(key, places)| {
                    places
                        .0
                        .iter()
                        .rev()
                        .find_map(|place| value_at(record, *place, index))
                        .map(|value| (*key, value))
                })
                .collect()
        })
        .collect();
    Ok(occurrences)
}

fn value_at(record: &Record, place: Place, index: usize) -> Option<String> {
    let field = record
        .fields
        .iter()
        .filter(|field| field.tag() == place.tag)
        .nth(index)?;
    let Field::Data { subfields, .. } = field else {
        return None;
    };
    subfields
        .iter()
        .find(|subfield| subfield.code == place.code)
        .map(|subfield| String::from_utf8_lossy(&subfield.value).into_owned())
}

/// The record's own price: the first `c` subfield of `345` or `020`, in the record's
/// order, that holds a number.
///
/// Koha: `C4::Biblio::GetMarcPrice` (MARC21) with `MungeMarcPrice`, which takes the first
/// run of digits, commas and points, drops a final point and the marks before groups of
/// three digits, and reads a comma left as the decimal mark. Koha first looks for the
/// active currency's symbol or code among several prices; Elzevir takes the first.
#[must_use]
pub fn record_price(record: &Record) -> Option<Amount> {
    const PRICE_TAGS: [Tag; 2] = [Tag::new(*b"345"), Tag::new(*b"020")];
    record
        .fields
        .iter()
        .filter_map(|field| match field {
            Field::Data { tag, subfields, .. } if PRICE_TAGS.contains(tag) => Some(subfields),
            _ => None,
        })
        .flatten()
        .filter(|subfield| subfield.code == b'c')
        .find_map(|subfield| munged_price(&String::from_utf8_lossy(&subfield.value)))
}

fn munged_price(text: &str) -> Option<Amount> {
    let start = text.find(|c: char| c.is_ascii_digit() || c == ',' || c == '.')?;
    let rest = text.get(start..)?;
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == ',' || c == '.'))
        .unwrap_or(rest.len());
    let run = rest.get(..end)?;
    if !run.bytes().any(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let run = run.strip_suffix('.').unwrap_or(run);
    let mut kept = String::with_capacity(run.len());
    let bytes = run.as_bytes();
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        let grouping = (byte == b',' || byte == b'.')
            && bytes
                .get(index + 1..index + 4)
                .is_some_and(|group| group.iter().all(u8::is_ascii_digit));
        if grouping {
            kept.push_str(run.get(index + 1..index + 4)?);
            index += 4;
        } else {
            kept.push(char::from(byte));
            index += 1;
        }
    }
    let kept = kept.replacen(',', ".", 1);
    if !perl_true(&kept) {
        return None;
    }
    Amount::parse(&kept, DecimalMark::Point).ok()
}

/// One line a record makes, before its values are read as numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileLine<F> {
    /// The fund, as the caller resolved the code (none: the fund chosen on the page).
    pub fund: F,
    /// The record's quantity as written, used when the line has no Items from the file.
    pub quantity: Option<String>,
    /// The list price of one copy.
    pub price: Option<FilePrice>,
    /// The replacement price.
    pub replacement_price: Option<String>,
    /// The discount.
    pub discount: Option<String>,
    /// The Items the file gives for this line; the line orders one copy for each.
    pub items: Vec<ItemOrder>,
}

/// The lines `order` makes: one for the record, or, when the file gives Items, one per
/// fund they name, in the order the funds first appear, each ordering a copy per Item.
///
/// `fund` resolves a fund code, none when neither the Item nor the record names one, so
/// that two codes for one fund share a line. The price of a line with Items is the last
/// of its Items' prices, or else the record's (Koha:
/// `Koha::MarcOrder::create_items_and_generate_order_hash`, whose `budget_hash` keeps
/// the last Item's price).
pub fn lines<F: Clone + PartialEq>(
    order: &FileOrder,
    fund: impl Fn(Option<&str>) -> F,
) -> Vec<FileLine<F>> {
    let line = |fund: F, items: Vec<ItemOrder>| FileLine {
        fund,
        quantity: order.record.quantity.clone(),
        price: order.record.price.clone(),
        replacement_price: order.record.replacement_price.clone(),
        discount: order.record.discount.clone(),
        items,
    };
    if order.items.is_empty() {
        return vec![line(fund(order.record.fund.as_deref()), Vec::new())];
    }
    let mut lines: Vec<FileLine<F>> = Vec::new();
    for item in &order.items {
        let key = fund(item.fund.as_deref());
        match lines.iter_mut().find(|line| line.fund == key) {
            Some(line) => line.items.push(item.clone()),
            None => lines.push(line(key, vec![item.clone()])),
        }
    }
    for line in &mut lines {
        if let Some(price) = line.items.last().and_then(|item| item.price.clone()) {
            line.price = Some(FilePrice::Mapped(price));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_marc::Subfield;

    fn field(tag: &str, subfields: &[(u8, &str)]) -> Field {
        Field::Data {
            tag: Tag::new(tag.as_bytes().try_into().unwrap()),
            indicators: *b"  ",
            subfields: subfields
                .iter()
                .map(|(code, value)| Subfield {
                    code: *code,
                    value: value.as_bytes().to_vec(),
                })
                .collect(),
        }
    }

    fn record(fields: Vec<Field>) -> Record {
        Record {
            leader: *b"00000nam a2200000 a 4500",
            fields,
        }
    }

    fn mapping(text: &str) -> MarcOrderMapping {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn places_are_fields_and_subfields_joined_by_bars() {
        let places: Places = "947$a|947$c".parse().unwrap();
        assert_eq!(places.to_string(), "947$a|947$c");
        for refused in [
            "", "947", "947$", "947$ab", "94$a", "001$a", "947$a|", "9 7$a",
        ] {
            assert!(refused.parse::<Places>().is_err(), "{refused}");
        }
        assert!(toml::from_str::<MarcOrderMapping>("price = \"abc\"").is_err());
        assert!(toml::from_str::<MarcOrderMapping>("sort1 = \"947$a\"").is_err());
    }

    #[test]
    fn the_line_takes_the_first_occurrence_and_the_last_place_with_a_value() {
        let mapping = mapping(
            "price = \"947$a|947$c\"\nquantity = \"969$h\"\nfund = \"922$a\"\n\
             discount = \"947$d\"\nreplacement_price = \"947$r\"\n",
        );
        let file = record(vec![
            field("947", &[(b'a', "10.00"), (b'c', "12.50"), (b'd', "0")]),
            field("947", &[(b'a', "99.00")]),
            field("969", &[(b'h', "3")]),
            field("969", &[(b'h', "4")]),
            field("922", &[(b'a', "LIV")]),
            field("922", &[(b'a', "INF")]),
        ]);
        let order = read(&file, &mapping).unwrap();
        assert_eq!(
            order.record,
            RecordOrder {
                price: Some(FilePrice::Mapped("12.50".into())),
                replacement_price: None,
                quantity: Some("3".into()),
                fund: Some("LIV".into()),
                discount: None,
            }
        );
        assert!(order.items.is_empty());
    }

    #[test]
    fn uneven_mapped_fields_are_a_problem_and_a_missing_one_is_not() {
        let mapping = mapping("price = \"947$a\"\nfund = \"922$a\"\nquantity = \"969$h\"\n");
        let uneven = record(vec![
            field("947", &[(b'a', "1")]),
            field("947", &[(b'a', "2")]),
            field("922", &[(b'a', "LIV")]),
        ]);
        assert_eq!(
            read(&uneven, &mapping),
            Err(FileOrderProblem::Uneven {
                tag: Tag::new(*b"922")
            })
        );
        let missing = record(vec![field("947", &[(b'a', "7,00")])]);
        assert_eq!(
            read(&missing, &mapping).unwrap().record.price,
            Some(FilePrice::Mapped("7,00".into()))
        );
    }

    #[test]
    fn without_a_mapped_price_the_record_s_own_price_is_read() {
        let mapping = mapping("price = \"947$a\"\n");
        let file = record(vec![
            field("020", &[(b'a', "9788535914849"), (b'c', "sem preço")]),
            field("020", &[(b'c', "R$ 1.234,50")]),
            field("947", &[(b'a', "")]),
        ]);
        assert_eq!(
            read(&file, &mapping).unwrap().record.price,
            Some(FilePrice::Found(
                Amount::from_millionths(1_234_500_000).unwrap()
            ))
        );
        let cases = [
            ("$9.50 USD", Some(9_500_000)),
            ("25.", Some(25_000_000)),
            ("1,234.56", Some(1_234_560_000)),
            ("12,5", Some(12_500_000)),
            ("0", None),
            ("free", None),
        ];
        for (text, millionths) in cases {
            assert_eq!(
                munged_price(text).map(Amount::millionths),
                millionths,
                "{text}"
            );
        }
        let neither = record(vec![field("245", &[(b'a', "Title")])]);
        assert_eq!(
            read(&neither, &MarcOrderMapping::default()).unwrap(),
            FileOrder::default()
        );
    }

    #[test]
    fn each_item_occurrence_makes_its_quantity_of_items_with_the_record_s_fund() {
        let mapping = mapping(
            "fund = \"922$a\"\n[items]\nhome_branch = \"975$a\"\npolicy = \"975$y\"\n\
             barcode = \"975$p\"\nquantity = \"975$q\"\nfund = \"975$f\"\n",
        );
        let file = record(vec![
            field("922", &[(b'a', "LIV")]),
            field("975", &[(b'a', "CEN"), (b'y', "LIVRO"), (b'q', "2")]),
            field("975", &[(b'a', "NOR"), (b'p', "FICT-9"), (b'f', "INF")]),
        ]);
        let items = read(&file, &mapping).unwrap().items;
        assert_eq!(items.len(), 3);
        assert_eq!(items[0], items[1]);
        assert_eq!(items[0].home_branch.as_deref(), Some("CEN"));
        assert_eq!(items[0].policy.as_deref(), Some("LIVRO"));
        assert_eq!(items[0].fund.as_deref(), Some("LIV"));
        assert_eq!(items[2].barcode.as_deref(), Some("FICT-9"));
        assert_eq!(items[2].fund.as_deref(), Some("INF"));
        assert_eq!(items[2].policy, None);
    }

    #[test]
    fn item_quantities_must_be_whole_numbers_within_a_line() {
        let mapping = mapping("[items]\nhome_branch = \"975$a\"\nquantity = \"975$q\"\n");
        let odd = record(vec![field("975", &[(b'a', "CEN"), (b'q', "2.5")])]);
        assert_eq!(
            read(&odd, &mapping),
            Err(FileOrderProblem::ItemQuantity {
                value: "2.5".into()
            })
        );
        let many = record(vec![
            field("975", &[(b'a', "CEN"), (b'q', "600")]),
            field("975", &[(b'a', "CEN"), (b'q', "401")]),
        ]);
        assert_eq!(
            read(&many, &mapping),
            Err(FileOrderProblem::TooManyCopies { copies: 1_001 })
        );
        let zero = record(vec![field("975", &[(b'a', "CEN"), (b'q', "0")])]);
        assert_eq!(read(&zero, &mapping).unwrap().items.len(), 1);
    }

    #[test]
    fn items_make_one_line_per_fund_with_the_last_item_s_price() {
        let mapping = mapping(
            "price = \"922$p\"\nfund = \"922$a\"\nquantity = \"922$q\"\n[items]\n\
             home_branch = \"975$a\"\nprice = \"975$p\"\nfund = \"975$f\"\n",
        );
        let file = record(vec![
            field("922", &[(b'a', "LIV"), (b'p', "30,00"), (b'q', "7")]),
            field("975", &[(b'a', "CEN"), (b'p', "10,00")]),
            field("975", &[(b'a', "CEN"), (b'f', "INF")]),
            field("975", &[(b'a', "NOR"), (b'f', "liv")]),
        ]);
        let order = read(&file, &mapping).unwrap();
        // Codes of one fund in other cases still share its line.
        let lines = lines(&order, |code| code.map(str::to_uppercase));
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].fund.as_deref(), Some("LIV"));
        assert_eq!(lines[0].items.len(), 2);
        assert_eq!(lines[0].price, Some(FilePrice::Mapped("30,00".into())));
        assert_eq!(lines[1].fund.as_deref(), Some("INF"));
        assert_eq!(lines[1].items.len(), 1);
        assert_eq!(lines[1].price, Some(FilePrice::Mapped("30,00".into())));
        let mut first_priced = order.clone();
        first_priced.items.truncate(1);
        let lines = super::lines(&first_priced, |code| code.map(str::to_owned));
        assert_eq!(lines[0].price, Some(FilePrice::Mapped("10,00".into())));
        assert_eq!(lines[0].quantity.as_deref(), Some("7"));
    }

    #[test]
    fn a_record_without_items_makes_one_line_with_its_own_fund() {
        let mapping = mapping("fund = \"922$a\"\n");
        let bare = record(vec![field("020", &[(b'c', "R$ 45,90")])]);
        let lines = lines(&read(&bare, &mapping).unwrap(), |code| {
            code.map(str::to_owned)
        });
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].fund, None);
        assert!(lines[0].items.is_empty());
        assert!(matches!(lines[0].price, Some(FilePrice::Found(_))));
    }
}
