// SPDX-License-Identifier: GPL-3.0-or-later
//! News, pages and home page blocks: what the library publishes without writing code
//! (docs/specs/interface/news-and-pages.md and appearance.md, items 10 to 13).

use std::cmp::Ordering;
use std::collections::HashMap;

use elzevir_domain::catalog::BranchId;
use elzevir_domain::language::Language;
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::content_images::{ContentImage, ImageBytes, ImageId};
use crate::content_translations::{ContentTranslation, StoredTranslation, WrittenLanguage};
use crate::page_address::PageSlug;
use crate::page_document::{BlockType, PageDocument};
use crate::staff::StaffId;

/// Most contents an institution keeps (spec, item 5).
pub const MAX_CONTENTS: usize = 5_000;

/// Most news the board of a home shows (spec, items 11 and 15).
pub const BOARD_NEWS: usize = 6;

/// Most characters of a news item's excerpt on the board (spec, item 11).
pub const EXCERPT_CHARS: usize = 280;

/// Most characters of a title (spec, item 2).
pub const MAX_TITLE_CHARS: usize = 250;

/// Most characters of a text (spec, item 2).
pub const MAX_TEXT_CHARS: usize = 200_000;

/// Highest position (spec, item 2).
pub const MAX_POSITION: u16 = 9_999;

/// `contents.id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ContentId(pub i64);

/// A news item, a page or a home page block (spec, item 1; appearance.md, item 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ContentKind {
    /// A dated announcement.
    News,
    /// A lasting text.
    Page,
    /// A text shown in a place of a page, such as the OPAC footer.
    Block,
}

impl ContentKind {
    /// Every kind, in the order the staff list shows them.
    pub const ALL: [Self; 3] = [Self::News, Self::Page, Self::Block];

    /// The value stored in `contents.kind` and sent by the form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::News => "news",
            Self::Page => "page",
            Self::Block => "block",
        }
    }

    /// The kind named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }
}

/// Where a content is shown (spec, item 2); Koha's `location`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ContentAudience {
    /// The staff interface only (Koha `staff_only`).
    Staff,
    /// The OPAC only (Koha `opac_only`).
    Opac,
    /// Both (Koha `staff_and_opac`).
    Both,
}

impl ContentAudience {
    /// Every audience, in the order the form offers them.
    pub const ALL: [Self; 3] = [Self::Opac, Self::Staff, Self::Both];

    /// The value stored in `contents.audience` and sent by the form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Staff => "staff",
            Self::Opac => "opac",
            Self::Both => "both",
        }
    }

    /// The audience named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|audience| audience.as_str() == name)
    }

    /// Whether the OPAC shows it.
    #[must_use]
    pub const fn on_opac(self) -> bool {
        matches!(self, Self::Opac | Self::Both)
    }

    /// Whether the staff interface shows it.
    #[must_use]
    pub const fn on_staff(self) -> bool {
        matches!(self, Self::Staff | Self::Both)
    }
}

/// What stands for the words searched in a block of [`BlockPlace::OpacNoResults`]
/// (docs/specs/opac/searches-without-result.md, item 24).
pub const SEARCHED_WORDS: &str = "{words}";

/// Where a home page block is shown (appearance.md, item 10); Koha's `location` of an
/// HTML customization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BlockPlace {
    /// The OPAC home, under the noticeboard (Koha `OpacMainUserBlock`, `OpacNav`,
    /// `OpacNavBottom` and `OpacNavRight`).
    OpacHome,
    /// The foot of every OPAC page (Koha `opaccredits`).
    OpacFooter,
    /// The OPAC's patron sign-in panel (Koha `OpacLoginInstructions`).
    OpacSignIn,
    /// The page the OPAC answers with while the library keeps it closed (Koha
    /// `OpacMaintenanceNotice`).
    OpacMaintenance,
    /// Under a search of the OPAC that found nothing (Koha `OPACNoResultsFound`), where
    /// [`SEARCHED_WORDS`] stands for what was searched.
    OpacNoResults,
    /// The staff home, under the noticeboard (Koha `IntranetmainUserblock`).
    StaffHome,
    /// The staff sign-in page (Koha `StaffLoginInstructions`).
    StaffSignIn,
    /// The routing slip of a subscription's issue (routing-lists.md, item 13; Koha
    /// `RoutingListNote`).
    RoutingSlip,
}

impl BlockPlace {
    /// Every place, in the order the form offers them.
    pub const ALL: [Self; 8] = [
        Self::OpacHome,
        Self::OpacFooter,
        Self::OpacSignIn,
        Self::OpacMaintenance,
        Self::OpacNoResults,
        Self::StaffHome,
        Self::StaffSignIn,
        Self::RoutingSlip,
    ];

    /// The value stored in `contents.place` and sent by the form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OpacHome => "opac_home",
            Self::OpacFooter => "opac_footer",
            Self::OpacSignIn => "opac_sign_in",
            Self::OpacMaintenance => "opac_maintenance",
            Self::OpacNoResults => "opac_no_results",
            Self::StaffHome => "staff_home",
            Self::StaffSignIn => "staff_sign_in",
            // Named for the staff interface it belongs to, as the database reads it.
            Self::RoutingSlip => "staff_routing_slip",
        }
    }

    /// The place named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|place| place.as_str() == name)
    }

    /// The place of a Koha HTML customization's `location`, if Elzevir has one
    /// (appearance.md, item 13).
    #[must_use]
    pub fn from_koha(location: &str) -> Option<Self> {
        match location {
            "OpacMainUserBlock" | "OpacNav" | "OpacNavBottom" | "OpacNavRight" => {
                Some(Self::OpacHome)
            }
            "opaccredits" => Some(Self::OpacFooter),
            "OpacLoginInstructions" => Some(Self::OpacSignIn),
            "OpacMaintenanceNotice" => Some(Self::OpacMaintenance),
            "IntranetmainUserblock" => Some(Self::StaffHome),
            "StaffLoginInstructions" => Some(Self::StaffSignIn),
            "RoutingListNote" => Some(Self::RoutingSlip),
            _ => None,
        }
    }

    /// The interface the place belongs to.
    #[must_use]
    pub const fn audience(self) -> ContentAudience {
        match self {
            Self::OpacHome
            | Self::OpacFooter
            | Self::OpacSignIn
            | Self::OpacMaintenance
            | Self::OpacNoResults => ContentAudience::Opac,
            Self::StaffHome | Self::StaffSignIn | Self::RoutingSlip => ContentAudience::Staff,
        }
    }

    /// Which branches' blocks the place shows (appearance.md, item 11): the staff home
    /// shows every branch's; the OPAC home adds a signed-in patron's branch to the blocks
    /// for every branch; the footer and the sign-in places, drawn the same for everyone,
    /// show only the blocks for every branch; the routing slip adds those of the slip's
    /// branch (routing-lists.md, item 13).
    #[must_use]
    pub const fn branches(self) -> BlockBranches {
        match self {
            Self::StaffHome => BlockBranches::Any,
            Self::RoutingSlip => BlockBranches::Chosen,
            Self::OpacHome => BlockBranches::Reader,
            Self::OpacFooter
            | Self::OpacSignIn
            | Self::OpacMaintenance
            | Self::OpacNoResults
            | Self::StaffSignIn => BlockBranches::Every,
        }
    }
}

impl BlockPlace {
    /// The block types an entry here may be written in; none for the sign-in places,
    /// which stay in Markdown, and Text and Links in the footer, which is on every page
    /// (page-builder.md, item 32).
    #[must_use]
    pub const fn block_types(self) -> &'static [BlockType] {
        match self {
            Self::OpacHome | Self::StaffHome => &BlockType::ALL,
            Self::OpacFooter => &[BlockType::Text, BlockType::Links],
            Self::OpacSignIn
            | Self::OpacMaintenance
            | Self::OpacNoResults
            | Self::StaffSignIn
            | Self::RoutingSlip => &[],
        }
    }

    /// Whether an entry here may be written in blocks.
    #[must_use]
    pub const fn takes_blocks(self) -> bool {
        !self.block_types().is_empty()
    }

    /// Checks that a block would be shown here: `one_branch` when it is for one branch
    /// only.
    ///
    /// # Errors
    /// [`ContentFieldError::BlockBranch`] for one branch at a place that shows only blocks
    /// for every branch.
    pub fn takes(self, one_branch: bool) -> Result<(), ContentFieldError> {
        if one_branch && self.branches() == BlockBranches::Every {
            return Err(ContentFieldError::BlockBranch);
        }
        Ok(())
    }
}

/// The blocks of which branches a place shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockBranches {
    /// Those of any branch.
    Any,
    /// Those for every branch and those of the signed-in patron's branch.
    Reader,
    /// Only those for every branch.
    Every,
    /// Those for every branch and those of the branch the page is for: the routing
    /// slip's (routing-lists.md, item 13).
    Chosen,
}

/// The kind of a content with what belongs to it: news have days (spec, item 3), pages a
/// state, an optional window and where they are linked (page-builder.md, items 3 to 5),
/// and blocks a place (appearance.md, item 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentDates {
    /// A news item, visible from `published` to `expires`, both included.
    News {
        /// First day it is visible.
        published: Date,
        /// Last day it is visible; `None` never expires.
        expires: Option<Date>,
    },
    /// A page, visible while it is published and within its window.
    Page {
        /// Draft or published.
        state: PageState,
        /// First day it is visible, if any.
        first: Option<Date>,
        /// Last day it is visible, if any.
        last: Option<Date>,
        /// Where it is linked.
        links: PageLinks,
        /// Who reads it on the OPAC.
        #[serde(default)]
        readers: PageReaders,
    },
    /// A home page block, shown in its place while it exists.
    Block(BlockPlace),
}

/// Who reads a page of the OPAC (docs/specs/opac/restricted-pages.md, item 1); the staff
/// interface shows its pages to the staff whatever this says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PageReaders {
    /// Anyone.
    #[default]
    Everyone,
    /// Who signed in, on the OPAC or on the staff interface.
    SignedIn,
}

/// Whether readers may see a page at all (page-builder.md, item 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PageState {
    /// Seen only by the editors.
    Draft,
    /// Seen by readers within its window.
    Published,
}

impl PageState {
    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Published => "published",
        }
    }

    /// The state stored as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Draft, Self::Published]
            .into_iter()
            .find(|state| state.as_str() == name)
    }
}

/// Where a page is linked; with neither it is standalone (page-builder.md, item 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct PageLinks {
    /// Listed under the board of its interface's home.
    pub home: bool,
    /// Listed in the row of links at the foot of every OPAC page.
    pub footer: bool,
}

impl PageLinks {
    /// Checks that a page shown on `audience`, for `branch`, may be linked this way: the
    /// footer is drawn the same for every OPAC reader, so only an OPAC page for every
    /// branch goes there (page-builder.md, item 5).
    ///
    /// # Errors
    /// [`ContentFieldError::FooterPage`] otherwise.
    pub fn takes(
        self,
        audience: ContentAudience,
        branch: Option<BranchId>,
    ) -> Result<(), ContentFieldError> {
        if self.footer && (!audience.on_opac() || branch.is_some()) {
            return Err(ContentFieldError::FooterPage);
        }
        Ok(())
    }
}

/// On a given day, whether a news item or a page is shown (spec, item 4;
/// page-builder.md, item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContentStatus {
    /// A page not published.
    Draft,
    /// Its publication day has not come.
    Scheduled,
    /// Shown.
    Published,
    /// Its expiry day has passed.
    Expired,
}

/// Whether a single news suggestion can describe this entire closing. A dated
/// opening overrides a weekly or annual holiday. Never assume a reopening date.
#[must_use]
pub fn closed_for_news(
    calendar: &elzevir_domain::calendar::Calendar,
    today: Date,
    first: Date,
    last: Date,
) -> bool {
    if first < today || last < first {
        return false;
    }
    let mut day = first;
    for _ in 0..31 {
        if !calendar.is_closed(day) {
            return false;
        }
        if day == last {
            return true;
        }
        let Ok(next) = day.tomorrow() else {
            return false;
        };
        day = next;
    }
    false
}

impl ContentDates {
    /// The days of a news item.
    ///
    /// # Errors
    /// [`ContentFieldError::ExpiresBeforePublished`] when it would expire before it is
    /// published.
    pub fn news(published: Date, expires: Option<Date>) -> Result<Self, ContentFieldError> {
        if expires.is_some_and(|expires| expires < published) {
            return Err(ContentFieldError::ExpiresBeforePublished);
        }
        Ok(Self::News { published, expires })
    }

    /// A page's state, window and links.
    ///
    /// # Errors
    /// [`ContentFieldError::ExpiresBeforePublished`] when its last day comes before its
    /// first.
    pub fn page(
        state: PageState,
        first: Option<Date>,
        last: Option<Date>,
        links: PageLinks,
    ) -> Result<Self, ContentFieldError> {
        if let (Some(first), Some(last)) = (first, last)
            && last < first
        {
            return Err(ContentFieldError::ExpiresBeforePublished);
        }
        Ok(Self::Page {
            state,
            first,
            last,
            links,
            readers: PageReaders::Everyone,
        })
    }

    /// The same page, read by `readers`; news and blocks stay as they are.
    #[must_use]
    pub const fn read_by(self, readers: PageReaders) -> Self {
        match self {
            Self::Page {
                state,
                first,
                last,
                links,
                ..
            } => Self::Page {
                state,
                first,
                last,
                links,
                readers,
            },
            Self::News { .. } | Self::Block(_) => self,
        }
    }

    /// Whether only who signed in reads it on the OPAC.
    #[must_use]
    pub const fn restricted(self) -> bool {
        matches!(
            self,
            Self::Page {
                readers: PageReaders::SignedIn,
                ..
            }
        )
    }

    /// Checks that its links take it, shown on `audience`, for `branch`: the footer is drawn
    /// the same for every OPAC reader, so a page only for who signed in stays out of it too
    /// (docs/specs/opac/restricted-pages.md, item 4).
    ///
    /// # Errors
    /// [`ContentFieldError::FooterPage`] otherwise.
    pub fn linked_as_shown(
        self,
        audience: ContentAudience,
        branch: Option<BranchId>,
    ) -> Result<(), ContentFieldError> {
        if self.restricted() && self.links().footer {
            return Err(ContentFieldError::FooterPage);
        }
        self.links().takes(audience, branch)
    }

    /// A page as every page written before drafts were (page-builder.md, items 6 and
    /// 36): published, with no window, in its home's list.
    #[must_use]
    pub const fn listed_page() -> Self {
        Self::Page {
            state: PageState::Published,
            first: None,
            last: None,
            links: PageLinks {
                home: true,
                footer: false,
            },
            readers: PageReaders::Everyone,
        }
    }

    /// Its kind.
    #[must_use]
    pub const fn kind(self) -> ContentKind {
        match self {
            Self::News { .. } => ContentKind::News,
            Self::Page { .. } => ContentKind::Page,
            Self::Block(_) => ContentKind::Block,
        }
    }

    /// Whether it is shown on `today`, the library's calendar day: a page's window works
    /// as a news item's days (page-builder.md, item 4).
    ///
    /// Koha: `Koha::AdditionalContents::get_public_query_search_params` (`published_on`
    /// up to today, `expirationdate` empty or from today) and
    /// `Koha::AdditionalContent::is_expired`.
    #[must_use]
    pub fn status(self, today: Date) -> ContentStatus {
        let (first, last) = match self {
            Self::News { published, expires } => (Some(published), expires),
            Self::Page {
                state: PageState::Draft,
                ..
            } => return ContentStatus::Draft,
            Self::Page { first, last, .. } => (first, last),
            Self::Block(_) => (None, None),
        };
        if first.is_some_and(|first| first > today) {
            ContentStatus::Scheduled
        } else if last.is_some_and(|last| last < today) {
            ContentStatus::Expired
        } else {
            ContentStatus::Published
        }
    }

    /// Where a page is linked; news and blocks are linked nowhere.
    #[must_use]
    pub const fn links(self) -> PageLinks {
        match self {
            Self::Page { links, .. } => links,
            Self::News { .. } | Self::Block(_) => PageLinks {
                home: false,
                footer: false,
            },
        }
    }
}

/// Why a field cannot be part of a content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum ContentFieldError {
    /// The title is nothing but spaces.
    #[error("the title is empty")]
    TitleEmpty,
    /// The title is longer than [`MAX_TITLE_CHARS`].
    #[error("the title is longer than {MAX_TITLE_CHARS} characters")]
    TitleTooLong,
    /// The title has a control character, such as a line break.
    #[error("the title has a control character")]
    TitleControl,
    /// The text is nothing but spaces.
    #[error("the text is empty")]
    TextEmpty,
    /// The text is longer than [`MAX_TEXT_CHARS`].
    #[error("the text is longer than {MAX_TEXT_CHARS} characters")]
    TextTooLong,
    /// The position is not from 1 to [`MAX_POSITION`].
    #[error("the position is not from 1 to {MAX_POSITION}")]
    Position,
    /// The expiry day comes before the publication day, or a page's last day before its
    /// first.
    #[error("the last day comes before the first")]
    ExpiresBeforePublished,
    /// A page for the staff, or for one branch, in the footer links, which every OPAC
    /// reader sees (page-builder.md, item 5).
    #[error("only an OPAC page for every branch goes in the footer links")]
    FooterPage,
    /// A block of one branch at a place that shows only blocks for every branch.
    #[error("this place shows only blocks for every branch")]
    BlockBranch,
    /// The address name is longer than [`crate::page_address::MAX_SLUG_CHARS`].
    #[error(
        "the address is longer than {} characters",
        crate::page_address::MAX_SLUG_CHARS
    )]
    SlugTooLong,
    /// The address name has a character other than `a` to `z`, `0` to `9` and `-`, or a
    /// `-` at an end or twice in a row.
    #[error("the address has a character that is not allowed")]
    SlugCharacters,
    /// The address name is digits only, which is a page number.
    #[error("the address is digits only")]
    SlugDigits,
    /// Blocks in a content that is written only in Markdown: a news item or a sign-in
    /// area entry (page-builder.md, items 17 and 32).
    #[error("this content is written in Markdown only")]
    BlocksNotHere,
    /// A block other than Text and Links in the OPAC footer, which is on every page
    /// (page-builder.md, item 32).
    #[error("the footer takes Text and Links blocks only")]
    FooterBlocks,
}

/// A title: trimmed, 1 to [`MAX_TITLE_CHARS`] characters, no control characters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentTitle(String);

impl ContentTitle {
    /// Checks `typed` as a title.
    ///
    /// # Errors
    /// [`ContentFieldError`] when it is empty, too long or has a control character.
    pub fn new(typed: &str) -> Result<Self, ContentFieldError> {
        let title = typed.trim();
        if title.is_empty() {
            return Err(ContentFieldError::TitleEmpty);
        }
        if title.chars().count() > MAX_TITLE_CHARS {
            return Err(ContentFieldError::TitleTooLong);
        }
        if title.chars().any(char::is_control) {
            return Err(ContentFieldError::TitleControl);
        }
        Ok(Self(title.to_owned()))
    }

    /// The title.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The title of a copy, as `suffixed` writes it from a title ("{title} (copy)"),
    /// shortening this title as needed so the copy's fits (page-builder.md, item 8).
    /// `None` when even an empty title would not fit.
    #[must_use]
    pub fn copied(&self, suffixed: impl Fn(&str) -> String) -> Option<Self> {
        let chars: Vec<char> = self.0.chars().collect();
        (0..=chars.len()).rev().find_map(|kept| {
            let shortened: String = chars.iter().take(kept).collect();
            Self::new(&suffixed(shortened.trim_end())).ok()
        })
    }
}

/// A Markdown text: trimmed, 1 to [`MAX_TEXT_CHARS`] characters, with line breaks as
/// `\n`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentText(String);

impl ContentText {
    /// Checks `typed` as a text.
    ///
    /// # Errors
    /// [`ContentFieldError`] when it is empty or too long.
    pub fn new(typed: &str) -> Result<Self, ContentFieldError> {
        let text = typed.replace("\r\n", "\n");
        let text = text.trim();
        if text.is_empty() {
            return Err(ContentFieldError::TextEmpty);
        }
        if text.chars().count() > MAX_TEXT_CHARS {
            return Err(ContentFieldError::TextTooLong);
        }
        Ok(Self(text.to_owned()))
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Where a content goes among the others: 1 to [`MAX_POSITION`] (spec, item 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Position(u16);

impl Position {
    /// Checks `number` as a position.
    ///
    /// # Errors
    /// [`ContentFieldError::Position`] when it is not from 1 to [`MAX_POSITION`].
    pub fn new(number: i64) -> Result<Self, ContentFieldError> {
        u16::try_from(number)
            .ok()
            .filter(|number| (1..=MAX_POSITION).contains(number))
            .map(Self)
            .ok_or(ContentFieldError::Position)
    }

    /// The number.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

/// How a content's text is written (page-builder.md, item 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContentFormat {
    /// One Markdown text: every news item, and every content written before blocks.
    Markdown,
    /// A document of blocks: pages, and the entries of the home areas and the OPAC
    /// footer.
    Blocks,
}

impl ContentFormat {
    /// Its name in the database and the form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Markdown => "markdown",
            Self::Blocks => "blocks",
        }
    }

    /// The format named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Markdown, Self::Blocks]
            .into_iter()
            .find(|format| format.as_str() == name)
    }
}

/// What a content says: a Markdown text, or a page's document of blocks
/// (page-builder.md, items 10 and 17).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentBody {
    /// A Markdown text.
    Markdown(ContentText),
    /// A document of blocks.
    Blocks(PageDocument),
}

impl ContentBody {
    /// How it is written.
    #[must_use]
    pub const fn format(&self) -> ContentFormat {
        match self {
            Self::Markdown(_) => ContentFormat::Markdown,
            Self::Blocks(_) => ContentFormat::Blocks,
        }
    }

    /// What the `body` column holds: the Markdown, or the document as JSON.
    #[must_use]
    pub fn stored(&self) -> String {
        match self {
            Self::Markdown(text) => text.as_str().to_owned(),
            Self::Blocks(document) => document.to_json(),
        }
    }

    /// Reads the `body` column as written in `format`.
    ///
    /// # Errors
    /// A description of what is wrong, for a body that breaks its rules.
    pub fn read(format: ContentFormat, stored: &str) -> Result<Self, String> {
        match format {
            ContentFormat::Markdown => ContentText::new(stored)
                .map(Self::Markdown)
                .map_err(|error| error.to_string()),
            ContentFormat::Blocks => PageDocument::from_json(stored).map(Self::Blocks),
        }
    }

    /// The texts readers see, one per line, for the pages' search index
    /// (page-builder.md, item 34): the Markdown as written, or the texts of the blocks.
    #[must_use]
    pub fn search_text(&self) -> String {
        match self {
            Self::Markdown(text) => text.as_str().to_owned(),
            Self::Blocks(document) => document.words().join("\n"),
        }
    }

    /// The Markdown text; `None` for blocks.
    #[must_use]
    pub const fn markdown(&self) -> Option<&ContentText> {
        match self {
            Self::Markdown(text) => Some(text),
            Self::Blocks(_) => None,
        }
    }

    /// Checks that a content with `dates` may be written this way: a page and an entry of
    /// a home area take every block, an entry of the OPAC footer Text and Links only, and
    /// news and the sign-in areas Markdown alone (page-builder.md, items 17 and 32).
    ///
    /// # Errors
    /// [`ContentFieldError::BlocksNotHere`] for blocks where only Markdown goes, and
    /// [`ContentFieldError::FooterBlocks`] for another block type in the footer.
    pub fn takes(&self, dates: &ContentDates) -> Result<(), ContentFieldError> {
        let Self::Blocks(document) = self else {
            return Ok(());
        };
        let taken = match dates {
            ContentDates::Page { .. } => &BlockType::ALL[..],
            ContentDates::Block(place) => place.block_types(),
            ContentDates::News { .. } => &[],
        };
        if taken.is_empty() {
            return Err(ContentFieldError::BlocksNotHere);
        }
        if document
            .blocks()
            .iter()
            .all(|block| taken.contains(&block.kind()))
        {
            Ok(())
        } else {
            Err(ContentFieldError::FooterBlocks)
        }
    }
}

/// What a content says, where it shows and when (spec, item 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentDraft {
    /// Kind and days.
    pub dates: ContentDates,
    /// Its title.
    pub title: ContentTitle,
    /// Its text: Markdown, or a page's blocks.
    pub body: ContentBody,
    /// Where it shows; a block's is its place's, whatever is given here.
    pub audience: ContentAudience,
    /// Its branch; `None` is every branch.
    pub branch: Option<BranchId>,
    /// Its position among the others, if any.
    pub position: Option<Position>,
}

impl ContentDraft {
    /// The interface it is shown on: a block's place decides it.
    #[must_use]
    pub const fn shown_on(&self) -> ContentAudience {
        match self.dates {
            ContentDates::Block(place) => place.audience(),
            ContentDates::News { .. } | ContentDates::Page { .. } => self.audience,
        }
    }

    /// A page's duplicate under `title`: the same text, window, links, audience and
    /// branch, as a draft (page-builder.md, item 8). `None` for news and blocks.
    #[must_use]
    pub fn duplicated(&self, title: ContentTitle) -> Option<Self> {
        let ContentDates::Page {
            first,
            last,
            links,
            readers,
            ..
        } = self.dates
        else {
            return None;
        };
        Some(Self {
            dates: ContentDates::Page {
                state: PageState::Draft,
                first,
                last,
                links,
                readers,
            },
            title,
            ..self.clone()
        })
    }
}

/// A change to the news and pages (spec, item 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentCommand {
    /// A new content.
    Create {
        /// What it says.
        draft: ContentDraft,
        /// The address name typed for a page; `None` makes it from the title
        /// (page-builder.md, item 1). Ignored for news and blocks.
        slug: Option<PageSlug>,
        /// Who wrote it.
        author: StaffId,
        /// When.
        at: Timestamp,
    },
    /// A content rewritten whole.
    Update {
        /// The content.
        id: ContentId,
        /// The version the person edited.
        row_version: i64,
        /// What it says now.
        draft: ContentDraft,
        /// The address name typed for a page; `None` keeps the one it has. Ignored for
        /// news and blocks.
        slug: Option<PageSlug>,
        /// Who changed it.
        author: StaffId,
        /// When.
        at: Timestamp,
    },
    /// A page published or returned to draft, changing nothing else (page-builder.md,
    /// item 7).
    SetPageState {
        /// The page.
        id: ContentId,
        /// The version the person saw.
        row_version: i64,
        /// Its new state.
        state: PageState,
    },
    /// A content taken down.
    Remove {
        /// The content.
        id: ContentId,
        /// The version the person saw.
        row_version: i64,
    },
    /// An image for the texts (spec, item 17); the same bytes give the image kept before.
    AddImage {
        /// The image.
        image: ImageBytes,
        /// Who sent it.
        author: StaffId,
        /// When.
        at: Timestamp,
    },
    /// The hourly run: removes the images no text mentions that were uploaded before
    /// `uploaded_before` (spec, item 19).
    ForgetImages {
        /// Images uploaded since are kept, mentioned or not.
        uploaded_before: Timestamp,
    },
    /// What a content says in another language, written for the first time or again
    /// (docs/specs/opac/language.md, item 16).
    Translate {
        /// The content.
        id: ContentId,
        /// The language.
        language: Language,
        /// The version of that text the person edited; 0 when there was none.
        row_version: i64,
        /// What it says there now.
        said: ContentTranslation,
        /// Who wrote it.
        author: StaffId,
        /// When.
        at: Timestamp,
    },
    /// A content's text in another language taken away; its own stays.
    RemoveTranslation {
        /// The content.
        id: ContentId,
        /// The language.
        language: Language,
        /// The version of that text the person saw.
        row_version: i64,
    },
    /// The switch: Koha's news and pages and their images, replacing what an earlier
    /// switch brought (spec, items 20 to 24).
    MigrateKoha {
        /// What comes.
        batch: Box<crate::koha_migration::KohaContentsBatch>,
        /// When.
        at: Timestamp,
    },
}

impl ContentCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Create { .. } | Self::Update { .. } => "content.save",
            Self::SetPageState {
                state: PageState::Published,
                ..
            } => "content.publish",
            Self::SetPageState {
                state: PageState::Draft,
                ..
            } => "content.unpublish",
            Self::Remove { .. } => "content.remove",
            Self::Translate { .. } => "content.translate",
            Self::RemoveTranslation { .. } => "content.remove_translation",
            Self::AddImage { .. } => "content.image",
            Self::ForgetImages { .. } => "content.forget_images",
            Self::MigrateKoha { .. } => "content.migrate_koha",
        }
    }
}

/// What a successful content command returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentOutput {
    /// The content created.
    Created(ContentId),
    /// The content changed or removed.
    Done,
    /// The image kept, new or the one with the same bytes.
    Image(ImageId),
    /// How many unused images went.
    Forgotten(usize),
    /// What the switch wrote.
    KohaMigrated(crate::koha_migration::KohaContentsMigrated),
}

/// Why a content change was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ContentRefusal {
    /// No such content.
    #[error("no such content")]
    NotFound,
    /// Someone changed the content since it was read.
    #[error("the content changed meanwhile")]
    Stale,
    /// The institution already keeps [`MAX_CONTENTS`] contents.
    #[error("the institution keeps at most {MAX_CONTENTS} news and pages")]
    Full,
    /// The branch does not exist.
    #[error("no such branch")]
    UnknownBranch,
    /// A text in blocks for a content that takes only Markdown.
    #[error("this content takes only a formatted text")]
    BlocksNotHere,
    /// The institution already keeps [`crate::content_images::MAX_IMAGES`] images.
    #[error(
        "the institution keeps at most {} images",
        crate::content_images::MAX_IMAGES
    )]
    ImagesFull,
    /// Another page has the address name (page-builder.md, item 1).
    #[error("another page has this address")]
    SlugTaken,
    /// A block shows an image the server no longer keeps (page-builder.md, item 13).
    #[error("block {block} shows an image the server does not keep")]
    MissingImage {
        /// The block, counted from 1.
        block: usize,
    },
    /// A card shows the contact of a branch that does not exist (page-builder.md,
    /// item 28).
    #[error("block {block} shows a branch that does not exist")]
    MissingBranch {
        /// The block, counted from 1.
        block: usize,
    },
}

/// A stored content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Content {
    /// The content.
    pub id: ContentId,
    /// What it says.
    pub draft: ContentDraft,
    /// The language of the title and the text when they are a translation; `None` for the
    /// content's own (docs/specs/opac/language.md, item 17).
    pub language: Option<Language>,
    /// A page's address name; news and blocks have none (page-builder.md, item 1).
    pub slug: Option<PageSlug>,
    /// The login of who changed it last, if that account still exists.
    pub author: Option<String>,
    /// When it changed last.
    pub updated_at: Timestamp,
    /// Its version, for an edit.
    pub row_version: i64,
}

/// The order of contents (spec, item 16): those with a position first, by position;
/// then news from the latest publication day, pages by title and blocks from the
/// earliest; the earliest id breaks ties, as the oracle's database returns equal rows in
/// the order they were written.
///
/// Koha: `Koha::AdditionalContents::search_for_display` (`ISNULL(number)`, `number`,
/// `published_on DESC`).
#[must_use]
pub fn display_order(left: &Content, right: &Content) -> Ordering {
    let position = |content: &Content| {
        content
            .draft
            .position
            .map_or(u32::MAX, |p| u32::from(p.get()))
    };
    position(left)
        .cmp(&position(right))
        .then_with(|| match (left.draft.dates, right.draft.dates) {
            (ContentDates::News { published: a, .. }, ContentDates::News { published: b, .. }) => {
                b.cmp(&a)
            }
            (ContentDates::Page { .. }, ContentDates::Page { .. }) => left
                .draft
                .title
                .as_str()
                .to_lowercase()
                .cmp(&right.draft.title.as_str().to_lowercase()),
            // Blocks keep the order they were written in; news come before pages and
            // pages before blocks, though no list mixes them.
            (a, b) => kind_rank(a).cmp(&kind_rank(b)),
        })
        .then_with(|| left.id.cmp(&right.id))
}

/// Where a kind goes when kinds meet in one list.
const fn kind_rank(dates: ContentDates) -> u8 {
    match dates {
        ContentDates::News { .. } => 0,
        ContentDates::Page { .. } => 1,
        ContentDates::Block(_) => 2,
    }
}

/// Whether the staff list shows `content` on `today` (page-builder.md, item 8): an
/// expired news item or page only when `show_expired`, and only when its title has every
/// word of `words`, compared without accents, case or punctuation. Empty `words` keep
/// every title.
#[must_use]
pub fn listed(content: &Content, today: Date, show_expired: bool, words: &str) -> bool {
    if !show_expired && content.draft.dates.status(today) == ContentStatus::Expired {
        return false;
    }
    let title = crate::suggestion_catalog::folded(content.draft.title.as_str());
    let title: Vec<&str> = title.split(' ').collect();
    crate::suggestion_catalog::folded(words)
        .split_whitespace()
        .all(|word| title.iter().any(|said| said.starts_with(word)))
}

/// News and pages failed or refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ContentError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] ContentRefusal),
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("news and pages unavailable: {0}")]
    Unavailable(String),
}

/// Who reads the contents (spec, items 11 to 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentReader {
    /// A staff member, who sees the staff contents of every branch.
    Staff,
    /// The OPAC; a signed-in patron also sees the contents of their home branch.
    Opac {
        /// The signed-in patron, if any.
        patron: Option<PatronId>,
        /// Whether the pages only for who signed in are seen
        /// (docs/specs/opac/restricted-pages.md, item 2).
        restricted: bool,
    },
    /// The OPAC, whose visitor chose whose contents to see besides the ones for every
    /// branch: those of one branch, or no other (docs/specs/opac/branches.md, item 13).
    OpacBranch(Option<BranchId>),
    /// The OPAC, whose visitor may choose any branch and opens one content by its address.
    OpacAnyBranch,
}

impl ContentReader {
    /// The OPAC for anyone, signed in nowhere.
    pub const ANYONE: Self = Self::Opac {
        patron: None,
        restricted: false,
    };

    /// The OPAC for `patron`, signed in or not.
    #[must_use]
    pub const fn opac(patron: Option<PatronId>) -> Self {
        Self::Opac {
            patron,
            restricted: patron.is_some(),
        }
    }

    /// Whether the pages only for who signed in are seen.
    #[must_use]
    pub const fn restricted(self) -> bool {
        match self {
            Self::Staff => true,
            Self::Opac { restricted, .. } => restricted,
            // They read the news, which are for anyone.
            Self::OpacBranch(_) | Self::OpacAnyBranch => false,
        }
    }

    /// The audiences this reader sees: a content for both is seen by both.
    #[must_use]
    pub const fn audiences(self) -> [ContentAudience; 2] {
        match self {
            Self::Staff => [ContentAudience::Staff, ContentAudience::Both],
            Self::Opac { .. } | Self::OpacBranch(_) | Self::OpacAnyBranch => {
                [ContentAudience::Opac, ContentAudience::Both]
            }
        }
    }
}

impl Content {
    /// Whether a reader sees it on `today`: a page always, a news item between its
    /// publication and its expiry, both included.
    ///
    /// Koha: `Koha::AdditionalContents::search_for_display`
    #[must_use]
    pub fn shown(&self, today: Date) -> bool {
        self.draft.dates.status(today) == ContentStatus::Published
    }
}

/// The news and pages of the institution.
pub trait ContentLibrary: Send + Sync {
    /// Every content, in [`display_order`].
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn contents(&self) -> Result<Vec<Content>, ContentError>;

    /// One content.
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn content(&self, id: ContentId) -> Result<Option<Content>, ContentError>;

    /// The news and pages `reader` sees on `today`, in [`display_order`]: their audience
    /// fits the reader, their branch is every branch, the patron's home branch or, for the
    /// staff, any branch, and [`Content::shown`] holds. Blocks are never among them.
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn visible(&self, reader: ContentReader, today: Date) -> Result<Vec<Content>, ContentError>;

    /// The blocks of `place`, in [`display_order`], with the branches of
    /// [`BlockPlace::branches`]; `patron` is the signed-in patron, whose home branch the
    /// OPAC home adds (appearance.md, item 11).
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn blocks(
        &self,
        place: BlockPlace,
        patron: Option<PatronId>,
    ) -> Result<Vec<Content>, ContentError>;

    /// The blocks of `place` for every branch and those of `branch`, in
    /// [`display_order`]: the routing slip's (routing-lists.md, item 13).
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn branch_blocks(
        &self,
        place: BlockPlace,
        branch: BranchId,
    ) -> Result<Vec<Content>, ContentError>;

    /// The page that had the address name `name` before it was renamed
    /// (page-builder.md, item 2).
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn former_page(&self, name: &str) -> Result<Option<ContentId>, ContentError>;

    /// The news item or page that came from Koha's `additional_contents.id` `koha_id`
    /// (page-builder.md, item 37).
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn koha_content(&self, koha_id: i64) -> Result<Option<ContentId>, ContentError>;

    /// Whether only the pages for who signed in show the image, so that nobody else is given
    /// it (docs/specs/opac/restricted-pages.md, item 5).
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn image_restricted(&self, id: ImageId) -> Result<bool, ContentError>;

    /// One image, to serve (spec, item 18).
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn image(&self, id: ImageId) -> Result<Option<ContentImage>, ContentError>;

    /// The versions kept of `page`, newest first (page-builder.md, item 35).
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn versions(
        &self,
        page: ContentId,
    ) -> Result<Vec<crate::page_history::VersionLine>, ContentError>;

    /// One kept version of `page`; `None` when `page` has no such version.
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn version(
        &self,
        page: ContentId,
        version: crate::page_history::VersionId,
    ) -> Result<Option<crate::page_history::PageVersion>, ContentError>;

    /// `contents` as whoever reads `language` sees them, in [`display_order`]: each with its
    /// text in that language when it has one, else with its own
    /// (docs/specs/opac/language.md, item 17).
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn said_in(
        &self,
        language: Language,
        contents: Vec<Content>,
    ) -> Result<Vec<Content>, ContentError>;

    /// The texts of `content` in other languages, in the order of [`Language::ALL`].
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn translations(&self, content: ContentId) -> Result<Vec<StoredTranslation>, ContentError>;

    /// The languages each content is also written in; a content with none is left out.
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn written_languages(&self) -> Result<HashMap<ContentId, Vec<WrittenLanguage>>, ContentError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`ContentError`] when it is refused or storage fails.
    fn change(
        &self,
        actor: StaffId,
        command: ContentCommand,
    ) -> Result<ContentOutput, ContentError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn home_areas_take_every_block_the_footer_text_and_links_and_sign_in_none() {
        let body = |json: &str| ContentBody::Blocks(PageDocument::from_json(json).unwrap());
        let text = body(r#"{"v":1,"blocks":[{"type":"text","text":"Olá"}]}"#);
        let hero = body(
            r#"{"v":1,"blocks":[{"type":"hero","title":"Bem-vindos","tone":"dark","height":"compact"}]}"#,
        );
        let markdown = ContentBody::Markdown(ContentText::new("Olá").unwrap());
        let place = ContentDates::Block;
        for home in [BlockPlace::OpacHome, BlockPlace::StaffHome] {
            assert!(home.takes_blocks());
            assert!(hero.takes(&place(home)).is_ok());
        }
        assert!(text.takes(&place(BlockPlace::OpacFooter)).is_ok());
        assert_eq!(
            hero.takes(&place(BlockPlace::OpacFooter)),
            Err(ContentFieldError::FooterBlocks)
        );
        for sign_in in [BlockPlace::OpacSignIn, BlockPlace::StaffSignIn] {
            assert!(!sign_in.takes_blocks());
            assert_eq!(
                text.takes(&place(sign_in)),
                Err(ContentFieldError::BlocksNotHere)
            );
            assert!(markdown.takes(&place(sign_in)).is_ok());
        }
        let news = ContentDates::news(date(2026, 1, 1), None).unwrap();
        assert_eq!(text.takes(&news), Err(ContentFieldError::BlocksNotHere));
    }

    #[test]
    fn titles_are_trimmed_bounded_and_on_one_line() {
        assert_eq!(
            ContentTitle::new("  Horário  ").unwrap().as_str(),
            "Horário"
        );
        assert_eq!(ContentTitle::new("  "), Err(ContentFieldError::TitleEmpty));
        assert!(ContentTitle::new(&"é".repeat(MAX_TITLE_CHARS)).is_ok());
        assert_eq!(
            ContentTitle::new(&"é".repeat(MAX_TITLE_CHARS + 1)),
            Err(ContentFieldError::TitleTooLong)
        );
        assert_eq!(
            ContentTitle::new("a\nb"),
            Err(ContentFieldError::TitleControl)
        );
    }

    #[test]
    fn texts_are_trimmed_and_bounded() {
        assert_eq!(
            ContentText::new(" # Regras\r\n\r\nTexto ")
                .unwrap()
                .as_str(),
            "# Regras\n\nTexto"
        );
        assert_eq!(ContentText::new("\n"), Err(ContentFieldError::TextEmpty));
        assert!(ContentText::new(&"é".repeat(MAX_TEXT_CHARS)).is_ok());
        assert_eq!(
            ContentText::new(&"é".repeat(MAX_TEXT_CHARS + 1)),
            Err(ContentFieldError::TextTooLong)
        );
    }

    #[test]
    fn positions_go_from_one_to_the_maximum() {
        assert_eq!(Position::new(0), Err(ContentFieldError::Position));
        assert_eq!(Position::new(1).unwrap().get(), 1);
        assert_eq!(Position::new(9_999).unwrap().get(), 9_999);
        assert_eq!(Position::new(10_000), Err(ContentFieldError::Position));
        assert_eq!(Position::new(-1), Err(ContentFieldError::Position));
    }

    #[test]
    fn closure_news_checks_every_day_and_limits_the_interval() {
        use elzevir_domain::calendar::{Calendar, DatedEntry};
        let first = date(2032, 1, 1);
        let last = date(2032, 1, 31);
        let mut calendar = Calendar::always_open();
        for day in 1..=31 {
            calendar = calendar.on(date(2032, 1, day), DatedEntry::Closed);
        }
        assert!(closed_for_news(&calendar, first, first, last));
        assert!(!closed_for_news(&calendar, last, first, last));
        assert!(!closed_for_news(&calendar, first, last, first));
        let extra = date(2032, 2, 1);
        let calendar = calendar.on(extra, DatedEntry::Closed);
        assert!(!closed_for_news(&calendar, first, first, extra));
        let middle = date(2032, 1, 15);
        let exception = Calendar::always_open()
            .closed_every(middle.weekday())
            .on(middle, DatedEntry::Open);
        assert!(!closed_for_news(&exception, first, middle, middle));
        let calendar = calendar.on(middle, DatedEntry::Open);
        assert!(!closed_for_news(&calendar, first, first, last));
    }

    #[test]
    fn a_news_item_shows_from_its_publication_to_its_expiry_both_included() {
        let news = ContentDates::news(date(2026, 12, 5), Some(date(2026, 12, 10))).unwrap();
        assert_eq!(news.status(date(2026, 12, 4)), ContentStatus::Scheduled);
        assert_eq!(news.status(date(2026, 12, 5)), ContentStatus::Published);
        assert_eq!(news.status(date(2026, 12, 10)), ContentStatus::Published);
        assert_eq!(news.status(date(2026, 12, 11)), ContentStatus::Expired);
        let lasting = ContentDates::news(date(2026, 12, 5), None).unwrap();
        assert_eq!(lasting.status(date(2099, 1, 1)), ContentStatus::Published);
        assert_eq!(
            ContentDates::listed_page().status(date(2000, 1, 1)),
            ContentStatus::Published
        );
        assert_eq!(
            ContentDates::news(date(2026, 12, 5), Some(date(2026, 12, 4))),
            Err(ContentFieldError::ExpiresBeforePublished)
        );
        assert!(ContentDates::news(date(2026, 12, 5), Some(date(2026, 12, 5))).is_ok());
    }

    fn content(id: i64, dates: ContentDates, title: &str, position: Option<i64>) -> Content {
        Content {
            id: ContentId(id),
            draft: ContentDraft {
                dates,
                title: ContentTitle::new(title).unwrap(),
                body: ContentBody::Markdown(ContentText::new("x").unwrap()),
                audience: ContentAudience::Opac,
                branch: None,
                position: position.map(|number| Position::new(number).unwrap()),
            },
            language: None,
            slug: None,
            author: None,
            updated_at: Timestamp::UNIX_EPOCH,
            row_version: 1,
        }
    }

    #[test]
    fn positions_come_first_then_the_latest_news_and_pages_by_title() {
        let news = |day| ContentDates::news(date(2026, 12, day), None).unwrap();
        let mut contents = [
            content(1, news(1), "Old", None),
            content(2, news(3), "New", None),
            content(3, news(1), "Pinned second", Some(2)),
            content(4, news(1), "Pinned first", Some(1)),
            content(5, news(3), "New, later id", None),
        ];
        contents.sort_by(display_order);
        let ids: Vec<i64> = contents.iter().map(|content| content.id.0).collect();
        // Equal news keep the order they were written in, as on the oracle.
        assert_eq!(ids, [4, 3, 2, 5, 1]);
        let mut pages = [
            content(1, ContentDates::listed_page(), "rules", None),
            content(2, ContentDates::listed_page(), "Hours", None),
        ];
        pages.sort_by(display_order);
        assert_eq!(pages[0].id, ContentId(2));
    }

    #[test]
    fn a_page_shows_only_published_and_within_its_window() {
        let links = PageLinks::default();
        let page = |state, first, last| ContentDates::page(state, first, last, links).unwrap();
        let window = (Some(date(2026, 12, 5)), Some(date(2026, 12, 10)));
        let draft = page(PageState::Draft, window.0, window.1);
        assert_eq!(draft.status(date(2026, 12, 7)), ContentStatus::Draft);
        let published = page(PageState::Published, window.0, window.1);
        assert_eq!(
            published.status(date(2026, 12, 4)),
            ContentStatus::Scheduled
        );
        assert_eq!(
            published.status(date(2026, 12, 5)),
            ContentStatus::Published
        );
        assert_eq!(
            published.status(date(2026, 12, 10)),
            ContentStatus::Published
        );
        assert_eq!(published.status(date(2026, 12, 11)), ContentStatus::Expired);
        let open = page(PageState::Published, None, None);
        assert_eq!(open.status(date(1999, 1, 1)), ContentStatus::Published);
        let from = page(PageState::Published, window.0, None);
        assert_eq!(from.status(date(2099, 1, 1)), ContentStatus::Published);
        let until = page(PageState::Published, None, window.1);
        assert_eq!(until.status(date(1999, 1, 1)), ContentStatus::Published);
        // One day is a window too; a last day before the first is refused.
        assert!(ContentDates::page(PageState::Published, window.0, window.0, links).is_ok());
        assert_eq!(
            ContentDates::page(PageState::Draft, window.1, window.0, links),
            Err(ContentFieldError::ExpiresBeforePublished)
        );
        assert!(ContentDates::listed_page().links().home);
        assert_eq!(
            ContentDates::news(date(2026, 1, 1), None).unwrap().links(),
            PageLinks::default()
        );
        for state in [PageState::Draft, PageState::Published] {
            assert_eq!(PageState::from_name(state.as_str()), Some(state));
        }
        assert_eq!(PageState::from_name("hidden"), None);
    }

    #[test]
    fn a_page_only_for_who_signed_in_stays_out_of_the_footer_and_stays_so_when_copied() {
        let linked = |footer| {
            let links = PageLinks { home: true, footer };
            ContentDates::page(PageState::Published, None, None, links)
                .unwrap()
                .read_by(PageReaders::SignedIn)
        };
        assert!(linked(false).restricted());
        assert!(
            linked(false)
                .linked_as_shown(ContentAudience::Opac, None)
                .is_ok()
        );
        assert_eq!(
            linked(true).linked_as_shown(ContentAudience::Opac, None),
            Err(ContentFieldError::FooterPage)
        );
        let news = ContentDates::news(date(2026, 12, 1), None).unwrap();
        assert!(!news.read_by(PageReaders::SignedIn).restricted());
        let page = ContentDraft {
            dates: linked(false),
            title: ContentTitle::new("Bases").unwrap(),
            body: ContentBody::Markdown(ContentText::new("x").unwrap()),
            audience: ContentAudience::Opac,
            branch: None,
            position: None,
        };
        let copy = page.duplicated(ContentTitle::new("Bases (copy)").unwrap());
        assert!(copy.unwrap().dates.restricted());
        // What was stored before the mark existed is read by everyone.
        let mut stored = serde_json::to_value(ContentDates::listed_page()).unwrap();
        stored["Page"].as_object_mut().unwrap().remove("readers");
        let read: ContentDates = serde_json::from_value(stored).unwrap();
        assert_eq!(read, ContentDates::listed_page());
    }

    #[test]
    fn only_an_opac_page_for_every_branch_goes_in_the_footer() {
        let footer = PageLinks {
            home: false,
            footer: true,
        };
        assert!(footer.takes(ContentAudience::Opac, None).is_ok());
        assert!(footer.takes(ContentAudience::Both, None).is_ok());
        assert_eq!(
            footer.takes(ContentAudience::Staff, None),
            Err(ContentFieldError::FooterPage)
        );
        assert_eq!(
            footer.takes(ContentAudience::Opac, Some(BranchId(1))),
            Err(ContentFieldError::FooterPage)
        );
        let home = PageLinks {
            home: true,
            footer: false,
        };
        assert!(
            home.takes(ContentAudience::Staff, Some(BranchId(1)))
                .is_ok()
        );
    }

    #[test]
    fn publishing_and_returning_to_draft_are_audited_apart() {
        let command = |state| ContentCommand::SetPageState {
            id: ContentId(1),
            row_version: 1,
            state,
        };
        assert_eq!(command(PageState::Published).kind(), "content.publish");
        assert_eq!(command(PageState::Draft).kind(), "content.unpublish");
    }

    #[test]
    fn the_staff_list_hides_expired_contents_and_filters_by_title_words() {
        let today = date(2026, 12, 6);
        let past = ContentDates::news(date(2026, 1, 1), Some(date(2026, 1, 2))).unwrap();
        let expired = content(1, past, "Feira de Ciências", None);
        assert!(!listed(&expired, today, false, ""));
        assert!(listed(&expired, today, true, ""));
        let page = content(
            2,
            ContentDates::listed_page(),
            "Horário de funcionamento",
            None,
        );
        assert!(listed(&page, today, false, ""));
        // Every word, at the start of a word of the title, without accents or case.
        assert!(listed(&page, today, false, "HORARIO"));
        assert!(listed(&page, today, false, "func hor"));
        assert!(!listed(&page, today, false, "horario sabado"));
        assert!(!listed(&page, today, false, "cionamento"));
        assert!(listed(&page, today, false, "  ,  "));
    }

    #[test]
    fn a_duplicate_is_a_draft_with_a_title_that_still_fits() {
        let suffixed = |title: &str| format!("{title} (copy)");
        let title = ContentTitle::new("Hours").unwrap();
        assert_eq!(title.copied(suffixed).unwrap().as_str(), "Hours (copy)");
        let long = ContentTitle::new(&"a".repeat(MAX_TITLE_CHARS)).unwrap();
        let copied = long.copied(suffixed).unwrap();
        assert_eq!(copied.as_str().chars().count(), MAX_TITLE_CHARS);
        assert!(copied.as_str().ends_with("a (copy)"));
        // A suffix that alone is too long leaves no title.
        assert_eq!(title.copied(|_| "x".repeat(MAX_TITLE_CHARS + 1)), None);
        let published = ContentDates::page(
            PageState::Published,
            Some(date(2026, 1, 1)),
            Some(date(2026, 12, 31)),
            PageLinks {
                home: true,
                footer: true,
            },
        )
        .unwrap();
        let page = content(1, published, "Hours", None);
        let duplicate = page
            .draft
            .duplicated(ContentTitle::new("Hours (copy)").unwrap())
            .unwrap();
        assert_eq!(
            duplicate.dates,
            ContentDates::page(
                PageState::Draft,
                Some(date(2026, 1, 1)),
                Some(date(2026, 12, 31)),
                PageLinks {
                    home: true,
                    footer: true,
                },
            )
            .unwrap()
        );
        assert_eq!(duplicate.body, page.draft.body);
        assert_eq!(duplicate.title.as_str(), "Hours (copy)");
        let news = content(
            2,
            ContentDates::news(date(2026, 1, 1), None).unwrap(),
            "x",
            None,
        );
        assert_eq!(news.draft.duplicated(title), None);
    }

    #[test]
    fn names_round_trip() {
        for kind in ContentKind::ALL {
            assert_eq!(ContentKind::from_name(kind.as_str()), Some(kind));
        }
        for audience in ContentAudience::ALL {
            assert_eq!(
                ContentAudience::from_name(audience.as_str()),
                Some(audience)
            );
        }
        assert!(ContentAudience::Both.on_opac() && ContentAudience::Both.on_staff());
        assert!(!ContentAudience::Staff.on_opac() && !ContentAudience::Opac.on_staff());
        assert_eq!(ContentKind::from_name("slip"), None);
        for place in BlockPlace::ALL {
            assert_eq!(BlockPlace::from_name(place.as_str()), Some(place));
        }
    }

    #[test]
    fn a_block_belongs_to_its_place_and_keeps_its_order() {
        assert_eq!(
            BlockPlace::from_koha("OpacNavRight"),
            Some(BlockPlace::OpacHome)
        );
        assert_eq!(
            BlockPlace::from_koha("opaccredits"),
            Some(BlockPlace::OpacFooter)
        );
        assert_eq!(
            BlockPlace::from_koha("RoutingListNote"),
            Some(BlockPlace::RoutingSlip)
        );
        assert_eq!(
            BlockPlace::from_koha("OpacMaintenanceNotice"),
            Some(BlockPlace::OpacMaintenance)
        );
        assert_eq!(BlockPlace::from_koha("opacheader"), None);
        assert_eq!(BlockPlace::StaffSignIn.audience(), ContentAudience::Staff);
        assert_eq!(BlockPlace::StaffHome.branches(), BlockBranches::Any);
        assert_eq!(BlockPlace::OpacHome.branches(), BlockBranches::Reader);
        assert_eq!(BlockPlace::OpacFooter.branches(), BlockBranches::Every);
        assert_eq!(
            BlockPlace::OpacSignIn.takes(true),
            Err(ContentFieldError::BlockBranch)
        );
        assert!(BlockPlace::OpacSignIn.takes(false).is_ok());
        assert!(BlockPlace::OpacHome.takes(true).is_ok());
        let mut footer = content(1, ContentDates::Block(BlockPlace::OpacFooter), "x", None);
        // The audience given is the place's, whatever the form sent.
        footer.draft.audience = ContentAudience::Staff;
        assert_eq!(footer.draft.shown_on(), ContentAudience::Opac);
        assert!(footer.shown(date(2000, 1, 1)));
        let block = |id, title, position| {
            content(
                id,
                ContentDates::Block(BlockPlace::OpacHome),
                title,
                position,
            )
        };
        let mut blocks = [
            block(3, "A", None),
            block(2, "B", None),
            block(1, "C", Some(5)),
        ];
        blocks.sort_by(display_order);
        let ids: Vec<i64> = blocks.iter().map(|content| content.id.0).collect();
        assert_eq!(ids, [1, 2, 3]);
    }

    #[test]
    fn a_reader_sees_its_audiences_and_contents_in_their_days() {
        assert_eq!(
            ContentReader::Staff.audiences(),
            [ContentAudience::Staff, ContentAudience::Both]
        );
        let opac = ContentReader::ANYONE.audiences();
        assert!(opac.iter().all(|audience| audience.on_opac()));
        let day = date(2026, 12, 5);
        let last_day = content(1, ContentDates::news(day, Some(day)).unwrap(), "x", None);
        assert!(last_day.shown(day));
        assert!(!last_day.shown(day.tomorrow().unwrap()));
        assert!(!last_day.shown(day.yesterday().unwrap()));
        assert!(content(2, ContentDates::listed_page(), "x", None).shown(day));
    }
}
