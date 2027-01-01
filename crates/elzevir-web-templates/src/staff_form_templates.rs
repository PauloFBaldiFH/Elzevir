// SPDX-License-Identifier: GPL-3.0-or-later
//! The record templates, under Administration
//! (docs/specs/catalog/record-templates.md, items 13 to 15).

use askama::Template;

use crate::I18n;

/// A template of the list.
pub struct FormTemplateRow {
    /// Its number, for the buttons.
    pub id: i64,
    /// The version shown.
    pub row_version: i64,
    /// Its page.
    pub url: String,
    /// Its name.
    pub name: String,
    /// The records it opens for, in words.
    pub uses: String,
    /// Whether it is on.
    pub on: bool,
}

/// `GET /equipe/admin/modelos-de-cadastro`.
#[derive(Template)]
#[template(path = "staff_form_templates.html")]
pub struct FormTemplatesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// How many there are, in words.
    pub total: String,
    /// The templates, in the library's order.
    pub rows: Vec<FormTemplateRow>,
    /// The templates that are on for the same records, one line for each kind.
    pub clashes: Vec<String>,
    /// What the last command did, or why it was refused.
    pub notice: Option<(String, bool)>,
    /// The name typed for a new template, when it was refused.
    pub typed: String,
    /// The button pressed last, such as `sobe/3`, which keeps the focus.
    pub focus: Option<String>,
}

impl FormTemplatesPage<'_> {
    /// A button's name for a screen reader, which says of which template.
    fn of(&self, key: &str, row: &FormTemplateRow) -> String {
        self.t.get_with(key, "name", &row.name)
    }

    fn focused(&self, button: &str, row: &FormTemplateRow) -> bool {
        self.focus
            .as_deref()
            .and_then(|focus| focus.split_once('/'))
            .is_some_and(|(name, id)| name == button && id == row.id.to_string())
    }
}

/// One choice of a list, or one mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateChoice {
    /// The value posted.
    pub value: String,
    /// Its name.
    pub label: String,
    /// Whether it is the one chosen.
    pub chosen: bool,
}

/// Choices under one heading.
pub struct TemplateChoices {
    /// The heading.
    pub name: String,
    /// The choices.
    pub choices: Vec<TemplateChoice>,
    /// Whether any is chosen, and the group starts open.
    pub open: bool,
}

/// A field in the template.
pub struct TemplateFieldRow {
    /// The value posted: the entity and the property.
    pub value: String,
    /// Its name in the form of today, with its entity.
    pub name: String,
    /// Whether every template has it, required.
    pub fixed: bool,
    /// How much it is asked for.
    pub demands: Vec<TemplateChoice>,
    /// Whether it may have several values, and the template may leave it one.
    pub repeats: bool,
    /// Whether it takes one value only.
    pub single: bool,
    /// Where its value may come from, the first being anywhere; none for a field without the
    /// choice.
    pub sources: Vec<TemplateChoice>,
    /// The kinds of authority it may be limited to; none for a field that names no authority.
    pub kinds: Vec<TemplateChoice>,
    /// The library's own name.
    pub label: String,
    /// The library's help.
    pub help: String,
    /// What it starts with; none for a field that cannot start with a value.
    pub start: Option<TemplateStart>,
}

/// What a field starts with in a new record.
pub struct TemplateStart {
    /// The text written.
    pub text: String,
    /// Whether it is the text, the current year or today's date; none for a list.
    pub ways: Vec<TemplateChoice>,
    /// The values of its list; none for a text.
    pub options: Vec<TemplateChoice>,
}

impl TemplateStart {
    fn is_set(&self) -> bool {
        !self.text.is_empty()
            || self.options.iter().any(|option| option.chosen)
            || self.ways.iter().skip(1).any(|way| way.chosen)
    }
}

impl TemplateFieldRow {
    /// Whether the library changed more than how much it is asked for.
    fn changed(&self) -> bool {
        self.single
            || self.sources.iter().skip(1).any(|source| source.chosen)
            || self.kinds.iter().any(|kind| kind.chosen)
            || !self.label.is_empty()
            || !self.help.is_empty()
            || self.start.as_ref().is_some_and(TemplateStart::is_set)
    }
}

/// A section of the template.
pub struct TemplateSectionRow {
    /// Its place, from 0.
    pub at: usize,
    /// Its name.
    pub name: String,
    /// Whether it starts folded.
    pub folded: bool,
    /// Its fields.
    pub fields: Vec<TemplateFieldRow>,
    /// Whether it may leave: a title may not.
    pub removable: bool,
}

/// `GET /equipe/admin/modelos-de-cadastro/{id}`.
#[derive(Template)]
#[template(path = "staff_form_template.html")]
pub struct FormTemplatePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The template's own page.
    pub url: String,
    /// The version the form edits.
    pub row_version: i64,
    /// Its name as kept, for the heading.
    pub kept_name: String,
    /// Its name in the form.
    pub name: String,
    /// Its description.
    pub description: String,
    /// The records it may open for.
    pub uses: Vec<TemplateChoices>,
    /// Its sections.
    pub sections: Vec<TemplateSectionRow>,
    /// The fields it does not show, by section of the form of today.
    pub hidden: Vec<TemplateChoices>,
    /// How many it shows and does not, in words.
    pub counts: String,
    /// What it would find, when asked.
    pub preview: Option<String>,
    /// Whether the form holds changes that were not saved.
    pub unsaved: bool,
    /// What the last command did, or why it was refused.
    pub notice: Option<(String, bool)>,
    /// The button pressed last, which keeps the focus while it is on the page.
    pub focus: Option<String>,
}

impl FormTemplatePage<'_> {
    fn named(&self, key: &str, name: &str) -> String {
        self.t.get_with(key, "name", name)
    }

    /// Whether the button `name` over `on` was pressed last. A message takes the focus
    /// before any button.
    fn focused(&self, name: &str, on: &impl std::fmt::Display) -> bool {
        self.notice.is_none()
            && self.preview.is_none()
            && self.focus.as_deref() == Some(format!("{name}/{on}").as_str())
    }
}

/// A list of values on the page that lists them.
pub struct ValueListRow {
    /// Its page.
    pub url: String,
    /// Its name.
    pub name: String,
    /// How many values it has, in words.
    pub values: String,
    /// The templates that use it, in words.
    pub users: String,
}

/// What the form of a list holds.
#[derive(Debug, Clone, Default)]
pub struct ValueListForm {
    /// Its name.
    pub name: String,
    /// Its values, one on each line.
    pub values: String,
}

/// `GET /equipe/admin/modelos-de-cadastro/listas`.
#[derive(Template)]
#[template(path = "staff_value_lists.html")]
pub struct ValueListsPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// How many there are, in words.
    pub total: String,
    /// The lists, by name.
    pub rows: Vec<ValueListRow>,
    /// What the last command did, or why it was refused.
    pub notice: Option<(String, bool)>,
    /// What was typed for a new list, when it was refused.
    pub typed: ValueListForm,
}

/// `GET /equipe/admin/modelos-de-cadastro/listas/{id}`.
#[derive(Template)]
#[template(path = "staff_value_list.html")]
pub struct ValueListPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The list's own page.
    pub url: String,
    /// The version the form edits.
    pub row_version: i64,
    /// Its name as kept, for the heading.
    pub kept_name: String,
    /// What the form holds.
    pub form: ValueListForm,
    /// The templates that use it, in words.
    pub users: String,
    /// Whether it may be deleted: no template uses it.
    pub deletable: bool,
    /// What the last command did, or why it was refused.
    pub notice: Option<(String, bool)>,
}
