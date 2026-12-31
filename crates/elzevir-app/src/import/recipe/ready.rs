// SPDX-License-Identifier: GPL-3.0-or-later
//! Drafts whose tables Elzevir knows (spec `import-recipe.md`, "Tables
//! Elzevir knows").
//!
//! A system with one fixed database has the same tables in every library, so
//! its columns need not be decided one by one. What is known is recognised
//! by the names of the columns alone, never by a value, and the result is a
//! draft like any other: the operator reviews and changes it.
use std::collections::BTreeMap;

use serde::Serialize;

use super::links::{ColumnRef, LINK, LinkKind, LinkMapping, LinkRole, VERSION_LINKS};
use super::{Clean, Decision, PENDING, PRESERVE, Recipe, VERSION_ITEMS};

/// A system whose tables are known.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Known {
    /// Biblioteca Fácil, by the tables of its backup.
    BibliotecaFacil,
}

/// The branch and the circulation policy of every copy, by name, for a
/// source that has neither.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CopiesAt {
    /// The branch that owns and holds them.
    pub branch: String,
    /// Their circulation policy.
    pub policy: String,
}

/// The key of the titles of Biblioteca Fácil, which names their table.
const TITLES_KEY: &str = "T09_NUMACERVO";

/// Columns of a title that go to one field. The other columns are kept with
/// the record.
const TITLES: [(&str, &str); 8] = [
    ("T09_TITULO", "Work.title"),
    ("T09_SUBTITULO", "Instance.catalog.subtitle"),
    ("T09_EDICAO", "Instance.editionStatement"),
    ("T09_ANOEDICAO2", "Instance.catalog.date"),
    ("T09_PAGINAS", "Instance.catalog.extent"),
    ("T09_ISBN", "Instance.catalog.isbn"),
    ("T09_CDD", "Work.catalog.ddc"),
    ("T09_CDU", "Work.catalog.udc"),
];

/// Columns of a title that describe its copy.
const COPIES: [(&str, &str); 2] = [
    ("T09_TOMBO", "Item.catalog.inventory_number"),
    ("T09_EXEMPLAR", "Item.catalog.copy_number"),
];

/// Columns with the date a title was deleted or withdrawn.
const GONE: [&str; 2] = ["T09_EXCLUSAO", "T09_BAIXA"];

/// Keywords, each a subject taken from no list.
const KEYWORDS: [&str; 5] = [
    "T09_PALAVRAS1",
    "T09_PALAVRAS2",
    "T09_PALAVRAS3",
    "T09_PALAVRAS4",
    "T09_PALAVRAS5",
];

/// Remarks, each a note.
const REMARKS: [&str; 2] = ["T09_OBS1", "T09_OBS2"];

/// Columns of other tables with a name that a title has no field for, each
/// with the source's own word for it, which goes before the name in a note.
const NAMES: [(&str, &str); 3] = [
    ("T07_CLASSIFICACAO", "Classificação"),
    ("T08_TIPOITEM", "Tipo de item"),
    ("T14_IDIOMA", "Idioma"),
];

/// The 1-based column of member `number` with this header.
fn column(recipe: &Recipe, number: usize, header: &str) -> Option<usize> {
    recipe
        .source
        .members
        .get(number.checked_sub(1)?)?
        .columns
        .iter()
        .find(|column| column.header == header)
        .map(|column| column.position)
}

/// The 1-based member and column with this header, when one member has it.
fn only(recipe: &Recipe, header: &str) -> Option<ColumnRef> {
    let mut found = (1..=recipe.source.members.len())
        .filter_map(|member| Some((member, column(recipe, member, header)?)));
    match (found.next(), found.next()) {
        (Some((member, column)), None) => Some(ColumnRef { member, column }),
        _ => None,
    }
}

/// The system the draft's tables are from and the 1-based member with its
/// titles.
#[must_use]
pub fn known(headers: &[&[String]]) -> Option<(Known, usize)> {
    let mut titles = headers.iter().enumerate().filter(|(_, header)| {
        [TITLES_KEY, "T09_TITULO", "T09_NUMEDITORA"]
            .iter()
            .all(|name| header.iter().any(|text| text == name))
    });
    match (titles.next(), titles.next()) {
        (Some((index, _)), None) => Some((Known::BibliotecaFacil, index + 1)),
        _ => None,
    }
}

/// Fills the decisions of a draft of Biblioteca Fácil whose subject is the
/// table of titles. Nothing already decided is changed. Without `copies` the
/// draft writes no copy, and the columns that describe it are kept with the
/// record.
pub fn biblioteca_facil(recipe: &mut Recipe, copies: Option<&CopiesAt>) {
    let subject = recipe.mapping.subject;
    let titles = |recipe: &Recipe, header: &str| column(recipe, subject, header);
    let mut decided: BTreeMap<usize, &str> = BTreeMap::new();
    let of_copies: &[(&str, &str)] = if copies.is_some() { &COPIES } else { &[] };
    for (header, target) in TITLES.iter().chain(of_copies) {
        if let Some(position) = titles(recipe, header) {
            decided.insert(position, target);
        }
    }
    let links = known_links(recipe, subject, &mut decided);
    let mut leave_out: Vec<usize> = GONE
        .iter()
        .filter_map(|header| titles(recipe, header))
        .collect();
    leave_out.sort_unstable();
    decide(recipe, &decided);
    recipe.mapping.leave_out = leave_out;
    if let Some(copies) = copies {
        recipe.mapping.fixed = [
            ("Item.catalog.home_branch", &copies.branch),
            ("Item.catalog.holding_branch", &copies.branch),
            ("Item.catalog.policy", &copies.policy),
        ]
        .map(|(target, name)| (target.to_owned(), name.trim().to_owned()))
        .into();
    }
    let isbn = titles(recipe, "T09_ISBN");
    if let Some(column) = subject
        .checked_sub(1)
        .and_then(|index| recipe.source.members.get_mut(index))
        .and_then(|member| {
            member
                .columns
                .iter_mut()
                .find(|column| Some(column.position) == isbn)
        })
    {
        column.clean = Some(Clean::Identifier);
    }
    let version = std::mem::replace(&mut recipe.version, VERSION_LINKS);
    recipe.mapping.links = Some(links);
    keep_what_fits(recipe);
    if recipe.mapping.links.as_ref().is_none_or(Vec::is_empty) {
        // A set of titles alone, without a keyword or a remark: there is no link to list.
        recipe.version = if copies.is_some() {
            version.max(VERSION_ITEMS)
        } else {
            version
        };
        recipe.mapping.links = None;
    }
}

/// The links a title of Biblioteca Fácil has to other tables and to its own keywords and
/// remarks, whose columns are decided as links.
fn known_links(
    recipe: &Recipe,
    subject: usize,
    decided: &mut BTreeMap<usize, &str>,
) -> Vec<LinkMapping> {
    let mut links = Vec::new();
    let link = |role, at: ColumnRef, via| LinkMapping {
        role,
        member: at.member,
        via,
        heading: at.column,
        kind: None,
        thesaurus: None,
        uncontrolled: false,
        relator: None,
        identifier: None,
        primary: false,
        label: None,
    };
    if let (Some(author), Some(junction)) = (
        only(recipe, "T05_AUTOR"),
        only(recipe, "T10_SEQUENCIA").map(|at| at.member),
    ) {
        links.push(LinkMapping {
            kind: Some(LinkKind::Fixed("person".to_owned())),
            primary: true,
            ..link(LinkRole::Contribution, author, Some(junction))
        });
    }
    for (header, role) in [
        ("T06_LOCALIZACAO", LinkRole::Place),
        ("T06_EDITORA", LinkRole::Publisher),
    ] {
        links.extend(only(recipe, header).map(|at| link(role, at, None)));
    }
    let own = |header: &&str| {
        column(recipe, subject, header).map(|column| ColumnRef {
            member: subject,
            column,
        })
    };
    for at in KEYWORDS.iter().filter_map(own) {
        decided.insert(at.column, LINK);
        links.push(LinkMapping {
            kind: Some(LinkKind::Fixed("topic".to_owned())),
            uncontrolled: true,
            ..link(LinkRole::Subject, at, None)
        });
    }
    for at in REMARKS.iter().filter_map(own) {
        decided.insert(at.column, LINK);
        links.push(link(LinkRole::Note, at, None));
    }
    for (header, label) in NAMES {
        links.extend(only(recipe, header).map(|at| LinkMapping {
            label: Some(label.to_owned()),
            ..link(LinkRole::Note, at, None)
        }));
    }
    links
}

/// Each undecided column goes where it is known to, or is kept.
fn decide(recipe: &mut Recipe, decided: &BTreeMap<usize, &str>) {
    for Decision { position, target } in &mut recipe.mapping.columns {
        if target == PENDING {
            decided
                .get(position)
                .copied()
                .unwrap_or(PRESERVE)
                .clone_into(target);
        }
    }
}

/// Takes out the links whose table or key is not in the set: an operator may
/// have left the authors or the publishers behind. The columns of the titles
/// are always there, so their links stay.
fn keep_what_fits(recipe: &mut Recipe) {
    let links = recipe.mapping.links.take().unwrap_or_default();
    let fits = |link: &LinkMapping| recipe.shape_fits(link);
    let kept = links.into_iter().filter(fits).collect();
    recipe.mapping.links = Some(kept);
}
