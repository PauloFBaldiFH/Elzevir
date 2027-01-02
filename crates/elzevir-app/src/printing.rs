// SPDX-License-Identifier: GPL-3.0-or-later
//! Printed documents: spine labels (docs/specs/catalog/labels.md), patron cards
//! (docs/specs/circulation/patron-cards.md) and receipts
//! (docs/specs/circulation/receipts.md).

use elzevir_domain::card_design::CardPlan;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::label_design::{Measure, Plan};
use elzevir_domain::labels::{code39, split_dewey_call_number};
use serde::Serialize;

use crate::listing::Family;
use crate::patrons::Patron;
use crate::print_settings::{LibraryImageId, ServedImage};

/// Most labels one sheet run prints (etiquetas.md, item 3).
pub const MAX_LABELS: usize = 5_000;

/// One spine label: an Item with a call number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpineLabel {
    /// The call number as stored.
    pub call_number: String,
    /// Its lines on the spine.
    pub lines: Vec<String>,
    /// The Item's barcode.
    pub barcode: Option<String>,
    /// The title of its Instance.
    pub title: String,
    /// The Work's main contributor.
    pub author: Option<String>,
}

/// The Items of `families` with a call number, in listing order, and how many were left
/// out for having none (labels.md, items 2 and 66).
#[must_use]
pub fn call_numbered(families: &[Family]) -> (Vec<ItemId>, usize) {
    let items = families
        .iter()
        .flat_map(|family| &family.works)
        .flat_map(|work| &work.instances)
        .flat_map(|instance| &instance.items);
    let mut with = Vec::new();
    let mut without = 0;
    for item in items {
        if item
            .call_number
            .as_deref()
            .is_some_and(|number| !number.trim().is_empty())
        {
            with.push(item.id);
        } else {
            without += 1;
        }
    }
    (with, without)
}

/// The spine labels of the Items of `families`, in listing order, and how many Items were
/// left out for having no call number (etiquetas.md, item 2).
#[must_use]
pub fn spine_labels(families: &[Family]) -> (Vec<SpineLabel>, usize) {
    let mut labels = Vec::new();
    let mut without = 0;
    for work in families.iter().flat_map(|family| &family.works) {
        let author = work.main_contributor.as_ref().map(|(_, name)| name.clone());
        for instance in &work.instances {
            for item in &instance.items {
                let Some(call_number) = item.call_number.as_deref().map(str::trim) else {
                    without += 1;
                    continue;
                };
                if call_number.is_empty() {
                    without += 1;
                    continue;
                }
                labels.push(SpineLabel {
                    call_number: call_number.to_owned(),
                    lines: split_dewey_call_number(call_number),
                    barcode: item.barcode.clone(),
                    title: instance.title.clone(),
                    author: author.clone(),
                });
            }
        }
    }
    (labels, without)
}

/// Most patron cards one run prints (carteirinhas.md, item 1).
pub const MAX_CARDS: usize = 50;

/// One patron card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PatronCard {
    /// The name as the card shows it: first name, then surname.
    pub name: String,
    /// Surname.
    pub surname: String,
    /// First name.
    pub first_name: Option<String>,
    /// Library card number.
    pub cardnumber: String,
    /// Name of the category.
    pub category: String,
    /// Name of the home branch.
    pub branch: String,
    /// The last day of the enrolment, as the language writes it.
    pub expires: Option<String>,
    /// The card number in Code 39, as [`code39`] gives it; `None` when it cannot be encoded.
    pub bars: Option<Vec<u8>>,
}

impl PatronCard {
    /// The card of `patron`, with the expiry already written out (carteirinhas.md, item 2).
    #[must_use]
    pub fn new(patron: &Patron, expires: Option<String>) -> Self {
        let fields = &patron.fields;
        let name = match fields.called() {
            Some(called) => format!("{called} {}", fields.surname),
            None => fields.surname.clone(),
        };
        Self {
            name,
            surname: fields.surname.clone(),
            first_name: fields.called().map(str::to_owned),
            cardnumber: fields.cardnumber.clone(),
            category: patron.category_name.clone(),
            branch: patron.branch_name.clone(),
            expires,
            bars: code39(&fields.cardnumber),
        }
    }
}

/// The words a card template prints around the data, in the interface's language.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CardTexts {
    /// Before the card number.
    pub cardnumber: String,
    /// Before the last day of the enrolment.
    pub expires: String,
}

/// A line of a receipt: what was paid and how much, as printed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ReceiptRow {
    /// The debit's type, and the title of its Item.
    pub what: String,
    /// The amount.
    pub amount: String,
}

/// The words a receipt template prints around the data, in the interface's language.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ReceiptTexts {
    /// Before the credit's number.
    pub number: String,
    /// Before the card number.
    pub cardnumber: String,
    /// Above the debits paid.
    pub paid: String,
    /// Before the part of the credit not used yet.
    pub available: String,
    /// Before the credit's whole amount.
    pub total: String,
    /// Before what the patron owes now.
    pub owed: String,
    /// The mark of a voided credit.
    pub void: String,
}

/// One receipt, every value already written out (receipts.md, items 2 to 5).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Receipt {
    /// The heading: the credit's type and "receipt".
    pub title: String,
    /// The branch where the credit was made.
    pub branch: Option<String>,
    /// The day of the credit.
    pub day: String,
    /// The credit's number, or that of its line in the account.
    pub number: String,
    /// Who it was for, and whether money was received.
    pub patron: String,
    /// The patron's card number.
    pub cardnumber: String,
    /// The method the payment was received in, with its label, when it was said.
    pub method: Option<String>,
    /// Whether the credit was voided.
    pub void: bool,
    /// The debits it paid.
    pub paid: Vec<ReceiptRow>,
    /// What is left of it to use, when something is.
    pub available: Option<String>,
    /// Its whole amount.
    pub total: String,
    /// What the patron owes now.
    pub owed: String,
    /// The words around the data.
    pub texts: ReceiptTexts,
}

/// The statement that a patron owes nothing, already written out in the interface's
/// language (docs/specs/circulation/discharge.md, item 9).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DischargePaper {
    /// The heading.
    pub title: String,
    /// The branch that issued it, while it exists.
    pub branch: Option<String>,
    /// The statement as the built-in template prints it, one paragraph each.
    pub lines: Vec<String>,
    /// The masked ID number with its label, when the record has one.
    pub id_number: Option<String>,
    /// The code with its label; none on a statement that came from Koha.
    pub code: Option<String>,
    /// Where anyone checks the code; none without one (discharge.md, item 20).
    pub check: Option<String>,
    /// The patron's name alone, for a text of the library's own.
    pub patron: String,
    /// The day of the issue alone, likewise.
    pub day: String,
    /// `on_date` or `closing`, likewise.
    pub kind: String,
}

/// Why a document was not printed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PrintError {
    /// More labels than one run prints.
    #[error("{count} labels, at most {max} at a time")]
    TooMany {
        /// Labels asked for.
        count: usize,
        /// The most there may be.
        max: usize,
    },
    /// The template did not typeset.
    #[error("the template failed: {0}")]
    Template(String),
}

/// Port: drawing label plans (labels.md, item 47). The print crate implements it.
pub trait LabelPrinter: Send + Sync {
    /// Measures text with the fonts the PDF embeds, for planning lines.
    fn measure(&self) -> &dyn Measure;

    /// The PDF of every page of `plan`.
    ///
    /// # Errors
    ///
    /// When the program that draws plans fails.
    fn label_pdf(&self, plan: &Plan) -> Result<Vec<u8>, PrintError>;

    /// The first page of `plan` as SVG, for the preview.
    ///
    /// # Errors
    ///
    /// When the program that draws plans fails.
    fn label_svg(&self, plan: &Plan) -> Result<String, PrintError>;

    /// The PDF of every page of a card plan, with the files of the images it places
    /// (patron-cards.md, item 19).
    ///
    /// # Errors
    ///
    /// When the program that draws plans fails.
    fn card_pdf(&self, plan: &CardPlan, art: &CardArt<'_>) -> Result<Vec<u8>, PrintError>;

    /// The first page of a card plan as SVG, for the preview: each card's edge always
    /// drawn, and each image linked from `urls` rather than embedded, so the page stays
    /// small and loads the files as any other image (item 26).
    ///
    /// # Errors
    ///
    /// When the program that draws plans fails.
    fn card_svg(
        &self,
        plan: &CardPlan,
        urls: &[(LibraryImageId, String)],
        separator: char,
    ) -> Result<String, PrintError>;
}

/// What a card plan draws besides the plan itself (patron-cards.md, item 19).
#[derive(Debug, Clone, Copy)]
pub struct CardArt<'a> {
    /// The files of the library images the plan places; an image without one is left out.
    pub images: &'a [(LibraryImageId, ServedImage)],
    /// The decimal separator of the card sizes the guide grid writes (item 11.3).
    pub separator: char,
}

/// Most order lines one basket group's PDF prints (docs/specs/acquisitions/orders.md,
/// item 9): 500 baskets of lines would be beyond any order a vendor reads on paper.
pub const MAX_GROUP_ORDER_LINES: usize = 10_000;

/// One line of a basket group's order, every value already written out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct GroupOrderLine {
    /// The record's title.
    pub title: String,
    /// Its ISBN, empty when it has none.
    pub isbn: String,
    /// How many copies.
    pub quantity: String,
    /// The price of one copy, tax included.
    pub price: String,
    /// The line's total, tax included.
    pub total: String,
    /// The vendor's discount, in percent.
    pub discount: String,
    /// The tax rate, in percent.
    pub tax_rate: String,
    /// The line's total without tax.
    pub untaxed: String,
}

/// One basket of a group's order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct GroupOrderBasket {
    /// The basket's name.
    pub name: String,
    /// Its lines that are not cancelled.
    pub lines: Vec<GroupOrderLine>,
    /// The basket's total, tax included.
    pub total: String,
    /// The basket's total without tax.
    pub untaxed: String,
}

/// The words a basket group's order prints around the data, in the interface's
/// language.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct GroupOrderTexts {
    /// Before the vendor's name.
    pub vendor: String,
    /// Before the branch billed.
    pub billing: String,
    /// Before where the Items are delivered.
    pub delivery: String,
    /// Before the delivery comment.
    pub comment: String,
    /// The column of titles.
    pub title: String,
    /// The column of ISBNs.
    pub isbn: String,
    /// The column of quantities.
    pub quantity: String,
    /// The column of prices.
    pub price: String,
    /// The column of totals.
    pub total: String,
    /// Before the whole order's total.
    pub grand_total: String,
    /// The column of discounts.
    pub discount: String,
    /// The column of tax rates.
    pub tax_rate: String,
    /// The column of totals without tax.
    pub untaxed: String,
}

/// A closed basket group's order, every value already written out (orders.md, item 9;
/// Koha: `printbasketgrouppdf`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct GroupOrder {
    /// The heading, naming the group.
    pub title: String,
    /// The day it is printed.
    pub day: String,
    /// The vendor's name.
    pub vendor: String,
    /// The branch billed, when one is said.
    pub billing: Option<String>,
    /// Where the Items are delivered, when it is said.
    pub delivery: Option<String>,
    /// The delivery comment, when there is one.
    pub comment: Option<String>,
    /// The library's own text above the baskets, when it wrote one.
    pub notice: Option<String>,
    /// Whether the discount, the tax rate and the totals without tax are printed.
    pub taxes: bool,
    /// The baskets, in the group's order.
    pub baskets: Vec<GroupOrderBasket>,
    /// The whole order's total, tax included.
    pub total: String,
    /// The words around the data.
    pub texts: GroupOrderTexts,
}

/// One title on a gift's paper, every value already written out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct GiftPaperRow {
    /// The title.
    pub title: String,
    /// The author, empty when nobody wrote it down.
    pub author: String,
    /// The ISBN, likewise.
    pub isbn: String,
    /// How many copies.
    pub copies: String,
    /// Where it went, for a title that the library did not keep; empty for the others.
    pub destination: String,
}

/// The words a gift's paper prints around the data, in the interface's language.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct GiftPaperTexts {
    /// The column of titles.
    pub title: String,
    /// The column of ISBNs.
    pub isbn: String,
    /// The column of copies.
    pub copies: String,
    /// Above the titles.
    pub rows: String,
    /// Above the titles that the library did not keep.
    pub refused: String,
    /// The column of where those went.
    pub destination: String,
    /// Before the line for an identity document, written by hand.
    pub document: String,
    /// Before the line for the day of the signature, written by hand.
    pub signed_on: String,
}

/// The agreement of a gift or exchange, or its letter of thanks, every value already
/// written out (docs/specs/acquisitions/gifts.md, items 32 to 35).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct GiftPaper {
    /// The heading.
    pub title: String,
    /// The branch that received the material.
    pub branch: String,
    /// The day: of the material in an agreement, of the printing in a letter.
    pub day: String,
    /// The donor's name.
    pub donor: String,
    /// The lines of the donor's address; none when it is not on file.
    pub address: Vec<String>,
    /// The paragraphs before the titles.
    pub opening: Vec<String>,
    /// The titles: those given in an agreement, those accepted in a letter.
    pub rows: Vec<GiftPaperRow>,
    /// The titles that the library did not keep; none in a letter.
    pub refused: Vec<GiftPaperRow>,
    /// The paragraphs after the titles.
    pub closing: Vec<String>,
    /// The words around the data.
    pub texts: GiftPaperTexts,
}

/// Port: typesetting printed documents as PDF. The print crate implements it.
pub trait Printer: Send + Sync {
    /// A PDF with `labels`, in order, on the sheets of the spine label template.
    ///
    /// # Errors
    ///
    /// When there are too many labels or the template fails.
    fn spine_labels(&self, labels: &[SpineLabel]) -> Result<Vec<u8>, PrintError>;

    /// Whether `[printing] spine_labels` names the library's own template, which then
    /// prints the quick spine labels instead of the default design (labels.md, item 66).
    fn custom_spine_labels(&self) -> bool {
        false
    }

    /// Whether `[printing] patron_cards` names the library's own template, which then
    /// prints the quick patron cards instead of the default card design
    /// (patron-cards.md, item 46).
    fn custom_patron_cards(&self) -> bool {
        false
    }

    /// A PDF with `cards`, in order, on the sheets of the patron card template.
    ///
    /// # Errors
    ///
    /// When there are too many cards or the template fails.
    fn patron_cards(&self, cards: &[PatronCard], texts: &CardTexts) -> Result<Vec<u8>, PrintError>;

    /// A PDF with `receipt`, on the receipt template.
    ///
    /// # Errors
    ///
    /// When the template fails.
    fn receipt(&self, receipt: &Receipt) -> Result<Vec<u8>, PrintError>;

    /// A PDF with the statement that a patron owes nothing, on its template
    /// (docs/specs/circulation/discharge.md, item 9).
    ///
    /// # Errors
    ///
    /// When the template fails.
    fn discharge(&self, paper: &DischargePaper) -> Result<Vec<u8>, PrintError>;

    /// A PDF with `card`, on the catalog card template
    /// (docs/specs/catalog/catalog-card.md, item 17).
    ///
    /// # Errors
    ///
    /// When the template fails.
    fn catalog_card(&self, card: &crate::citation::CatalogCard) -> Result<Vec<u8>, PrintError>;

    /// A PDF with a closed basket group's `order` (docs/specs/acquisitions/orders.md,
    /// item 9).
    ///
    /// # Errors
    ///
    /// When the order has too many lines or the template fails.
    fn basket_group_order(&self, order: &GroupOrder) -> Result<Vec<u8>, PrintError>;

    /// A PDF with the `agreement` of a gift or exchange, on the library's template
    /// (docs/specs/acquisitions/gifts.md, item 33).
    ///
    /// # Errors
    ///
    /// When the template fails.
    fn gift_agreement(&self, agreement: &GiftPaper) -> Result<Vec<u8>, PrintError>;

    /// A PDF with the `letter` that thanks for a gift or exchange, on the library's
    /// template (docs/specs/acquisitions/gifts.md, item 34).
    ///
    /// # Errors
    ///
    /// When the template fails.
    fn gift_thanks(&self, letter: &GiftPaper) -> Result<Vec<u8>, PrintError>;
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{AgentKind, BranchId, InstanceId, ItemId, PolicyId, WorkId};

    use super::*;
    use crate::catalog::{ItemStatus, ItemView, Movement};
    use crate::listing::{FamilyCursor, FamilyHead, FamilyInstance, FamilyWork};
    use crate::material::Material;

    fn item(id: i64, call_number: Option<&str>) -> ItemView {
        ItemView {
            holding_branch: BranchId(1),
            id: ItemId(id),
            barcode: Some(format!("000{id}")),
            inventory_number: None,
            home_branch: BranchId(1),
            policy: PolicyId(1),
            call_number: call_number.map(str::to_owned),
            location: None,
            collection: None,
            status: ItemStatus::default(),
            due: None,
            movement: Movement::default(),
            acquired_on: None,
            source: None,
            opac_hidden: false,
            courses: Vec::new(),
            taken: Vec::new(),
        }
    }

    #[test]
    fn each_item_with_a_call_number_gets_a_label() {
        let family = Family {
            cursor: FamilyCursor {
                sort_key: String::new(),
                head: FamilyHead::Work(WorkId(1)),
            },
            hub_title: None,
            works: vec![FamilyWork {
                id: WorkId(1),
                title: "Dom Casmurro".to_owned(),
                main_contributor: Some((AgentKind::Person, "Assis, Machado de".to_owned())),
                main_agent: None,
                main_entry: false,
                main_roles: Vec::new(),
                other_agents: Vec::new(),
                classification: None,
                languages: Vec::new(),
                other_titles: Vec::new(),
                genres: Vec::new(),
                audience: None,
                summary: None,
                coverage: Vec::new(),
                subjects: Vec::new(),
                instances: vec![FamilyInstance {
                    opac_hidden: false,
                    agents: Vec::new(),
                    places: Vec::new(),
                    elsewhere: 0,
                    hidden_by_rule: false,
                    id: InstanceId(1),
                    version: 1,
                    title: "Dom Casmurro".to_owned(),
                    edition: None,
                    place: None,
                    publisher: None,
                    date: None,
                    extent: None,
                    responsibility: None,
                    series: None,
                    isbn: None,
                    material: Material::default(),
                    items: vec![
                        item(1, Some("869.3 A848d ex.1")),
                        item(2, None),
                        item(3, Some("  ")),
                        item(4, Some("869.3 A848d ex.2")),
                    ],
                }],
            }],
        };
        let (items, skipped) = call_numbered(std::slice::from_ref(&family));
        assert_eq!((items, skipped), (vec![ItemId(1), ItemId(4)], 2));
        let (labels, without) = spine_labels(&[family]);
        assert_eq!(without, 2);
        assert_eq!(labels.len(), 2);
        assert_eq!(
            labels.first(),
            Some(&SpineLabel {
                call_number: "869.3 A848d ex.1".to_owned(),
                lines: vec!["869.3".to_owned(), "A848d".to_owned(), "ex.1".to_owned()],
                barcode: Some("0001".to_owned()),
                title: "Dom Casmurro".to_owned(),
                author: Some("Assis, Machado de".to_owned()),
            })
        );
    }

    #[test]
    fn a_card_reads_its_patron_and_encodes_the_card_number() {
        use elzevir_domain::patron::PatronCategoryId;

        use crate::patrons::{PatronFields, ReadingHistory};

        let patron = Patron {
            notice_language: None,
            last_active: None,
            id: elzevir_domain::patron::PatronId(1),
            row_version: 1,
            fields: PatronFields {
                cardnumber: "000123".to_owned(),
                surname: "Silva".to_owned(),
                first_name: Some("Ana".to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: BranchId(1),
                category: PatronCategoryId(1),
                enrolled: jiff::civil::date(2026, 11, 19),
                expires: Some(jiff::civil::date(2027, 11, 19)),
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            },
            branch_name: "Central".to_owned(),
            category_name: "Adulto".to_owned(),
            has_password: false,
            extra_lines: Vec::new(),
            covered: Vec::new(),
            notice_email: None,
            guarantors: crate::guarantors::Guarantors::default(),
            due_notices: elzevir_domain::due_notice::DueNotices::default(),
            auto_renew: true,
        };
        let card = PatronCard::new(&patron, Some("19/11/2027".to_owned()));
        assert_eq!(card.name, "Ana Silva");
        assert_eq!(
            (card.category.as_str(), card.branch.as_str()),
            ("Adulto", "Central")
        );
        assert_eq!(card.bars, code39("000123"));
        assert!(card.bars.is_some());
        let mut lower = patron;
        lower.fields.cardnumber = "abc".to_owned();
        lower.fields.first_name = None;
        let card = PatronCard::new(&lower, None);
        assert_eq!((card.name.as_str(), card.bars), ("Silva", None));
    }
}
