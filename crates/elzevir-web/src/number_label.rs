// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own label with a call number that is not saved yet, for the trial of a
//! profile and the preview of the item grid (docs/specs/catalog/call-number.md, sections 39
//! and 40; labels.md, item 81). Nothing is saved or printed.
use std::collections::HashMap;
use std::sync::Arc;

use elzevir_app::label_reading::{LabelReader, label_values};
use elzevir_app::printing::LabelPrinter;
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_domain::label_design::{Arrangement, LabelValues, Part, Plan, PlanWarning, plan};
use elzevir_web_templates::I18n;
use serde_json::{Value, json};

use super::PreviewRow;
use crate::AppState;
use crate::quick_labels::{Defaults, QuickRefusal, defaults_of};

/// What draws a label with a proposed number: the defaults a quick print uses.
struct NumberLabels<'a> {
    t: &'a I18n,
    printer: &'a Arc<dyn LabelPrinter>,
    reader: &'a Arc<dyn LabelReader>,
    defaults: Defaults,
}

/// `values` with `text` as `part`, which is left out when it is empty.
fn put(values: &mut LabelValues, part: Part, text: &str) {
    values.0.retain(|(present, _)| *present != part);
    let text = text.trim();
    if !text.is_empty() {
        values.0.push((part, text.to_owned()));
    }
}

/// Whether some text of `plan` does not fit its label.
fn is_cut(plan: &Plan) -> bool {
    plan.warnings
        .iter()
        .any(|warning| matches!(warning, PlanWarning::Cut { .. }))
}

impl<'a> NumberLabels<'a> {
    /// [`QuickRefusal::NoDefaults`] when the library's labels do not come from a design or
    /// that design does not print the call number.
    fn of(state: &'a AppState) -> Result<Self, QuickRefusal> {
        let own_template = state
            .printer
            .as_ref()
            .is_some_and(|printer| printer.custom_spine_labels());
        let (Some(printer), Some(reader), false) = (
            state.label_printer.as_ref(),
            state.label_reader.as_ref(),
            own_template,
        ) else {
            return Err(QuickRefusal::NoDefaults);
        };
        let defaults = defaults_of(state)?;
        let shows_number = defaults.design.arrangement != Arrangement::BarcodeOnly
            && defaults
                .design
                .elements
                .iter()
                .any(|element| element.parts.contains(&Part::CallNumber));
        if !shows_number {
            return Err(QuickRefusal::NoDefaults);
        }
        Ok(Self {
            t: &state.inner.i18n,
            printer,
            reader,
            defaults,
        })
    }

    /// The plan of one label, by itself, with `number` as its call number.
    fn plan(&self, values: &LabelValues, number: &str) -> Result<Plan, QuickRefusal> {
        let mut values = values.clone();
        put(&mut values, Part::CallNumber, number);
        plan(
            &self.defaults.sheet,
            &self.defaults.adjustment,
            &self.defaults.design,
            1,
            &[values],
            self.printer.measure(),
        )
        .ok()
        .and_then(Plan::first_alone)
        .ok_or(QuickRefusal::Failed)
    }

    /// The drawing with its words, for the page.
    fn drawn(&self, values: &LabelValues, number: &str) -> Result<Value, QuickRefusal> {
        let plan = self.plan(values, number)?;
        let svg = self
            .printer
            .label_svg(&plan)
            .map_err(|_| QuickRefusal::Failed)?;
        let lines: Vec<&str> = plan
            .labels
            .iter()
            .flat_map(|label| &label.lines)
            .map(|line| line.text.as_str())
            .collect();
        Ok(json!({
            "title": self.t.get("call-trial-label"),
            "svg": svg,
            "alt": self.t.get_with("call-trial-label-lines", "lines", &lines.join(" | ")),
            "note": is_cut(&plan).then(|| self.t.get("call-trial-label-cut")),
        }))
    }

    /// What the label of each row prints besides its number: the saved Item, or the
    /// Instance for a new one, with the copy and inventory numbers in the grid.
    fn values(
        &self,
        instance: InstanceId,
        rows: &[PreviewRow],
    ) -> Result<Vec<LabelValues>, QuickRefusal> {
        let failed = |_| QuickRefusal::Failed;
        let saved: Vec<ItemId> = rows.iter().filter_map(|row| row.item.map(ItemId)).collect();
        let saved: HashMap<ItemId, LabelValues> = self
            .reader
            .label_sources(&saved)
            .map_err(failed)?
            .iter()
            .map(|source| (source.item, label_values(source)))
            .collect();
        let new = self
            .reader
            .instance_label(instance)
            .map_err(failed)?
            .unwrap_or_default();
        Ok(rows
            .iter()
            .map(|row| {
                let of_item = row.item.and_then(|item| saved.get(&ItemId(item)));
                let mut values = of_item.unwrap_or(&new).clone();
                put(&mut values, Part::CopyNumber, &row.copy);
                put(&mut values, Part::AccessionNumber, &row.inventory);
                values
            })
            .collect())
    }

    /// Adds the label of the only number of `answer` and of each other number it offers, or,
    /// for several rows, a sentence on each number that does not fit.
    fn add(
        &self,
        instance: InstanceId,
        rows: &[PreviewRow],
        answer: &mut Value,
    ) -> Result<(), QuickRefusal> {
        let values = self.values(instance, rows)?;
        let numbers: Vec<String> = texts(&answer["values"]).collect();
        if let ([of_row], [number]) = (&*values, &*numbers) {
            set(answer, 0, "label", self.drawn(of_row, number)?);
            let options = answer.pointer_mut("/sources/0/alternatives/options");
            for option in options.and_then(Value::as_array_mut).into_iter().flatten() {
                let number = option["number"].as_str().unwrap_or_default().to_owned();
                option["label"] = self.drawn(of_row, &number)?;
            }
            return Ok(());
        }
        for (index, (of_row, number)) in values.iter().zip(&numbers).enumerate() {
            if is_cut(&self.plan(of_row, number)?) {
                set(answer, index, "fit", json!(self.t.get("call-label-cut")));
            }
        }
        Ok(())
    }
}

/// Sets `key` of the row at `index` in what `answer` says of each row.
fn set(answer: &mut Value, index: usize, key: &str, value: Value) {
    let rows = answer.get_mut("sources").and_then(Value::as_array_mut);
    if let Some(row) = rows.and_then(|rows| rows.get_mut(index)) {
        row[key] = value;
    }
}

/// The strings of a JSON list.
fn texts(list: &Value) -> impl Iterator<Item = String> + '_ {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|text| text.as_str().map(str::to_owned))
}

/// The label of the saved `item` with `number`: the drawing with its words, a sentence when
/// it fails, or nothing without printing defaults. It blocks.
pub(crate) fn label_with(state: &AppState, item: ItemId, number: &str) -> Value {
    let drawn = NumberLabels::of(state).and_then(|labels| {
        let sources = labels
            .reader
            .label_sources(&[item])
            .map_err(|_| QuickRefusal::Failed)?;
        let source = sources.first().ok_or(QuickRefusal::Failed)?;
        labels.drawn(&label_values(source), number)
    });
    match drawn {
        Ok(label) => label,
        Err(QuickRefusal::NoDefaults) => Value::Null,
        Err(QuickRefusal::Failed) => {
            json!({"note": state.inner.i18n.get("call-trial-label-failed")})
        }
    }
}

/// Adds to the `answer` of the grid's preview how its numbers stand on the label. It blocks.
pub(super) fn add_labels(
    state: &AppState,
    instance: InstanceId,
    rows: &[PreviewRow],
    answer: &mut Value,
) {
    // Without values the preview asks something of the person, and there is no label.
    if answer["values"].as_array().is_none_or(Vec::is_empty) {
        return;
    }
    let added = NumberLabels::of(state).and_then(|labels| labels.add(instance, rows, answer));
    if let Err(QuickRefusal::Failed) = added {
        let note = state.inner.i18n.get("call-trial-label-failed");
        if rows.len() == 1 {
            set(answer, 0, "label", json!({"note": note}));
        } else {
            set(answer, 0, "fit", json!(note));
        }
    }
}
