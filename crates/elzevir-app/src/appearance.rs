// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's name, logo, accent color, background and browser icon
//! (docs/specs/interface/appearance.md, items 1 to 7 and 15 to 21).

use elzevir_domain::discovery::Discovery;
use elzevir_domain::elsewhere::Place;
use elzevir_domain::language::{LanguageSelector, OpacLanguages};
use elzevir_domain::written_forms::WrittenForms;
use serde::{Deserialize, Serialize};

use crate::backdrop::{Background, BackgroundChoice, BackgroundImage, IconImage};
use crate::content_images::{ImageBytes, ImageId};
use crate::full_text::FullText;
use crate::staff::{Permission, StaffId};

/// Most characters of the library's name (spec, item 1).
pub const MAX_NAME_CHARS: usize = 80;

/// Most bytes of a logo, loaded with every page (spec, item 4).
pub const MAX_LOGO_BYTES: usize = 1024 * 1024;

/// The library's name: trimmed, 1 to [`MAX_NAME_CHARS`] characters, on one line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryName(String);

/// Why a typed name is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    /// It is longer than [`MAX_NAME_CHARS`].
    #[error("the name is longer than {MAX_NAME_CHARS} characters")]
    TooLong,
    /// It has a line break or another control character.
    #[error("the name has a control character")]
    Control,
}

impl LibraryName {
    /// Checks `typed` as a name; an empty one means no name (spec, item 1).
    ///
    /// # Errors
    /// [`NameError`] when it is too long or has a control character.
    pub fn new(typed: &str) -> Result<Option<Self>, NameError> {
        let name = typed.trim();
        if name.chars().any(char::is_control) {
            return Err(NameError::Control);
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(NameError::TooLong);
        }
        Ok((!name.is_empty()).then(|| Self(name.to_owned())))
    }

    /// Koha's `LibraryName` as Elzevir's name: `<br>` and `<p>` tags become spaces, as
    /// Koha does before showing it, runs of spaces and control characters become one
    /// space, and a name too long is cut at the last word that fits (spec, item 8).
    ///
    /// Koha: `C4::Auth::get_template_and_user` (`LibraryNameTitle`).
    #[must_use]
    pub fn from_koha(value: &str) -> Option<Self> {
        let spaced = without_line_tags(value);
        let words: Vec<&str> = spaced
            .split(|c: char| c.is_whitespace() || c.is_control())
            .filter(|word| !word.is_empty())
            .collect();
        let mut name = String::new();
        for word in &words {
            let wanted =
                name.chars().count() + usize::from(!name.is_empty()) + word.chars().count();
            if wanted > MAX_NAME_CHARS {
                break;
            }
            if !name.is_empty() {
                name.push(' ');
            }
            name.push_str(word);
        }
        if name.is_empty()
            && let Some(first) = words.first()
        {
            // A first word longer than the limit is cut at the limit.
            name = first.chars().take(MAX_NAME_CHARS).collect();
        }
        Self::new(&name).ok().flatten()
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// `value` with each `<br>`, `<p>` and `</p>` tag, in any case and with an optional
/// slash, replaced by a space.
///
/// Koha: `C4::Auth::get_template_and_user` (`s/<(?:\/?)(?:br|p)\s*(?:\/?)>/ /sgi`).
fn without_line_tags(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find('<') {
        let (before, tag) = rest.split_at(at);
        out.push_str(before);
        if let Some(length) = line_tag_length(tag) {
            out.push(' ');
            rest = tag.get(length..).unwrap_or_default();
        } else {
            out.push('<');
            rest = tag.get(1..).unwrap_or_default();
        }
    }
    out.push_str(rest);
    out
}

/// The length of the `<br>` or `<p>` tag `text` starts with, if it starts with one.
fn line_tag_length(text: &str) -> Option<usize> {
    let mut at = 1;
    let bytes = text.as_bytes();
    if bytes.get(at) == Some(&b'/') {
        at += 1;
    }
    let name = if bytes
        .get(at..at + 2)
        .is_some_and(|two| two.eq_ignore_ascii_case(b"br"))
    {
        2
    } else if bytes.get(at).is_some_and(|c| c.eq_ignore_ascii_case(&b'p')) {
        1
    } else {
        return None;
    };
    at += name;
    while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    if bytes.get(at) == Some(&b'/') {
        at += 1;
    }
    (bytes.get(at) == Some(&b'>')).then_some(at + 1)
}

/// The accent colors the library picks from, each checked for contrast in the light and
/// dark themes (spec, item 3). Their values live in `elzevir.css`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Accent {
    /// Elzevir's own color.
    #[default]
    Teal,
    /// Blue.
    Blue,
    /// Indigo.
    Indigo,
    /// Violet.
    Violet,
    /// Rose.
    Rose,
    /// Orange.
    Orange,
    /// Amber.
    Amber,
    /// Green.
    Green,
    /// Graphite.
    Graphite,
}

impl Accent {
    /// Every accent, in the order of the specification.
    pub const ALL: [Self; 9] = [
        Self::Teal,
        Self::Blue,
        Self::Indigo,
        Self::Violet,
        Self::Rose,
        Self::Orange,
        Self::Amber,
        Self::Green,
        Self::Graphite,
    ];

    /// Its name, stored in `appearance.accent`, sent by the form and written in the
    /// page's `data-accent`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Teal => "teal",
            Self::Blue => "blue",
            Self::Indigo => "indigo",
            Self::Violet => "violet",
            Self::Rose => "rose",
            Self::Orange => "orange",
            Self::Amber => "amber",
            Self::Green => "green",
            Self::Graphite => "graphite",
        }
    }

    /// The accent named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|accent| accent.as_str() == name)
    }
}

/// An image small enough to be the logo (spec, item 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogoImage(ImageBytes);

impl LogoImage {
    /// Checks the size of `image`.
    ///
    /// # Errors
    /// [`LogoTooBig`] past [`MAX_LOGO_BYTES`].
    pub fn new(image: ImageBytes) -> Result<Self, LogoTooBig> {
        if image.bytes().len() > MAX_LOGO_BYTES {
            return Err(LogoTooBig);
        }
        Ok(Self(image))
    }

    /// The image.
    #[must_use]
    pub const fn image(&self) -> &ImageBytes {
        &self.0
    }
}

/// The logo is larger than [`MAX_LOGO_BYTES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the logo is larger than {MAX_LOGO_BYTES} bytes")]
pub struct LogoTooBig;

/// The institution's appearance.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Appearance {
    /// The library's name, if set.
    pub name: Option<LibraryName>,
    /// The logo, if set.
    pub logo: Option<ImageId>,
    /// The accent of the OPAC.
    pub accent: Accent,
    /// The background of the OPAC.
    pub background: Background,
    /// The browser icon, if set; without one the logo stands in for it.
    pub icon: Option<ImageId>,
    /// The carousel of the OPAC home (docs/specs/opac/cover-carousel.md, item 14).
    pub carousel: crate::carousel::HomeCarousel,
    /// The languages the OPAC offers, the first answering whoever asks for none of them;
    /// `None` while the library has not chosen, which is the language of the installation
    /// alone (docs/specs/opac/language.md, items 1 and 15).
    pub languages: Option<OpacLanguages>,
    /// Where the OPAC shows the choice of language.
    pub language_selector: LanguageSelector,
    /// How dates, times and amounts are written (docs/specs/opac/written-forms.md).
    pub forms: WrittenForms,
    /// What the library tells search engines
    /// (docs/specs/opac/found-by-search-engines.md, items 10 to 12).
    pub discovery: Discovery,
    /// The ways to the full text by the institution's subscriptions
    /// (docs/specs/opac/full-text.md).
    pub full_text: FullText,
    /// The other catalogs a record leads to (docs/specs/opac/title-elsewhere.md).
    pub elsewhere: Vec<Place>,
    /// Its version, for an edit.
    pub row_version: i64,
}

/// A change to the appearance (spec, item 5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppearanceCommand {
    /// The name and the accent, with the version the person read.
    Save {
        /// The name, or none.
        name: Option<LibraryName>,
        /// The accent.
        accent: Accent,
        /// The version the person edited.
        row_version: i64,
    },
    /// An image kept and made the logo.
    SetLogo {
        /// The image.
        image: LogoImage,
        /// Who sent it.
        author: StaffId,
        /// When.
        at: jiff::Timestamp,
    },
    /// The logo taken away.
    RemoveLogo,
    /// The background, with the version the person read (spec, item 21).
    Background {
        /// The drawing, or the library's image.
        choice: BackgroundChoice,
        /// The version the person edited.
        row_version: i64,
    },
    /// An image kept and made the background.
    SetBackgroundImage {
        /// The image.
        image: BackgroundImage,
        /// Who sent it.
        author: StaffId,
        /// When.
        at: jiff::Timestamp,
    },
    /// The background image taken away; the drawing chosen last comes back.
    RemoveBackgroundImage,
    /// An image kept and made the browser icon.
    SetIcon {
        /// The image.
        image: IconImage,
        /// Who sent it.
        author: StaffId,
        /// When.
        at: jiff::Timestamp,
    },
    /// The browser icon taken away.
    RemoveIcon,
    /// The home carousel, with the version the person read
    /// (docs/specs/opac/cover-carousel.md, item 15).
    Carousel {
        /// The carousel as chosen.
        carousel: crate::carousel::HomeCarousel,
        /// The version the person edited.
        row_version: i64,
    },
    /// The languages of the OPAC, with the version the person read
    /// (docs/specs/opac/language.md, item 15).
    Languages {
        /// The languages offered, the library's preferred first.
        languages: OpacLanguages,
        /// Where the pages show the choice.
        selector: LanguageSelector,
        /// The version the person edited.
        row_version: i64,
    },
    /// How dates, times and amounts are written, with the version the person read
    /// (docs/specs/opac/written-forms.md, item 6).
    Forms {
        /// The three forms.
        forms: WrittenForms,
        /// The version the person edited.
        row_version: i64,
    },
    /// What the library tells search engines, with the version the person read
    /// (docs/specs/opac/found-by-search-engines.md, item 12).
    Discovery {
        /// The choice and the description.
        discovery: Discovery,
        /// The version the person edited.
        row_version: i64,
    },
    /// The ways to the full text, with the version the person read
    /// (docs/specs/opac/full-text.md, item 10).
    FullText {
        /// The proxy and the resolver.
        full_text: FullText,
        /// The version the person edited.
        row_version: i64,
    },
    /// The other catalogs a record leads to, with the version the person read
    /// (docs/specs/opac/title-elsewhere.md, item 5).
    Elsewhere {
        /// The places, none to have no links.
        places: Vec<Place>,
        /// The version the person edited.
        row_version: i64,
    },
    /// The library's own style for the public pages, under a permission of its own
    /// (docs/specs/interface/library-style.md, item 12).
    Style(crate::library_style::StyleCommand),
    /// The switch: Koha's `LibraryName`, which leaves the logo and accent as they are
    /// (spec, item 8).
    MigrateKohaName(LibraryName),
}

impl AppearanceCommand {
    /// What it asks for. Koha: `manage_sysprefs` for how the portal looks; here the style
    /// has a permission of its own (docs/specs/interface/library-style.md).
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::Style(_) => Permission::OpacStyle,
            _ => Permission::OpacAppearance,
        }
    }

    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Save { .. } => "appearance.save",
            Self::SetLogo { .. } => "appearance.logo",
            Self::RemoveLogo => "appearance.remove_logo",
            Self::Background { .. } => "appearance.background",
            Self::SetBackgroundImage { .. } => "appearance.background_image",
            Self::RemoveBackgroundImage => "appearance.remove_background_image",
            Self::SetIcon { .. } => "appearance.icon",
            Self::RemoveIcon => "appearance.remove_icon",
            Self::Carousel { .. } => "appearance.carousel",
            Self::Languages { .. } => "appearance.languages",
            Self::Forms { .. } => "appearance.forms",
            Self::Discovery { .. } => "appearance.discovery",
            Self::FullText { .. } => "appearance.full_text",
            Self::Elsewhere { .. } => "appearance.elsewhere",
            Self::Style(command) => command.kind(),
            Self::MigrateKohaName(_) => "appearance.migrate_koha",
        }
    }

    /// The image the command carries, which the audit names without its bytes.
    #[must_use]
    pub const fn image(&self) -> Option<&ImageBytes> {
        match self {
            Self::SetLogo { image, .. } => Some(image.image()),
            Self::SetBackgroundImage { image, .. } => Some(image.image()),
            Self::SetIcon { image, .. } => Some(image.image()),
            Self::Save { .. }
            | Self::RemoveLogo
            | Self::Background { .. }
            | Self::RemoveBackgroundImage
            | Self::RemoveIcon
            | Self::Carousel { .. }
            | Self::Languages { .. }
            | Self::Forms { .. }
            | Self::Discovery { .. }
            | Self::FullText { .. }
            | Self::Elsewhere { .. }
            | Self::Style(_)
            | Self::MigrateKohaName(_) => None,
        }
    }
}

/// What a successful appearance command returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppearanceOutput {
    /// The appearance changed.
    Done,
    /// The image sent, now the logo, the background or the icon.
    Image(ImageId),
}

/// Why an appearance change was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AppearanceRefusal {
    /// Someone changed the appearance since it was read.
    #[error("the appearance changed meanwhile")]
    Stale,
    /// The institution already keeps [`crate::content_images::MAX_IMAGES`] images.
    #[error(
        "the institution keeps at most {} images",
        crate::content_images::MAX_IMAGES
    )]
    ImagesFull,
    /// There is no background image to show (spec, edge case 16).
    #[error("the institution keeps no background image")]
    NoBackgroundImage,
    /// The carousel's source is not a published library list
    /// (docs/specs/opac/cover-carousel.md, item 14).
    #[error("list {} is not a published library list", .0.0)]
    UnknownList(crate::record_lists::ListId),
}

/// The appearance failed or was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AppearanceError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] AppearanceRefusal),
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("appearance unavailable: {0}")]
    Unavailable(String),
}

/// The institution's appearance, read and changed.
pub trait AppearanceSettings: Send + Sync {
    /// The current appearance.
    ///
    /// # Errors
    /// [`AppearanceError::Unavailable`] when storage fails.
    fn appearance(&self) -> Result<Appearance, AppearanceError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`AppearanceError`] when it is refused or storage fails.
    fn change(
        &self,
        actor: StaffId,
        command: AppearanceCommand,
    ) -> Result<AppearanceOutput, AppearanceError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_trimmed_bounded_and_on_one_line() {
        assert_eq!(
            LibraryName::new("  Biblioteca Pública  ")
                .unwrap()
                .unwrap()
                .as_str(),
            "Biblioteca Pública"
        );
        assert_eq!(LibraryName::new("   "), Ok(None));
        assert_eq!(
            LibraryName::new(&"a".repeat(80))
                .unwrap()
                .unwrap()
                .as_str()
                .len(),
            80
        );
        assert_eq!(LibraryName::new(&"a".repeat(81)), Err(NameError::TooLong));
        assert_eq!(
            LibraryName::new("Biblioteca\nCentral"),
            Err(NameError::Control)
        );
    }

    #[test]
    fn koha_names_lose_their_line_tags_and_are_cut_at_a_word() {
        let name = |value: &str| LibraryName::from_koha(value).map(|n| n.as_str().to_owned());
        assert_eq!(
            name("Biblioteca<br />Pública<p>Municipal</P>").as_deref(),
            Some("Biblioteca Pública Municipal")
        );
        assert_eq!(
            name("Sala <b>Leitura</b>").as_deref(),
            Some("Sala <b>Leitura</b>")
        );
        assert_eq!(name("   ").as_deref(), None);
        assert_eq!(name("").as_deref(), None);
        let long = "Biblioteca ".repeat(11);
        let cut = name(&long).unwrap();
        assert!(cut.chars().count() <= MAX_NAME_CHARS);
        assert!(cut.ends_with("Biblioteca"));
        assert_eq!(
            name(&"x".repeat(120)).unwrap().chars().count(),
            MAX_NAME_CHARS
        );
        assert_eq!(name("a\tb\n c").as_deref(), Some("a b c"));
    }

    #[test]
    fn accents_round_trip_by_name() {
        for accent in Accent::ALL {
            assert_eq!(Accent::from_name(accent.as_str()), Some(accent));
        }
        assert_eq!(Accent::from_name("pink"), None);
        assert_eq!(Accent::default(), Accent::Teal);
    }

    #[test]
    fn a_logo_is_at_most_one_mebibyte() {
        let png = |size: usize| {
            let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
            bytes.resize(size, 0);
            ImageBytes::new(bytes).unwrap()
        };
        assert!(LogoImage::new(png(MAX_LOGO_BYTES)).is_ok());
        assert_eq!(LogoImage::new(png(MAX_LOGO_BYTES + 1)), Err(LogoTooBig));
    }
}
