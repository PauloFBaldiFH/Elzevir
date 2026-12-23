// SPDX-License-Identifier: GPL-3.0-or-later
//! Label designs: what a label shows and how (docs/specs/catalog/labels.md, items 32 to
//! 37), and the lines each element takes on a label (items 33 and 46).

mod lines;
mod plan;

#[cfg(test)]
mod tests;

pub use lines::{Face, Measure, Wrapped, Wrapping, element_lines, element_text, wrap};
pub use plan::{
    BARCODE_TEXT, LabelValues, NARROWEST_BAR, NoSuchPosition, Plan, PlanWarning, PlannedBarcode,
    PlannedLabel, PlannedLine, plan,
};
pub(crate) use plan::{lay_bars, rounded, share};

use serde::{Deserialize, Serialize};

use crate::symbology::Symbology;

/// The most elements a design has (item 33).
pub const MAX_ELEMENTS: usize = 20;
/// The most parts an element joins on its line (item 33).
pub const MAX_PARTS: usize = 4;
/// The most lines an element may take (item 33).
pub const MAX_LINES: u8 = 4;
/// The longest fixed text, in characters (item 34).
pub const MAX_FIXED_TEXT: usize = 200;
/// The longest design name, in characters (item 32).
pub const MAX_NAME: usize = 100;
/// The longest description, in characters (item 32).
pub const MAX_DESCRIPTION: usize = 500;

/// Where text and barcode go on a label (item 32.1; Koha's printing type).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Arrangement {
    /// Text only (Koha `BIB`).
    TextOnly,
    /// Barcode only (Koha `BAR`).
    BarcodeOnly,
    /// The barcode at the top, then the text (Koha `BARBIB`).
    BarcodeThenText,
    /// The text, then the barcode at the bottom (Koha `BIBBAR`).
    TextThenBarcode,
    /// Each Item takes two positions: text only, then barcode only (Koha `ALT`).
    Alternating,
}

impl Arrangement {
    /// Every arrangement, in the order a form offers them.
    pub const ALL: [Self; 5] = [
        Self::TextOnly,
        Self::BarcodeOnly,
        Self::BarcodeThenText,
        Self::TextThenBarcode,
        Self::Alternating,
    ];

    /// Koha's code for it, which is also the stored one.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::TextOnly => "BIB",
            Self::BarcodeOnly => "BAR",
            Self::BarcodeThenText => "BARBIB",
            Self::TextThenBarcode => "BIBBAR",
            Self::Alternating => "ALT",
        }
    }

    /// The arrangement whose code is `code`.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|arrangement| arrangement.code() == code)
    }

    /// Whether some label of this arrangement prints text.
    #[must_use]
    pub const fn prints_text(self) -> bool {
        !matches!(self, Self::BarcodeOnly)
    }
}

/// A font family of the closed list (item 32.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FontFamily {
    /// Liberation Serif, for Koha's Times.
    Serif,
    /// Liberation Sans, for Koha's Helvetica.
    Sans,
    /// Liberation Mono, for Koha's Courier.
    Mono,
    /// `DejaVu` Sans Mono, the font of today's spine labels.
    DejaVuSansMono,
}

impl FontFamily {
    /// Every family, in the order a form offers them.
    pub const ALL: [Self; 4] = [Self::Serif, Self::Sans, Self::Mono, Self::DejaVuSansMono];
}

/// The style of an element's text (item 33.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Style {
    /// Upright, regular weight.
    Regular,
    /// Upright, bold.
    Bold,
    /// Italic, regular weight.
    Italic,
    /// Italic and bold.
    BoldItalic,
}

impl Style {
    /// Every style, in the order a form offers them.
    pub const ALL: [Self; 4] = [Self::Regular, Self::Bold, Self::Italic, Self::BoldItalic];
}

/// Alignment across the content area (item 32.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Across {
    /// From the left edge (Koha `L`).
    Left,
    /// Centred (Koha `C`).
    Centre,
    /// To the right edge (Koha `R`).
    Right,
}

/// Alignment down the text area (item 32.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Down {
    /// From the top, as Koha.
    Top,
    /// Centred.
    Middle,
    /// On the bottom edge.
    Bottom,
}

/// Where a part's value comes from (item 34).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Part {
    /// The name of the Item's home branch.
    Branch,
    /// The Instance's main title.
    Title,
    /// The rest of the Instance's title.
    Subtitle,
    /// The name of the Work's first contributor.
    MainContributor,
    /// That contributor's dates.
    ContributorDates,
    /// The Item's call number.
    CallNumber,
    /// The Instance's first series statement.
    SeriesTitle,
    /// Its numbering.
    SeriesNumbering,
    /// From the Instance's first publication statement.
    PlaceOfPublication,
    /// From the Instance's first publication statement.
    Publisher,
    /// From the Instance's first publication statement.
    DateOfPublication,
    /// The Instance's extent.
    Extent,
    /// The Instance's other physical details.
    OtherPhysicalDetails,
    /// The Instance's dimensions.
    Dimensions,
    /// The Instance's first ISBN.
    Isbn,
    /// The Instance's first ISSN.
    Issn,
    /// The label of the Work's first subject.
    Subject,
    /// The name of the Item's type.
    ItemType,
    /// The name of the Item's location.
    Location,
    /// The name of the Item's collection.
    Collection,
    /// The Item's copy number.
    CopyNumber,
    /// The Item's accession number.
    AccessionNumber,
    /// The Item's barcode as written.
    Barcode,
    /// Text typed in the design.
    FixedText(String),
}

impl Part {
    /// Every part read from the catalog, in the order a form offers them (the fixed text
    /// comes last).
    pub const READ: [Self; 23] = [
        Self::Title,
        Self::Subtitle,
        Self::MainContributor,
        Self::ContributorDates,
        Self::CallNumber,
        Self::Branch,
        Self::SeriesTitle,
        Self::SeriesNumbering,
        Self::PlaceOfPublication,
        Self::Publisher,
        Self::DateOfPublication,
        Self::Extent,
        Self::OtherPhysicalDetails,
        Self::Dimensions,
        Self::Isbn,
        Self::Issn,
        Self::Subject,
        Self::ItemType,
        Self::Location,
        Self::Collection,
        Self::CopyNumber,
        Self::AccessionNumber,
        Self::Barcode,
    ];
}

/// One element: a line, or a few, of a label's text (item 33).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Element {
    /// The parts joined on the line with a space.
    pub parts: Vec<Part>,
    /// The style of its text.
    pub style: Style,
    /// The most lines it takes, 1 to [`MAX_LINES`].
    pub most_lines: u8,
    /// Whether a cut last line ends with "…".
    pub ellipsis: bool,
    /// How the call number, its only part, is split for the spine, when it is (items 4,
    /// 75, 76 and 80). Kept as `false`, `true` (Dewey, as before part f) or a code such as
    /// `"lc"`.
    #[serde(with = "split_kept")]
    pub split: Option<CallNumberSplit>,
}

/// How a call number is split into a spine label's lines (item 75).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CallNumberSplit {
    /// Dewey, as Koha's `C4::ClassSplitRoutine::Dewey` (item 4).
    Dewey,
    /// Library of Congress, which Koha also uses for NLM call numbers (item 76).
    LibraryOfCongress,
    /// Dewey, with an abbreviation and its number on one line (item 80).
    DeweyTogether,
    /// Library of Congress, with an abbreviation and its number on one line (item 80).
    LibraryOfCongressTogether,
}

impl CallNumberSplit {
    /// Every method, in the order forms offer them.
    pub const ALL: [Self; 4] = [
        Self::Dewey,
        Self::DeweyTogether,
        Self::LibraryOfCongress,
        Self::LibraryOfCongressTogether,
    ];

    /// The code forms post.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Dewey => "dewey",
            Self::LibraryOfCongress => "lc",
            Self::DeweyTogether => "dewey-together",
            Self::LibraryOfCongressTogether => "lc-together",
        }
    }

    /// The method a code names.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|each| each.code() == code)
    }

    /// The lines `call_number` takes on a spine label.
    #[must_use]
    pub fn lines(self, call_number: &str) -> Vec<String> {
        use crate::labels::{keep_together, split_dewey_call_number, split_lc_call_number};
        match self {
            Self::Dewey => split_dewey_call_number(call_number),
            Self::LibraryOfCongress => split_lc_call_number(call_number),
            Self::DeweyTogether => keep_together(split_dewey_call_number(call_number)),
            Self::LibraryOfCongressTogether => keep_together(split_lc_call_number(call_number)),
        }
    }
}

/// The stored form of [`Element::split`]: designs saved before part f keep `true` for
/// Dewey and `false` for none, so they read unchanged.
mod split_kept {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::CallNumberSplit;

    #[derive(Serialize, Deserialize)]
    #[serde(untagged)]
    enum Kept {
        Flag(bool),
        Method(String),
    }

    #[expect(
        clippy::ref_option,
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's `with` passes the field by reference"
    )]
    pub(super) fn serialize<S: Serializer>(
        split: &Option<CallNumberSplit>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match split {
            None => Kept::Flag(false),
            Some(CallNumberSplit::Dewey) => Kept::Flag(true),
            Some(method) => Kept::Method(method.code().to_owned()),
        }
        .serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<CallNumberSplit>, D::Error> {
        match Kept::deserialize(deserializer)? {
            Kept::Flag(split) => Ok(split.then_some(CallNumberSplit::Dewey)),
            Kept::Method(code) => CallNumberSplit::from_code(&code)
                .map(Some)
                .ok_or_else(|| serde::de::Error::custom("unknown call number split")),
        }
    }
}

impl Element {
    /// An element of one part on one line, regular, without "…".
    #[must_use]
    pub fn of(part: Part) -> Self {
        Self {
            parts: vec![part],
            style: Style::Regular,
            most_lines: 1,
            ellipsis: false,
            split: None,
        }
    }

    /// Whether its only part is the call number, the one element split for the spine.
    #[must_use]
    pub fn is_call_number(&self) -> bool {
        matches!(self.parts.as_slice(), [Part::CallNumber])
    }
}

/// The settings of a label design, as a form or the switch proposes them (item 32).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Design {
    /// Where text and barcode go.
    pub arrangement: Arrangement,
    /// The barcode's symbology.
    pub symbology: Symbology,
    /// The barcode's width in thousandths of the label's width.
    pub barcode_width: u16,
    /// The bars' height in thousandths of the label's height.
    pub bar_height: u16,
    /// The font family.
    pub font: FontFamily,
    /// The size in whole points.
    pub size: u8,
    /// Baseline to baseline, in percent of the size.
    pub line_spacing: u16,
    /// Alignment across.
    pub across: Across,
    /// Alignment down.
    pub down: Down,
    /// Whether the PDF draws each label's edge.
    pub outlines: bool,
    /// The elements, in order from the top.
    pub elements: Vec<Element>,
}

/// One number of a design with a range (item 32).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DesignNumber {
    /// Thousandths of the label's width, 100 to 1,000.
    BarcodeWidth,
    /// Thousandths of the label's height, 50 to 1,000.
    BarHeight,
    /// Whole points, 2 to 72.
    Size,
    /// Percent of the size, 80 to 300.
    LineSpacing,
}

impl DesignNumber {
    /// The lowest and highest value allowed.
    #[must_use]
    pub const fn range(self) -> (u16, u16) {
        match self {
            Self::BarcodeWidth => (100, 1_000),
            Self::BarHeight => (50, 1_000),
            Self::Size => (2, 72),
            Self::LineSpacing => (80, 300),
        }
    }
}

/// Why a design cannot be saved (item 35); the name and the preferred sheet are checked
/// where the other designs and the sheets are known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DesignRefusal {
    /// A number is outside its range.
    OutOfRange {
        /// Which number.
        number: DesignNumber,
    },
    /// The arrangement prints text and there is no element.
    NoElements,
    /// More than [`MAX_ELEMENTS`] elements.
    TooManyElements,
    /// An element has no part.
    NoParts {
        /// The element, counted from 0.
        element: usize,
    },
    /// An element has more than [`MAX_PARTS`] parts.
    TooManyParts {
        /// The element, counted from 0.
        element: usize,
    },
    /// An element's most lines is outside 1 to [`MAX_LINES`].
    MostLines {
        /// The element, counted from 0.
        element: usize,
    },
    /// A fixed text is empty or longer than [`MAX_FIXED_TEXT`] characters.
    FixedText {
        /// The element, counted from 0.
        element: usize,
    },
    /// Split for the spine asked of an element that is not the call number alone.
    SplitNotCallNumber {
        /// The element, counted from 0.
        element: usize,
    },
}

impl Design {
    /// The refusals of item 35 this design meets, none when it can be saved.
    #[must_use]
    pub fn refusals(&self) -> Vec<DesignRefusal> {
        let mut refusals = Vec::new();
        let numbers = [
            (DesignNumber::BarcodeWidth, self.barcode_width),
            (DesignNumber::BarHeight, self.bar_height),
            (DesignNumber::Size, u16::from(self.size)),
            (DesignNumber::LineSpacing, self.line_spacing),
        ];
        for (number, value) in numbers {
            let (low, high) = number.range();
            if !(low..=high).contains(&value) {
                refusals.push(DesignRefusal::OutOfRange { number });
            }
        }
        if self.elements.is_empty() && self.arrangement.prints_text() {
            refusals.push(DesignRefusal::NoElements);
        }
        if self.elements.len() > MAX_ELEMENTS {
            refusals.push(DesignRefusal::TooManyElements);
        }
        for (element, entry) in self.elements.iter().enumerate() {
            refusals.extend(element_refusals(element, entry));
        }
        refusals
    }

    /// A new design, as Koha's new layout with a readable size (item 37).
    #[must_use]
    pub fn new_default() -> Self {
        let one = Element::of;
        let title = Element {
            most_lines: 2,
            ..one(Part::Title)
        };
        Self {
            arrangement: Arrangement::BarcodeOnly,
            symbology: Symbology::Code39,
            barcode_width: 800,
            bar_height: 200,
            font: FontFamily::Serif,
            size: 10,
            line_spacing: 100,
            across: Across::Left,
            down: Down::Top,
            outlines: false,
            elements: vec![
                title,
                one(Part::MainContributor),
                one(Part::Isbn),
                one(Part::Issn),
                one(Part::ItemType),
                one(Part::Barcode),
                one(Part::CallNumber),
            ],
        }
    }

    /// The factory design "Spine label", today's spine PDF (item 36).
    #[must_use]
    pub fn factory_spine() -> Self {
        Self {
            arrangement: Arrangement::TextOnly,
            font: FontFamily::DejaVuSansMono,
            size: 9,
            line_spacing: 108,
            across: Across::Centre,
            down: Down::Middle,
            elements: vec![Element {
                style: Style::Bold,
                split: Some(CallNumberSplit::Dewey),
                ..Element::of(Part::CallNumber)
            }],
            ..Self::new_default()
        }
    }
}

/// The refusals of item 35 that `entry`, element number `element`, meets.
fn element_refusals(element: usize, entry: &Element) -> Vec<DesignRefusal> {
    let mut refusals = Vec::new();
    if entry.parts.is_empty() {
        refusals.push(DesignRefusal::NoParts { element });
    }
    if entry.parts.len() > MAX_PARTS {
        refusals.push(DesignRefusal::TooManyParts { element });
    }
    if !(1..=MAX_LINES).contains(&entry.most_lines) {
        refusals.push(DesignRefusal::MostLines { element });
    }
    let bad_text = |part: &Part| match part {
        Part::FixedText(text) => text.trim().is_empty() || text.chars().count() > MAX_FIXED_TEXT,
        _ => false,
    };
    if entry.parts.iter().any(bad_text) {
        refusals.push(DesignRefusal::FixedText { element });
    }
    if entry.split.is_some() && !entry.is_call_number() {
        refusals.push(DesignRefusal::SplitNotCallNumber { element });
    }
    refusals
}
