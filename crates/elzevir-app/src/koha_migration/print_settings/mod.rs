// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's label and card templates and printer profiles for the switch: `creator_templates`
//! and `printers_profile` read and fitted to the rules of sheets and adjustments
//! (docs/specs/catalog/labels.md, items 27 to 31).
//!
//! A template or profile that the rules refuse is left out and named in the report by Koha
//! number, name and reason; nothing else depends on it, since Koha's layouts and batches do
//! not name a template (item 29). Names are not personal data, so the report shows them.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::length::{Length, LengthUnit};
use elzevir_domain::print_sheet::{
    Adjustment, AdjustmentLength, AdjustmentRefusal, Axis, Sheet, SheetDraft, SheetKind,
    SheetLength, SheetRefusal,
};
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};
use crate::print_settings::{MAX_DESCRIPTION, MAX_NAME, MAX_TRAY};

/// The longest length text read; a float in a dump is far shorter.
const MAX_LENGTH_TEXT: usize = 40;

/// The most significant digits read from a length; a single-precision float has about 9.
const MAX_DIGITS: usize = 30;

/// The largest power of ten a length's exponent may reach either way.
const MAX_EXPONENT: i32 = 30;

/// The lengths of `creator_templates`, in the order of [`SheetLength`].
const TEMPLATE_LENGTHS: [(&str, SheetLength); 10] = [
    ("page_width", SheetLength::PageWidth),
    ("page_height", SheetLength::PageHeight),
    ("label_width", SheetLength::LabelWidth),
    ("label_height", SheetLength::LabelHeight),
    ("top_margin", SheetLength::TopMargin),
    ("left_margin", SheetLength::LeftMargin),
    ("top_text_margin", SheetLength::TopPadding),
    ("left_text_margin", SheetLength::LeftPadding),
    ("col_gap", SheetLength::ColumnGap),
    ("row_gap", SheetLength::RowGap),
];

/// The lengths of `printers_profile`, in the order of [`AdjustmentLength`].
const PROFILE_LENGTHS: [(&str, AdjustmentLength); 4] = [
    ("offset_horz", AdjustmentLength::OffsetAcross),
    ("offset_vert", AdjustmentLength::OffsetDown),
    ("creep_horz", AdjustmentLength::CreepAcross),
    ("creep_vert", AdjustmentLength::CreepDown),
];

/// Koha's `creator_templates` column of a sheet length, for the report.
#[must_use]
pub fn template_column(which: SheetLength) -> &'static str {
    TEMPLATE_LENGTHS
        .iter()
        .find(|(_, length)| *length == which)
        .map_or("", |(column, _)| column)
}

/// Koha's `printers_profile` column of an adjustment length, for the report.
#[must_use]
pub fn profile_column(which: AdjustmentLength) -> &'static str {
    PROFILE_LENGTHS
        .iter()
        .find(|(_, length)| *length == which)
        .map_or("", |(column, _)| column)
}

/// A unit of Koha's label creator.
///
/// Koha: `C4::Creators::Lib::get_unit_values`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KohaUnit {
    /// `POINT`, a PostScript point: 1/72 inch.
    Point,
    /// `AGATE`, an Adobe agate: 1/14 inch.
    Agate,
    /// `INCH`.
    Inch,
    /// `MM`.
    Millimetre,
    /// `CM`.
    Centimetre,
}

impl KohaUnit {
    /// The unit of Koha's code, which Koha compares exactly.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "POINT" => Some(Self::Point),
            "AGATE" => Some(Self::Agate),
            "INCH" => Some(Self::Inch),
            "MM" => Some(Self::Millimetre),
            "CM" => Some(Self::Centimetre),
            _ => None,
        }
    }

    /// Micrometres per unit as an exact fraction (item 27).
    const fn micrometres_per_unit(self) -> (i128, i128) {
        match self {
            Self::Point => (25_400, 72),
            Self::Agate => (25_400, 14),
            Self::Inch => (25_400, 1),
            Self::Millimetre => (1_000, 1),
            Self::Centimetre => (10_000, 1),
        }
    }

    /// The unit forms show: the same one, with agates shown as points (item 28).
    #[must_use]
    pub const fn shown(self) -> LengthUnit {
        match self {
            Self::Point | Self::Agate => LengthUnit::Point,
            Self::Inch => LengthUnit::Inch,
            Self::Millimetre => LengthUnit::Millimetre,
            Self::Centimetre => LengthUnit::Centimetre,
        }
    }

    /// A length as a dump writes a `float` column in this unit (`3.8`, `-0.25`,
    /// `3.7999999523`, `1e-05`), converted exactly and rounded half away from zero to the
    /// micrometre (item 27); `None` when it is not such a number or does not fit.
    #[must_use]
    pub fn length(self, text: &str) -> Option<Length> {
        let (mantissa, exponent) = decimal(text)?;
        let (mut numerator, mut denominator) = self.micrometres_per_unit();
        let scale = 10_i128.checked_pow(exponent.unsigned_abs())?;
        if exponent >= 0 {
            numerator = numerator.checked_mul(scale)?;
        } else {
            denominator = denominator.checked_mul(scale)?;
        }
        let scaled = mantissa.checked_mul(numerator)?;
        let half = denominator / 2;
        let rounded = if scaled >= 0 {
            scaled.checked_add(half)? / denominator
        } else {
            -((-scaled).checked_add(half)? / denominator)
        };
        i64::try_from(rounded).ok().map(Length::from_micrometres)
    }
}

/// A decimal number as a whole mantissa and a power of ten: `-1.25e3` is `(-125, 1)`.
pub(super) fn decimal(text: &str) -> Option<(i128, i32)> {
    let text = text.trim();
    if text.is_empty() || text.len() > MAX_LENGTH_TEXT {
        return None;
    }
    let (number, exponent) = match text.split_once(['e', 'E']) {
        Some((number, exponent)) => (number, exponent.parse::<i32>().ok()?),
        None => (text, 0),
    };
    let (negative, digits) = match number.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, number.strip_prefix('+').unwrap_or(number)),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let all = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    if (whole.is_empty() && fraction.is_empty()) || !all(whole) || !all(fraction) {
        return None;
    }
    let joined = format!("{whole}{fraction}");
    let significant = joined.trim_start_matches('0');
    if significant.len() > MAX_DIGITS {
        return None;
    }
    let mantissa: i128 = if significant.is_empty() {
        0
    } else {
        significant.parse().ok()?
    };
    let exponent = exponent.checked_sub(i32::try_from(fraction.len()).ok()?)?;
    if exponent.abs() > MAX_EXPONENT {
        return (mantissa == 0).then_some((0, 0));
    }
    Some((if negative { -mantissa } else { mantissa }, exponent))
}

/// A row of `creator_templates` as the dump has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaTemplateRow {
    /// `template_id`, Koha's key.
    pub id: u64,
    /// `creator`: `Labels` or `Patroncards`.
    pub creator: Option<String>,
    /// `template_code`, the name.
    pub code: Option<String>,
    /// `template_desc`.
    pub description: Option<String>,
    /// `units`.
    pub units: Option<String>,
    /// The lengths, in the order of [`SheetLength`], as written.
    pub lengths: [Option<String>; 10],
    /// `cols`.
    pub columns: Option<String>,
    /// `rows`.
    pub rows: Option<String>,
    /// `profile_id`; 0 is none.
    pub profile: Option<u64>,
}

/// A row of `printers_profile` as the dump has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaProfileRow {
    /// `profile_id`, Koha's key.
    pub id: u64,
    /// `printer_name`, the name.
    pub name: Option<String>,
    /// `template_id`; 0 is none.
    pub template: Option<u64>,
    /// `paper_bin`, the tray.
    pub tray: Option<String>,
    /// `units`.
    pub units: Option<String>,
    /// Offsets and creeps, in the order of [`AdjustmentLength`], as written.
    pub lengths: [Option<String>; 4],
}

/// A Koha template, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaSheet {
    /// Koha's `template_id`, kept at the edge.
    pub koha_id: u64,
    /// Labels or cards, by Koha's creator.
    pub kind: SheetKind,
    /// The name; the writer adds " (2)" when another sheet has it (item 29).
    pub name: String,
    /// The description, when there is one.
    pub description: Option<String>,
    /// The unit forms show.
    pub unit: LengthUnit,
    /// The checked geometry.
    pub sheet: Sheet,
    /// The Koha profile applied by default, when it comes too (item 28).
    pub profile: Option<u64>,
}

/// A Koha printer profile, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaAdjustment {
    /// Koha's `profile_id`, kept at the edge.
    pub koha_id: u64,
    /// The name; the writer adds " (2)" when another adjustment has it (item 29).
    pub name: String,
    /// The tray, when there is one.
    pub tray: Option<String>,
    /// The unit forms show.
    pub unit: LengthUnit,
    /// The checked offsets and creeps.
    pub adjustment: Adjustment,
}

/// The templates, profiles, label layouts, images and card layouts of one switch. The writer
/// brings the adjustments first, so a sheet finds its default adjustment, and the images
/// before the card layouts that place them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaPrintBatch {
    /// The profiles, by Koha number.
    pub adjustments: Vec<KohaAdjustment>,
    /// The templates, by Koha number.
    pub sheets: Vec<KohaSheet>,
    /// The label layouts, by Koha number (labels.md, item 50); a batch without them, as
    /// before part b, brings none.
    #[serde(default)]
    pub designs: Vec<super::KohaDesign>,
    /// The Koha images, by Koha number (patron-cards.md, item 28); written after the
    /// sheets, so the card designs find them.
    #[serde(default)]
    pub images: Vec<super::KohaImage>,
    /// The card layouts, by Koha number (patron-cards.md, item 29).
    #[serde(default)]
    pub card_designs: Vec<super::KohaCardDesign>,
}

/// Why a template or profile is left out (item 29).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeftOut {
    /// Its unit is not one Koha knows.
    Unit(Option<String>),
    /// Its creator is neither `Labels` nor `Patroncards`.
    Creator(Option<String>),
    /// A template length that is not a number.
    SheetNumber(SheetLength),
    /// A profile length that is not a number.
    AdjustmentNumber(AdjustmentLength),
    /// The geometry item 12 refuses.
    Sheet(Vec<SheetRefusal>),
    /// An offset or creep beyond ±50 mm.
    Adjustment(Vec<AdjustmentRefusal>),
}

/// A template or profile left out, with its Koha number and name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOutRow {
    /// Koha's number.
    pub koha_id: u64,
    /// Its name as Koha has it, if any.
    pub name: Option<String>,
    /// Why.
    pub reason: LeftOut,
}

/// What the switch fitted or left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrintSettingsRead {
    /// Templates left out.
    pub templates_left: Vec<LeftOutRow>,
    /// Profiles left out.
    pub profiles_left: Vec<LeftOutRow>,
    /// Templates without a name, named "Koha template N", by Koha number.
    pub templates_named: Vec<u64>,
    /// Profiles without a name, named "Koha profile N", by Koha number.
    pub profiles_named: Vec<u64>,
    /// Names, descriptions and trays cut to their limit.
    pub texts_cut: usize,
    /// Templates whose last column or row ends past the page, which still come with the
    /// warning staff see (item 12): Koha number, which way, and by how much.
    pub overflows: Vec<(u64, Axis, Length)>,
}

/// Reads `creator_templates` and `printers_profile` into the plan, by Koha number.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    plan.print_templates = rows(Table::PrintTemplates)
        .iter()
        .filter_map(|row| {
            Some(KohaTemplateRow {
                id: number(text(row, "template_id").as_deref())?,
                creator: text(row, "creator"),
                code: text(row, "template_code"),
                description: text(row, "template_desc"),
                units: text(row, "units"),
                lengths: TEMPLATE_LENGTHS.map(|(column, _)| text(row, column)),
                columns: text(row, "cols"),
                rows: text(row, "rows"),
                profile: number(text(row, "profile_id").as_deref()),
            })
        })
        .collect();
    plan.print_templates.sort_by_key(|row| row.id);
    plan.print_profiles = rows(Table::PrintProfiles)
        .iter()
        .filter_map(|row| {
            Some(KohaProfileRow {
                id: number(text(row, "profile_id").as_deref())?,
                name: text(row, "printer_name"),
                template: number(text(row, "template_id").as_deref()),
                tray: text(row, "paper_bin"),
                units: text(row, "units"),
                lengths: PROFILE_LENGTHS.map(|(column, _)| text(row, column)),
            })
        })
        .collect();
    plan.print_profiles.sort_by_key(|row| row.id);
}

/// The text cut to `most` characters, counting the cut.
fn cut(text: &str, most: usize, count: &mut usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }
    *count += 1;
    text.chars()
        .take(most)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

/// A name, or "Koha {what} N" when Koha's is empty (item 29).
fn name(koha: Option<&str>, what: &str, id: u64, read: &mut PrintSettingsRead) -> (String, bool) {
    match koha {
        Some(name) => (cut(name, MAX_NAME, &mut read.texts_cut), false),
        None => (format!("Koha {what} {id}"), true),
    }
}

/// A grid count; anything not 1 to 99 becomes 0, which item 12 refuses.
fn count(text: Option<&str>) -> u8 {
    text.and_then(|text| text.parse::<u8>().ok()).unwrap_or(0)
}

/// The template's geometry, or why it is left out.
fn template_sheet(row: &KohaTemplateRow) -> Result<(KohaUnit, SheetKind, Sheet), LeftOut> {
    let unit = row
        .units
        .as_deref()
        .and_then(KohaUnit::from_code)
        .ok_or_else(|| LeftOut::Unit(row.units.clone()))?;
    let kind = match row.creator.as_deref() {
        Some("Labels") => SheetKind::Labels,
        Some("Patroncards") => SheetKind::Cards,
        other => return Err(LeftOut::Creator(other.map(str::to_owned))),
    };
    let mut lengths = [Length::ZERO; 10];
    for ((slot, written), (_, which)) in lengths.iter_mut().zip(&row.lengths).zip(TEMPLATE_LENGTHS)
    {
        // Koha's columns are NOT NULL DEFAULT 0, so an empty cell is a zero.
        *slot = match written {
            Some(text) => unit.length(text).ok_or(LeftOut::SheetNumber(which))?,
            None => Length::ZERO,
        };
    }
    let [
        page_width,
        page_height,
        label_width,
        label_height,
        top_margin,
        left_margin,
        top_padding,
        left_padding,
        column_gap,
        row_gap,
    ] = lengths;
    let draft = SheetDraft {
        page_width,
        page_height,
        label_width,
        label_height,
        top_margin,
        left_margin,
        top_padding,
        left_padding,
        columns: count(row.columns.as_deref()),
        rows: count(row.rows.as_deref()),
        column_gap,
        row_gap,
    };
    let sheet = Sheet::new(draft).map_err(LeftOut::Sheet)?;
    Ok((unit, kind, sheet))
}

/// The profile's offsets and creeps, or why it is left out.
fn profile_adjustment(row: &KohaProfileRow) -> Result<(KohaUnit, Adjustment), LeftOut> {
    let unit = row
        .units
        .as_deref()
        .and_then(KohaUnit::from_code)
        .ok_or_else(|| LeftOut::Unit(row.units.clone()))?;
    let mut lengths = [Length::ZERO; 4];
    for ((slot, written), (_, which)) in lengths.iter_mut().zip(&row.lengths).zip(PROFILE_LENGTHS) {
        *slot = match written {
            Some(text) => unit.length(text).ok_or(LeftOut::AdjustmentNumber(which))?,
            None => Length::ZERO,
        };
    }
    let [offset_across, offset_down, creep_across, creep_down] = lengths;
    let adjustment = Adjustment::new(offset_across, offset_down, creep_across, creep_down)
        .map_err(LeftOut::Adjustment)?;
    Ok((unit, adjustment))
}

impl KohaPlan {
    /// The templates and profiles that come, fitted to the rules of sheets and adjustments,
    /// and what was fitted or left out (items 27 to 29).
    #[must_use]
    pub fn print_batch(&self) -> (KohaPrintBatch, PrintSettingsRead) {
        let mut read = PrintSettingsRead::default();
        let mut batch = KohaPrintBatch::default();
        for row in &self.print_profiles {
            let (unit, adjustment) = match profile_adjustment(row) {
                Ok(fitted) => fitted,
                Err(reason) => {
                    read.profiles_left.push(LeftOutRow {
                        koha_id: row.id,
                        name: row.name.clone(),
                        reason,
                    });
                    continue;
                }
            };
            let (name, named) = name(row.name.as_deref(), "profile", row.id, &mut read);
            if named {
                read.profiles_named.push(row.id);
            }
            batch.adjustments.push(KohaAdjustment {
                koha_id: row.id,
                name,
                tray: row
                    .tray
                    .as_deref()
                    .map(|tray| cut(tray, MAX_TRAY, &mut read.texts_cut)),
                unit: unit.shown(),
                adjustment,
            });
        }
        let brought: BTreeSet<u64> = batch.adjustments.iter().map(|a| a.koha_id).collect();
        let linked = profiles_by_template(&self.print_profiles, &brought);
        for row in &self.print_templates {
            let (unit, kind, sheet) = match template_sheet(row) {
                Ok(fitted) => fitted,
                Err(reason) => {
                    read.templates_left.push(LeftOutRow {
                        koha_id: row.id,
                        name: row.code.clone(),
                        reason,
                    });
                    continue;
                }
            };
            for axis in [Axis::Across, Axis::Down] {
                if let Some(past) = sheet.overflow(axis) {
                    read.overflows.push((row.id, axis, past));
                }
            }
            let (name, named) = name(row.code.as_deref(), "template", row.id, &mut read);
            if named {
                read.templates_named.push(row.id);
            }
            // The template's own profile wins; Koha's profile.template_id is the fallback.
            let profile = match row.profile {
                Some(profile) => brought.contains(&profile).then_some(profile),
                None => linked.get(&row.id).copied(),
            };
            batch.sheets.push(KohaSheet {
                koha_id: row.id,
                kind,
                name,
                description: row
                    .description
                    .as_deref()
                    .map(|text| cut(text, MAX_DESCRIPTION, &mut read.texts_cut)),
                unit: unit.shown(),
                sheet,
                profile,
            });
        }
        (batch, read)
    }
}

/// For each template a profile names, the first such profile that comes (item 28).
fn profiles_by_template(rows: &[KohaProfileRow], brought: &BTreeSet<u64>) -> BTreeMap<u64, u64> {
    let mut linked = BTreeMap::new();
    for row in rows {
        if let Some(template) = row.template
            && brought.contains(&row.id)
        {
            linked.entry(template).or_insert(row.id);
        }
    }
    linked
}

#[cfg(test)]
mod tests;
