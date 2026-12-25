// SPDX-License-Identifier: GPL-3.0-or-later
//! The sets offered for harvest, under Administration (docs/specs/opac/oai-pmh.md,
//! item 11i).

use askama::Template;

use crate::I18n;

/// A set as the list shows it.
pub struct HarvestSetRow {
    /// The address of its page.
    pub url: String,
    /// Its name.
    pub name: String,
    /// Its `setSpec`.
    pub spec: String,
    /// What is in it, in words.
    pub source: String,
    /// Where the portal shows its records.
    pub found: String,
    /// How many it has now, in words.
    pub count: Option<String>,
    /// Whether the portal no longer reads its search, so it stopped following the catalog.
    pub stopped: bool,
}

/// The choice of sending the Items with the records (item 15a).
pub struct HarvestItemsView {
    /// The version of the settings the form edits.
    pub row_version: i64,
    /// Whether they go out now.
    pub on: bool,
    /// How many records it is about, in words.
    pub records: String,
    /// The last change, in words.
    pub last: Option<String>,
}

/// `GET /equipe/admin/coleta`.
#[derive(Template)]
#[template(path = "staff_harvest_sets.html")]
pub struct HarvestSetsPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The choice of sending the Items.
    pub items: Option<HarvestItemsView>,
    /// The address harvesters ask, when the library answers them.
    pub address: Option<&'a str>,
    /// How many sets there are, in words.
    pub total: String,
    /// The sets, by `setSpec`.
    pub rows: Vec<HarvestSetRow>,
    /// What the last command did, and whether it was refused.
    pub notice: Option<(String, bool)>,
}

/// One thing a set may be made of.
pub struct HarvestSource {
    /// The search, as the portal's address carries it.
    pub value: String,
    /// Its name.
    pub label: String,
    /// Whether it is the one of this set.
    pub chosen: bool,
}

/// The things of one kind, such as the branches.
pub struct HarvestSources {
    /// The kind.
    pub name: String,
    /// The things.
    pub options: Vec<HarvestSource>,
}

/// A field of the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HarvestSetField {
    /// The name.
    Name,
    /// The `setSpec`.
    Spec,
    /// The description.
    Description,
    /// The search.
    Search,
}

/// `GET /equipe/admin/coleta/novo` and `GET /equipe/admin/coleta/{id}`.
#[derive(Template)]
#[template(path = "staff_harvest_set.html")]
pub struct HarvestSetPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The title.
    pub heading: String,
    /// Where the form is sent.
    pub action: String,
    /// The version the form edits; `None` for a new set.
    pub row_version: Option<i64>,
    /// The name typed.
    pub name: String,
    /// The `setSpec` typed.
    pub spec: String,
    /// The description typed.
    pub description: String,
    /// What a set may be made of.
    pub sources: Vec<HarvestSources>,
    /// The search typed, when it is none of `sources`.
    pub other: String,
    /// Whether the form holds what was not saved.
    pub unsaved: bool,
    /// How many records the search finds, and where the portal shows them.
    pub preview: Option<(String, String)>,
    /// Why it was refused, and the field to correct.
    pub refused: Option<(String, Option<HarvestSetField>)>,
    /// Whether another person changed the set meanwhile.
    pub conflict: bool,
}

impl HarvestSetPage<'_> {
    fn wrong(&self, field: HarvestSetField) -> bool {
        matches!(&self.refused, Some((_, Some(wrong))) if *wrong == field)
    }

    fn wrong_name(&self) -> bool {
        self.wrong(HarvestSetField::Name)
    }

    fn wrong_spec(&self) -> bool {
        self.wrong(HarvestSetField::Spec)
    }

    fn wrong_description(&self) -> bool {
        self.wrong(HarvestSetField::Description)
    }

    fn wrong_search(&self) -> bool {
        self.wrong(HarvestSetField::Search)
    }

    /// Whether the refusal takes the focus itself, for want of a field to correct.
    fn refusal_focused(&self) -> bool {
        matches!(self.refused, Some((_, None)))
    }

    /// Whether nothing above the form takes the focus of a new set's name.
    fn starts_at_name(&self) -> bool {
        self.wrong_name()
            || self.row_version.is_none() && self.refused.is_none() && self.preview.is_none()
    }
}
