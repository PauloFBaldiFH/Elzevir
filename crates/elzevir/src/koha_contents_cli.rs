// SPDX-License-Identifier: GPL-3.0-or-later
//! The news, pages and home page blocks of `migrate-koha` and `switch-from-koha`: Koha's
//! `additional_contents` (docs/specs/interface/news-and-pages.md, items 20 to 24, and
//! appearance.md, item 13).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::contents::{ContentCommand, ContentOutput};
use elzevir_app::koha_migration::{
    ContentLeftover, ContentsRead, HtmlDropped, KohaContentsMigrated, KohaPlan, no_results_block,
    restricted_page,
};
use elzevir_app::koha_prefs::PrefsReport;
use elzevir_domain::language::Language;
use elzevir_store::ElzevirStore;

/// The language of the texts kept: `--lang`, or the system's as for `elzevir init`
/// (item 21).
pub(crate) fn language(lang: Option<&str>) -> Result<&str, String> {
    match crate::first_use::language(lang) {
        language @ ("en" | "pt-BR") => Ok(language),
        _ => Err("--lang must be en or pt-BR".to_owned()),
    }
}

/// The library's language, whose texts and patrons follow it (docs/specs/opac/language.md,
/// items 25 to 27); `lang` is one [`language`] accepts.
pub(crate) fn library(lang: &str) -> Language {
    Language::from_tag(lang).unwrap_or(Language::English)
}

/// The news, pages and blocks, in one command, with their texts in `language`; `today`
/// is the library's day, which decides the blocks Koha shows. `preferences` is what Koha's
/// preferences say, when they were read: the text of a search that found nothing
/// (docs/specs/opac/searches-without-result.md, item 26) and the page only for who signed in
/// (docs/specs/opac/restricted-pages.md, item 10).
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
    language: &str,
    today: jiff::civil::Date,
    preferences: Option<&PrefsReport>,
) -> Result<(KohaContentsMigrated, ContentsRead), String> {
    let (mut batch, mut read) = plan.contents_batch(language, today);
    if let Some(preferences) = preferences {
        let no_results = preferences.no_results.as_deref();
        batch
            .contents
            .extend(no_results.and_then(|html| no_results_block(html, &mut read)));
        let untitled = match library(language) {
            Language::Portuguese => "Página restrita",
            Language::English => "Restricted page",
        };
        let page = preferences.restricted_page.as_ref();
        batch
            .contents
            .extend(page.and_then(|page| restricted_page(page, untitled, &mut read)));
    }
    let answer = store
        .submit(WriteCommand::Content(ContentCommand::MigrateKoha {
            batch: Box::new(batch),
            at: jiff::Timestamp::now(),
        }))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::Content(ContentOutput::KohaMigrated(done)) = answer else {
        return Err("unexpected answer from the store".to_owned());
    };
    Ok((done, read))
}

fn reason(why: ContentLeftover) -> &'static str {
    match why {
        ContentLeftover::NoPlace => "no place in Elzevir yet",
        ContentLeftover::NotShownToday => "a block Koha does not show today",
        ContentLeftover::BranchBlock => {
            "a branch's block where Elzevir shows only blocks for every branch"
        }
        ContentLeftover::Slip => "printed on the checkout slip, not kept",
        ContentLeftover::Location => "a location of news and pages the Elzevir does not have",
        ContentLeftover::Category => "a category the Elzevir does not have",
        ContentLeftover::NeverShown => "a news item Koha never shows",
        ContentLeftover::UnknownBranch => "a branch that did not come",
        ContentLeftover::NoText => "no text",
        ContentLeftover::TextTooLong => "a text longer than 200,000 characters",
    }
}

fn dropped(kind: HtmlDropped) -> &'static str {
    match kind {
        HtmlDropped::Script => "scripts",
        HtmlDropped::Style => "style sheets",
        HtmlDropped::Frame => "frames",
        HtmlDropped::Object => "embedded objects",
        HtmlDropped::Form => "forms",
        HtmlDropped::Other => "other markup (svg, math, template)",
        HtmlDropped::EventAttribute => "elements with event attributes",
        HtmlDropped::StyleAttribute => "elements with their own style",
        HtmlDropped::Link => "links to other addresses, kept as text",
        HtmlDropped::Image => "images not kept, their description left",
    }
}

/// The report: counts and Koha's categories and locations only, never a text
/// (item 22).
pub(crate) fn report(done: &KohaContentsMigrated, read: &ContentsRead) -> String {
    let mut text = format!(
        "news and pages: {} news, {} pages and {} home page blocks migrated, {} from an \
         earlier switch replaced; {} images kept, {} already kept; {} titled from their \
         text; {} positions moved to keep Koha's order; {} blocks given a position to keep \
         Koha's order; {} texts in other languages brought, {} left out; {} without their author's \
         staff account\n",
        done.news,
        done.pages,
        done.blocks,
        done.replaced,
        done.images_added,
        done.images_known,
        read.untitled,
        read.positions_moved,
        read.blocks_placed,
        done.translations,
        read.other_languages,
        done.without_author,
    );
    for ((category, location, why), count) in &read.left {
        // Writing to a String cannot fail.
        writeln!(
            text,
            "news and pages left out: {count} of {category} at {location}: {}",
            reason(*why)
        )
        .unwrap_or_default();
    }
    if !read.dropped.is_empty() {
        let parts: Vec<String> = read
            .dropped
            .iter()
            .map(|(kind, count)| format!("{count} {}", dropped(*kind)))
            .collect();
        writeln!(text, "news and pages HTML dropped: {}", parts.join(", ")).unwrap_or_default();
    }
    text
}
