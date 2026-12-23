// SPDX-License-Identifier: GPL-3.0-or-later
//! The label and card templates, printer profiles and label layouts of `migrate-koha` and
//! `switch-from-koha` (docs/specs/catalog/labels.md, items 27 to 31 and 50 to 52).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{
    CardLayoutsRead, ImagesRead, KohaPlan, LayoutLeftOut, LayoutsRead, LeftOut, LeftOutRow,
    PrintSettingsRead, SplitRead, profile_column, template_column,
};
use elzevir_app::print_settings::{
    PrintSettingsCommand, PrintSettingsOutput, PrintSwitched, SwitchCounts, SwitchedRow,
};
use elzevir_domain::label_design::{CallNumberSplit, DesignNumber, DesignRefusal};
use elzevir_domain::length::{Length, LengthUnit};
use elzevir_domain::print_sheet::{Axis, SheetRefusal};
use elzevir_store::ElzevirStore;

/// What the plan fitted, changed or left out of the templates, profiles and layouts.
#[derive(Debug, Default)]
pub(crate) struct PrintRead {
    /// Templates and profiles.
    pub(crate) settings: PrintSettingsRead,
    /// Label layouts.
    pub(crate) layouts: LayoutsRead,
    /// Koha images (patron-cards.md, item 28).
    pub(crate) images: ImagesRead,
    /// Card layouts (patron-cards.md, item 29).
    pub(crate) cards: CardLayoutsRead,
}

/// The profiles, templates, label layouts, images and card layouts, in one command.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<(PrintSwitched, PrintRead), String> {
    let (mut batch, settings) = plan.print_batch();
    let (designs, layouts) = plan.label_designs();
    batch.designs = designs;
    let (images, images_read) = plan.library_images();
    let (card_designs, cards) = plan.card_designs(&batch.sheets, &images);
    batch.images = images;
    batch.card_designs = card_designs;
    let read = PrintRead {
        settings,
        layouts,
        images: images_read,
        cards,
    };
    let answer = store
        .submit(WriteCommand::PrintSettings(
            PrintSettingsCommand::MigrateKoha(Box::new(batch)),
        ))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::PrintSettings(PrintSettingsOutput::Switched(done)) = answer else {
        return Err("unexpected answer from the store".to_owned());
    };
    Ok((done, read))
}

fn millimetres(length: Length) -> String {
    format!("{} mm", length.format(LengthUnit::Millimetre, '.'))
}

/// Why a row was left out, in Koha's column names.
fn reason(left: &LeftOut) -> String {
    match left {
        LeftOut::Unit(unit) => format!(
            "unit {} is not one Koha knows",
            unit.as_deref().unwrap_or("(empty)")
        ),
        LeftOut::Creator(creator) => format!(
            "creator {} is neither Labels nor Patroncards",
            creator.as_deref().unwrap_or("(empty)")
        ),
        LeftOut::SheetNumber(which) => format!("{} is not a number", template_column(*which)),
        LeftOut::AdjustmentNumber(which) => {
            format!("{} is not a number", profile_column(*which))
        }
        LeftOut::Sheet(refusals) => refusals
            .iter()
            .map(sheet_reason)
            .collect::<Vec<_>>()
            .join("; "),
        LeftOut::Adjustment(refusals) => refusals
            .iter()
            .map(|refusal| format!("{} is beyond 50 mm either way", profile_column(refusal.0)))
            .collect::<Vec<_>>()
            .join("; "),
    }
}

fn sheet_reason(refusal: &SheetRefusal) -> String {
    match refusal {
        SheetRefusal::Zero(which) => format!("{} is zero", template_column(*which)),
        SheetRefusal::TooLong(which) => {
            format!("{} is longer than one metre", template_column(*which))
        }
        SheetRefusal::Negative(which) => format!("{} is negative", template_column(*which)),
        SheetRefusal::BadCount(Axis::Across) => "cols is not 1 to 99".to_owned(),
        SheetRefusal::BadCount(Axis::Down) => "rows is not 1 to 99".to_owned(),
        SheetRefusal::StartsOffPage { axis, overflow } => format!(
            "the last {} starts {} past the page's {} edge",
            match axis {
                Axis::Across => "column",
                Axis::Down => "row",
            },
            millimetres(*overflow),
            edge(*axis)
        ),
        SheetRefusal::PaddingTooLarge(Axis::Across) => {
            "left_text_margin is not less than label_width".to_owned()
        }
        SheetRefusal::PaddingTooLarge(Axis::Down) => {
            "top_text_margin is not less than label_height".to_owned()
        }
    }
}

const fn edge(axis: Axis) -> &'static str {
    match axis {
        Axis::Across => "right",
        Axis::Down => "bottom",
    }
}

fn counts(what: &str, counts: SwitchCounts) -> String {
    format!(
        "{what}: {} brought, {} updated, {} already here\n",
        counts.added, counts.updated, counts.unchanged
    )
}

fn left_out(text: &mut String, what: &str, rows: &[LeftOutRow]) {
    for row in rows {
        // Writing to a String cannot fail.
        writeln!(
            text,
            "{what} {} \"{}\" left out: {}",
            row.koha_id,
            row.name.as_deref().unwrap_or_default(),
            reason(&row.reason)
        )
        .unwrap_or_default();
    }
}

/// Why a layout was left out, in Koha's column names.
fn layout_reason(left: &LayoutLeftOut) -> String {
    let code = |code: &Option<String>| code.clone().unwrap_or_else(|| "(empty)".to_owned());
    match left {
        LayoutLeftOut::Arrangement(found) => {
            format!("printing_type {} is not one Koha knows", code(found))
        }
        LayoutLeftOut::Symbology(found) => {
            format!("barcode_type {} is not one Koha knows", code(found))
        }
        LayoutLeftOut::Font(found) => format!("font {} is not one Koha knows", code(found)),
        LayoutLeftOut::Number(column) => format!("{column} is not a number"),
        LayoutLeftOut::Design(refusals) => refusals
            .iter()
            .map(design_reason)
            .collect::<Vec<_>>()
            .join("; "),
    }
}

/// A design refusal in Koha's terms; elements are counted from 1, as staff read them.
fn design_reason(refusal: &DesignRefusal) -> String {
    match refusal {
        DesignRefusal::OutOfRange { number } => match number {
            DesignNumber::BarcodeWidth => "scale_width is not 0.1 to 1".to_owned(),
            DesignNumber::BarHeight => "scale_height is not 0.0025 to 0.05".to_owned(),
            DesignNumber::Size => "font_size is not 2 to 72".to_owned(),
            DesignNumber::LineSpacing => "the line spacing is out of range".to_owned(),
        },
        DesignRefusal::NoElements => "format_string prints nothing Elzevir reads".to_owned(),
        DesignRefusal::TooManyElements => "format_string has more than 20 fields".to_owned(),
        DesignRefusal::NoParts { element } => format!("field {} is empty", element + 1),
        DesignRefusal::TooManyParts { element } => {
            format!("field {} has more than 4 tokens", element + 1)
        }
        DesignRefusal::MostLines { element } => {
            format!("field {} has too many lines", element + 1)
        }
        DesignRefusal::FixedText { element } => {
            format!(
                "field {} has a text longer than 200 characters",
                element + 1
            )
        }
        DesignRefusal::SplitNotCallNumber { element } => {
            format!("field {} splits what is not the call number", element + 1)
        }
    }
}

/// The lines of the label layouts (items 50 to 52): left out, nameless, tokens
/// with no part and format strings Koha cannot read. Layouts hold no personal data.
fn layouts_report(text: &mut String, read: &LayoutsRead) {
    let name = |name: &Option<String>| name.clone().unwrap_or_default();
    // Writing to a String cannot fail.
    for row in &read.left {
        writeln!(
            text,
            "layout {} \"{}\" left out: {}",
            row.koha_id,
            name(&row.name),
            layout_reason(&row.reason)
        )
        .unwrap_or_default();
    }
    for id in &read.named {
        writeln!(text, "layout {id} has no name: named \"Koha layout {id}\"").unwrap_or_default();
    }
    for (id, layout, token) in &read.tokens {
        writeln!(
            text,
            "layout {id} \"{}\": token {token} prints nothing in Elzevir, left out",
            name(layout)
        )
        .unwrap_or_default();
    }
    for (id, layout, format) in &read.unparsed {
        writeln!(
            text,
            "layout {id} \"{}\": Koha cannot read format_string {format}",
            name(layout)
        )
        .unwrap_or_default();
    }
    if let Some(split) = &read.split {
        split_report(text, split);
    }
}

/// How the layouts that split the call number split it (item 77).
fn split_report(text: &mut String, split: &SplitRead) {
    let method = match split.split {
        // The switch reads Koha's own routines, which never join two words.
        Some(CallNumberSplit::Dewey | CallNumberSplit::DeweyTogether) => "Dewey",
        Some(CallNumberSplit::LibraryOfCongress | CallNumberSplit::LibraryOfCongressTogether) => {
            "Library of Congress"
        }
        None => "none: the call number prints whole, as in Koha",
    };
    let source = split.source.as_deref().unwrap_or("ddc, Koha's default");
    // Writing to a String cannot fail.
    writeln!(
        text,
        "call number split: {method} (DefaultClassificationSource {source}, routine {})",
        split.routine
    )
    .unwrap_or_default();
    if split.routine == "RegEx" {
        writeln!(
            text,
            "the split rule is a regular expression, which Elzevir does not have: split by Dewey"
        )
        .unwrap_or_default();
    }
    if split.other_items > 0 {
        writeln!(
            text,
            "{} items name a classification source Koha splits another way; designs split all items one way",
            split.other_items
        )
        .unwrap_or_default();
    }
}

/// The report: counts, then each row left out, renamed or past the page's edge, by Koha
/// number and name (items 29 and 51). Templates, profiles and layouts hold no personal
/// data.
pub(crate) fn report(done: &PrintSwitched, read: &PrintRead) -> String {
    let card_lines = crate::koha_card_layouts_cli::report(done, &read.images, &read.cards);
    let layouts = &read.layouts;
    let read = &read.settings;
    let mut text = counts("printer profiles", done.adjustments);
    text.push_str(&counts("label and card templates", done.sheets));
    text.push_str(&counts("label layouts", done.designs));
    left_out(&mut text, "profile", &read.profiles_left);
    left_out(&mut text, "template", &read.templates_left);
    // Writing to a String cannot fail.
    for id in &read.profiles_named {
        writeln!(
            text,
            "profile {id} has no name: named \"Koha profile {id}\""
        )
        .unwrap_or_default();
    }
    for id in &read.templates_named {
        writeln!(
            text,
            "template {id} has no name: named \"Koha template {id}\""
        )
        .unwrap_or_default();
    }
    if read.texts_cut > 0 {
        writeln!(
            text,
            "names, descriptions and trays cut to fit: {}",
            read.texts_cut
        )
        .unwrap_or_default();
    }
    for renamed in &done.renamed {
        let what = match renamed.row {
            SwitchedRow::Adjustment => "profile",
            SwitchedRow::Sheet => "template",
            SwitchedRow::Design => "layout",
            SwitchedRow::Image => "image",
            SwitchedRow::CardDesign => "card layout",
        };
        writeln!(
            text,
            "{what} {}: name taken, brought as \"{}\"",
            renamed.koha_id, renamed.name
        )
        .unwrap_or_default();
    }
    for (id, axis, past) in &read.overflows {
        writeln!(
            text,
            "template {id}: the last {} ends {} past the page's {} edge (kept, with a warning)",
            match axis {
                Axis::Across => "column",
                Axis::Down => "row",
            },
            millimetres(*past),
            edge(*axis)
        )
        .unwrap_or_default();
    }
    layouts_report(&mut text, layouts);
    text.push_str(&card_lines);
    text
}

#[cfg(test)]
mod tests {
    use elzevir_app::koha_migration::LayoutLeftOutRow;
    use elzevir_app::print_settings::SwitchRenamed;
    use elzevir_domain::print_sheet::{AdjustmentLength, AdjustmentRefusal, SheetLength};

    use super::*;

    /// Layouts left out, nameless, unknown tokens, unread and card layouts.
    fn layouts() -> LayoutsRead {
        LayoutsRead {
            left: vec![
                LayoutLeftOutRow {
                    koha_id: 4,
                    name: Some("Grande".to_owned()),
                    reason: LayoutLeftOut::Design(vec![
                        DesignRefusal::OutOfRange {
                            number: DesignNumber::Size,
                        },
                        DesignRefusal::TooManyParts { element: 0 },
                    ]),
                },
                LayoutLeftOutRow {
                    koha_id: 7,
                    name: None,
                    reason: LayoutLeftOut::Symbology(Some("UPCE".to_owned())),
                },
            ],
            named: vec![3],
            tokens: vec![(6, Some("Lombada".to_owned()), "booksellerid".to_owned())],
            unparsed: vec![(8, None, "\"title".to_owned())],
            split: Some(SplitRead {
                source: Some("loc".to_owned()),
                routine: "RegEx".to_owned(),
                split: Some(CallNumberSplit::Dewey),
                other_items: 12,
            }),
        }
    }

    #[test]
    fn the_report_names_rows_by_number_name_and_reason() {
        let done = PrintSwitched {
            adjustments: SwitchCounts {
                added: 1,
                updated: 0,
                unchanged: 2,
            },
            sheets: SwitchCounts {
                added: 6,
                updated: 1,
                unchanged: 0,
            },
            designs: SwitchCounts {
                added: 5,
                updated: 0,
                unchanged: 0,
            },
            renamed: vec![
                SwitchRenamed {
                    row: SwitchedRow::Sheet,
                    koha_id: 4,
                    name: "Lombada (2)".to_owned(),
                },
                SwitchRenamed {
                    row: SwitchedRow::Design,
                    koha_id: 6,
                    name: "Lombada (2)".to_owned(),
                },
            ],
            ..PrintSwitched::default()
        };
        let read = PrintSettingsRead {
            templates_left: vec![
                LeftOutRow {
                    koha_id: 8,
                    name: Some("Furlongs".to_owned()),
                    reason: LeftOut::Unit(Some("FURLONG".to_owned())),
                },
                LeftOutRow {
                    koha_id: 9,
                    name: Some("Fora".to_owned()),
                    reason: LeftOut::Sheet(vec![
                        SheetRefusal::StartsOffPage {
                            axis: Axis::Across,
                            overflow: Length::from_micrometres(10_500),
                        },
                        SheetRefusal::Zero(SheetLength::LabelHeight),
                    ]),
                },
            ],
            profiles_left: vec![LeftOutRow {
                koha_id: 5,
                name: None,
                reason: LeftOut::Adjustment(vec![AdjustmentRefusal(
                    AdjustmentLength::OffsetAcross,
                )]),
            }],
            templates_named: vec![7],
            profiles_named: vec![],
            texts_cut: 1,
            overflows: vec![(10, Axis::Down, Length::from_micrometres(1_200))],
        };
        let read = PrintRead {
            settings: read,
            layouts: layouts(),
            ..PrintRead::default()
        };
        assert_eq!(
            report(&done, &read),
            "printer profiles: 1 brought, 0 updated, 2 already here\n\
             label and card templates: 6 brought, 1 updated, 0 already here\n\
             label layouts: 5 brought, 0 updated, 0 already here\n\
             profile 5 \"\" left out: offset_horz is beyond 50 mm either way\n\
             template 8 \"Furlongs\" left out: unit FURLONG is not one Koha knows\n\
             template 9 \"Fora\" left out: the last column starts 10.5 mm past the page's right edge; label_height is zero\n\
             template 7 has no name: named \"Koha template 7\"\n\
             names, descriptions and trays cut to fit: 1\n\
             template 4: name taken, brought as \"Lombada (2)\"\n\
             layout 6: name taken, brought as \"Lombada (2)\"\n\
             template 10: the last row ends 1.2 mm past the page's bottom edge (kept, with a warning)\n\
             layout 4 \"Grande\" left out: font_size is not 2 to 72; field 1 has more than 4 tokens\n\
             layout 7 \"\" left out: barcode_type UPCE is not one Koha knows\n\
             layout 3 has no name: named \"Koha layout 3\"\n\
             layout 6 \"Lombada\": token booksellerid prints nothing in Elzevir, left out\n\
             layout 8 \"\": Koha cannot read format_string \"title\n\
             call number split: Dewey (DefaultClassificationSource loc, routine RegEx)\n\
             the split rule is a regular expression, which Elzevir does not have: split by Dewey\n\
             12 items name a classification source Koha splits another way; designs split all items one way\n\
             card images: 0 brought, 0 updated, 0 already here\n\
             card layouts: 0 brought, 0 updated, 0 already here\n"
        );
    }
}
