// SPDX-License-Identifier: GPL-3.0-or-later
//! The template as its form holds it, and what each button does to it before anything is
//! saved (docs/specs/catalog/record-templates.md, item 13b). Every post carries the whole
//! template, so the page needs no script.

use std::collections::BTreeSet;

use elzevir_domain::form_template::{
    Demand, FieldName, FormTemplate, StartingValue, TemplateField, TemplateSection, TemplateUse,
    ValueSource,
};
use elzevir_domain::statement::EntityKind;
use elzevir_domain::value_list::ValueListId;

use crate::record_form::subject_kind;

/// How a post names each entity.
const ENTITIES: [(EntityKind, &str); 3] = [
    (EntityKind::Work, "obra"),
    (EntityKind::Instance, "instancia"),
    (EntityKind::Item, "exemplar"),
];

/// A field as a post names it, such as `obra:subject`.
pub(super) fn posted_field(field: FieldName) -> String {
    let entity = ENTITIES
        .iter()
        .find(|(entity, _)| *entity == field.entity())
        .map_or("", |(_, name)| name);
    format!("{entity}:{}", field.property())
}

/// The field of a posted name.
pub(super) fn field_of(posted: &str) -> Option<FieldName> {
    let (name, property) = posted.split_once(':')?;
    let (entity, _) = ENTITIES.iter().find(|(_, entity)| *entity == name)?;
    FieldName::new(*entity, property).ok()
}

/// A kind of record as a post names it, such as `conteudo:txt`.
pub(super) fn posted_use(kind: &TemplateUse) -> String {
    match kind {
        TemplateUse::Class(name) => format!("classe:{name}"),
        TemplateUse::Content(code) => format!("conteudo:{code}"),
        TemplateUse::Issuance(code) => format!("emissao:{code}"),
    }
}

fn use_of(posted: &str) -> Option<TemplateUse> {
    let (kind, code) = posted.split_once(':')?;
    let code = code.to_owned();
    let kind = match kind {
        "classe" => TemplateUse::Class(code),
        "conteudo" => TemplateUse::Content(code),
        "emissao" => TemplateUse::Issuance(code),
        _ => return None,
    };
    kind.is_known().then_some(kind)
}

/// The source a field takes, as a post names it: `oficial`, or `lista:3`.
pub(super) fn posted_source(source: &ValueSource) -> String {
    match source {
        ValueSource::Official => "oficial".to_owned(),
        ValueSource::List(id) => format!("lista:{}", id.0),
        // The kinds of authority are marked one by one.
        ValueSource::Authorities(_) => String::new(),
    }
}

fn source_of(posted: &str) -> Option<ValueSource> {
    if posted == "oficial" {
        return Some(ValueSource::Official);
    }
    let list = posted.strip_prefix("lista:")?.parse().ok()?;
    Some(ValueSource::List(ValueListId(list)))
}

/// What a button of the form does. A section goes by its place, from 0.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) enum Action {
    /// Counts what the template would find.
    #[default]
    Preview,
    Save,
    /// Deletes the kept template, whatever the form holds.
    Delete,
    /// Adds an empty section at the end.
    NewSection,
    /// Adds the fields marked in the list of what is not shown.
    Include,
    /// Takes the marked fields to another section.
    MoveMarked,
    /// Takes the marked fields out of the template.
    RemoveMarked,
    /// Trades a section with the one above or below.
    MoveSection {
        at: usize,
        up: bool,
    },
    /// Takes a section out, with its fields.
    RemoveSection(usize),
    /// Takes a field one place up or down, into the next section at the end of its own.
    MoveField {
        field: FieldName,
        up: bool,
    },
}

impl Action {
    fn of(posted: &str) -> Option<Self> {
        let (name, on) = posted.split_once('/').unwrap_or((posted, ""));
        Some(match name {
            "previa" => Self::Preview,
            "salvar" => Self::Save,
            "apagar" => Self::Delete,
            "secao-nova" => Self::NewSection,
            "incluir" => Self::Include,
            "levar" => Self::MoveMarked,
            "tirar" => Self::RemoveMarked,
            "secao-sobe" | "secao-desce" => Self::MoveSection {
                at: on.parse().ok()?,
                up: name == "secao-sobe",
            },
            "secao-tira" => Self::RemoveSection(on.parse().ok()?),
            "campo-sobe" | "campo-desce" => Self::MoveField {
                field: field_of(on)?,
                up: name == "campo-sobe",
            },
            _ => return None,
        })
    }
}

/// A posted form.
#[derive(Debug, Default)]
pub(super) struct Draft {
    pub csrf: String,
    pub row_version: i64,
    pub action: Action,
    pub template: FormTemplate,
    marked: BTreeSet<FieldName>,
    /// Where the marked fields go.
    move_to: usize,
    included: Vec<FieldName>,
    /// Where the fields included go.
    include_in: usize,
    new_section: String,
}

impl Draft {
    /// Reads a post; `None` for one this form does not send. The fields of a section come
    /// after its name, and what is said of a field after the field.
    pub(super) fn read(posted: Vec<(String, String)>) -> Option<Self> {
        let mut draft = Self::default();
        for (name, value) in posted {
            match name.as_str() {
                "csrf" => draft.csrf = value,
                "row_version" => draft.row_version = value.parse().ok()?,
                "acao" => draft.action = Action::of(&value)?,
                "nome" => draft.template.name = value,
                "descricao" => draft.template.description = value,
                "uso" => draft.template.uses.push(use_of(&value)?),
                "secao" => draft.template.sections.push(TemplateSection {
                    name: value,
                    folded: false,
                    fields: Vec::new(),
                }),
                "dobrada" => draft.template.sections.last_mut()?.folded = true,
                "campo" => {
                    let field = TemplateField::new(field_of(&value)?);
                    draft.template.sections.last_mut()?.fields.push(field);
                }
                "exigencia" => draft.last_field()?.demand = Demand::from_code(&value)?,
                "unico" => draft.last_field()?.single = true,
                "rotulo" => draft.last_field()?.label = (!value.is_empty()).then_some(value),
                "ajuda" => draft.last_field()?.help = (!value.is_empty()).then_some(value),
                // A year or a day goes before the text beside it.
                "inicio" => {
                    draft.last_field()?.starting = match value.as_str() {
                        "texto" => None,
                        "ano" => Some(StartingValue::Year),
                        "hoje" => Some(StartingValue::Today),
                        _ => return None,
                    }
                }
                "inicio_valor" => {
                    let field = draft.last_field()?;
                    if field.starting.is_none() && !value.is_empty() {
                        field.starting = Some(StartingValue::Text(value));
                    }
                }
                "fonte" if value.is_empty() => {}
                "fonte" => draft.last_field()?.source = Some(source_of(&value)?),
                "tipo" => {
                    let kind = subject_kind(&value)?;
                    let field = draft.last_field()?;
                    match &mut field.source {
                        Some(ValueSource::Authorities(kinds)) => kinds.push(kind),
                        source => *source = Some(ValueSource::Authorities(vec![kind])),
                    }
                }
                "marcado" => {
                    draft.marked.insert(field_of(&value)?);
                }
                "levar_para" => draft.move_to = value.parse().ok()?,
                "inclui" => draft.included.push(field_of(&value)?),
                "incluir_em" => draft.include_in = value.parse().ok()?,
                "secao_nova" => draft.new_section = value,
                _ => return None,
            }
        }
        Some(draft)
    }

    fn last_field(&mut self) -> Option<&mut TemplateField> {
        self.template.sections.last_mut()?.fields.last_mut()
    }

    /// Does to the template what the button asks, and says whether it changed.
    pub(super) fn apply(&mut self) -> bool {
        let before = self.template.clone();
        match self.action.clone() {
            Action::Preview | Action::Save | Action::Delete => {}
            Action::NewSection => self.template.sections.push(TemplateSection {
                name: std::mem::take(&mut self.new_section),
                folded: false,
                fields: Vec::new(),
            }),
            Action::Include => {
                let shown: BTreeSet<_> = self.template.fields().map(|kept| kept.field).collect();
                let new = std::mem::take(&mut self.included)
                    .into_iter()
                    .filter(|field| !shown.contains(field))
                    .map(TemplateField::new);
                if let Some(section) = self.template.sections.get_mut(self.include_in) {
                    section.fields.extend(new);
                }
            }
            Action::MoveMarked => {
                if self.move_to < self.template.sections.len() {
                    let taken = self.take_marked(false);
                    if let Some(section) = self.template.sections.get_mut(self.move_to) {
                        section.fields.extend(taken);
                    }
                }
            }
            Action::RemoveMarked => {
                self.take_marked(true);
            }
            Action::MoveSection { at, up } => {
                let other = if up { at.checked_sub(1) } else { Some(at + 1) };
                if let Some(other) = other
                    && at.max(other) < self.template.sections.len()
                {
                    self.template.sections.swap(at, other);
                }
            }
            Action::RemoveSection(at) => {
                let removable = self.template.sections.get(at).is_some_and(|section| {
                    !section.fields.iter().any(|kept| kept.field.is_fixed())
                });
                if removable {
                    self.template.sections.remove(at);
                }
            }
            Action::MoveField { field, up } => move_field(&mut self.template.sections, field, up),
        }
        self.template != before
    }

    /// Takes the marked fields out of their sections, in order; the ones every template has
    /// stay when they would leave the template.
    fn take_marked(&mut self, leaving: bool) -> Vec<TemplateField> {
        let goes =
            |field: &FieldName| self.marked.contains(field) && !(leaving && field.is_fixed());
        let mut taken = Vec::new();
        for section in &mut self.template.sections {
            let (going, staying): (Vec<_>, Vec<_>) = std::mem::take(&mut section.fields)
                .into_iter()
                .partition(|kept| goes(&kept.field));
            section.fields = staying;
            taken.extend(going);
        }
        self.marked.clear();
        taken
    }
}

/// Takes `field` one place up or down. The first of a section goes to the end of the one
/// above, and the last to the start of the one below.
fn move_field(sections: &mut [TemplateSection], field: FieldName, up: bool) {
    let place = sections.iter().enumerate().find_map(|(at, section)| {
        let position = section.fields.iter().position(|kept| kept.field == field)?;
        Some((at, position))
    });
    let Some((at, position)) = place else {
        return;
    };
    let fields = sections.get(at).map_or(0, |section| section.fields.len());
    let inside = if up {
        position.checked_sub(1)
    } else {
        Some(position + 1).filter(|next| *next < fields)
    };
    if let Some(other) = inside {
        if let Some(section) = sections.get_mut(at) {
            section.fields.swap(position, other);
        }
        return;
    }
    let next = if up { at.checked_sub(1) } else { Some(at + 1) };
    let Some(next) = next.filter(|next| *next < sections.len()) else {
        return;
    };
    let Some(moved) = sections
        .get_mut(at)
        .map(|section| section.fields.remove(position))
    else {
        return;
    };
    if let Some(section) = sections.get_mut(next) {
        let to = if up { section.fields.len() } else { 0 };
        section.fields.insert(to, moved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn posted(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        let owned = |(name, value): &(&str, &str)| ((*name).to_owned(), (*value).to_owned());
        pairs.iter().map(owned).collect()
    }

    /// A form of two sections, with `more` posted after them.
    fn draft(more: &[(&str, &str)]) -> Draft {
        let form = [
            ("nome", "Tese"),
            ("uso", "conteudo:txt"),
            ("secao", "Título"),
            ("campo", "obra:title"),
            ("exigencia", "required"),
            ("campo", "obra:contribution"),
            ("exigencia", "recommended"),
            ("rotulo", "Autoria"),
            ("ajuda", ""),
            ("secao", "Notas"),
            ("dobrada", "sim"),
            ("campo", "instancia:note"),
            ("unico", "sim"),
        ];
        Draft::read(posted(&[&form, more].concat())).unwrap()
    }

    fn places(draft: &Draft) -> Vec<Vec<String>> {
        let named = |section: &TemplateSection| {
            let fields = section.fields.iter();
            fields.map(|kept| posted_field(kept.field)).collect()
        };
        draft.template.sections.iter().map(named).collect()
    }

    /// Where the fields are after a button.
    fn after(more: &[(&str, &str)]) -> Vec<Vec<String>> {
        let mut draft = draft(more);
        draft.apply();
        places(&draft)
    }

    #[test]
    fn a_post_carries_the_whole_template() {
        let mut draft = draft(&[("acao", "salvar")]);
        assert_eq!(draft.action, Action::Save);
        assert!(!draft.apply());
        let author = draft.template.fields().nth(1).unwrap();
        assert_eq!(author.demand, Demand::Recommended);
        assert_eq!(author.label.as_deref(), Some("Autoria"));
        assert_eq!(author.help, None);
        let notes = draft.template.sections.last().unwrap();
        assert!(notes.folded && notes.fields.first().unwrap().single);
    }

    #[test]
    fn a_post_says_where_the_value_of_a_field_comes_from() {
        let source = |more: &[(&str, &str)]| {
            let draft = draft(more);
            let note = draft.template.fields().last();
            note.and_then(|kept| kept.source.clone())
        };
        assert_eq!(source(&[("fonte", "")]), None);
        assert_eq!(source(&[("fonte", "oficial")]), Some(ValueSource::Official));
        let list = ValueSource::List(ValueListId(3));
        assert_eq!(posted_source(&list), "lista:3");
        assert_eq!(source(&[("fonte", "lista:3")]), Some(list));
        let kinds = source(&[("tipo", "person"), ("tipo", "family")]);
        assert!(matches!(kinds, Some(ValueSource::Authorities(kinds)) if kinds.len() == 2));
        for (name, value) in [("fonte", "lista:x"), ("fonte", "outra"), ("tipo", "livro")] {
            let form = [("secao", "A"), ("campo", "obra:title"), (name, value)];
            assert!(Draft::read(posted(&form)).is_none(), "{value}");
        }
    }

    #[test]
    fn what_the_form_does_not_send_is_refused() {
        for pair in [
            ("campo", "obra:title"),
            ("exigencia", "required"),
            ("acao", "publicar"),
            ("uso", "conteudo:livro"),
            ("inclui", "obra:245"),
            ("outro", ""),
        ] {
            assert!(Draft::read(posted(&[pair])).is_none(), "{pair:?}");
        }
        assert!(Draft::read(posted(&[("secao", "A"), ("campo", "obra:245")])).is_none());
    }

    #[test]
    fn a_field_goes_up_and_down_across_sections() {
        let note = ["instancia:note"];
        assert_eq!(
            after(&[("acao", "campo-sobe/obra:contribution")]),
            [vec!["obra:contribution", "obra:title"], note.to_vec()]
        );
        assert_eq!(
            after(&[("acao", "campo-desce/obra:contribution")]),
            [
                vec!["obra:title"],
                vec!["obra:contribution", "instancia:note"]
            ]
        );
        assert_eq!(
            after(&[("acao", "campo-sobe/instancia:note")]),
            [
                vec!["obra:title", "obra:contribution", "instancia:note"],
                vec![]
            ]
        );
        // The first and the last stay.
        for stays in ["campo-sobe/obra:title", "campo-desce/instancia:note"] {
            assert!(!draft(&[("acao", stays)]).apply(), "{stays}");
        }
    }

    #[test]
    fn a_section_goes_up_and_leaves_unless_it_has_a_title() {
        let titles = vec!["obra:title", "obra:contribution"];
        let note = vec!["instancia:note"];
        assert_eq!(after(&[("acao", "secao-sobe/1")]), [note, titles.clone()]);
        assert_eq!(after(&[("acao", "secao-tira/1")]), [titles]);
        for stays in [
            "secao-tira/0",
            "secao-sobe/0",
            "secao-desce/1",
            "secao-tira/9",
        ] {
            assert!(!draft(&[("acao", stays)]).apply(), "{stays}");
        }
    }

    #[test]
    fn the_marked_fields_move_or_leave_together() {
        let marked = [("marcado", "obra:title"), ("marcado", "obra:contribution")];
        let to_notes = [("levar_para", "1"), ("acao", "levar")];
        assert_eq!(
            after(&[&marked[..], &to_notes[..]].concat()),
            [
                vec![],
                vec!["instancia:note", "obra:title", "obra:contribution"]
            ]
        );
        // The title is in every template.
        assert_eq!(
            after(&[&marked[..], &[("acao", "tirar")][..]].concat()),
            [vec!["obra:title"], vec!["instancia:note"]]
        );
    }

    #[test]
    fn a_field_included_goes_in_once() {
        let include = [
            ("inclui", "obra:subject"),
            ("inclui", "instancia:note"),
            ("incluir_em", "1"),
            ("acao", "incluir"),
        ];
        assert_eq!(
            after(&include),
            [
                vec!["obra:title", "obra:contribution"],
                vec!["instancia:note", "obra:subject"]
            ]
        );
        let mut with_section = draft(&[("secao_nova", "Assuntos"), ("acao", "secao-nova")]);
        assert!(with_section.apply());
        assert_eq!(
            with_section.template.sections.last().unwrap().name,
            "Assuntos"
        );
    }
}
