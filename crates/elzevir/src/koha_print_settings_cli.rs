// SPDX-License-Identifier: GPL-3.0-or-later
//! The label and card templates and printer profiles of `migrate-koha` and
//! `switch-from-koha` (docs/specs/catalog/labels.md, items 27 to 31).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{
    KohaPlan, LeftOut, LeftOutRow, PrintSettingsRead, profile_column, template_column,
};
use elzevir_app::print_settings::{
    PrintSettingsCommand, PrintSettingsOutput, PrintSwitched, SwitchCounts,
};
use elzevir_domain::length::{Length, LengthUnit};
use elzevir_domain::print_sheet::{Axis, SheetRefusal};
use elzevir_store::ElzevirStore;

/// The profiles and templates, in one command.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<(PrintSwitched, PrintSettingsRead), String> {
    let (batch, read) = plan.print_batch();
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

/// The report: counts, then each row left out, renamed or past the page's edge, by Koha
/// number and name (item 29). Templates and profiles hold no personal data.
pub(crate) fn report(done: &PrintSwitched, read: &PrintSettingsRead) -> String {
    let mut text = counts("printer profiles", done.adjustments);
    text.push_str(&counts("label and card templates", done.sheets));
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
        let what = if renamed.sheet { "template" } else { "profile" };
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
    text
}

#[cfg(test)]
mod tests {
    use elzevir_app::print_settings::SwitchRenamed;
    use elzevir_domain::print_sheet::{AdjustmentLength, AdjustmentRefusal, SheetLength};

    use super::*;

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
            renamed: vec![SwitchRenamed {
                sheet: true,
                koha_id: 4,
                name: "Lombada (2)".to_owned(),
            }],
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
        assert_eq!(
            report(&done, &read),
            "printer profiles: 1 brought, 0 updated, 2 already here\n\
             label and card templates: 6 brought, 1 updated, 0 already here\n\
             profile 5 \"\" left out: offset_horz is beyond 50 mm either way\n\
             template 8 \"Furlongs\" left out: unit FURLONG is not one Koha knows\n\
             template 9 \"Fora\" left out: the last column starts 10.5 mm past the page's right edge; label_height is zero\n\
             template 7 has no name: named \"Koha template 7\"\n\
             names, descriptions and trays cut to fit: 1\n\
             template 4: name taken, brought as \"Lombada (2)\"\n\
             template 10: the last row ends 1.2 mm past the page's bottom edge (kept, with a warning)\n"
        );
    }
}
