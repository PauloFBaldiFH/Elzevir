// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's news, pages and home page blocks for the switch: `additional_contents` and its
//! localizations (docs/specs/interface/news-and-pages.md, items 20 to 24, and
//! appearance.md, item 13).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::language::Language;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{HtmlDropped, KohaHtml, KohaPlan, date, html_to_markdown, text};
use crate::contents::{
    BlockPlace, ContentAudience, ContentDates, ContentText, ContentTitle, MAX_POSITION,
    MAX_TITLE_CHARS, PageLinks, PageReaders, PageState, Position, SEARCHED_WORDS,
};
use crate::koha_languages::language_of;

/// Characters of the text a row without a title takes as its title (item 23).
pub const UNTITLED_CHARS: usize = 80;

/// The longest address an image the server keeps can have, to check a text's length
/// before the images have addresses.
const LONGEST_IMAGE_URL: &str = "/media/9223372036854775807";

/// One localization of a Koha content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaContentText {
    /// `lang`: `default`, `en`, `pt-BR` and so on.
    pub lang: String,
    /// `title`.
    pub title: String,
    /// `content`, Koha's HTML.
    pub html: String,
}

/// A row of `additional_contents` with its localizations, as the dump has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaContentRow {
    /// `id`.
    pub id: u64,
    /// `category`: `news`, `pages`, `html_customizations`.
    pub category: String,
    /// `location`: `staff_only`, `opac_only`, `staff_and_opac`, `slip` or a block's name.
    pub location: String,
    /// `branchcode`; `None` is every branch.
    pub branch: Option<String>,
    /// `published_on`.
    pub published: Option<Date>,
    /// `expirationdate`.
    pub expires: Option<Date>,
    /// `number`, Koha's position.
    pub number: Option<i64>,
    /// The login of the staff account the author became, when they became one.
    pub author: Option<String>,
    /// The localizations, by language.
    pub texts: Vec<KohaContentText>,
}

/// Why a Koha content does not come (item 23).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ContentLeftover {
    /// `html_customizations` at a location Elzevir has no place for yet
    /// (appearance.md, item 13).
    NoPlace,
    /// `html_customizations` Koha does not show on the day of the switch: not published
    /// yet, or expired. Elzevir's blocks have no days.
    NotShownToday,
    /// `html_customizations` of one branch at a place Elzevir draws the same for every
    /// reader, which shows only blocks for every branch.
    BranchBlock,
    /// Location `slip`: news printed on the checkout slip.
    Slip,
    /// Another location of news and pages.
    Location,
    /// Another category.
    Category,
    /// A news item without a publication day, or expiring before it: Koha never shows it.
    NeverShown,
    /// A branch that did not come.
    UnknownBranch,
    /// No text, or only spaces once turned into Markdown, and no title.
    NoText,
    /// A text longer than the Elzevir keeps once turned into Markdown.
    TextTooLong,
}

/// A Koha news item or page, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaContent {
    /// Koha's `id`, kept at the edge (item 24).
    pub koha_id: u64,
    /// Kind and days.
    pub dates: ContentDates,
    /// Its title.
    pub title: ContentTitle,
    /// Its text, with the images it wrote into the HTML.
    pub text: KohaHtml,
    /// What it says in the other languages Elzevir has (docs/specs/opac/language.md,
    /// item 25).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub translations: Vec<KohaTranslation>,
    /// Where it shows.
    pub audience: ContentAudience,
    /// Its branch's Koha code; `None` is every branch.
    pub branch: Option<String>,
    /// Its position.
    pub position: Option<Position>,
    /// The login of its author's staff account.
    pub author: Option<String>,
}

/// What a Koha news item, page or block says in another language, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaTranslation {
    /// The language.
    pub language: Language,
    /// Its title there.
    pub title: ContentTitle,
    /// Its text there, with the images it wrote into the HTML.
    pub text: KohaHtml,
}

/// The news and pages of a switch, written in one command (item 24).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaContentsBatch {
    /// The contents, in Koha's order of `id`.
    pub contents: Vec<KohaContent>,
}

/// What the writer did with the news and pages.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KohaContentsMigrated {
    /// News written.
    pub news: usize,
    /// Pages written.
    pub pages: usize,
    /// Home page blocks written.
    pub blocks: usize,
    /// Contents an earlier switch brought, replaced.
    pub replaced: usize,
    /// Images kept now.
    pub images_added: usize,
    /// Texts in other languages written.
    pub translations: usize,
    /// Images the server already kept.
    pub images_known: usize,
    /// Contents whose author's staff account is not in the Elzevir.
    pub without_author: usize,
}

/// What reading the contents left out or changed, for the report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContentsRead {
    /// Rows left out, by category, location and why.
    pub left: BTreeMap<(String, String, ContentLeftover), usize>,
    /// Localizations not kept: in a language without an interface here, the `default` one
    /// beside the library's language, or empty (docs/specs/opac/language.md, item 25).
    pub other_languages: usize,
    /// What the HTML lost, by kind (item 22).
    pub dropped: BTreeMap<HtmlDropped, usize>,
    /// Images written into the HTML, for the server to keep.
    pub images: usize,
    /// Rows that took their title from their text.
    pub untitled: usize,
    /// Rows whose position is not Koha's number, moved to keep Koha's order (item 20).
    pub positions_moved: usize,
    /// Blocks without a number given a position, since Elzevir's blocks have no days to
    /// keep Koha's order by (appearance.md, item 13).
    pub blocks_placed: usize,
}

/// Reads the two tables into `plan.contents`, after the staff (item 20).
pub(super) fn read(rows: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows_of = |table| rows.get(&table).map_or(&[][..], Vec::as_slice);
    let logins: BTreeSet<&str> = plan
        .staff_accounts
        .accounts
        .iter()
        .map(|account| account.login.as_str())
        .collect();
    let authors: BTreeMap<String, String> = rows_of(Table::Borrowers)
        .iter()
        .filter_map(|row| {
            let login = text(row, "userid")?;
            if !logins.contains(login.as_str()) {
                return None;
            }
            Some((text(row, "borrowernumber")?, login))
        })
        .collect();
    let mut texts: BTreeMap<u64, Vec<KohaContentText>> = BTreeMap::new();
    for row in rows_of(Table::ContentTexts) {
        let Some(id) = text(row, "additional_content_id").and_then(|id| id.parse().ok()) else {
            continue;
        };
        texts.entry(id).or_default().push(KohaContentText {
            lang: text(row, "lang").unwrap_or_else(|| "default".to_owned()),
            title: text(row, "title").unwrap_or_default(),
            html: text(row, "content").unwrap_or_default(),
        });
    }
    for row in rows_of(Table::Contents) {
        let Some(id) = text(row, "id").and_then(|id| id.parse().ok()) else {
            continue;
        };
        let mut localizations = texts.remove(&id).unwrap_or_default();
        localizations.sort_by(|a, b| a.lang.cmp(&b.lang));
        plan.contents.push(KohaContentRow {
            id,
            category: text(row, "category").unwrap_or_default(),
            location: text(row, "location").unwrap_or_default(),
            branch: text(row, "branchcode"),
            published: date(text(row, "published_on").as_deref()),
            expires: date(text(row, "expirationdate").as_deref()),
            number: text(row, "number").and_then(|number| number.parse().ok()),
            author: text(row, "borrowernumber").and_then(|number| authors.get(&number).cloned()),
            texts: localizations,
        });
    }
}

impl KohaPlan {
    /// The news, pages and blocks that come, with their texts in `language` when Koha has
    /// one (item 21), and what was left out; `today` is the library's day of the switch,
    /// which decides the blocks Koha shows.
    #[must_use]
    pub fn contents_batch(&self, language: &str, today: Date) -> (KohaContentsBatch, ContentsRead) {
        let mut read = ContentsRead::default();
        let branches: BTreeSet<&str> = self
            .branches
            .iter()
            .map(|branch| branch.code.as_str())
            .collect();
        let mut kept = Vec::new();
        for row in &self.contents {
            match content(row, language, today, &branches, &mut read) {
                Ok(content) => kept.push((content, row.number)),
                Err(why) => {
                    let key = (row.category.clone(), row.location.clone(), why);
                    *read.left.entry(key).or_default() += 1;
                }
            }
        }
        let shift = kept
            .iter()
            .filter_map(|(_, number)| *number)
            .min()
            .map_or(0, |lowest| (1 - lowest).max(0));
        let contents = kept
            .into_iter()
            .map(|(mut content, number)| {
                content.position = number.and_then(|number| {
                    let moved = number
                        .saturating_add(shift)
                        .clamp(1, i64::from(MAX_POSITION));
                    read.positions_moved += usize::from(moved != number);
                    Position::new(moved).ok()
                });
                content
            })
            .collect();
        let mut batch = KohaContentsBatch { contents };
        read.blocks_placed = place_blocks(&mut batch.contents, &self.contents);
        (batch, read)
    }
}

/// Koha's preference that holds what the OPAC says to who found nothing.
pub const NO_RESULTS: &str = "OPACNoResultsFound";

/// What Koha writes for the words searched there.
const KOHA_WORDS: &str = "{QUERY_KW}";

/// Koha's text for a search without a result as a block
/// (docs/specs/opac/searches-without-result.md, item 26); `None` when it was empty or
/// cannot be kept, which `read` then counts. It has no row in `additional_contents`, whose
/// ids start at 1, so its Koha id is 0.
///
/// Koha: `opac-search.pl`, the `# no hits` branch.
#[must_use]
pub fn no_results_block(html: &str, read: &mut ContentsRead) -> Option<KohaContent> {
    if html.trim().is_empty() {
        return None;
    }
    let text = KohaContentText {
        lang: "default".to_owned(),
        title: String::new(),
        html: html.replace(KOHA_WORDS, SEARCHED_WORDS),
    };
    match said(&text, read) {
        Ok((title, text)) => Some(KohaContent {
            koha_id: 0,
            dates: ContentDates::Block(BlockPlace::OpacNoResults),
            title,
            text,
            translations: Vec::new(),
            audience: BlockPlace::OpacNoResults.audience(),
            branch: None,
            position: None,
            author: None,
        }),
        Err(why) => {
            let key = ("systempreferences".to_owned(), NO_RESULTS.to_owned(), why);
            *read.left.entry(key).or_default() += 1;
            None
        }
    }
}

/// The Koha id of the one page Koha keeps for who signed in or is in the library, which has
/// no row in `additional_contents`: past the largest number of that column.
pub const RESTRICTED_PAGE: u64 = 1 << 32;

/// Koha's restricted page, from `RestrictedPageTitle` and `RestrictedPageContent`, as a page
/// only for who signed in (docs/specs/opac/restricted-pages.md, item 10); `None` when it has no
/// text or cannot be kept, which `read` then counts. No list shows it, since Koha links it
/// nowhere, and without a title it takes `untitled`.
///
/// Koha: `opac/opac-restrictedpage.pl`
#[must_use]
pub fn restricted_page(
    page: &KohaRestrictedPage,
    untitled: &str,
    read: &mut ContentsRead,
) -> Option<KohaContent> {
    if page.html.trim().is_empty() {
        return None;
    }
    let title = Some(page.title.trim()).filter(|title| !title.is_empty());
    let text = KohaContentText {
        lang: "default".to_owned(),
        title: title.unwrap_or(untitled).to_owned(),
        html: page.html.clone(),
    };
    match said(&text, read) {
        Ok((title, text)) => Some(KohaContent {
            koha_id: RESTRICTED_PAGE,
            dates: ContentDates::Page {
                state: PageState::Published,
                first: None,
                last: None,
                links: PageLinks::default(),
                readers: PageReaders::SignedIn,
            },
            title,
            text,
            translations: Vec::new(),
            audience: ContentAudience::Opac,
            branch: None,
            position: None,
            author: None,
        }),
        Err(why) => {
            let name = "RestrictedPageContent".to_owned();
            let key = ("systempreferences".to_owned(), name, why);
            *read.left.entry(key).or_default() += 1;
            None
        }
    }
}

/// What Koha's preferences say of its restricted page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaRestrictedPage {
    /// `RestrictedPageTitle`.
    pub title: String,
    /// `RestrictedPageContent`, in HTML.
    pub html: String,
}

/// Gives each block without a position the next position of its place, in Koha's order
/// (its number, then the latest publication, then the earliest id), so the order Koha
/// shows survives without days; returns how many got one.
///
/// Koha: `Koha::AdditionalContents::search_for_display` (`ISNULL(number)`, `number`,
/// `published_on DESC`).
fn place_blocks(contents: &mut [KohaContent], rows: &[KohaContentRow]) -> usize {
    let published: BTreeMap<u64, Option<Date>> =
        rows.iter().map(|row| (row.id, row.published)).collect();
    let mut placed = 0;
    for place in BlockPlace::ALL {
        let in_place = |content: &KohaContent| content.dates == ContentDates::Block(place);
        let mut last = contents
            .iter()
            .filter(|content| in_place(content))
            .filter_map(|content| content.position)
            .map(Position::get)
            .max()
            .unwrap_or(0);
        let mut unplaced: Vec<&mut KohaContent> = contents
            .iter_mut()
            .filter(|content| in_place(content) && content.position.is_none())
            .collect();
        unplaced.sort_by(|a, b| {
            let day = |content: &KohaContent| published.get(&content.koha_id).copied().flatten();
            day(b).cmp(&day(a)).then(a.koha_id.cmp(&b.koha_id))
        });
        for content in unplaced {
            last = last.saturating_add(1).min(MAX_POSITION);
            content.position = Position::new(i64::from(last)).ok();
            placed += 1;
        }
    }
    placed
}

/// One row as a content, or why it does not come.
fn content(
    row: &KohaContentRow,
    language: &str,
    today: Date,
    branches: &BTreeSet<&str>,
    read: &mut ContentsRead,
) -> Result<KohaContent, ContentLeftover> {
    let (dates, audience) = kind(row, today)?;
    if row
        .branch
        .as_deref()
        .is_some_and(|code| !branches.contains(code))
    {
        return Err(ContentLeftover::UnknownBranch);
    }
    let own = language_of(language);
    let chosen = row
        .texts
        .iter()
        .find(|text| text.lang == language)
        .or_else(|| {
            let mut texts = row.texts.iter();
            texts.find(|text| own.is_some() && language_of(&text.lang) == own)
        })
        .or_else(|| row.texts.iter().find(|text| text.lang == "default"))
        .or_else(|| row.texts.first())
        .ok_or(ContentLeftover::NoText)?;
    let (title, text) = said(chosen, read)?;
    let mut translations = Vec::new();
    for other in &row.texts {
        if other.lang == chosen.lang {
            continue;
        }
        let known = language_of(&other.lang).filter(|spoken| {
            // One for the staff alone has only its main text (language.md, item 21).
            audience != ContentAudience::Staff
                && Some(*spoken) != own
                && Some(*spoken) != language_of(&chosen.lang)
                && translations
                    .iter()
                    .all(|kept: &KohaTranslation| kept.language != *spoken)
        });
        match known.map(|spoken| (spoken, said(other, read))) {
            Some((language, Ok((title, text)))) => translations.push(KohaTranslation {
                language,
                title,
                text,
            }),
            Some((_, Err(_))) | None => read.other_languages += 1,
        }
    }
    Ok(KohaContent {
        koha_id: row.id,
        dates,
        title,
        text,
        translations,
        audience,
        branch: row.branch.clone(),
        position: None,
        author: row.author.clone(),
    })
}

/// A localization's title and text, or why the Elzevir cannot keep it.
fn said(
    text: &KohaContentText,
    read: &mut ContentsRead,
) -> Result<(ContentTitle, KohaHtml), ContentLeftover> {
    let converted = html_to_markdown(&text.html);
    let longest: Vec<String> = converted
        .images
        .iter()
        .map(|_| LONGEST_IMAGE_URL.to_owned())
        .collect();
    match ContentText::new(&converted.markdown(&longest)) {
        Ok(_) => {}
        Err(crate::contents::ContentFieldError::TextTooLong) => {
            return Err(ContentLeftover::TextTooLong);
        }
        Err(_) => return Err(ContentLeftover::NoText),
    }
    let (title, untitled) = title(&text.title, &converted.plain)?;
    read.untitled += usize::from(untitled);
    read.images += converted.images.len();
    for (kind, count) in &converted.dropped {
        *read.dropped.entry(*kind).or_default() += count;
    }
    Ok((title, converted))
}

/// What a row becomes and where it shows, or why it does not come.
fn kind(
    row: &KohaContentRow,
    today: Date,
) -> Result<(ContentDates, ContentAudience), ContentLeftover> {
    match row.category.as_str() {
        "news" => {
            let audience = audience(row)?;
            let published = row.published.ok_or(ContentLeftover::NeverShown)?;
            let dates = ContentDates::news(published, row.expires)
                .map_err(|_| ContentLeftover::NeverShown)?;
            Ok((dates, audience))
        }
        "pages" => Ok((ContentDates::listed_page(), audience(row)?)),
        "html_customizations" => {
            let place = BlockPlace::from_koha(&row.location).ok_or(ContentLeftover::NoPlace)?;
            if !shown_on(row, today) {
                return Err(ContentLeftover::NotShownToday);
            }
            place
                .takes(row.branch.is_some())
                .map_err(|_| ContentLeftover::BranchBlock)?;
            Ok((ContentDates::Block(place), place.audience()))
        }
        _ => Err(ContentLeftover::Category),
    }
}

/// Whether Koha shows an HTML customization on `today`: published on or before it, and
/// not expired before it.
///
/// Koha: `Koha::AdditionalContents::get_public_query_search_params`
fn shown_on(row: &KohaContentRow, today: Date) -> bool {
    row.published.is_some_and(|published| published <= today)
        && row.expires.is_none_or(|expires| expires >= today)
}

/// Where a news item or page shows, or why it does not come.
fn audience(row: &KohaContentRow) -> Result<ContentAudience, ContentLeftover> {
    match row.location.as_str() {
        "staff_only" => Ok(ContentAudience::Staff),
        "opac_only" => Ok(ContentAudience::Opac),
        "staff_and_opac" => Ok(ContentAudience::Both),
        "slip" => Err(ContentLeftover::Slip),
        _ => Err(ContentLeftover::Location),
    }
}

/// Koha's title with control characters as spaces and cut to the longest the Elzevir
/// keeps, or the start of the text without one; and whether it came from the text.
fn title(koha: &str, plain: &str) -> Result<(ContentTitle, bool), ContentLeftover> {
    let clean = |text: &str, most: usize| -> String {
        text.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>()
            .trim()
            .chars()
            .take(most)
            .collect()
    };
    let own = clean(koha, MAX_TITLE_CHARS);
    if let Ok(title) = ContentTitle::new(&own) {
        return Ok((title, false));
    }
    ContentTitle::new(&clean(plain, UNTITLED_CHARS))
        .map(|title| (title, true))
        .map_err(|_| ContentLeftover::NoText)
}

#[cfg(test)]
mod tests;
