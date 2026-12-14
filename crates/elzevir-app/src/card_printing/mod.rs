// SPDX-License-Identifier: GPL-3.0-or-later
//! The print form of cards (docs/specs/circulation/patron-cards.md, items 39 to 42): what
//! it offers and chooses, the cards in the chosen order, and the print report.
//!
//! It follows the label print form ([`crate::label_printing`]): retired rows asked for stay
//! offered, each list's preferred row comes first, and a choice not offered falls back to
//! the first.

#[cfg(test)]
mod tests;

use elzevir_domain::card_design::{
    CardLanguage, CardOrder, CardPlan, CardValues, CardWarning, QrRefusal, Side, ordered,
};
use elzevir_domain::print_sheet::SheetKind;
use elzevir_domain::symbology::SymbolRefusal;

use crate::card_batches::{CardPrintDefaults, PatronCardData};
use crate::label_printing::{AdjustmentChoice, first_of};
use crate::print_settings::{
    AdjustmentId, CardDesignId, RowState, SheetId, StoredAdjustment, StoredCardDesign, StoredSheet,
};

/// What a card print form asked for; `None` asks for the first offer, and no back design
/// prints fronts only (item 40).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardPrintAsked {
    /// The design.
    pub design: Option<CardDesignId>,
    /// The back design, if any.
    pub back: Option<CardDesignId>,
    /// The cards sheet.
    pub sheet: Option<SheetId>,
    /// The printer adjustment.
    pub adjustment: AdjustmentChoice,
    /// The order of the cards.
    pub order: CardOrder,
}

impl Default for CardPrintAsked {
    fn default() -> Self {
        Self {
            design: None,
            back: None,
            sheet: None,
            adjustment: AdjustmentChoice::SheetDefault,
            order: CardOrder::AsListed,
        }
    }
}

/// What the card print form offers, in order, and what it has chosen (item 40).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardPrintOffers {
    /// Designs: the library's default first.
    pub designs: Vec<StoredCardDesign>,
    /// Back designs: designs whose side is back.
    pub backs: Vec<StoredCardDesign>,
    /// Cards sheets: the design's preferred sheet first, else the default sheet.
    pub sheets: Vec<StoredSheet>,
    /// Printer adjustments: the sheet's default first.
    pub adjustments: Vec<StoredAdjustment>,
    /// The chosen design, if any design is offered.
    pub design: Option<CardDesignId>,
    /// The chosen back design; `None` prints fronts only.
    pub back: Option<CardDesignId>,
    /// The chosen sheet, if any sheet is offered.
    pub sheet: Option<SheetId>,
    /// The chosen adjustment; `None` prints without one.
    pub adjustment: Option<AdjustmentId>,
}

impl CardPrintOffers {
    /// The chosen design's row.
    #[must_use]
    pub fn chosen_design(&self) -> Option<&StoredCardDesign> {
        self.designs.iter().find(|row| Some(row.id) == self.design)
    }

    /// The chosen back design's row.
    #[must_use]
    pub fn chosen_back(&self) -> Option<&StoredCardDesign> {
        self.backs.iter().find(|row| Some(row.id) == self.back)
    }

    /// The chosen sheet's row.
    #[must_use]
    pub fn chosen_sheet(&self) -> Option<&StoredSheet> {
        self.sheets.iter().find(|row| Some(row.id) == self.sheet)
    }

    /// The chosen adjustment's row.
    #[must_use]
    pub fn chosen_adjustment(&self) -> Option<&StoredAdjustment> {
        self.adjustments
            .iter()
            .find(|row| Some(row.id) == self.adjustment)
    }
}

/// Whether `row` is offered: in use, or the one asked for (item 40, and labels item 18).
fn offered(state: RowState, id: i64, asked: Option<i64>) -> bool {
    state == RowState::InUse || Some(id) == asked
}

/// The offers and choices of a card print form, from every stored row (item 40).
#[must_use]
pub fn card_print_offers(
    designs: Vec<StoredCardDesign>,
    sheets: Vec<StoredSheet>,
    adjustments: Vec<StoredAdjustment>,
    defaults: CardPrintDefaults,
    asked: CardPrintAsked,
) -> CardPrintOffers {
    let backs: Vec<StoredCardDesign> = designs
        .iter()
        .filter(|row| row.fields.design.side == Side::Back)
        .filter(|row| offered(row.state, row.id.0, asked.back.map(|id| id.0)))
        .cloned()
        .collect();
    let back = asked
        .back
        .filter(|id| backs.iter().any(|row| row.id == *id));
    let mut designs: Vec<StoredCardDesign> = designs
        .into_iter()
        .filter(|row| offered(row.state, row.id.0, asked.design.map(|id| id.0)))
        .collect();
    first_of(&mut designs, defaults.design.map(|id| id.0), |row| row.id.0);
    let design = asked
        .design
        .filter(|id| designs.iter().any(|row| row.id == *id))
        .or_else(|| designs.first().map(|row| row.id));
    let preferred = designs
        .iter()
        .find(|row| Some(row.id) == design)
        .and_then(|row| row.fields.sheet);
    let mut sheets: Vec<StoredSheet> = sheets
        .into_iter()
        .filter(|row| row.kind == SheetKind::Cards)
        .filter(|row| offered(row.state, row.id.0, asked.sheet.map(|id| id.0)))
        .collect();
    let lead = preferred
        .filter(|id| sheets.iter().any(|row| row.id == *id))
        .or(defaults.sheet);
    first_of(&mut sheets, lead.map(|id| id.0), |row| row.id.0);
    let sheet = asked
        .sheet
        .filter(|id| sheets.iter().any(|row| row.id == *id))
        .or_else(|| sheets.first().map(|row| row.id));
    let sheet_default = sheets
        .iter()
        .find(|row| Some(row.id) == sheet)
        .and_then(|row| row.fields.adjustment);
    let chosen = match asked.adjustment {
        AdjustmentChoice::Chosen(id) => Some(id.0),
        AdjustmentChoice::SheetDefault | AdjustmentChoice::None => None,
    };
    let mut adjustments: Vec<StoredAdjustment> = adjustments
        .into_iter()
        .filter(|row| offered(row.state, row.id.0, chosen))
        .collect();
    first_of(&mut adjustments, sheet_default.map(|id| id.0), |row| {
        row.id.0
    });
    let wanted = match asked.adjustment {
        AdjustmentChoice::SheetDefault => sheet_default,
        AdjustmentChoice::None => None,
        AdjustmentChoice::Chosen(id) => Some(id),
    };
    let adjustment = wanted.filter(|id| adjustments.iter().any(|row| row.id == *id));
    CardPrintOffers {
        designs,
        backs,
        sheets,
        adjustments,
        design,
        back,
        sheet,
        adjustment,
    }
}

/// The cards of a print in the chosen order (items 39 and 40.5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardsToPrint {
    /// Each card's values, in print order.
    pub values: Vec<CardValues>,
    /// Each card's card number, in print order, for the report.
    pub card_numbers: Vec<String>,
    /// The places in the batch or list, from 1, whose patron is gone (item 39).
    pub gone: Vec<usize>,
}

/// The cards of `read` (one per batch entry or listed patron, `None` for a patron gone) in
/// `order`, dates written in `language` (items 39 and 40.5). With a back design both sides
/// write the front design's dates.
#[must_use]
pub fn cards_to_print(
    read: &[Option<PatronCardData>],
    order: CardOrder,
    language: CardLanguage,
) -> CardsToPrint {
    let gone = read
        .iter()
        .enumerate()
        .filter(|(_, data)| data.is_none())
        .map(|(index, _)| index + 1)
        .collect();
    let present: Vec<&PatronCardData> = read.iter().flatten().collect();
    let keys: Vec<_> = present.iter().map(|data| data.order_key()).collect();
    let mut cards = CardsToPrint {
        gone,
        ..CardsToPrint::default()
    };
    for index in ordered(&keys, order) {
        if let Some(data) = present.get(index) {
            cards.values.push(data.values(language));
            cards.card_numbers.push(data.card_number.clone());
        }
    }
    cards
}

/// Where a card side falls: its page and its front's position on the page, both from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardSpot {
    /// The page, from 1.
    pub page: usize,
    /// The position of the card's front on its page, from 1, in reading order.
    pub position: usize,
    /// Whether it is the back.
    pub back: bool,
}

/// A card whose barcode cannot be printed (item 42).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardBarcodeProblem {
    /// Where the card is.
    pub spot: CardSpot,
    /// The card number.
    pub card_number: String,
    /// Why it cannot be printed.
    pub refusal: SymbolRefusal,
}

/// A card whose QR code prints nothing (item 51).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardQrProblem {
    /// Where the card is.
    pub spot: CardSpot,
    /// The card number.
    pub card_number: String,
    /// Why it prints nothing.
    pub refusal: QrRefusal,
}

/// An element of a design, counted from 1, and whether it is the back design's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesignElement {
    /// The element, from 1.
    pub element: usize,
    /// Whether it is the back design's.
    pub back: bool,
}

/// The print report of cards (item 42).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardPrintReport {
    /// How many cards the print takes.
    pub cards: usize,
    /// How many pages it takes.
    pub pages: usize,
    /// Every card whose barcode cannot be printed.
    pub barcodes: Vec<CardBarcodeProblem>,
    /// Every card side with a text cut.
    pub cut: Vec<CardSpot>,
    /// Every element wholly outside the card.
    pub outside: Vec<DesignElement>,
    /// Every image element whose image is gone.
    pub no_image: Vec<DesignElement>,
    /// Whether a narrow bar is under the narrowest a printer makes.
    pub narrow_bars: bool,
    /// Every card whose QR code prints nothing (item 51).
    pub qr_codes: Vec<CardQrProblem>,
    /// Whether a QR code's module is under the smallest a phone reads (item 51).
    pub narrow_modules: bool,
    /// The places in the batch or list, from 1, whose patron is gone.
    pub gone: Vec<usize>,
}

impl CardPrintReport {
    /// The report of `plan`, made from `cards` from position `start` of a sheet with
    /// `positions` cards a page, `sides` pages (1 or 2) for each page of cards.
    #[must_use]
    pub fn of(
        plan: &CardPlan,
        cards: &CardsToPrint,
        start: u16,
        positions: u16,
        sides: usize,
    ) -> Self {
        let per_page = usize::from(positions.max(1));
        let spot = |card: usize, back: bool| {
            let slot = usize::from(start.max(1) - 1) + card;
            CardSpot {
                page: slot / per_page * sides.max(1) + usize::from(back) + 1,
                position: slot % per_page + 1,
                back,
            }
        };
        let mut report = Self {
            cards: cards.values.len(),
            pages: plan.pages,
            gone: cards.gone.clone(),
            ..Self::default()
        };
        for warning in &plan.warnings {
            match *warning {
                CardWarning::Barcode {
                    card,
                    back,
                    refusal,
                } => report.barcodes.push(CardBarcodeProblem {
                    spot: spot(card, back),
                    card_number: cards.card_numbers.get(card).cloned().unwrap_or_default(),
                    refusal,
                }),
                CardWarning::Cut { card, back, .. } => {
                    let at = spot(card, back);
                    if !report.cut.contains(&at) {
                        report.cut.push(at);
                    }
                }
                CardWarning::Outside { back, element } => report.outside.push(DesignElement {
                    element: element + 1,
                    back,
                }),
                CardWarning::NoImage { back, element } => report.no_image.push(DesignElement {
                    element: element + 1,
                    back,
                }),
                CardWarning::NarrowBars => report.narrow_bars = true,
                CardWarning::Qr {
                    card,
                    back,
                    refusal,
                } => report.qr_codes.push(CardQrProblem {
                    spot: spot(card, back),
                    card_number: cards.card_numbers.get(card).cloned().unwrap_or_default(),
                    refusal,
                }),
                CardWarning::NarrowModules => report.narrow_modules = true,
            }
        }
        report
    }

    /// How many things the report lists, for the PDF response's header (item 42).
    #[must_use]
    pub fn count(&self) -> usize {
        self.barcodes.len()
            + self.cut.len()
            + self.outside.len()
            + self.no_image.len()
            + usize::from(self.narrow_bars)
            + self.qr_codes.len()
            + usize::from(self.narrow_modules)
            + self.gone.len()
    }
}

/// Page `page` (from 0) of `plan` alone, as the first page of a plan of its own, so a
/// preview draws only it (item 42).
#[must_use]
pub fn page_alone(plan: &CardPlan, page: usize) -> CardPlan {
    CardPlan {
        page_width: plan.page_width,
        page_height: plan.page_height,
        cards: plan
            .cards
            .iter()
            .filter(|card| card.page == page)
            .map(|card| {
                let mut card = card.clone();
                card.page = 0;
                card
            })
            .collect(),
        pages: usize::from(plan.pages > page),
        warnings: Vec::new(),
    }
}
