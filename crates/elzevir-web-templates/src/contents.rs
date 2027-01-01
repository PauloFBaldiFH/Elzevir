// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the news and pages (docs/specs/interface/news-and-pages.md,
//! item 8).

use askama::Template;

use crate::I18n;

/// One content in the staff list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentRow {
    /// Where its form opens.
    pub url: String,
    /// Where readers find a page, as a path; `None` for news and blocks
    /// (page-builder.md, item 8).
    pub address: Option<String>,
    /// Its title.
    pub title: String,
    /// Fluent key of its audience, or of a block's place.
    pub audience_key: &'static str,
    /// Its branch's name, or `None` for every branch.
    pub branch: Option<String>,
    /// Its position, if any.
    pub position: Option<u16>,
    /// When a news item or a page with a window is shown, as one phrase; empty
    /// otherwise.
    pub period: String,
    /// Fluent key of its status, and the class of its pill; `None` for a block.
    pub status: Option<(&'static str, &'static str)>,
    /// Fluent keys of where a page is linked: the home list, the footer links, or
    /// standalone; empty for news and blocks.
    pub links: Vec<&'static str>,
    /// Who changed it last, if that account still exists.
    pub author: Option<String>,
    /// The day it changed last, as shown.
    pub changed: String,
    /// Where it is seen: as the reader sees it, or its preview; `None` for a block.
    pub view: Option<String>,
    /// Where "Duplicate" posts; `None` for news and blocks.
    pub duplicate: Option<String>,
    /// The other languages it is written in (docs/specs/opac/language.md, item 19).
    pub languages: Vec<ContentLanguage>,
}

/// How a content stands in one language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageState {
    /// Its own text, in the library's language.
    Own,
    /// Not written: its own text is shown.
    Missing,
    /// Written.
    Written,
    /// Written before its own text last changed.
    Behind,
}

impl LanguageState {
    /// Fluent key of what the state says.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Own => "contents-language-own",
            Self::Missing => "contents-language-missing",
            Self::Written => "contents-language-written",
            Self::Behind => "contents-language-behind",
        }
    }

    /// Whether the text should be read over again.
    #[must_use]
    pub const fn is_behind(self) -> bool {
        matches!(self, Self::Behind)
    }
}

/// One language of a content, in its form and in the staff list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentLanguage {
    /// The tag, for `lang`.
    pub tag: &'static str,
    /// Its name in itself.
    pub name: &'static str,
    /// Where the text is written.
    pub url: String,
    /// How the content stands in it.
    pub state: LanguageState,
    /// Whether the form writes this one.
    pub current: bool,
}

/// The languages a content's form leads to (docs/specs/opac/language.md, item 16).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContentLanguages {
    /// The content's own first; empty when there is no other language.
    pub choices: Vec<ContentLanguage>,
    /// The content's own title, and its text as safe HTML, when the form writes another
    /// language; `None` on the content's own form.
    pub original: Option<(String, String)>,
}

impl ContentLanguages {
    /// The language the form writes, when it is not the content's own.
    #[must_use]
    pub fn other(&self) -> Option<&ContentLanguage> {
        self.original.as_ref()?;
        self.choices.iter().find(|language| language.current)
    }
}

/// The tabs of the staff list (page-builder.md, item 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentTab {
    /// The news.
    News,
    /// The pages.
    Pages,
    /// The site areas' entries.
    Areas,
}

impl ContentTab {
    /// Every tab, in the order they are shown.
    pub const ALL: [Self; 3] = [Self::News, Self::Pages, Self::Areas];

    /// Its name in the address (`?tab=`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::News => "news",
            Self::Pages => "pages",
            Self::Areas => "areas",
        }
    }

    /// The tab named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.as_str() == name)
    }

    /// Fluent key of its label.
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::News => "contents-news",
            Self::Pages => "contents-pages",
            Self::Areas => "contents-areas",
        }
    }

    /// Fluent key of what an empty tab says.
    #[must_use]
    pub const fn empty_key(self) -> &'static str {
        match self {
            Self::News => "contents-none-news",
            Self::Pages => "contents-none-pages",
            Self::Areas => "contents-none-areas",
        }
    }
}

/// `GET /equipe/conteudo`: one tab of the news, pages and site areas.
#[derive(Template)]
#[template(path = "staff_contents.html")]
pub struct StaffContents<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session, for "Duplicate".
    pub csrf: &'a str,
    /// Branches offered for calendar suggestions, empty without both permissions.
    pub closure_branches: Vec<ContentChoice>,
    /// The tab shown.
    pub tab: ContentTab,
    /// Its contents that pass the filter, in display order.
    pub rows: Vec<ContentRow>,
    /// How many contents the tab has before the filter.
    pub total: usize,
    /// The title words typed in the filter.
    pub words: String,
    /// Whether expired news or pages are shown.
    pub show_expired: bool,
    /// What the last change did, as shown.
    pub notice: Option<String>,
}

/// A value of a `<select>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentChoice {
    /// The value sent.
    pub value: String,
    /// What the person reads.
    pub label: String,
    /// Whether it is chosen.
    pub selected: bool,
}

/// The form of a new or a stored content.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one independent box or answer of the form"
)]
#[derive(Template)]
#[template(path = "staff_content_form.html")]
pub struct StaffContentForm<'a> {
    /// Guard the initial suggestion against an accidental Enter in a field.
    pub closure_confirmation: Option<String>,
    /// Interface texts.
    pub t: &'a I18n,
    /// The texts the editor's script fills in, with `{number}`, `{type}`, `{position}`
    /// and `{count}` where it puts its values (page-builder.md, items 20 and 21).
    pub editor: EditorTexts,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// `news`, `page` or `block`.
    pub kind: &'static str,
    /// Fluent key of the page's title.
    pub heading_key: &'static str,
    /// Where the form posts.
    pub action: String,
    /// Where the remove button posts; `None` for a new content.
    pub remove: Option<String>,
    /// The languages it may be written in, and the one this form writes.
    pub languages: ContentLanguages,
    /// The version edited; 0 for a new content.
    pub row_version: i64,
    /// The title, as stored or typed.
    pub title: String,
    /// The Markdown text, as stored or typed.
    pub text: String,
    /// A page's address name, as stored or typed; empty makes it from the title
    /// (page-builder.md, item 1).
    pub slug: String,
    /// Where the page's address starts: `/page/`, or `/equipe/pagina/` for a staff page.
    pub address_prefix: &'static str,
    /// The audiences, one chosen; for news and pages.
    pub audiences: Vec<ContentChoice>,
    /// The places, one chosen; for blocks.
    pub places: Vec<ContentChoice>,
    /// Every branch, then each branch; one chosen.
    pub branches: Vec<ContentChoice>,
    /// The position, as stored or typed.
    pub position: String,
    /// The publication day (`YYYY-MM-DD`) of a news item, or a page's first day; a
    /// page's may be empty.
    pub published: String,
    /// The expiry day (`YYYY-MM-DD`) of a news item, or a page's last day; may be empty.
    pub expires: String,
    /// What a page's form offers for its state (page-builder.md, item 3); `None` for
    /// news and blocks.
    pub page_state: Option<PageStateForm>,
    /// Whether a page is ticked for its home's list.
    pub on_home: bool,
    /// Whether a page is ticked for the footer links.
    pub in_footer: bool,
    /// Whether only who signed in reads the page on the OPAC.
    pub restricted: bool,
    /// How the page reaches readers, as sentences (page-builder.md, item 9); empty for
    /// news and blocks.
    pub reach: Vec<String>,
    /// Why the last change was refused, as shown.
    pub refused: Option<String>,
    /// What the last change did, as shown ("Duplicate", page-builder.md, item 8).
    pub notice: Option<String>,
    /// `markdown` or `blocks` (page-builder.md, item 10).
    pub format: &'static str,
    /// A page's blocks, in order; empty in Markdown.
    pub blocks: Vec<BlockForm>,
    /// The types "Add block" offers.
    pub block_types: Vec<ContentChoice>,
    /// The types the editor's "Add block" menu offers, each with what it is for
    /// (page-builder.md, item 22).
    pub block_kinds: Vec<BlockKind>,
    /// One empty block of each type, numbered 0, which the editor's script copies.
    pub new_blocks: Vec<BlockForm>,
    /// Whether "Convert to blocks" is offered: a page in Markdown (page-builder.md,
    /// item 17).
    pub can_convert: bool,
    /// A stored page's earlier versions, newest first (page-builder.md, item 35); empty
    /// for news, blocks and a new page.
    pub history: Vec<VersionLine>,
    /// The history's heading, with how many versions it holds.
    pub history_title: String,
}

/// One earlier version of a page, as its form lists it (page-builder.md, item 35).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionLine {
    /// When it was saved, as shown: day and time in the library's time zone.
    pub saved: String,
    /// The login of who wrote it, if that account still exists.
    pub author: Option<String>,
    /// Where it is viewed as readers would see it.
    pub view: String,
    /// Where the form opens with it, to be saved as usual.
    pub restore: String,
}

/// One block in the editor without scripts (page-builder.md, item 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockForm {
    /// Its number, from 1.
    pub number: usize,
    /// Its type's name in the form.
    pub kind: &'static str,
    /// Its heading, as shown: "Block 2: Text".
    pub heading: String,
    /// Its type's name, as shown: "Text".
    pub type_name: String,
    /// Its drag handle's name for screen readers: "Drag Block 2: Text".
    pub drag_label: String,
    /// The Markdown of a Text block, as typed.
    pub text: String,
    /// The title of a Hero, as typed.
    pub title: String,
    /// The subtitle of a Hero, as typed.
    pub subtitle: String,
    /// The tones a Hero offers, the typed one chosen.
    pub tones: Vec<ContentChoice>,
    /// The heights a Hero offers, the typed one chosen.
    pub heights: Vec<ContentChoice>,
    /// The background image's address of a Hero, as typed.
    pub image: String,
    /// The image focuses a Hero offers, the typed one chosen.
    pub focuses: Vec<ContentChoice>,
    /// The heading of a Links block, as typed.
    pub links_heading: String,
    /// The styles a Links block offers, the typed one chosen.
    pub styles: Vec<ContentChoice>,
    /// The button slots of a Hero.
    pub buttons: Vec<ButtonForm>,
    /// The ratios a Columns block offers, the typed one chosen.
    pub ratios: Vec<ContentChoice>,
    /// The two cells of a Columns block.
    pub cells: Vec<CellForm>,
    /// The sources a Showcase offers, its own chosen (page-builder.md, item 33).
    pub sources: Vec<ContentChoice>,
    /// What a page does not show of an HTML block and why (page-builder.md, item 38).
    pub left_out: Vec<String>,
    /// The count of titles of a Showcase, as typed.
    pub count: String,
}

/// One cell of a Columns block in the editor (page-builder.md, item 30).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellForm {
    /// Its number in the block: 1 left, 2 right.
    pub number: usize,
    /// Its legend, as shown: "Left cell".
    pub legend: String,
    /// What it holds, text or image, the typed one chosen.
    pub kinds: Vec<ContentChoice>,
    /// Whether it holds an image, so the form shows the image's fields first.
    pub is_image: bool,
    /// The Markdown text, as typed.
    pub text: String,
    /// The image's address, as typed.
    pub image: String,
    /// The image's description, as typed.
    pub description: String,
    /// The image's caption, as typed.
    pub caption: String,
}

/// One button slot of a block in the editor (page-builder.md, item 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ButtonForm {
    /// Its number in the block, from 1.
    pub number: usize,
    /// Its legend, as shown: "Button 2".
    pub legend: String,
    /// Its label, as typed.
    pub label: String,
    /// The destination kinds, the typed one chosen.
    pub kinds: Vec<ContentChoice>,
    /// The pages it may go to, the typed one chosen, after a "no page" choice.
    pub pages: Vec<ContentChoice>,
    /// The words, path or address typed.
    pub text: String,
    /// The description of a Links item, as typed.
    pub description: String,
    /// What a card shows: "Written card" first, then each branch's contact, the typed
    /// one chosen.
    pub branches: Vec<ContentChoice>,
    /// The title of a card, as typed.
    pub title: String,
    /// The Markdown text of a card, as typed.
    pub body: String,
    /// The icons a Links item or a card offers, after "no icon", the typed one chosen.
    pub icons: Vec<ContentChoice>,
    /// Whether it opens in a new tab.
    pub new_tab: bool,
    /// Why readers would not see it now, for a page they cannot open: "destination
    /// unavailable".
    pub unavailable: Option<String>,
}

/// The texts the page editor's script shows, each with the places it fills.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorTexts {
    /// A block's heading: "Block {number}: {type}".
    pub label: String,
    /// A move announced: "{type} moved to position {position} of {count}."
    pub moved: String,
    /// A removal announced: "{type} removed."
    pub removed: String,
    /// A drag handle's name: "Drag {block}".
    pub drag: String,
    /// An addition announced: "{type} added at position {position} of {count}."
    pub added: String,
    /// Most blocks of a document.
    pub max: usize,
    /// The block open when the form is drawn, from 1.
    pub open: usize,
}

/// A block type in the editor's "Add block" menu: its name, which also names its icon
/// `block-{value}`, and one line on what it is for (page-builder.md, item 22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockKind {
    /// The type's name in the form, such as `hero`.
    pub value: &'static str,
    /// The type's name for people.
    pub label: String,
    /// What the type is for, in one line.
    pub about: String,
}

/// A page's state in its form (page-builder.md, item 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageStateForm {
    /// A new page or a draft: "Save draft" and "Publish".
    Draft,
    /// A published page: "Save", and "Return to draft", which posts here.
    Published {
        /// Where "Return to draft" posts.
        unpublish: String,
    },
}

/// The text as the reader will see it, for the form's preview.
#[derive(Template)]
#[template(path = "content_preview.html")]
pub struct ContentPreview<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The title, as typed.
    pub title: String,
    /// The text turned into safe HTML by [`crate::markdown_html`], or its blocks drawn.
    pub html: String,
    /// Whether the text draws the first-level heading itself (page-builder.md, item 15).
    pub own_heading: bool,
}

/// The live preview's own page, drawn in a frame beside the block editor with the
/// reader's styles and the library's accent (page-builder.md, item 24). The editor's
/// script fills it with [`ContentPreview`] and sets its theme.
#[derive(Template)]
#[template(path = "content_preview_frame.html")]
pub struct ContentPreviewFrame<'a> {
    /// Interface texts.
    pub t: &'a I18n,
}

/// One news item on a home's board (spec, items 11 and 15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsCard {
    /// Its title.
    pub title: String,
    /// Its first words as plain text.
    pub excerpt: String,
    /// Its publication day, as shown.
    pub day: String,
    /// Where it is read whole.
    pub read: String,
    /// Where it is edited; `None` without the news and pages permission.
    pub edit: Option<String>,
    /// Its colour class.
    pub color: &'static str,
    /// The language of its words, when it is not the page's (docs/specs/opac/language.md,
    /// item 18).
    pub lang: Option<&'static str>,
}

/// A link to a page, under a home's board (spec, items 14 and 15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageLink {
    /// The page's title.
    pub title: String,
    /// Where it is read.
    pub url: String,
    /// The language of its words, when it is not the page's (docs/specs/opac/language.md,
    /// item 18).
    pub lang: Option<&'static str>,
}

/// A page the OPAC search found, in the "Library pages" box above the results
/// (docs/specs/interface/page-builder.md, item 34).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundPage {
    /// The page's title.
    pub title: String,
    /// Where it is read.
    pub url: String,
    /// The start of what readers see in it, as plain text.
    pub excerpt: String,
    /// The language of its words, when it is not the page's (docs/specs/opac/language.md,
    /// item 18).
    pub lang: Option<&'static str>,
}

/// A news item or a page, read whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadContent {
    /// Its title.
    pub title: String,
    /// Where it is read on its own.
    pub url: String,
    /// The publication day of a news item, as shown; `None` for a page.
    pub day: Option<String>,
    /// Its text as safe HTML.
    pub html: String,
    /// Whether the text draws the first-level heading itself, as a page that opens with
    /// a Hero does (page-builder.md, item 15).
    pub own_heading: bool,
    /// The language of its words, when it is not the page's (docs/specs/opac/language.md,
    /// item 18).
    pub lang: Option<&'static str>,
    /// Where it is edited; `None` on the OPAC and without the permission.
    pub edit: Option<String>,
}

/// A block of a page as drawn (page-builder.md, item 16): every value is already safe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawnBlock {
    /// A Markdown text, as safe HTML.
    Text {
        /// The text as safe HTML.
        html: String,
    },
    /// Links (page-builder.md, item 27); a block whose items the reader may not follow
    /// is not drawn.
    Links {
        /// Its heading; empty for none.
        heading: String,
        /// Its style's class, such as `pb-links-tiles`.
        style: &'static str,
        /// The items the reader may follow.
        items: Vec<DrawnLink>,
    },
    /// Information cards (page-builder.md, item 28).
    Cards {
        /// Its heading; empty for none.
        heading: String,
        /// The cards.
        cards: Vec<DrawnCard>,
    },
    /// Two cells side by side (page-builder.md, item 30).
    Columns {
        /// Its ratio's class, such as `pb-ratio-wide-left`.
        ratio: &'static str,
        /// The left and right cells.
        cells: Vec<DrawnCell>,
    },
    /// A strip of covers (page-builder.md, item 33); a Showcase with no title is drawn
    /// only in the preview, with its note.
    Showcase {
        /// Its heading.
        heading: String,
        /// Its covers, in order.
        covers: Vec<crate::CarouselCover>,
        /// "No titles to show", in the preview of a Showcase with none.
        empty: Option<String>,
        /// The address and label of "See all", which opens the source.
        see_all: Option<(String, String)>,
        /// The texts of its buttons and role.
        texts: ShowcaseTexts,
    },
    /// A piece of HTML of the library (page-builder.md, item 38).
    Html {
        /// What of it is shown, cleaned.
        html: String,
        /// What is not shown and why, in the preview.
        left_out: Vec<String>,
        /// The heading of what is not shown.
        left_out_title: String,
    },
    /// A banner (page-builder.md, item 15).
    Hero {
        /// Whether it opens the page, so its title is the page's first-level heading.
        first: bool,
        /// Its title.
        title: String,
        /// Its subtitle; empty for none.
        subtitle: String,
        /// Its classes of tone and height, such as `pb-tone-accent pb-height-tall`, and
        /// `pb-has-image` with a background image.
        classes: String,
        /// Its background image's address and the class of its focus, such as
        /// `pb-focus-top`.
        image: Option<(String, &'static str)>,
        /// The buttons a reader may follow, the main one first.
        buttons: Vec<DrawnButton>,
    },
}

/// The texts of a Showcase's controls, which its script shows (page-builder.md, item 33).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShowcaseTexts {
    /// What the strip is, for screen readers.
    pub role: String,
    /// The label of the button to the previous cover.
    pub previous: String,
    /// The label of the button to the next cover.
    pub next: String,
}

/// A cell of a Columns block as drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawnCell {
    /// A Markdown text, as safe HTML.
    Text {
        /// The text as safe HTML.
        html: String,
    },
    /// An image with its text alternative and caption.
    Image {
        /// Its address on the server.
        src: String,
        /// Its description.
        alt: String,
        /// Its caption; empty for none.
        caption: String,
    },
}

/// A Links item as drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawnLink {
    /// Its label, address and how it opens.
    pub button: DrawnButton,
    /// Its description; empty for none.
    pub description: String,
    /// Its icon's symbol in `elzevir-icons.svg`, if any.
    pub icon: Option<&'static str>,
}

/// A card as drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawnCard {
    /// Its icon's symbol in `elzevir-icons.svg`, if any.
    pub icon: Option<&'static str>,
    /// Its title.
    pub title: String,
    /// Its text as safe HTML; empty for none.
    pub html: String,
    /// Its link, if it has one the reader may follow.
    pub link: Option<DrawnButton>,
    /// The lines of a branch's contact card; empty for a written card.
    pub contact: Vec<DrawnContact>,
}

/// One line of a branch's contact card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawnContact {
    /// What it is, for screen readers: "Phone".
    pub label: String,
    /// Its icon's symbol in `elzevir-icons.svg`.
    pub icon: &'static str,
    /// The text as the branch registry has it.
    pub text: String,
    /// Where it leads (`tel:`, `mailto:` or the website), when that is safe.
    pub href: Option<String>,
}

/// A button as drawn: every value is already checked and is escaped when drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawnButton {
    /// Its label.
    pub label: String,
    /// Where it goes.
    pub href: String,
    /// Whether it opens in a new tab.
    pub new_tab: bool,
    /// Whether it leaves the site.
    pub outside: bool,
    /// What screen readers hear after the label, such as "(opens in a new tab)"; empty
    /// for none.
    pub note: String,
}

/// A page's blocks in order, as one piece of HTML.
#[derive(Template)]
#[template(path = "page_blocks.html")]
pub struct PageBlocks {
    /// The blocks, in order.
    pub blocks: Vec<DrawnBlock>,
}

/// `GET /news/{id}` and `GET /page/{id}`: one news item or page on the OPAC.
#[derive(Template)]
#[template(path = "opac_content.html")]
pub struct OpacContentPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What is read.
    pub content: ReadContent,
}

/// `GET /news`: every published news item the reader may see.
#[derive(Template)]
#[template(path = "opac_news.html")]
pub struct OpacNewsList<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The news, in display order.
    pub news: Vec<ReadContent>,
    /// The branches whose news the visitor may choose; empty where there is no choice
    /// (docs/specs/opac/branches.md, item 13).
    pub branches: Vec<NewsBranch>,
}

/// A branch whose news may be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsBranch {
    /// The branch.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether its news show now.
    pub chosen: bool,
}

/// `GET /equipe/noticia/{id}` and `GET /equipe/pagina/{id}`: one news item or page.
#[derive(Template)]
#[template(path = "staff_content.html")]
pub struct StaffContentPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What is read.
    pub content: ReadContent,
    /// Why readers do not see it, on an editor's preview (page-builder.md, item 8).
    pub preview: Option<String>,
}
