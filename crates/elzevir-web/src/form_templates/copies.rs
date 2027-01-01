// SPDX-License-Identifier: GPL-3.0-or-later
//! The copies of a record by its template: the columns of the item grid and the form of
//! one copy (docs/specs/catalog/record-templates.md, items 27 to 32).

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::CatalogReadError;
use elzevir_app::form_items::{
    EmptyCell, always_there, empty_cells, property_of, speaks_of_copies,
};
use elzevir_app::items::{GridItem, ItemRow};
use elzevir_domain::catalog::{InstanceId, ItemId, WorkId};
use elzevir_domain::form_template::{Demand, FormTemplate, RecordKinds, TemplateField};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::{FormLensBar, FormSection, GridColumn, I18n};

use super::lens::{Lenses, count};
use super::numbered;
use crate::AppState;
use crate::editing::{CellDemanded, invalid_cell_demands};

/// What draws the copies of one record.
pub(crate) struct Copies {
    pub(super) instance: InstanceId,
    pub(super) lenses: Lenses,
    pub(super) kinds: RecordKinds,
}

impl Copies {
    /// Of `instance`, of `work`; none while no template is on. Blocking.
    ///
    /// # Errors
    ///
    /// When the record cannot be read.
    pub(crate) fn of(
        state: &AppState,
        instance: InstanceId,
        work: WorkId,
    ) -> Result<Option<Self>, CatalogReadError> {
        let lenses = Lenses::read(state, Some(instance), None);
        if lenses.is_empty() {
            return Ok(None);
        }
        let described = |entity, id| {
            let statements = &state.inner.staff_ports.statements;
            statements.description(EntityRef { entity, id })
        };
        let kinds = RecordKinds::of(
            &described(EntityKind::Work, work.0)?,
            &described(EntityKind::Instance, instance.0)?,
        );
        Ok(Some(Self {
            instance,
            lenses,
            kinds,
        }))
    }

    /// Of `instance`; none too when it is gone.
    fn of_instance(
        state: &AppState,
        instance: InstanceId,
    ) -> Result<Option<Self>, CatalogReadError> {
        let view = state.inner.opac.catalog.instance(instance)?;
        view.map_or(Ok(None), |view| Self::of(state, instance, view.work))
    }

    /// Of the record of `item`.
    ///
    /// # Errors
    ///
    /// When the record cannot be read.
    pub(crate) fn of_item(
        state: &AppState,
        item: ItemId,
    ) -> Result<Option<Self>, CatalogReadError> {
        let instance = state.inner.staff_ports.items.instance_of(item)?;
        instance.map_or(Ok(None), |instance| Self::of_instance(state, instance))
    }

    /// The template that draws the copies, when it says something of them.
    fn shown(&self) -> Option<&FormTemplate> {
        let template = &self.lenses.shows(&self.kinds)?.template;
        speaks_of_copies(template).then_some(template)
    }

    /// Puts out of sight the `columns` the template leaves out, and names, helps and marks
    /// the others. Answers what the button that shows every one says (items 27 and 28).
    pub(crate) fn columns(&self, t: &I18n, columns: &mut [GridColumn]) -> Option<String> {
        if let Some(asked) = self.lenses.in_force(&self.kinds) {
            for column in &mut *columns {
                let demand = field_of(&asked.template, column.name).map(|kept| kept.demand);
                column.demand = match demand {
                    Some(Demand::Required) => Some("form-demand-required"),
                    Some(Demand::Recommended) => Some("form-demand-recommended"),
                    _ => None,
                };
            }
        }
        let template = self.shown()?;
        for column in &mut *columns {
            let Some(property) = property_of(column.name) else {
                continue;
            };
            let kept = field_of(template, column.name);
            column.out = kept.is_none() && !always_there(property);
            // A name for two columns would call both the same.
            if let Some(kept) = kept.filter(|_| property == "shelfMark") {
                column.named.clone_from(&kept.label);
            }
            if let Some(kept) = kept.filter(|_| is_first(column.name)) {
                column.help.clone_from(&kept.help);
            }
        }
        let out = columns.iter().any(|column| column.out);
        out.then(|| {
            t.get_numbers(
                "items-show-all-columns",
                &[("count", numbered(columns.len()))],
            )
        })
    }

    /// Draws `sections`, the form of one copy, and what goes above them (item 31).
    pub(crate) fn form(
        &self,
        t: &I18n,
        sections: Vec<FormSection>,
    ) -> (Vec<FormSection>, Option<FormLensBar>) {
        let drawn = self
            .lenses
            .arrange(t, EntityKind::Item, sections, &self.kinds);
        let bar = self.shown().map(|template| FormLensBar {
            choices: Vec::new(),
            remember: None,
            instance: None,
            tied: Some(t.get_with("form-lens-of-copy", "name", &template.name)),
            show_all: Some(
                t.get_numbers("form-lens-show-all", &[("count", numbered(count(&drawn)))]),
            ),
        });
        (drawn, bar)
    }
}

/// The field of `template` that the grid's `column` is of.
fn field_of<'a>(template: &'a FormTemplate, column: &str) -> Option<&'a TemplateField> {
    let property = property_of(column)?;
    template
        .fields()
        .find(|kept| kept.field.entity() == EntityKind::Item && kept.field.property() == property)
}

/// Whether `column` is the first of those of its property, which carries its help.
fn is_first(column: &str) -> bool {
    !matches!(
        column,
        "inventory_number" | "copy_number" | "holding_branch" | "collection"
    )
}

/// The refusal of the `rows` that lack what the template of `instance` requires of a copy;
/// none when they may be saved (item 30). `numbered` says that the save gives an empty
/// barcode one.
pub(crate) async fn refused_rows(
    state: &AppState,
    instance: InstanceId,
    rows: &[ItemRow],
    numbered: bool,
) -> Option<Response> {
    let (asking, sent) = (state.clone(), rows.to_vec());
    let read = tokio::task::spawn_blocking(move || {
        let Some(copies) = Copies::of_instance(&asking, instance)? else {
            return Ok(None);
        };
        let Some(kept) = copies.lenses.in_force(&copies.kinds) else {
            return Ok(None);
        };
        let ports = &asking.inner.staff_ports;
        let stored: Vec<GridItem> = ports.items.grid_items(instance)?;
        let statements = |item: ItemId| {
            ports.statements.statements(EntityRef {
                entity: EntityKind::Item,
                id: item.0,
            })
        };
        let empty = empty_cells(&kept.template, &sent, &stored, numbered, statements)?;
        let t = &asking.inner.i18n;
        let told = empty.iter().map(|cell| said(t, &kept.template.name, cell));
        Ok::<_, CatalogReadError>(Some(told.collect::<Vec<_>>()))
    });
    match read.await {
        Ok(Ok(told)) => told
            .filter(|told| !told.is_empty())
            .map(invalid_cell_demands),
        Ok(Err(_)) | Err(_) => Some(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

fn said(t: &I18n, template: &str, cell: &EmptyCell<'_>) -> CellDemanded {
    let property = cell.field.field.property();
    let name = cell.field.label.clone();
    let name = name.unwrap_or_else(|| crate::quality_rules::property_label(t, property));
    let key = if cell.had {
        "form-demand-emptied"
    } else {
        "items-demand-missing"
    };
    CellDemanded {
        row: cell.row,
        column: cell.column,
        key,
        message: t.get_texts(key, &[("field", &name), ("template", template)]),
    }
}
