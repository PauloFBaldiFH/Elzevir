// SPDX-License-Identifier: GPL-3.0-or-later
//! The diagnosis per column of a recipe and the choice of a cleaning step
//! (ADR 0036, step 5b; spec `import-recipe.md`, "Column diagnosis and
//! declared cleaning", point 8). Counts and row numbers, never a cell; the
//! columns of a patron member go without their headers.
use elzevir_app::import::recipe::rehearse::{ColumnCount, Found};
use elzevir_app::import::recipe::{Clean, DateOrder, Edit, Form, Source, Step};
use elzevir_web_templates::{RecipeColumnView, RecipeFinding, RecipeStepView};
use std::collections::BTreeMap;

/// Takes every `clean-{member}-{position}` field out of the form and declares
/// the steps that differ from the recipe's own. The rehearsal checks that
/// each fits its column's destination.
pub(super) fn declare(
    source: &mut Source,
    fields: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    for (index, member) in (1..).zip(source.members.clone()) {
        for column in &member.columns {
            let name = format!("clean-{index}-{}", column.position);
            let Some(step) = fields.remove(&name) else {
                continue;
            };
            let step: Step = step.parse()?;
            // A column can trim and take a step, which the choice shows as
            // the step: sending it back changes nothing.
            if step != Step::of(column) {
                source
                    .declare(Edit {
                        member: index,
                        position: column.position,
                        step,
                    })
                    .map_err(|error| error.to_string())?;
            }
        }
    }
    Ok(())
}

/// Shapes the diagnosis for the staff screen; `patrons` is the patron member,
/// whose headers are not shown.
pub(super) fn view(
    source: &Source,
    patrons: Option<usize>,
    counts: &[ColumnCount],
) -> Vec<RecipeColumnView> {
    counts
        .iter()
        .map(|count| {
            let column = count
                .member
                .checked_sub(1)
                .and_then(|index| source.members.get(index))
                .and_then(|member| {
                    member
                        .columns
                        .iter()
                        .find(|column| column.position == count.position)
                });
            let declared = column.map_or(Step::None, Step::of);
            RecipeColumnView {
                member: count.member,
                position: count.position,
                header: column
                    .filter(|_| patrons != Some(count.member))
                    .map(|column| column.header.clone()),
                target: count.target.clone(),
                values: count.values,
                findings: findings(count),
                steps: steps(count, declared),
            }
        })
        .collect()
}

/// What was counted, the refusals first.
fn findings(count: &ColumnCount) -> Vec<RecipeFinding> {
    let blank = if count.required {
        "import-recipe-column-blank-required"
    } else {
        "import-recipe-column-blank"
    };
    let one = |key, found: Option<Found>| found.map(|found| (key, found.count, found.first));
    [
        one("import-recipe-column-refused", count.refused),
        one("import-recipe-column-refused-before", count.refused_before),
        one("import-recipe-column-cleaned", count.cleaned),
        one("import-recipe-column-several", count.several),
        one(blank, count.blank),
        one("import-recipe-column-spaced", count.spaced),
    ]
    .into_iter()
    .flatten()
    .chain(
        count
            .forms
            .iter()
            .map(|seen| (form_key(seen.form), seen.count, seen.first)),
    )
    .collect()
}

/// The steps the column can take, the declared one marked, each with the
/// refused values it would leave when the rehearsal worked that out.
fn steps(count: &ColumnCount, declared: Step) -> Vec<RecipeStepView> {
    Step::ALL
        .into_iter()
        .filter(|step| match (step, &count.target) {
            (Step::Clean(clean), Some(target)) => clean.fits(target),
            _ => true,
        })
        .map(|step| RecipeStepView {
            name: step.name(),
            label: step_key(step),
            declared: step == declared,
            left: count
                .steps
                .iter()
                .find(|left| left.step == step.name())
                .map(|left| left.refused),
        })
        .collect()
}

const fn step_key(step: Step) -> &'static str {
    match step {
        Step::None => "import-recipe-step-none",
        Step::Trim => "import-recipe-step-trim",
        Step::Clean(Clean::Identifier) => "import-recipe-step-identifier",
        Step::Clean(Clean::Date(DateOrder::Dmy)) => "import-recipe-step-date-dmy",
        Step::Clean(Clean::Date(DateOrder::Mdy)) => "import-recipe-step-date-mdy",
        Step::Clean(Clean::Date(DateOrder::Ymd)) => "import-recipe-step-date-ymd",
        Step::Clean(Clean::Brackets) => "import-recipe-step-brackets",
    }
}

const fn form_key(form: Form) -> &'static str {
    match form {
        Form::Plain => "import-recipe-form-plain",
        Form::Separated => "import-recipe-form-separated",
        Form::Iso => "import-recipe-form-iso",
        Form::DayFirst => "import-recipe-form-day-first",
        Form::MonthFirst => "import-recipe-form-month-first",
        Form::DayOrMonthFirst => "import-recipe-form-day-or-month-first",
        Form::YearFirst => "import-recipe-form-year-first",
        Form::Other => "import-recipe-form-other",
    }
}
