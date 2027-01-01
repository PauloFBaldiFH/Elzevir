// SPDX-License-Identifier: GPL-3.0-or-later
//! The form of a Work or an Instance drawn by a record template
//! (docs/specs/catalog/record-templates.md, items 1a to 1e and 3c to 6). Every field stays
//! in the page: one the template does not show is hidden there, so that a record that is
//! created or saved never loses it.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::form_demands::in_force;
use elzevir_app::form_items::speaks_of_copies;
use elzevir_app::form_templates::{
    FormChoice, FormLens, FormTemplateCommand, FormTemplateError, FormTemplateId, KeptList,
    KeptTemplate, lens, lens_by_kind,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::form_template::{Demand, FieldName, FormTemplate, RecordKinds};
use elzevir_domain::statement::{Description, EntityKind};
use elzevir_web_templates::{FormField, FormLensBar, FormPart, FormSection, I18n, TemplateChoice};
use jiff::civil::Date;
use serde::Deserialize;

use super::{numbered, send, sources, starting};
use crate::AppState;
use crate::editing::CSRF_HEADER;
use crate::security::tokens_match;
use crate::staff::current_session;

/// The value of the choice "By the kind of record".
const BY_KIND: &str = "tipo";
/// The value of the choice "Complete".
const COMPLETE: &str = "completo";
/// What a required field says beside its name.
const REQUIRED: &str = "form-demand-required";

/// The choice a value names; `None` for a value the form does not have.
#[expect(
    clippy::option_option,
    reason = "none is a choice too: to go by the kind of record"
)]
fn read_choice(value: &str) -> Option<Option<FormChoice>> {
    match value {
        BY_KIND => Some(None),
        COMPLETE => Some(Some(FormChoice::Complete)),
        id => {
            let id = id.parse().ok()?;
            Some(Some(FormChoice::Template(FormTemplateId(id))))
        }
    }
}

fn written(choice: Option<FormChoice>) -> String {
    match choice {
        None => BY_KIND.to_owned(),
        Some(FormChoice::Complete) => COMPLETE.to_owned(),
        Some(FormChoice::Template(id)) => id.0.to_string(),
    }
}

/// The templates that are on and what was chosen for the form being drawn.
#[derive(Default)]
pub(crate) struct Lenses {
    templates: Vec<KeptTemplate>,
    choice: Option<FormChoice>,
    /// The lists of values that their fields take (item 22).
    lists: Vec<KeptList>,
    /// The library's day, for a new record that gets the starting values (item 18).
    fresh: Option<Date>,
}

impl Lenses {
    /// Those for the form of `instance`, or of a new record. `asked` is the choice in the
    /// address of the form, which goes before the one remembered. When they cannot be read
    /// the form has every field, as with no template. Blocking.
    pub(crate) fn read(
        state: &AppState,
        instance: Option<InstanceId>,
        asked: Option<&str>,
    ) -> Self {
        let Some(store) = &state.form_templates else {
            return Self::default();
        };
        let mut templates = store.form_templates().unwrap_or_default();
        templates.retain(|kept| kept.on);
        if templates.is_empty() {
            return Self::default();
        }
        let remembered = || instance.and_then(|id| store.form_choice(id).ok().flatten());
        let choice = asked.and_then(read_choice).unwrap_or_else(remembered);
        // Without its list a field is free, and nothing is refused.
        let lists = store.value_lists().unwrap_or_default();
        Self {
            templates,
            choice,
            lists,
            fresh: None,
        }
    }

    /// The lists of values of the library.
    pub(super) fn lists(&self) -> &[KeptList] {
        &self.lists
    }

    /// The same for a new record that comes from no draft, no copy and no import: its empty
    /// fields get the starting values of the template.
    pub(crate) fn fresh(self, state: &AppState) -> Self {
        Self {
            fresh: Some(crate::patrons::today(state)),
            ..self
        }
    }

    /// The template whose demands hold for a record of `kinds` (item 8a).
    pub(super) fn in_force(&self, kinds: &RecordKinds) -> Option<&KeptTemplate> {
        in_force(&self.templates, self.choice, kinds)
    }

    /// The template that draws the form of a record of `kinds`; none when it is "Complete".
    pub(super) fn shows(&self, kinds: &RecordKinds) -> Option<&KeptTemplate> {
        match lens(&self.templates, self.choice, kinds) {
            FormLens::Template(kept) => Some(kept),
            FormLens::Complete | FormLens::Tied(_) => None,
        }
    }

    /// Whether no template is on.
    pub(super) fn is_empty(&self) -> bool {
        self.templates.is_empty()
    }

    /// [`Lenses::read`] outside the threads that answer requests.
    pub(crate) async fn load(
        state: &AppState,
        instance: Option<InstanceId>,
        asked: Option<String>,
    ) -> Self {
        let state = state.clone();
        tokio::task::spawn_blocking(move || Self::read(&state, instance, asked.as_deref()))
            .await
            .unwrap_or_default()
    }

    /// Draws `sections`, the form of `entity`, by the template of the record described by
    /// `work` and `instance`.
    pub(crate) fn arrange(
        &self,
        t: &I18n,
        entity: EntityKind,
        sections: Vec<FormSection>,
        kinds: &RecordKinds,
    ) -> Vec<FormSection> {
        let mut drawn = match self.shows(kinds) {
            Some(kept) if entity != EntityKind::Item || speaks_of_copies(&kept.template) => {
                arranged(entity, sections, &kept.template)
            }
            _ => sections,
        };
        // "Complete" shows every field and asks for the same ones (item 8a).
        if let Some(kept) = self.in_force(kinds) {
            mark_demands(entity, &mut drawn, &kept.template);
            sources::draw(t, entity, &mut drawn, &kept.template, &self.lists);
        }
        drawn
    }

    /// The choice above the fields, for a form of `fields` fields; none while the library
    /// has no template on. `stored` is the record, when
    /// it is one, that keeps the choice.
    pub(crate) fn bar(
        &self,
        t: &I18n,
        kinds: &RecordKinds,
        fields: usize,
        stored: Option<InstanceId>,
    ) -> Option<FormLensBar> {
        if self.templates.is_empty() {
            return None;
        }
        let drawn = lens(&self.templates, self.choice, kinds);
        // A template that is off or gone leaves the record to its kind.
        let choice = match (&drawn, self.choice) {
            (FormLens::Template(kept), Some(_))
                if self.choice == Some(FormChoice::Template(kept.id)) =>
            {
                self.choice
            }
            (_, Some(FormChoice::Complete)) => self.choice,
            _ => None,
        };
        let by_kind = lens_by_kind(&self.templates, kinds);
        let complete = t.get("form-lens-complete");
        let opened = match &by_kind {
            FormLens::Template(kept) => &kept.template.name,
            FormLens::Complete | FormLens::Tied(_) => &complete,
        };
        let option = |of: Option<FormChoice>, label: String| TemplateChoice {
            value: written(of),
            label,
            chosen: of == choice,
        };
        let mut choices = vec![
            option(None, t.get_with("form-lens-by-kind", "name", opened)),
            option(Some(FormChoice::Complete), complete.clone()),
        ];
        choices.extend(self.templates.iter().map(|kept| {
            let of = Some(FormChoice::Template(kept.id));
            option(of, kept.template.name.clone())
        }));
        let tied = match &drawn {
            FormLens::Tied(best) => {
                let names: Vec<_> = best
                    .iter()
                    .map(|kept| kept.template.name.as_str())
                    .collect();
                Some(t.get_with("form-lens-tied", "names", &names.join(", ")))
            }
            _ => None,
        };
        Some(FormLensBar {
            choices,
            remember: stored.map(|id| format!("/equipe/acervo/instancia/{}/modelo", id.0)),
            instance: stored.map(|id| id.0),
            tied,
            show_all: matches!(drawn, FormLens::Template(_))
                .then(|| t.get_numbers("form-lens-show-all", &[("count", numbered(fields))])),
        })
    }

    /// Draws the blocks of a form that creates, and the choice above them.
    pub(crate) fn draw(
        &self,
        t: &I18n,
        parts: &mut [FormPart],
        work: &Description,
        instance: &Description,
    ) -> Option<FormLensBar> {
        let kinds = RecordKinds::of(work, instance);
        for part in &mut *parts {
            let entity = if part.name == "work" {
                EntityKind::Work
            } else {
                EntityKind::Instance
            };
            part.sections = self.arrange(t, entity, std::mem::take(&mut part.sections), &kinds);
            if let (Some(today), FormLens::Template(kept)) =
                (self.fresh, lens(&self.templates, self.choice, &kinds))
            {
                starting::fill(t, entity, &mut part.sections, &kept.template, today);
            }
        }
        let fields = parts.iter().map(|part| count(&part.sections)).sum();
        self.bar(t, &kinds, fields, None)
    }
}

/// How many fields `sections` have.
pub(crate) fn count(sections: &[FormSection]) -> usize {
    sections.iter().map(|section| section.fields.len()).sum()
}

/// Marks the fields of `entity` that `template` requires or recommends. One that stands for
/// several is asked for as the most wanted of them (item 9b).
fn mark_demands(entity: EntityKind, sections: &mut [FormSection], template: &FormTemplate) {
    for kept in template
        .fields()
        .filter(|kept| kept.field.entity() == entity && !kept.field.is_fixed())
    {
        let key = match kept.demand {
            Demand::Required => REQUIRED,
            Demand::Recommended => "form-demand-recommended",
            Demand::Optional | Demand::Folded => continue,
        };
        let mut fields = sections.iter_mut().flat_map(|section| &mut section.fields);
        if let Some(field) = fields.find(|field| is_of(entity, field, kept.field))
            && field.asked.demand != Some(REQUIRED)
        {
            field.asked.demand = Some(key);
        }
    }
}

/// Whether `field`, in the form of `entity`, is one of those the template calls `named`
/// (item 3d).
pub(super) fn is_of(entity: EntityKind, field: &FormField, named: FieldName) -> bool {
    match (entity, field.change) {
        // One field holds the five relations between Works.
        (EntityKind::Work, "Relations") => matches!(
            named.property(),
            "translationOf" | "derivativeOf" | "partOf" | "supplementTo" | "continues"
        ),
        (EntityKind::Instance, "Hosts") => named.property() == "partOf",
        (EntityKind::Instance, "Place") => named.property() == "provisionActivity.place",
        (EntityKind::Instance, "Publisher") => named.property() == "provisionActivity.agent",
        (EntityKind::Instance, "Date") => named.property() == "provisionActivity.date",
        _ => field.term == named.property(),
    }
}

/// `sections` as `template` shows them: its sections with the fields of `entity`, then the
/// other fields in the sections they were in, out of sight.
fn arranged(
    entity: EntityKind,
    sections: Vec<FormSection>,
    template: &FormTemplate,
) -> Vec<FormSection> {
    let mut left = sections;
    let mut take = |wanted: &dyn Fn(&FormField) -> bool| -> Vec<FormField> {
        let mut taken = Vec::new();
        for section in &mut left {
            let fields = std::mem::take(&mut section.fields);
            let (yes, no): (Vec<_>, Vec<_>) = fields.into_iter().partition(|field| wanted(field));
            taken.extend(yes);
            section.fields = no;
        }
        taken
    };
    // What is no property opens and closes the block (item 3c).
    let classes = take(&|field| field.change == "Classes");
    let opac = take(&|field| field.change == "OpacHidden");
    let mut drawn = Vec::new();
    for section in &template.sections {
        let mut fields = Vec::new();
        for kept in section
            .fields
            .iter()
            .filter(|kept| kept.field.entity() == entity)
        {
            let mut taken = take(&|field| is_of(entity, field, kept.field));
            for field in &mut taken {
                field.tucked = kept.demand == Demand::Folded;
            }
            // The library's words are of the first field the name brings (item 18c).
            if let Some(first) = taken.first_mut() {
                first.asked.name.clone_from(&kept.label);
                first.asked.help.clone_from(&kept.help);
            }
            fields.extend(taken);
        }
        if !fields.is_empty() {
            drawn.push(FormSection {
                heading_key: None,
                name: Some(section.name.clone()),
                folded: section.folded,
                out: false,
                fields,
            });
        }
    }
    if let Some(first) = drawn.first_mut() {
        first.fields.splice(0..0, classes);
    }
    if let Some(last) = drawn.last_mut() {
        last.fields.extend(opac);
    }
    left.retain(|section| !section.fields.is_empty());
    for section in &mut left {
        section.out = true;
    }
    drawn.append(&mut left);
    drawn
}

/// What is chosen for the form of a stored record.
#[derive(Deserialize)]
pub(crate) struct Choice {
    modelo: String,
}

/// `POST /equipe/acervo/instancia/{id}/modelo`: remembers what the form of the record is
/// drawn by (item 1c). The record does not change.
pub(super) async fn choose(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(choice): Json<Choice>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let Some(store) = state.form_templates.as_ref().map(Arc::clone) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !session.identity.can(Permission::Cataloguing) {
        return crate::refusal::lacks(&[Permission::Cataloguing]);
    }
    let token = headers
        .get(CSRF_HEADER)
        .and_then(|token| token.to_str().ok());
    if !tokens_match(&session.csrf, token.unwrap_or_default()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(choice) = read_choice(&choice.modelo) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let command = FormTemplateCommand::Choose {
        instance: InstanceId(id),
        choice,
    };
    match send(&store, &session, command).await {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        // The record or the template is gone.
        Err(FormTemplateError::Refused(_)) => StatusCode::NOT_FOUND.into_response(),
        Err(error) => super::failed(&error),
    }
}

#[cfg(test)]
#[path = "lens_tests.rs"]
mod tests;
