// SPDX-License-Identifier: GPL-3.0-or-later
//! The template of the patron form as its page holds it, and what each button does to it
//! before anything is saved (docs/specs/circulation/patron-form.md, item 22). Every post
//! carries the whole template, so the page needs no script.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::patron_form::{FormField, FormFields, PatronForm};
use elzevir_domain::patron_template::{
    PatronStart, PatronTemplate, TemplateEntry, TemplatePart, TemplateRow,
};

/// How much the library asks for a field: the three choices as one (item 17).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Demand {
    Required,
    Optional,
    Folded,
    LeftOut,
}

impl Demand {
    pub(super) const ALL: [Self; 4] = [Self::Required, Self::Optional, Self::Folded, Self::LeftOut];

    /// The value posted.
    pub(super) const fn code(self) -> &'static str {
        match self {
            Self::Required => "required",
            Self::Optional => "optional",
            Self::Folded => "folded",
            Self::LeftOut => "hidden",
        }
    }

    /// Message key of its name.
    pub(super) const fn key(self) -> &'static str {
        match self {
            Self::Required => "form-templates-required",
            Self::Optional => "form-templates-optional",
            Self::Folded => "form-templates-folded",
            Self::LeftOut => "patron-template-left-out",
        }
    }

    fn of(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|demand| demand.code() == code)
    }

    /// Whether the library may ask this much for `field`.
    pub(super) fn fits(self, field: FormField) -> bool {
        self != Self::Required || field != FormField::PreferredName
    }

    /// How much `form` asks for `field`.
    pub(super) const fn in_force(form: PatronForm, field: FormField) -> Self {
        if form.requires(field) {
            Self::Required
        } else if !form.shows(field) {
            Self::LeftOut
        } else if form.folds(field) {
            Self::Folded
        } else {
            Self::Optional
        }
    }
}

/// What a button of the page does. A section goes by its place, from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Action {
    /// Shows the form again as it is.
    #[default]
    Keep,
    Save,
    /// Goes back to the original form, whatever this one holds.
    Reset,
    NewSection,
    MoveMarked,
    MoveSection {
        at: usize,
        up: bool,
    },
    /// Takes a section out; its fields go to the one above, or to the one below.
    RemoveSection(usize),
    MoveField {
        entry: TemplateEntry,
        up: bool,
    },
}

impl Action {
    fn of(posted: &str) -> Option<Self> {
        let (name, on) = posted.split_once('/').unwrap_or((posted, ""));
        Some(match name {
            "manter" => Self::Keep,
            "salvar" => Self::Save,
            "original" => Self::Reset,
            "secao-nova" => Self::NewSection,
            "levar" => Self::MoveMarked,
            "secao-sobe" | "secao-desce" => Self::MoveSection {
                at: on.parse().ok()?,
                up: name == "secao-sobe",
            },
            "secao-tira" => Self::RemoveSection(on.parse().ok()?),
            "campo-sobe" | "campo-desce" => Self::MoveField {
                entry: TemplateEntry::from_name(on)?,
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
    /// The version of the library's choices the page showed.
    pub choices_version: i64,
    pub action: Action,
    pub template: PatronTemplate,
    /// How much each field is asked for, where the page lets it be chosen.
    pub demands: BTreeMap<&'static str, Demand>,
    marked: BTreeSet<String>,
    /// Where the marked fields go.
    move_to: usize,
    new_section: String,
}

fn written(value: String) -> Option<String> {
    (!value.is_empty()).then_some(value)
}

impl Draft {
    /// The form of what is kept, with nothing changed.
    pub(super) fn of(template: PatronTemplate, row_version: i64, choices_version: i64) -> Self {
        Self {
            row_version,
            choices_version,
            template,
            ..Self::default()
        }
    }

    /// Reads a post; `None` for one this page does not send. The fields of a section come
    /// after its name, and what is said of a field after the field.
    pub(super) fn read(posted: Vec<(String, String)>) -> Option<Self> {
        let mut draft = Self::default();
        for (name, value) in posted {
            match name.as_str() {
                "csrf" => draft.csrf = value,
                "row_version" => draft.row_version = value.parse().ok()?,
                "escolhas" => draft.choices_version = value.parse().ok()?,
                "acao" => draft.action = Action::of(&value)?,
                "secao" => draft.template.sections.push(TemplatePart {
                    name: value,
                    rows: Vec::new(),
                }),
                "campo" => {
                    let row = TemplateRow::new(TemplateEntry::from_name(&value)?);
                    draft.template.sections.last_mut()?.rows.push(row);
                }
                "exigencia" => {
                    let demand = Demand::of(&value)?;
                    let TemplateEntry::Own(field) = draft.last_row()?.entry else {
                        return None;
                    };
                    if !demand.fits(field) {
                        return None;
                    }
                    draft.demands.insert(field.name(), demand);
                }
                "rotulo" => draft.last_row()?.label = written(value),
                "ajuda" => draft.last_row()?.help = written(value),
                // Today goes before the day beside it.
                "inicio" => {
                    draft.last_row()?.starting = match value.as_str() {
                        "texto" => None,
                        "hoje" => Some(PatronStart::Today),
                        _ => return None,
                    }
                }
                "inicio_valor" => {
                    let row = draft.last_row()?;
                    if row.starting.is_none() {
                        row.starting = written(value.replace("\r\n", "\n")).map(PatronStart::Text);
                    }
                }
                "marcado" => {
                    draft.marked.insert(value);
                }
                "levar_para" => draft.move_to = value.parse().ok()?,
                "secao_nova" => draft.new_section = value,
                _ => return None,
            }
        }
        Some(draft)
    }

    fn last_row(&mut self) -> Option<&mut TemplateRow> {
        self.template.sections.last_mut()?.rows.last_mut()
    }

    /// How much `field` is asked for in the form, over `form`, the one in force.
    pub(super) fn demand(&self, form: PatronForm, field: FormField) -> Demand {
        let posted = self.demands.get(field.name()).copied();
        posted.unwrap_or_else(|| Demand::in_force(form, field))
    }

    /// The library's choices as the form asks for them. A field whose demand did not change
    /// stays in the sets it is in, also where one of them wins over another.
    pub(super) fn asked(&self, form: PatronForm) -> PatronForm {
        let set = |kept: FormFields, demand: Demand| -> FormFields {
            FormField::ALL
                .into_iter()
                .filter(|field| match self.demand(form, *field) {
                    now if now == Demand::in_force(form, *field) => kept.contains(*field),
                    now => now == demand,
                })
                .collect()
        };
        PatronForm {
            required: set(form.required, Demand::Required),
            hidden: set(form.hidden, Demand::LeftOut),
            folded: set(form.folded, Demand::Folded),
        }
    }

    /// Does to the template what the button asks, and says whether it changed.
    pub(super) fn apply(&mut self) -> bool {
        let before = self.template.clone();
        let sections = &mut self.template.sections;
        match self.action {
            Action::Keep | Action::Save | Action::Reset => {}
            Action::NewSection => sections.push(TemplatePart {
                name: std::mem::take(&mut self.new_section),
                rows: Vec::new(),
            }),
            Action::MoveMarked => self.move_marked(),
            Action::MoveSection { at, up } => {
                let other = if up { at.checked_sub(1) } else { Some(at + 1) };
                if let Some(other) = other
                    && at.max(other) < sections.len()
                {
                    sections.swap(at, other);
                }
            }
            Action::RemoveSection(at) => remove_section(sections, at),
            Action::MoveField { entry, up } => move_field(sections, entry, up),
        }
        self.template != before
    }

    /// Takes the marked fields, in order, to the end of the section chosen.
    fn move_marked(&mut self) {
        let sections = &mut self.template.sections;
        if self.move_to >= sections.len() {
            return;
        }
        let mut taken = Vec::new();
        for section in sections.iter_mut() {
            let (going, staying): (Vec<_>, Vec<_>) = std::mem::take(&mut section.rows)
                .into_iter()
                .partition(|row| self.marked.contains(&row.entry.name()));
            section.rows = staying;
            taken.extend(going);
        }
        if let Some(section) = sections.get_mut(self.move_to) {
            section.rows.extend(taken);
        }
        self.marked.clear();
    }
}

/// Takes out the section at `at`; the last one stays (item 18).
fn remove_section(sections: &mut Vec<TemplatePart>, at: usize) {
    if sections.len() < 2 || at >= sections.len() {
        return;
    }
    let rows = sections.remove(at).rows;
    match at.checked_sub(1) {
        Some(above) => {
            if let Some(section) = sections.get_mut(above) {
                section.rows.extend(rows);
            }
        }
        None => {
            if let Some(section) = sections.first_mut() {
                section.rows.splice(0..0, rows);
            }
        }
    }
}

/// Takes `entry` one place up or down. The first of a section goes to the end of the one
/// above, and the last to the start of the one below.
fn move_field(sections: &mut [TemplatePart], entry: TemplateEntry, up: bool) {
    let place = sections.iter().enumerate().find_map(|(at, section)| {
        let position = section.rows.iter().position(|row| row.entry == entry)?;
        Some((at, position))
    });
    let Some((at, position)) = place else {
        return;
    };
    let rows = sections.get(at).map_or(0, |section| section.rows.len());
    let inside = if up {
        position.checked_sub(1)
    } else {
        Some(position + 1).filter(|next| *next < rows)
    };
    if let Some(other) = inside {
        if let Some(section) = sections.get_mut(at) {
            section.rows.swap(position, other);
        }
        return;
    }
    let next = if up { at.checked_sub(1) } else { Some(at + 1) };
    let Some(next) = next.filter(|next| *next < sections.len()) else {
        return;
    };
    let Some(moved) = sections
        .get_mut(at)
        .map(|section| section.rows.remove(position))
    else {
        return;
    };
    if let Some(section) = sections.get_mut(next) {
        let to = if up { section.rows.len() } else { 0 };
        section.rows.insert(to, moved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two sections, with `more` posted after them.
    fn draft(more: &[(&str, &str)]) -> Option<Draft> {
        let form = [
            ("secao", ""),
            ("campo", "cardnumber"),
            ("campo", "surname"),
            ("rotulo", "Family name"),
            ("secao", "Contact"),
            ("campo", "phone"),
            ("exigencia", "required"),
            ("ajuda", "With the area code"),
            ("inicio_valor", "(77) "),
            ("campo", "extra:4"),
            ("inicio", "hoje"),
            ("inicio_valor", "2027-01-01"),
        ];
        let pairs = form.iter().chain(more);
        let owned = |(name, value): &(&str, &str)| ((*name).to_owned(), (*value).to_owned());
        Draft::read(pairs.map(owned).collect())
    }

    /// The fields of each section after a button.
    fn after(more: &[(&str, &str)]) -> Vec<Vec<String>> {
        let mut draft = draft(more).unwrap();
        draft.apply();
        let sections = draft.template.sections.iter();
        sections
            .map(|section| section.rows.iter().map(|row| row.entry.name()).collect())
            .collect()
    }

    #[test]
    fn a_post_carries_the_whole_template() {
        let draft = draft(&[("acao", "salvar"), ("row_version", "3"), ("escolhas", "5")]).unwrap();
        assert_eq!((draft.row_version, draft.choices_version), (3, 5));
        assert_eq!(draft.action, Action::Save);
        let rows: Vec<_> = draft.template.rows().collect();
        assert_eq!(rows[1].label.as_deref(), Some("Family name"));
        assert_eq!(rows[2].help.as_deref(), Some("With the area code"));
        assert_eq!(rows[2].starting, Some(PatronStart::Text("(77) ".into())));
        assert_eq!(rows[3].starting, Some(PatronStart::Today));
        assert_eq!(draft.demands.get("phone"), Some(&Demand::Required));
    }

    #[test]
    fn what_the_page_does_not_send_is_refused() {
        for pair in [
            ("campo", "title"),
            ("exigencia", "hidden"),
            ("acao", "publicar"),
            ("acao", "campo-sobe/title"),
            ("inicio", "ano"),
            ("outro", ""),
        ] {
            assert!(draft(&[pair]).is_none(), "{pair:?}");
        }
        let preferred = [("campo", "preferred_name"), ("exigencia", "required")];
        assert!(draft(&preferred).is_none());
        assert!(Draft::read(vec![("campo".into(), "surname".into())]).is_none());
    }

    #[test]
    fn the_buttons_move_fields_and_sections_and_lose_none() {
        let up = |field: &str| after(&[("acao", &format!("campo-sobe/{field}"))]);
        assert_eq!(
            up("surname"),
            [vec!["surname", "cardnumber"], vec!["phone", "extra:4"]]
        );
        assert_eq!(
            up("phone"),
            [vec!["cardnumber", "surname", "phone"], vec!["extra:4"]]
        );
        assert_eq!(up("cardnumber"), after(&[]));
        assert_eq!(
            after(&[("acao", "campo-desce/surname")]),
            [vec!["cardnumber"], vec!["surname", "phone", "extra:4"]]
        );
        assert_eq!(
            after(&[("acao", "secao-sobe/1")]),
            [vec!["phone", "extra:4"], vec!["cardnumber", "surname"]]
        );
        let all = vec!["cardnumber", "surname", "phone", "extra:4"];
        assert_eq!(
            after(&[("acao", "secao-tira/0")]),
            std::slice::from_ref(&all)
        );
        assert_eq!(
            after(&[("acao", "secao-tira/1")]),
            std::slice::from_ref(&all)
        );
        let marked = [("marcado", "phone"), ("levar_para", "0"), ("acao", "levar")];
        assert_eq!(
            after(&marked),
            [vec!["cardnumber", "surname", "phone"], vec!["extra:4"]]
        );
        let new = after(&[("secao_nova", "School"), ("acao", "secao-nova")]);
        assert_eq!(new.len(), 3);
    }

    #[test]
    fn a_demand_is_one_of_the_three_choices_and_leaves_the_others_as_they_are() {
        let form = PatronForm {
            required: FormFields::from_names("email,cpf"),
            hidden: FormFields::from_names("email"),
            folded: FormFields::from_names("phone,cpf"),
        };
        // Left out wins, and the sets stay as the library saved them.
        assert_eq!(Demand::in_force(form, FormField::Email), Demand::LeftOut);
        assert_eq!(Draft::default().asked(form), form);
        let asked = draft(&[]).unwrap().asked(form);
        assert_eq!(asked.required, FormFields::from_names("email,cpf,phone"));
        assert_eq!(asked.hidden, form.hidden);
        assert_eq!(asked.folded, FormFields::from_names("cpf"));
    }
}
