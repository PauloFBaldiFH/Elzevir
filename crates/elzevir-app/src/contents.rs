// SPDX-License-Identifier: GPL-3.0-or-later
//! News and pages: what the library publishes without writing code
//! (docs/specs/interface/news-and-pages.md).

use std::cmp::Ordering;

use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::content_images::{ContentImage, ImageBytes, ImageId};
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

/// A news item or a page (spec, item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ContentKind {
    /// A dated announcement.
    News,
    /// A lasting text.
    Page,
}

impl ContentKind {
    /// Both kinds, in the order the staff list shows them.
    pub const ALL: [Self; 2] = [Self::News, Self::Page];

    /// The value stored in `contents.kind` and sent by the form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::News => "news",
            Self::Page => "page",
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

/// The kind of a content with the days that belong to it: only news have days
/// (spec, item 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentDates {
    /// A news item, visible from `published` to `expires`, both included.
    News {
        /// First day it is visible.
        published: Date,
        /// Last day it is visible; `None` never expires.
        expires: Option<Date>,
    },
    /// A page, visible while it exists.
    Page,
}

/// On a given day, whether a news item is shown (spec, item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContentStatus {
    /// Its publication day has not come.
    Scheduled,
    /// Shown.
    Published,
    /// Its expiry day has passed.
    Expired,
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

    /// Its kind.
    #[must_use]
    pub const fn kind(self) -> ContentKind {
        match self {
            Self::News { .. } => ContentKind::News,
            Self::Page => ContentKind::Page,
        }
    }

    /// Whether it is shown on `today`, the library's calendar day.
    ///
    /// Koha: `Koha::AdditionalContents::get_public_query_search_params` (`published_on`
    /// up to today, `expirationdate` empty or from today) and
    /// `Koha::AdditionalContent::is_expired`.
    #[must_use]
    pub fn status(self, today: Date) -> ContentStatus {
        match self {
            Self::News { published, .. } if published > today => ContentStatus::Scheduled,
            Self::News {
                expires: Some(expires),
                ..
            } if expires < today => ContentStatus::Expired,
            Self::News { .. } | Self::Page => ContentStatus::Published,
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
    /// The expiry day comes before the publication day.
    #[error("the news item would expire before it is published")]
    ExpiresBeforePublished,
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

/// What a content says, where it shows and when (spec, item 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentDraft {
    /// Kind and days.
    pub dates: ContentDates,
    /// Its title.
    pub title: ContentTitle,
    /// Its Markdown text.
    pub text: ContentText,
    /// Where it shows.
    pub audience: ContentAudience,
    /// Its branch; `None` is every branch.
    pub branch: Option<BranchId>,
    /// Its position among the others, if any.
    pub position: Option<Position>,
}

/// A change to the news and pages (spec, item 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentCommand {
    /// A new content.
    Create {
        /// What it says.
        draft: ContentDraft,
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
        /// Who changed it.
        author: StaffId,
        /// When.
        at: Timestamp,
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
            Self::Remove { .. } => "content.remove",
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
    /// The institution already keeps [`crate::content_images::MAX_IMAGES`] images.
    #[error(
        "the institution keeps at most {} images",
        crate::content_images::MAX_IMAGES
    )]
    ImagesFull,
}

/// A stored content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Content {
    /// The content.
    pub id: ContentId,
    /// What it says.
    pub draft: ContentDraft,
    /// The login of who changed it last, if that account still exists.
    pub author: Option<String>,
    /// When it changed last.
    pub updated_at: Timestamp,
    /// Its version, for an edit.
    pub row_version: i64,
}

/// The order of contents (spec, item 16): those with a position first, by position;
/// then news from the latest publication day and pages by title; the earliest id breaks
/// ties, as the oracle's database returns equal rows in the order they were written.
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
            (ContentDates::Page, ContentDates::Page) => left
                .draft
                .title
                .as_str()
                .to_lowercase()
                .cmp(&right.draft.title.as_str().to_lowercase()),
            // News before pages; the pages and news lists never mix them.
            (ContentDates::News { .. }, ContentDates::Page) => Ordering::Less,
            (ContentDates::Page, ContentDates::News { .. }) => Ordering::Greater,
        })
        .then_with(|| left.id.cmp(&right.id))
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
    },
}

impl ContentReader {
    /// The audiences this reader sees: a content for both is seen by both.
    #[must_use]
    pub const fn audiences(self) -> [ContentAudience; 2] {
        match self {
            Self::Staff => [ContentAudience::Staff, ContentAudience::Both],
            Self::Opac { .. } => [ContentAudience::Opac, ContentAudience::Both],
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
    /// staff, any branch, and [`Content::shown`] holds.
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn visible(&self, reader: ContentReader, today: Date) -> Result<Vec<Content>, ContentError>;

    /// One image, to serve (spec, item 18).
    ///
    /// # Errors
    /// [`ContentError::Unavailable`] when storage fails.
    fn image(&self, id: ImageId) -> Result<Option<ContentImage>, ContentError>;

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
    fn a_news_item_shows_from_its_publication_to_its_expiry_both_included() {
        let news = ContentDates::news(date(2026, 12, 5), Some(date(2026, 12, 10))).unwrap();
        assert_eq!(news.status(date(2026, 12, 4)), ContentStatus::Scheduled);
        assert_eq!(news.status(date(2026, 12, 5)), ContentStatus::Published);
        assert_eq!(news.status(date(2026, 12, 10)), ContentStatus::Published);
        assert_eq!(news.status(date(2026, 12, 11)), ContentStatus::Expired);
        let lasting = ContentDates::news(date(2026, 12, 5), None).unwrap();
        assert_eq!(lasting.status(date(2099, 1, 1)), ContentStatus::Published);
        assert_eq!(
            ContentDates::Page.status(date(2000, 1, 1)),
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
                text: ContentText::new("x").unwrap(),
                audience: ContentAudience::Opac,
                branch: None,
                position: position.map(|number| Position::new(number).unwrap()),
            },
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
            content(1, ContentDates::Page, "rules", None),
            content(2, ContentDates::Page, "Hours", None),
        ];
        pages.sort_by(display_order);
        assert_eq!(pages[0].id, ContentId(2));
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
    }

    #[test]
    fn a_reader_sees_its_audiences_and_contents_in_their_days() {
        assert_eq!(
            ContentReader::Staff.audiences(),
            [ContentAudience::Staff, ContentAudience::Both]
        );
        let opac = ContentReader::Opac { patron: None }.audiences();
        assert!(opac.iter().all(|audience| audience.on_opac()));
        let day = date(2026, 12, 5);
        let last_day = content(1, ContentDates::news(day, Some(day)).unwrap(), "x", None);
        assert!(last_day.shown(day));
        assert!(!last_day.shown(day.tomorrow().unwrap()));
        assert!(!last_day.shown(day.yesterday().unwrap()));
        assert!(content(2, ContentDates::Page, "x", None).shown(day));
    }
}
