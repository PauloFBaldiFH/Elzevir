// SPDX-License-Identifier: GPL-3.0-or-later
//! The repositories the library harvests, under the import
//! (docs/specs/catalog/oai-harvesting.md, section 3).

use askama::Template;

use crate::I18n;

/// A repository as the list shows it.
pub struct RepositoryRow {
    /// The address of its page.
    pub url: String,
    /// Its name.
    pub name: String,
    /// Where it is asked.
    pub address: String,
    /// The set asked for.
    pub set: Option<String>,
    /// In use or paused, in words.
    pub state: String,
    /// Its last harvest, in words.
    pub last: String,
}

/// `GET /equipe/acervo/importar/repositorios`.
#[derive(Template)]
#[template(path = "staff_harvest_sources.html")]
pub struct RepositoriesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Whether the operator keeps the list.
    pub keeps: bool,
    /// How many repositories there are, in words.
    pub total: String,
    /// The repositories, by name.
    pub rows: Vec<RepositoryRow>,
    /// What the last command did, and whether it was refused.
    pub notice: Option<(String, bool)>,
}

/// A harvest, as the page of its repository shows it.
pub struct HarvestLine {
    /// When it was asked for.
    pub asked: String,
    /// By whom.
    pub operator: String,
    /// From which day, in words.
    pub from: String,
    /// How it is or how it ended, in words.
    pub state: String,
    /// What it brought, one text for each number that is not zero.
    pub counts: Vec<String>,
    /// The page of its batch, when it is of the operator.
    pub batch: Option<String>,
    /// Whether it made a batch that only another person sees.
    pub batch_of_another: bool,
    /// The records that could not enter, by identifier, with the reason.
    pub refused: Vec<(String, String)>,
    /// Said when `refused` names only the first ones.
    pub refused_more: Option<String>,
    /// Whether the message about it could not go.
    pub not_told: bool,
}

/// A record of the catalog that its repository deleted.
pub struct DeletedThereRow {
    /// Its page here.
    pub url: String,
    /// Its title here.
    pub title: String,
    /// How many copies it has here, in words.
    pub copies: String,
    /// The day the harvest brought the word.
    pub since: String,
    /// Its identifier in the repository.
    pub identifier: String,
}

/// An authority of this library that its repository changed or deleted.
pub struct AuthorityThereRow {
    /// The list of authorities with it.
    pub url: String,
    /// Its heading here.
    pub heading: String,
    /// Its heading there now, or that it was deleted.
    pub there: String,
    /// How many Works here have it, in words.
    pub works: String,
    /// The day the harvest brought the word.
    pub since: String,
    /// Its identifier in the repository.
    pub identifier: String,
}

/// What the page of a repository shows besides its form.
pub struct RepositoryView {
    /// Its name.
    pub name: String,
    /// Where it is asked.
    pub address: String,
    /// The format asked for.
    pub format: String,
    /// The set asked for.
    pub set: Option<String>,
    /// Whether it is out of use.
    pub paused: bool,
    /// That it is harvested every day, and whose the batches are, in words.
    pub daily: Option<String>,
    /// Who hears by e-mail about each daily harvest.
    pub report_to: Option<String>,
    /// How far the harvest that has not ended is, in words.
    pub going_on: Option<String>,
    /// The first day the next harvest proposes, as a date field reads it; empty for
    /// everything.
    pub proposed: String,
    /// Its last harvests, newest first.
    pub runs: Vec<HarvestLine>,
    /// Whether it holds authorities.
    pub authorities: bool,
    /// The authorities it changed or deleted that are here.
    pub authorities_there: Vec<AuthorityThereRow>,
    /// How many they are, in words.
    pub authorities_total: String,
    /// The records it deleted that are here.
    pub deleted: Vec<DeletedThereRow>,
    /// How many they are, in words.
    pub deleted_total: String,
}

/// A field of the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepositoryField {
    /// The name.
    Name,
    /// The address.
    Address,
    /// The format.
    Format,
    /// The set.
    Set,
    /// The e-mail address of the report.
    Mail,
}

/// The form of a repository.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one box of the form, as it was marked"
)]
pub struct RepositoryForm {
    /// The version it edits; `None` for a new one.
    pub row_version: Option<i64>,
    /// The name typed.
    pub name: String,
    /// The address typed.
    pub address: String,
    /// Whether it holds authorities.
    pub authorities: bool,
    /// The format typed.
    pub format: String,
    /// The set typed.
    pub set: String,
    /// Whether it may be inside the library's network.
    pub own_network: bool,
    /// Whether it is out of use.
    pub paused: bool,
    /// Whether it is harvested every day.
    pub daily: bool,
    /// The e-mail address of the report.
    pub report_to: String,
    /// Whether it holds what was not saved.
    pub unsaved: bool,
}

/// `GET /equipe/acervo/importar/repositorios/novo` and the page of a repository.
#[derive(Template)]
#[template(path = "staff_harvest_source.html")]
pub struct RepositoryPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The title.
    pub heading: String,
    /// The address of the page, where its forms are sent.
    pub action: String,
    /// The repository; `None` for a new one.
    pub view: Option<RepositoryView>,
    /// Its form, for whoever keeps the list.
    pub form: Option<RepositoryForm>,
    /// What the last command did.
    pub notice: Option<String>,
    /// Why it was refused, and the field to correct.
    pub refused: Option<(String, Option<RepositoryField>)>,
    /// Whether another person changed it meanwhile.
    pub conflict: bool,
}

impl RepositoryPage<'_> {
    fn wrong(&self, field: RepositoryField) -> bool {
        matches!(&self.refused, Some((_, Some(wrong))) if *wrong == field)
    }

    fn wrong_name(&self) -> bool {
        self.wrong(RepositoryField::Name)
    }

    fn wrong_address(&self) -> bool {
        self.wrong(RepositoryField::Address)
    }

    fn wrong_format(&self) -> bool {
        self.wrong(RepositoryField::Format)
    }

    fn wrong_set(&self) -> bool {
        self.wrong(RepositoryField::Set)
    }

    fn wrong_mail(&self) -> bool {
        self.wrong(RepositoryField::Mail)
    }

    /// Whether the refusal takes the focus itself, for want of a field to correct.
    fn refusal_focused(&self) -> bool {
        matches!(self.refused, Some((_, None)))
    }

    /// Whether the focus starts at the name.
    fn starts_at_name(&self) -> bool {
        self.wrong_name() || self.view.is_none() && self.refused.is_none()
    }

    /// Whether the form is open: a new repository, or one with something to correct.
    fn form_open(&self) -> bool {
        self.view.is_none() || self.refused.is_some()
    }
}
