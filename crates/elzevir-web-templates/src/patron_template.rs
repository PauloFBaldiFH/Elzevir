// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's template of the patron form: its page, and the fields of the desk form and
//! of the portal as it draws them
//! (docs/specs/circulation/patron-form.md, items 15 to 24).

use std::collections::BTreeMap;

use askama::Template;

use crate::{ExtraInput, I18n, TemplateChoice};

/// What the library calls the program's fields and says under them, by the name of the field
/// (item 20).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatronFieldTexts(pub BTreeMap<String, PatronFieldText>);

/// The library's texts of a field.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatronFieldText {
    /// Its name.
    pub label: Option<String>,
    /// The help under it.
    pub help: Option<String>,
}

impl PatronFieldTexts {
    /// The library's name of `field`, or the official one, the message `key`.
    #[must_use]
    pub fn label(&self, t: &I18n, field: &str, key: &str) -> String {
        let own = self.0.get(field).and_then(|text| text.label.clone());
        own.unwrap_or_else(|| t.get(key))
    }

    /// The library's help of `field`.
    #[must_use]
    pub fn help(&self, field: &str) -> Option<&String> {
        self.0.get(field)?.help.as_ref()
    }
}

/// What is said under a field of the desk form.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum DeskHint {
    /// Nothing.
    #[default]
    None,
    /// The official hint.
    Official(String),
    /// The library's help, which takes its place (item 20).
    Library(String),
}

/// A field of the desk form.
#[derive(Debug, Clone, Default)]
pub struct DeskField {
    /// The name it posts; `extra` for an additional one.
    pub name: &'static str,
    /// Its name on the screen.
    pub label: String,
    /// What is said under it.
    pub hint: DeskHint,
    /// A limit said beside it, such as the length of a card number, and its `id`.
    pub limit: Option<(&'static str, String)>,
    /// Whether it must be filled in.
    pub required: bool,
    /// Whether the page opens with the focus in it.
    pub focused: bool,
    /// The additional field.
    pub extra: Option<ExtraInput>,
    /// Whether it is the first additional one, which comes after what is said of them all.
    pub leads_extras: bool,
}

impl DeskField {
    /// The text under it.
    pub(crate) const fn hint(&self) -> Option<&String> {
        match &self.hint {
            DeskHint::None => None,
            DeskHint::Official(text) | DeskHint::Library(text) => Some(text),
        }
    }

    /// Whether that text is the library's, which stays together with its field.
    pub(crate) const fn helped(&self) -> bool {
        matches!(self.hint, DeskHint::Library(_))
    }

    /// The `id` of its hint.
    pub(crate) fn hint_id(&self) -> String {
        match &self.extra {
            Some(extra) => format!("extra-{}-hint", extra.id),
            None => format!("{}-hint", self.name.replace('_', "-")),
        }
    }

    /// The `id`s of what describes an additional field: its format and its hint.
    pub(crate) fn described(&self) -> Option<String> {
        let extra = self.extra.as_ref()?;
        let format = extra
            .format
            .as_ref()
            .map(|_| format!("extra-{}-format", extra.id));
        let purpose = extra
            .purpose
            .as_ref()
            .map(|_| format!("extra-{}-purpose", extra.id));
        let hint = self.hint().map(|_| self.hint_id());
        let ids: Vec<_> = format.into_iter().chain(purpose).chain(hint).collect();
        (!ids.is_empty()).then(|| ids.join(" "))
    }

    /// The attributes every control of the program has. All its text is the program's.
    pub(crate) fn state(&self) -> String {
        let mut state = String::new();
        if self.required {
            state.push_str(" required");
        }
        if self.focused {
            state.push_str(" autofocus");
        }
        let hint = self.hint().map(|_| self.hint_id());
        let limit = self.limit.as_ref().map(|(id, _)| (*id).to_owned());
        let described: Vec<_> = limit.into_iter().chain(hint).collect();
        if !described.is_empty() {
            state.push_str(" aria-describedby=\"");
            state.push_str(&described.join(" "));
            state.push('"');
        }
        state
    }
}

/// A section of the desk form.
#[derive(Debug, Clone, Default)]
pub struct DeskSection {
    /// Its name; empty for no heading.
    pub name: String,
    /// Its fields, without the folded ones.
    pub fields: Vec<DeskField>,
}

/// A field on the page of the template.
pub struct PatronTemplateRow {
    /// The value posted.
    pub value: String,
    /// Its official name, or the name of the additional field.
    pub name: String,
    /// How much it is asked for; empty for a field without the choice here.
    pub demands: Vec<TemplateChoice>,
    /// How much it is asked for, in words, where it is not chosen here.
    pub demand: String,
    /// Whether it is an additional field, whose name and demand are in the registry.
    pub extra: bool,
    /// The library's name.
    pub label: String,
    /// The library's help.
    pub help: String,
    /// What it starts with; none for a field that cannot start with a value.
    pub start: Option<PatronRowStart>,
}

/// What a field starts with.
pub enum PatronRowStart {
    /// A text, which may have several lines.
    Text(String),
    /// A date: whether it is today's, and the one written.
    Date(bool, String),
    /// One of a list.
    List(Vec<TemplateChoice>),
}

impl PatronRowStart {
    fn is_set(&self) -> bool {
        match self {
            Self::Text(text) => !text.is_empty(),
            Self::Date(today, day) => *today || !day.is_empty(),
            Self::List(options) => options.iter().any(|option| option.chosen),
        }
    }
}

impl PatronTemplateRow {
    /// Whether the library wrote something in the part that starts closed.
    fn changed(&self) -> bool {
        !self.label.is_empty()
            || !self.help.is_empty()
            || self.start.as_ref().is_some_and(PatronRowStart::is_set)
    }
}

/// A section on the page of the template.
pub struct PatronTemplateSection {
    /// Its place, from 0.
    pub at: usize,
    /// Its name; empty for no heading.
    pub name: String,
    /// Its name, or its number when it has none.
    pub shown: String,
    /// Its fields.
    pub rows: Vec<PatronTemplateRow>,
}

/// A category at the foot of the page of the template.
pub struct CategoryTemplateRow<'a> {
    /// The page of its template.
    pub url: String,
    /// Its name.
    pub name: &'a str,
    /// Whether it has a template of its own.
    pub own: bool,
}

/// `GET /equipe/leitores/modelo`, with `?categoria=ID` for the template of a category.
#[derive(Template)]
#[template(path = "staff_patron_template.html")]
pub struct PatronTemplatePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The category it is for, its id and name; none for the Standard one.
    pub category: Option<(i64, &'a str)>,
    /// The other categories.
    pub categories: Vec<CategoryTemplateRow<'a>>,
    /// Where the page is.
    pub address: String,
    /// The version the form edits.
    pub row_version: i64,
    /// The version of the library's choices it read.
    pub choices_version: i64,
    /// Whether the person may change how much a field is asked for.
    pub chooses: bool,
    /// Its sections.
    pub sections: Vec<PatronTemplateSection>,
    /// How many fields they have.
    pub count: u64,
    /// Whether the library saved a form of its own.
    pub kept: bool,
    /// Whether the form holds changes that were not saved.
    pub unsaved: bool,
    /// What the last button did, or why it was refused.
    pub notice: Option<(String, bool)>,
    /// The button pressed last, which keeps the focus while it is on the page.
    pub focus: Option<String>,
}

impl PatronTemplatePage<'_> {
    fn named(&self, key: &str, name: &str) -> String {
        self.t.get_with(key, "name", name)
    }

    /// Whether the button `name` over `on` was pressed last. A message takes the focus
    /// before any button.
    fn focused(&self, name: &str, on: &impl std::fmt::Display) -> bool {
        self.notice.is_none() && self.focus.as_deref() == Some(format!("{name}/{on}").as_str())
    }
}
