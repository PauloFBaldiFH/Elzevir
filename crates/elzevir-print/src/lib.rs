// SPDX-License-Identifier: GPL-3.0-or-later
//! Printed documents typeset by Typst behind the application's
//! [`Printer`](elzevir_app::printing::Printer) port (docs/specs/catalog/labels.md).
//!
//! A template is one Typst file that reads its data, as JSON, from `sys.inputs.data`. It
//! sees no other file, no package and no clock, and only the fonts built into Typst.

#![forbid(unsafe_code)]

mod card_plan;
mod fonts;
mod label_plan;

pub use card_plan::CARD_PLAN;
pub use label_plan::LABEL_PLAN;

use std::sync::Arc;

use elzevir_app::citation::CatalogCard;
use elzevir_app::print_settings::LibraryImageId;
use elzevir_app::printing::{
    CardArt, CardTexts, DischargePaper, GiftPaper, GroupOrder, LabelPrinter, MAX_CARDS,
    MAX_GROUP_ORDER_LINES, MAX_LABELS, PatronCard, PrintError, Printer, Receipt, SpineLabel,
};
use elzevir_domain::card_design::CardPlan;
use elzevir_domain::label_design::{Measure, Plan, PlannedLabel};
use serde_json::json;
use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Dict, Duration, IntoValue};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};

use crate::card_plan::ImageFile;
use crate::fonts::Fonts;
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_layout::PagedDocument;

/// The spine label template built into the binary.
pub const SPINE_LABELS: &str = include_str!("../templates/spine-labels.typ");

/// The patron card template built into the binary.
pub const PATRON_CARDS: &str = include_str!("../templates/patron-cards.typ");

/// The receipt template built into the binary.
pub const RECEIPTS: &str = include_str!("../templates/receipts.typ");

/// The template of the statement that a patron owes nothing, built into the binary.
pub const DISCHARGES: &str = include_str!("../templates/discharges.typ");

/// The catalog card template built into the binary.
pub const CATALOG_CARD: &str = include_str!("../templates/catalog-card.typ");

/// The basket group order template built into the binary.
pub const BASKET_GROUP_ORDER: &str = include_str!("../templates/basket-group-order.typ");

/// The template of a gift's agreement built into the binary.
pub const GIFT_AGREEMENT: &str = include_str!("../templates/gift-agreement.typ");

/// The template of a gift's letter of thanks built into the binary.
pub const GIFT_THANKS: &str = include_str!("../templates/gift-thanks.typ");

/// The library's own templates; each one absent is the built-in one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Templates {
    /// Spine labels.
    pub spine_labels: Option<String>,
    /// Patron cards.
    pub patron_cards: Option<String>,
    /// Receipts.
    pub receipts: Option<String>,
    /// Statements that a patron owes nothing.
    pub discharges: Option<String>,
    /// Catalog cards.
    pub catalog_card: Option<String>,
    /// Agreements of gifts and exchanges.
    pub gift_agreement: Option<String>,
    /// Letters of thanks for gifts and exchanges.
    pub gift_thanks: Option<String>,
}

/// Typesets the documents with Typst.
#[derive(Clone)]
pub struct TypstPrinter {
    spine_labels: Arc<str>,
    /// Whether the spine template is the library's own.
    custom_spine_labels: bool,
    patron_cards: Arc<str>,
    /// Whether the patron card template is the library's own.
    custom_patron_cards: bool,
    receipts: Arc<str>,
    discharges: Arc<str>,
    catalog_card: Arc<str>,
    gift_agreement: Arc<str>,
    gift_thanks: Arc<str>,
    fonts: Arc<Fonts>,
}

impl TypstPrinter {
    /// A printer with the library's templates, else the built-in ones.
    #[must_use]
    pub fn new(templates: Templates) -> Self {
        let or = |own: Option<String>, built_in: &str| {
            own.map_or_else(|| Arc::from(built_in), Arc::from)
        };
        Self {
            custom_spine_labels: templates.spine_labels.is_some(),
            spine_labels: or(templates.spine_labels, SPINE_LABELS),
            custom_patron_cards: templates.patron_cards.is_some(),
            patron_cards: or(templates.patron_cards, PATRON_CARDS),
            receipts: or(templates.receipts, RECEIPTS),
            discharges: or(templates.discharges, DISCHARGES),
            catalog_card: or(templates.catalog_card, CATALOG_CARD),
            gift_agreement: or(templates.gift_agreement, GIFT_AGREEMENT),
            gift_thanks: or(templates.gift_thanks, GIFT_THANKS),
            fonts: Arc::new(Fonts::embedded()),
        }
    }

    /// The PDF of `template` with `data`.
    fn render(&self, template: &str, data: &serde_json::Value) -> Result<Vec<u8>, PrintError> {
        let document = self.compile(template, data)?;
        typst_pdf::pdf(&document, &typst_pdf::PdfOptions::default())
            .map_err(|errors| PrintError::Template(messages(&errors)))
    }

    /// The pages of `template` with `data`.
    fn compile(
        &self,
        template: &str,
        data: &serde_json::Value,
    ) -> Result<PagedDocument, PrintError> {
        self.compile_with(template, data, &[])
    }

    /// The pages of `template` with `data`, which may read `files` as images.
    fn compile_with(
        &self,
        template: &str,
        data: &serde_json::Value,
        files: &[ImageFile],
    ) -> Result<PagedDocument, PrintError> {
        let world = Document::new(template, data, Arc::clone(&self.fonts))?.with_files(files)?;
        typst::compile(&world)
            .output
            .map_err(|errors| PrintError::Template(messages(&errors)))
    }

    /// The first page of `document` as SVG.
    fn first_svg(document: &PagedDocument) -> Result<String, PrintError> {
        let page = document
            .pages()
            .first()
            .ok_or_else(|| PrintError::Template("the plan has no page".to_owned()))?;
        Ok(typst_svg::svg(page, &typst_svg::SvgOptions::default()))
    }
}

impl Printer for TypstPrinter {
    fn spine_labels(&self, labels: &[SpineLabel]) -> Result<Vec<u8>, PrintError> {
        if labels.len() > MAX_LABELS {
            return Err(PrintError::TooMany {
                count: labels.len(),
                max: MAX_LABELS,
            });
        }
        self.render(&self.spine_labels, &json!({ "labels": labels }))
    }

    fn custom_spine_labels(&self) -> bool {
        self.custom_spine_labels
    }

    fn custom_patron_cards(&self) -> bool {
        self.custom_patron_cards
    }

    fn patron_cards(&self, cards: &[PatronCard], texts: &CardTexts) -> Result<Vec<u8>, PrintError> {
        if cards.len() > MAX_CARDS {
            return Err(PrintError::TooMany {
                count: cards.len(),
                max: MAX_CARDS,
            });
        }
        self.render(
            &self.patron_cards,
            &json!({ "cards": cards, "texts": texts }),
        )
    }

    fn receipt(&self, receipt: &Receipt) -> Result<Vec<u8>, PrintError> {
        self.render(&self.receipts, &json!({ "receipt": receipt }))
    }

    fn discharge(&self, paper: &DischargePaper) -> Result<Vec<u8>, PrintError> {
        self.render(&self.discharges, &json!({ "paper": paper }))
    }

    fn catalog_card(&self, card: &CatalogCard) -> Result<Vec<u8>, PrintError> {
        self.render(&self.catalog_card, &json!({ "card": card }))
    }

    fn basket_group_order(&self, order: &GroupOrder) -> Result<Vec<u8>, PrintError> {
        let count = order.baskets.iter().map(|basket| basket.lines.len()).sum();
        if count > MAX_GROUP_ORDER_LINES {
            return Err(PrintError::TooMany {
                count,
                max: MAX_GROUP_ORDER_LINES,
            });
        }
        self.render(BASKET_GROUP_ORDER, &json!({ "order": order }))
    }

    fn gift_agreement(&self, agreement: &GiftPaper) -> Result<Vec<u8>, PrintError> {
        self.render(&self.gift_agreement, &json!({ "paper": agreement }))
    }

    fn gift_thanks(&self, letter: &GiftPaper) -> Result<Vec<u8>, PrintError> {
        self.render(&self.gift_thanks, &json!({ "paper": letter }))
    }
}

impl LabelPrinter for TypstPrinter {
    fn measure(&self) -> &dyn Measure {
        &*self.fonts
    }

    fn label_pdf(&self, plan: &Plan) -> Result<Vec<u8>, PrintError> {
        self.render(LABEL_PLAN, &label_plan::data(plan, plan.outlines))
    }

    fn label_svg(&self, plan: &Plan) -> Result<String, PrintError> {
        // The preview always shows each label's edge (labels.md, item 32.7). The edge of a
        // label that takes its whole page is the edge of the drawing.
        let page = (plan.page_width, plan.page_height);
        let whole = |label: &PlannedLabel| (label.frame.width, label.frame.height) == page;
        let outlines = !plan.labels.iter().all(whole);
        let document = self.compile(LABEL_PLAN, &label_plan::data(plan, outlines))?;
        Self::first_svg(&document)
    }

    fn card_pdf(&self, plan: &CardPlan, art: &CardArt<'_>) -> Result<Vec<u8>, PrintError> {
        let files = card_plan::files(art.images);
        let path = |image: i64| path_among(&files, art.images, image);
        let data = card_plan::data(plan, false, &path, art.separator);
        let document = self.compile_with(CARD_PLAN, &data, &files)?;
        typst_pdf::pdf(&document, &typst_pdf::PdfOptions::default())
            .map_err(|errors| PrintError::Template(messages(&errors)))
    }

    fn card_svg(
        &self,
        plan: &CardPlan,
        urls: &[(LibraryImageId, String)],
        separator: char,
    ) -> Result<String, PrintError> {
        let stand_ins = card_plan::stand_ins(urls);
        let files: Vec<ImageFile> = stand_ins.iter().map(|(file, _)| file.clone()).collect();
        let path = |image: i64| {
            let own = format!("/images/{image}.png");
            files.iter().any(|file| file.path == own).then_some(own)
        };
        // The preview always shows each card's edge, as label previews do (item 26).
        let data = card_plan::data(plan, true, &path, separator);
        let document = self.compile_with(CARD_PLAN, &data, &files)?;
        Ok(card_plan::linked(Self::first_svg(&document)?, &stand_ins))
    }
}

impl Default for TypstPrinter {
    /// The printer with the built-in templates.
    fn default() -> Self {
        Self::new(Templates::default())
    }
}

/// The path of library image `image`'s file among `files`, made from `images` in order.
fn path_among(
    files: &[ImageFile],
    images: &[(LibraryImageId, elzevir_app::print_settings::ServedImage)],
    image: i64,
) -> Option<String> {
    let index = images.iter().position(|(id, _)| id.0 == image)?;
    files.get(index).map(|file| file.path.clone())
}

/// The diagnostics of a failed run, one per line.
fn messages(errors: &[typst::diag::SourceDiagnostic]) -> String {
    errors
        .iter()
        .map(|error| error.message.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// One document to typeset: its template, its data and the fonts.
struct Document {
    library: LazyHash<Library>,
    main: Source,
    fonts: Arc<Fonts>,
    /// The only other files it reads: images, by their ids.
    files: Vec<(FileId, Bytes)>,
}

impl Document {
    fn new(
        template: &str,
        data: &serde_json::Value,
        fonts: Arc<Fonts>,
    ) -> Result<Self, PrintError> {
        let mut inputs = Dict::new();
        inputs.insert("data".into(), data.to_string().into_value());
        let path = VirtualPath::new("/main.typ")
            .map_err(|error| PrintError::Template(format!("{error:?}")))?;
        let main = RootedPath::new(VirtualRoot::Project, path).intern();
        Ok(Self {
            library: LazyHash::new(Library::builder().with_inputs(inputs).build()),
            main: Source::new(main, template.to_owned()),
            fonts,
            files: Vec::new(),
        })
    }

    /// The document with `files` it may read, each by its path.
    fn with_files(mut self, files: &[ImageFile]) -> Result<Self, PrintError> {
        for file in files {
            let path = VirtualPath::new(&file.path)
                .map_err(|error| PrintError::Template(format!("{error:?}")))?;
            let id = RootedPath::new(VirtualRoot::Project, path).intern();
            self.files.push((id, Bytes::new(file.bytes.clone())));
        }
        Ok(self)
    }

    /// The bytes of a file it may read besides the template.
    fn image(&self, id: FileId) -> FileResult<Bytes> {
        self.files
            .iter()
            .find(|(each, _)| *each == id)
            .map(|(_, bytes)| bytes.clone())
            .ok_or(FileError::AccessDenied)
    }
}

impl World for Document {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.fonts.book
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            Ok(self.main.clone())
        } else {
            Err(FileError::AccessDenied)
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == self.main.id() {
            Ok(Bytes::from_string(self.main.text().to_owned()))
        } else {
            self.image(id)
        }
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        // Documents do not depend on the clock.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(call_number: &str) -> SpineLabel {
        SpineLabel {
            call_number: call_number.to_owned(),
            lines: elzevir_domain::labels::split_dewey_call_number(call_number),
            barcode: Some("0001".to_owned()),
            title: "Dom Casmurro".to_owned(),
            author: None,
        }
    }

    #[test]
    fn spine_labels_are_typeset_as_a_pdf_a_page_per_sheet() {
        let printer = TypstPrinter::default();
        let labels: Vec<SpineLabel> = (0..70).map(|_| label("869.3 A848d ex.1")).collect();
        let pdf = printer.spine_labels(&labels).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        // 65 labels to a sheet: two pages.
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/Count 2"), "{} bytes", pdf.len());
    }

    #[test]
    fn a_broken_template_says_why() {
        let printer = TypstPrinter::new(Templates {
            spine_labels: Some("#let x = (".to_owned()),
            ..Templates::default()
        });
        let refused = printer.spine_labels(&[label("869.3 A848d")]);
        assert!(matches!(refused, Err(PrintError::Template(message)) if !message.is_empty()));
    }

    #[test]
    fn only_the_librarys_own_card_template_takes_the_place_of_the_card_defaults() {
        assert!(!TypstPrinter::default().custom_patron_cards());
        let own = TypstPrinter::new(Templates {
            patron_cards: Some("#let y = 2".to_owned()),
            ..Templates::default()
        });
        assert!(own.custom_patron_cards());
        assert!(!own.custom_spine_labels());
    }

    #[test]
    fn only_the_librarys_own_spine_template_takes_the_place_of_the_defaults() {
        assert!(!TypstPrinter::default().custom_spine_labels());
        let own = TypstPrinter::new(Templates {
            spine_labels: Some("#let x = 1".to_owned()),
            ..Templates::default()
        });
        assert!(own.custom_spine_labels());
    }

    #[test]
    fn a_template_reaches_no_file() {
        let printer = TypstPrinter::new(Templates {
            spine_labels: Some("#read(\"/etc/passwd\")".to_owned()),
            ..Templates::default()
        });
        assert!(matches!(
            printer.spine_labels(&[]),
            Err(PrintError::Template(_))
        ));
    }

    #[test]
    fn too_many_labels_are_refused() {
        let labels = vec![label("869.3"); MAX_LABELS + 1];
        assert_eq!(
            TypstPrinter::default().spine_labels(&labels),
            Err(PrintError::TooMany {
                count: MAX_LABELS + 1,
                max: MAX_LABELS
            })
        );
    }

    fn card(cardnumber: &str) -> PatronCard {
        PatronCard {
            name: "Ana Silva".to_owned(),
            surname: "Silva".to_owned(),
            first_name: Some("Ana".to_owned()),
            cardnumber: cardnumber.to_owned(),
            category: "Adulto".to_owned(),
            branch: "Biblioteca Central".to_owned(),
            expires: Some("19/11/2027".to_owned()),
            bars: elzevir_domain::labels::code39(cardnumber),
        }
    }

    #[test]
    fn a_receipt_is_typeset_on_one_page() {
        let row = |what: &str| elzevir_app::printing::ReceiptRow {
            what: what.to_owned(),
            amount: "2,00".to_owned(),
        };
        let receipt = Receipt {
            title: "Recibo de pagamento".to_owned(),
            branch: Some("Biblioteca Central".to_owned()),
            day: "03/12/2026".to_owned(),
            number: "2026-0042".into(),
            patron: "Recebido de Ana Silva".to_owned(),
            cardnumber: "000123".to_owned(),
            method: Some("Forma de pagamento: Pix".to_owned()),
            void: true,
            paid: vec![row("Multa por atraso · Dom Casmurro"), row("Taxa")],
            available: Some("1,00".to_owned()),
            total: "5,00".to_owned(),
            owed: "0,00".to_owned(),
            texts: elzevir_app::printing::ReceiptTexts::default(),
        };
        let pdf = TypstPrinter::default().receipt(&receipt).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(String::from_utf8_lossy(&pdf).contains("/Count 1"));
        let bare = Receipt {
            branch: None,
            method: None,
            void: false,
            paid: Vec::new(),
            available: None,
            ..receipt
        };
        assert!(TypstPrinter::default().receipt(&bare).is_ok());
    }

    #[test]
    fn a_discharge_is_typeset_on_one_page_and_with_the_least() {
        let paper = DischargePaper {
            title: "Declaração de nada consta".to_owned(),
            branch: Some("Biblioteca Central".to_owned()),
            lines: vec![
                "Declaramos que Ana Silva nada deve a esta biblioteca.".to_owned(),
                "Emitida em 24/12/2026.".to_owned(),
            ],
            id_number: Some("CPF: ***.982.247-**".to_owned()),
            code: Some("Código: 000G-40R4-0M30-E27Z".to_owned()),
            ..DischargePaper::default()
        };
        let pdf = TypstPrinter::default().discharge(&paper).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(String::from_utf8_lossy(&pdf).contains("/Count 1"));
        let bare = DischargePaper {
            branch: None,
            id_number: None,
            code: None,
            ..paper
        };
        assert!(TypstPrinter::default().discharge(&bare).is_ok());
    }

    #[test]
    fn a_gifts_papers_are_typeset_whole_and_with_the_least() {
        use elzevir_app::printing::{GiftPaperRow, GiftPaperTexts};
        let row = |title: &str| GiftPaperRow {
            title: title.to_owned(),
            author: "Autora Fictícia".to_owned(),
            isbn: "9780000000002".to_owned(),
            copies: "1".to_owned(),
            destination: String::new(),
        };
        let paper = GiftPaper {
            title: "Termo de doação 12".to_owned(),
            branch: "Biblioteca Central".to_owned(),
            day: "10/03/2026".to_owned(),
            donor: "Ágata Fictícia".to_owned(),
            address: vec!["Rua das Flores, 10".to_owned(), "Bairro Novo".to_owned()],
            opening: vec!["Ágata Fictícia doa o material abaixo.".to_owned()],
            rows: vec![row("O rio fictício"); 6],
            refused: vec![row("Um livro molhado"); 2],
            closing: vec!["A biblioteca decide o que entra no acervo.".to_owned()],
            texts: GiftPaperTexts::default(),
        };
        let printer = TypstPrinter::default();
        for pdf in [printer.gift_agreement(&paper), printer.gift_thanks(&paper)] {
            let pdf = pdf.unwrap();
            assert!(pdf.starts_with(b"%PDF-"));
            assert!(String::from_utf8_lossy(&pdf).contains("/Count 1"));
        }
        let least = GiftPaper {
            address: Vec::new(),
            rows: Vec::new(),
            refused: Vec::new(),
            ..paper
        };
        assert!(printer.gift_agreement(&least).is_ok());
        assert!(printer.gift_thanks(&least).is_ok());
        // The library's own wording takes the place of the built-in one.
        let own = TypstPrinter::new(Templates {
            gift_agreement: Some("#let x = (".to_owned()),
            ..Templates::default()
        });
        assert!(own.gift_agreement(&least).is_err());
        assert!(own.gift_thanks(&least).is_ok());
    }

    #[test]
    fn a_basket_group_order_is_typeset_with_its_baskets_and_lines() {
        use elzevir_app::printing::{GroupOrderBasket, GroupOrderLine, GroupOrderTexts};
        let line = |title: &str| GroupOrderLine {
            title: title.to_owned(),
            isbn: "9788535914849".to_owned(),
            quantity: "2".to_owned(),
            price: "R$ 45,90".to_owned(),
            total: "R$ 91,80".to_owned(),
            discount: "10".to_owned(),
            tax_rate: "5".to_owned(),
            untaxed: "R$ 87,43".to_owned(),
        };
        let order = GroupOrder {
            title: "Pedido · Remessa de março".to_owned(),
            day: "17/12/2026".to_owned(),
            vendor: "Livraria Fictícia".to_owned(),
            billing: Some("Biblioteca Central".to_owned()),
            delivery: Some("Rua Fictícia, 100".to_owned()),
            comment: Some("Entregar de manhã".to_owned()),
            baskets: vec![GroupOrderBasket {
                name: "Cesta de março".to_owned(),
                lines: vec![line("Romance fictício"), line("Poemas imaginários")],
                total: "R$ 183,60".to_owned(),
                untaxed: "R$ 174,86".to_owned(),
            }],
            notice: Some("Quote the number.\nThank you.".to_owned()),
            taxes: true,
            total: "R$ 183,60".to_owned(),
            texts: GroupOrderTexts::default(),
        };
        let pdf = TypstPrinter::default().basket_group_order(&order).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(String::from_utf8_lossy(&pdf).contains("/Count 1"));
        let bare = GroupOrder {
            billing: None,
            delivery: None,
            comment: None,
            baskets: Vec::new(),
            ..order.clone()
        };
        assert!(TypstPrinter::default().basket_group_order(&bare).is_ok());
        let plain = GroupOrder {
            notice: None,
            taxes: false,
            ..order.clone()
        };
        assert!(TypstPrinter::default().basket_group_order(&plain).is_ok());
        let crowded = GroupOrder {
            baskets: vec![GroupOrderBasket {
                lines: vec![line("Romance"); MAX_GROUP_ORDER_LINES + 1],
                ..GroupOrderBasket::default()
            }],
            ..bare
        };
        assert!(matches!(
            TypstPrinter::default().basket_group_order(&crowded),
            Err(PrintError::TooMany { .. })
        ));
    }

    /// Each run of text of a page: its words, where it starts and ends, and its baseline.
    fn runs(frame: &typst::layout::Frame, at: (f64, f64), into: &mut Vec<Run>) {
        use typst::layout::FrameItem;
        for (point, item) in frame.items() {
            let (x, y) = (at.0 + point.x.to_pt(), at.1 + point.y.to_pt());
            match item {
                FrameItem::Group(group) => runs(&group.frame, (x, y), into),
                FrameItem::Text(text) => into.push(Run {
                    text: text.text.to_string(),
                    from: x,
                    to: x + text.width().to_pt(),
                    baseline: y,
                }),
                _ => {}
            }
        }
    }

    struct Run {
        text: String,
        from: f64,
        to: f64,
        baseline: f64,
    }

    #[test]
    fn a_long_title_is_read_across_in_an_order_with_or_without_taxes() {
        use elzevir_app::printing::{GroupOrderBasket, GroupOrderLine, GroupOrderTexts};
        let title = "Introdução à história fictícia das bibliotecas escolares e dos seus \
                     leitores no interior do país, segundo os documentos da época";
        assert!(title.chars().count() > 120);
        let isbn = "9788535914849";
        let order = |taxes| GroupOrder {
            title: "Pedido".to_owned(),
            day: "17/12/2026".to_owned(),
            vendor: "Livraria Fictícia".to_owned(),
            billing: None,
            delivery: None,
            comment: None,
            baskets: vec![GroupOrderBasket {
                name: "Cesta".to_owned(),
                lines: vec![GroupOrderLine {
                    title: title.to_owned(),
                    isbn: isbn.to_owned(),
                    quantity: "1000".to_owned(),
                    price: "R$ 1.045,90".to_owned(),
                    total: "R$ 1.045.900,00".to_owned(),
                    discount: "12,5".to_owned(),
                    tax_rate: "10,25".to_owned(),
                    untaxed: "R$ 948.662,13".to_owned(),
                }],
                total: "R$ 1.045.900,00".to_owned(),
                untaxed: "R$ 948.662,13".to_owned(),
            }],
            notice: None,
            taxes,
            total: "R$ 1.045.900,00".to_owned(),
            texts: GroupOrderTexts {
                title: "Título".to_owned(),
                isbn: "ISBN".to_owned(),
                quantity: "Quantidade".to_owned(),
                price: "Preço".to_owned(),
                discount: "Desconto (%)".to_owned(),
                tax_rate: "Imposto (%)".to_owned(),
                untaxed: "Total sem imposto".to_owned(),
                total: "Total".to_owned(),
                ..GroupOrderTexts::default()
            },
        };
        for (taxes, most) in [(false, 3), (true, 3)] {
            let data = json!({ "order": order(taxes) });
            let document = TypstPrinter::default()
                .compile(BASKET_GROUP_ORDER, &data)
                .unwrap();
            let mut read = Vec::new();
            runs(&document.pages()[0].frame, (0.0, 0.0), &mut read);
            let mut lines: Vec<i64> = read
                .iter()
                .filter(|run| {
                    let words = run.text.trim();
                    words.chars().count() > 3 && title.contains(words)
                })
                .map(|run| run.baseline.round() as i64)
                .collect();
            lines.sort_unstable();
            lines.dedup();
            assert!(
                !lines.is_empty() && lines.len() <= most,
                "{taxes}: {lines:?}"
            );
            assert!(read.iter().any(|run| run.text.contains(isbn)));
            for (position, one) in read.iter().enumerate() {
                for other in read.iter().skip(position + 1) {
                    let over = (one.baseline - other.baseline).abs() < 1.0
                        && one.from + 0.5 < other.to
                        && other.from + 0.5 < one.to;
                    assert!(!over, "{taxes}: {:?} over {:?}", one.text, other.text);
                }
            }
        }
    }

    #[test]
    fn a_catalog_card_is_typeset_on_one_page_with_or_without_a_heading() {
        let card = CatalogCard {
            call_number: vec!["L557r".to_owned()],
            heading: Some("Lemos, Ana Maria, 1950-".to_owned()),
            body: "O rio : um romance / Ana Maria Lemos. – 2. ed. – São Paulo : Exemplo, 2009."
                .to_owned(),
            paragraphs: vec![
                "320 p. ; 21 cm. – (Coleção Rio ; 3)".to_owned(),
                "ISBN 9788535914849".to_owned(),
            ],
            tracings: "1. Rios – Paraná. I. Título.".to_owned(),
            classification: vec!["CDD 869.3".to_owned()],
            prepared_by: None,
        };
        let pdf = TypstPrinter::default().catalog_card(&card).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(String::from_utf8_lossy(&pdf).contains("/Count 1"));
        let signed = CatalogCard {
            prepared_by: Some(
                "Ficha catalográfica elaborada por Maria Fictícia – CRB-9/0000".to_owned(),
            ),
            ..card.clone()
        };
        let pdf = TypstPrinter::default().catalog_card(&signed).unwrap();
        assert!(String::from_utf8_lossy(&pdf).contains("/Count 1"));
        let title_entry = CatalogCard {
            heading: None,
            call_number: Vec::new(),
            classification: Vec::new(),
            ..card
        };
        assert!(TypstPrinter::default().catalog_card(&title_entry).is_ok());
    }

    #[test]
    fn patron_cards_are_typeset_ten_to_a_sheet() {
        let texts = CardTexts {
            cardnumber: "Cartão".to_owned(),
            expires: "Validade".to_owned(),
        };
        let mut cards: Vec<PatronCard> = (0..10).map(|n| card(&format!("00012{n}"))).collect();
        cards.push(card("sem-código"));
        let pdf = TypstPrinter::default()
            .patron_cards(&cards, &texts)
            .unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(String::from_utf8_lossy(&pdf).contains("/Count 2"));
        let many = vec![card("1"); MAX_CARDS + 1];
        assert!(matches!(
            TypstPrinter::default().patron_cards(&many, &texts),
            Err(PrintError::TooMany { .. })
        ));
    }
}
