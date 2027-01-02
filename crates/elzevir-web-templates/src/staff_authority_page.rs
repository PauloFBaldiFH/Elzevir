// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of an authority, and the one that makes an authority
//! (docs/specs/catalog/authorities.md, items 105 to 111).

use askama::Template;

use crate::I18n;

/// The page: of a new authority, or of a stored one.
#[derive(Template)]
#[template(path = "staff_authority_page.html")]
pub struct AuthorityPageView<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Where the form is sent.
    pub action: String,
    /// The title: what the page does, or the authority's name.
    pub title: String,
    /// The name, as typed.
    pub heading: String,
    /// What a stored authority adds; `None` while one is being made.
    pub stored: Option<StoredAuthorityView>,
    /// The classes to choose from, for a new one.
    pub classes: Vec<AuthorityClassOption>,
    /// The thesaurus typed, for a new one.
    pub thesaurus: String,
    /// The variant forms.
    pub variants: AuthorityTextField,
    /// The notes.
    pub notes: Vec<AuthorityTextField>,
    /// The facts, none for a class that has none.
    pub facts: Vec<AuthorityTextField>,
    /// What was refused, above the form.
    pub refused: Option<AuthorityRefusedView>,
    /// What was refused of the name.
    pub heading_error: Option<String>,
    /// Whether the last save was stored.
    pub saved: bool,
}

/// What only a stored authority shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAuthorityView {
    /// Symbol of its class in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// Its class, and the thesaurus of a subject.
    pub class: String,
    /// The version the form sends back.
    pub version: i64,
    /// How many Works use it, in words.
    pub works: String,
    /// The catalog filtered by it, when some Work does.
    pub catalog: Option<String>,
    /// Whether the name is corrected here: only while no Work names it.
    pub renames: bool,
    /// Its History.
    pub history: String,
    /// What its imported record says, by kind; empty without a record.
    pub record: Vec<RecordLines>,
    /// Its relations with other authorities.
    pub relations: AuthorityRelationsView,
}

/// One kind of thing the imported record says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordLines {
    /// Its name.
    pub label: String,
    /// Each thing.
    pub lines: Vec<String>,
}

/// A class of authority to choose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityClassOption {
    /// How the form names it.
    pub value: &'static str,
    /// Its name.
    pub label: String,
    /// Whether it is the one chosen.
    pub chosen: bool,
}

/// A field with one thing on each line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityTextField {
    /// How the form names it.
    pub name: &'static str,
    /// Its label.
    pub label: String,
    /// What to write there.
    pub hint: Option<String>,
    /// The lines.
    pub value: String,
    /// How tall it is.
    pub rows: usize,
    /// What was refused of it.
    pub error: Option<String>,
}

/// Why nothing was saved, and the authority that stands in the way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityRefusedView {
    /// The reason.
    pub text: String,
    /// The page of the other authority.
    pub other: Option<String>,
}

impl AuthorityPageView<'_> {
    /// Whether the name of the stored authority is corrected here.
    fn renames(&self) -> bool {
        self.stored.as_ref().is_some_and(|stored| stored.renames)
    }
}

/// The relations of a stored authority (docs/specs/catalog/authorities.md, items 118 to
/// 121).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuthorityRelationsView {
    /// Where its forms are sent.
    pub action: String,
    /// The relations there are, by kind.
    pub groups: Vec<AuthorityRelationGroup>,
    /// The kinds to choose from.
    pub kinds: Vec<AuthorityClassOption>,
    /// The name typed.
    pub name: String,
    /// The authorities with that name, when there is more than one.
    pub choices: Vec<AuthorityRelationChoice>,
    /// Why nothing was written.
    pub refused: Option<String>,
    /// Where to make the authority no one has the name of.
    pub make: Option<String>,
}

/// The relations of one kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityRelationGroup {
    /// What the others are to the authority.
    pub label: String,
    /// How the form names the kind.
    pub kind: &'static str,
    /// The others.
    pub rows: Vec<AuthorityRelationRow>,
}

/// One relation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityRelationRow {
    /// The heading of the other.
    pub heading: String,
    /// Its page.
    pub href: String,
    /// How the form names it, when the library wrote the relation and may remove it.
    pub key: Option<String>,
    /// What the button that removes it says to who does not see the row.
    pub remove: String,
}

/// An authority to choose for the name typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityRelationChoice {
    /// How the form names it.
    pub key: String,
    /// Its heading, class and thesaurus.
    pub label: String,
}
