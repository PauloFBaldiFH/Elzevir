// SPDX-License-Identifier: GPL-3.0-or-later
//! The style as the institution keeps it: what is being written, what the pages show, and
//! what they showed before (docs/specs/interface/library-style.md, items 11, 12 and 15).

use serde::{Deserialize, Serialize};

use super::{Style, StyleTooLong};
use crate::staff::StaffId;

/// Most styles kept that the pages showed before the present one.
pub const MAX_FORMER_STYLES: usize = 50;

/// One published style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct StyleId(pub i64);

/// The text of a style as the library wrote it, within [`super::MAX_STYLE_BYTES`].
///
/// The text is kept, and not what the server made of it, so that a version with a stricter
/// reading applies to the styles written before it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleSource(String);

impl StyleSource {
    /// `typed`, without the spaces at its ends and with one kind of line end.
    ///
    /// # Errors
    /// [`StyleTooLong`] past the limit.
    pub fn new(typed: &str) -> Result<Self, StyleTooLong> {
        let source = typed.replace("\r\n", "\n").trim().to_owned();
        if source.len() > super::MAX_STYLE_BYTES {
            return Err(StyleTooLong);
        }
        Ok(Self(source))
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// What the server reads of it.
    #[must_use]
    pub fn read(&self) -> Style {
        // A source is never past the limit.
        Style::read(&self.0).unwrap_or_default()
    }
}

/// The style of the institution.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryStyle {
    /// What was last seen in the preview, not yet shown to the public.
    pub draft: Option<StyleSource>,
    /// What the public pages show, if anything.
    pub shown: Option<(StyleId, StyleSource)>,
    /// Its version, for an edit.
    pub row_version: i64,
}

impl LibraryStyle {
    /// The style being written, or else the one shown.
    #[must_use]
    pub fn written(&self) -> Option<&StyleSource> {
        self.draft
            .as_ref()
            .or_else(|| self.shown.as_ref().map(|(_, source)| source))
    }
}

/// A style the pages showed, in the list of the earlier ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormerStyle {
    /// Its number.
    pub id: StyleId,
    /// When it was published.
    pub at: jiff::Timestamp,
    /// The login of who published it.
    pub author: Option<String>,
}

/// A change to the style.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StyleCommand {
    /// Keeps what was typed, to see it before the public does.
    Draft {
        /// The text.
        source: StyleSource,
        /// The version the person edited.
        row_version: i64,
    },
    /// Shows it on the public pages.
    Publish {
        /// The text.
        source: StyleSource,
        /// The version the person edited.
        row_version: i64,
        /// Who publishes it.
        author: StaffId,
        /// When.
        at: jiff::Timestamp,
    },
    /// Takes the style off the public pages; it stays among the earlier ones.
    TakeOff {
        /// The version the person read.
        row_version: i64,
    },
}

impl StyleCommand {
    /// How long the style it carries is.
    #[must_use]
    pub const fn bytes(&self) -> usize {
        match self {
            Self::Draft { source, .. } | Self::Publish { source, .. } => source.0.len(),
            Self::TakeOff { .. } => 0,
        }
    }

    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Draft { .. } => "library_style.draft",
            Self::Publish { .. } => "library_style.publish",
            Self::TakeOff { .. } => "library_style.take_off",
        }
    }
}

/// The styles the institution keeps.
pub trait StyleBook: Send + Sync {
    /// The style now.
    ///
    /// # Errors
    /// The failure of the storage, in words.
    fn style(&self) -> Result<LibraryStyle, String>;

    /// The styles published, the latest first.
    ///
    /// # Errors
    /// The failure of the storage, in words.
    fn former_styles(&self) -> Result<Vec<FormerStyle>, String>;

    /// The text of one of them.
    ///
    /// # Errors
    /// The failure of the storage, in words.
    fn former_style(&self, id: StyleId) -> Result<Option<StyleSource>, String>;
}
