// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's news and pages for the switch: `additional_contents` and its localizations
//! (docs/specs/interface/news-and-pages.md, items 20 to 24).

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{HtmlDropped, KohaHtml, KohaPlan, date, html_to_markdown, text};
use crate::contents::{
    ContentAudience, ContentDates, ContentText, ContentTitle, MAX_POSITION, MAX_TITLE_CHARS,
    Position,
};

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
    /// `html_customizations`: the appearance's (part e).
    Appearance,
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
    /// Where it shows.
    pub audience: ContentAudience,
    /// Its branch's Koha code; `None` is every branch.
    pub branch: Option<String>,
    /// Its position.
    pub position: Option<Position>,
    /// The login of its author's staff account.
    pub author: Option<String>,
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
    /// Contents an earlier switch brought, replaced.
    pub replaced: usize,
    /// Images kept now.
    pub images_added: usize,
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
    /// Localizations not kept, since one text comes per content (item 21).
    pub other_languages: usize,
    /// What the HTML lost, by kind (item 22).
    pub dropped: BTreeMap<HtmlDropped, usize>,
    /// Images written into the HTML, for the server to keep.
    pub images: usize,
    /// Rows that took their title from their text.
    pub untitled: usize,
    /// Rows whose position is not Koha's number, moved to keep Koha's order (item 20).
    pub positions_moved: usize,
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
    /// The news and pages that come, with their texts in `language` when Koha has one
    /// (item 21), and what was left out.
    #[must_use]
    pub fn contents_batch(&self, language: &str) -> (KohaContentsBatch, ContentsRead) {
        let mut read = ContentsRead::default();
        let branches: BTreeSet<&str> = self
            .branches
            .iter()
            .map(|branch| branch.code.as_str())
            .collect();
        let mut kept = Vec::new();
        for row in &self.contents {
            match content(row, language, &branches, &mut read) {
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
        (KohaContentsBatch { contents }, read)
    }
}

/// One row as a content, or why it does not come.
fn content(
    row: &KohaContentRow,
    language: &str,
    branches: &BTreeSet<&str>,
    read: &mut ContentsRead,
) -> Result<KohaContent, ContentLeftover> {
    let audience = audience(row)?;
    let dates = match row.category.as_str() {
        "news" => {
            let published = row.published.ok_or(ContentLeftover::NeverShown)?;
            ContentDates::news(published, row.expires).map_err(|_| ContentLeftover::NeverShown)?
        }
        _ => ContentDates::Page,
    };
    if row
        .branch
        .as_deref()
        .is_some_and(|code| !branches.contains(code))
    {
        return Err(ContentLeftover::UnknownBranch);
    }
    let chosen = row
        .texts
        .iter()
        .find(|text| text.lang == language)
        .or_else(|| row.texts.iter().find(|text| text.lang == "default"))
        .or_else(|| row.texts.first())
        .ok_or(ContentLeftover::NoText)?;
    let converted = html_to_markdown(&chosen.html);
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
    let (title, untitled) = title(&chosen.title, &converted.plain)?;
    read.untitled += usize::from(untitled);
    read.other_languages += row.texts.len().saturating_sub(1);
    read.images += converted.images.len();
    for (kind, count) in &converted.dropped {
        *read.dropped.entry(*kind).or_default() += count;
    }
    Ok(KohaContent {
        koha_id: row.id,
        dates,
        title,
        text: converted,
        audience,
        branch: row.branch.clone(),
        position: None,
        author: row.author.clone(),
    })
}

/// Where a row shows, or why it does not come.
fn audience(row: &KohaContentRow) -> Result<ContentAudience, ContentLeftover> {
    match row.category.as_str() {
        "news" | "pages" => {}
        "html_customizations" => return Err(ContentLeftover::Appearance),
        _ => return Err(ContentLeftover::Category),
    }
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
