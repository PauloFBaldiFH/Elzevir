// SPDX-License-Identifier: GPL-3.0-or-later
//! The subscription form's preview and its tick boxes (docs/specs/serials/subscriptions.md,
//! items 8 to 12 and 23.9).

use std::collections::BTreeSet;

use elzevir_app::serials::Pattern;
use elzevir_app::subscriptions::{SubscriptionLanguage, SubscriptionRefusal};
use elzevir_domain::serial::frequency::{Count, FrequencyRule, TimeUnit};
use elzevir_domain::serial::subscription::{
    DEFAULT_PREVIEW, LengthUnit, PreviewIssue, TermsRefusal,
};
use elzevir_web_templates::{I18n, PreviewRow, SubscriptionPreview, WeekdayBox};
use jiff::civil::Date;

use super::{Fields, Settings, chosen_frequency, chosen_pattern, counters, terms_form};
use crate::patrons::shown;
use crate::serials::subscriptions::number_of;

/// The weekdays as the boxes list them, Monday first; 0 is Sunday.
const WEEK: [u8; 7] = [1, 2, 3, 4, 5, 6, 0];

/// The issues the fields predict, as if no position were irregular (item 9).
struct Predicted<'a> {
    issues: Vec<PreviewIssue>,
    first_issue: Date,
    rule: FrequencyRule,
    pattern: &'a Pattern,
    language: Option<SubscriptionLanguage>,
}

/// The prediction of the fields, or the Fluent keys of what keeps it from being drawn.
fn predicted<'a>(
    fields: &Fields,
    settings: &'a Settings,
) -> Result<Predicted<'a>, Vec<&'static str>> {
    let frequency = chosen_frequency(fields, settings);
    let pattern = chosen_pattern(fields, settings);
    let (Some(frequency), Some(pattern)) = (frequency, pattern) else {
        let mut missing = Vec::new();
        if frequency.is_none() {
            missing.push(SubscriptionRefusal::UnknownFrequency.message_key());
        }
        if pattern.is_none() {
            missing.push(SubscriptionRefusal::UnknownPattern.message_key());
        }
        return Err(missing);
    };
    let (values, inner) = counters(fields, pattern);
    let mut form = terms_form(fields, values, inner);
    // Only what dates and numbers the issues is checked here; the rest when saving. The
    // preview marks the irregular positions itself, from the fields.
    form.call_number = None;
    form.note = None;
    form.staff_note = None;
    form.grace_days = 0;
    form.irregular = BTreeSet::new();
    form.start = form.start.or(form.first_issue);
    if form.length.is_none() && form.end.is_none() {
        // Without a length or an end date the preview shows its first issues (item 10).
        form.length = Some((
            LengthUnit::Issues,
            i64::try_from(DEFAULT_PREVIEW).unwrap_or(1),
        ));
    }
    let terms = form.check(frequency.rule).map_err(|refused| {
        refused
            .into_iter()
            .map(TermsRefusal::message_key)
            .collect::<Vec<_>>()
    })?;
    Ok(Predicted {
        issues: terms.preview(frequency.rule, &pattern.pattern),
        first_issue: terms.first_issue,
        rule: frequency.rule,
        pattern,
        language: SubscriptionLanguage::from_tag(fields.language.trim()),
    })
}

/// Whether `rule` is one issue a day, which offers the weekday boxes (Koha:
/// `daily_options` in `showpredictionpattern.tt`).
fn daily(rule: FrequencyRule) -> bool {
    rule == FrequencyRule::OneEvery {
        unit: TimeUnit::Day,
        units: Count::ONE,
    }
}

/// `date`'s weekday, 0 for Sunday.
fn weekday(date: Date) -> u8 {
    u8::try_from(date.weekday().to_sunday_zero_offset()).unwrap_or(0)
}

/// Whether `issue` has a tick box: after the first, with a date (item 9).
const fn tickable(issue: &PreviewIssue) -> bool {
    issue.position > 1 && issue.published.is_some()
}

/// The irregular positions the fields hold that the rules accept.
fn irregular_positions(fields: &Fields) -> BTreeSet<i64> {
    fields
        .irregular
        .iter()
        .filter_map(|position| position.trim().parse().ok())
        .filter(|position| *position > 0)
        .collect()
}

/// Ticks or unticks the positions of each weekday box changed since the form was drawn
/// (item 9). The script ticks the same boxes at once; this keeps the form working
/// without it.
pub(super) fn apply_weekdays(fields: &mut Fields, settings: &Settings) {
    if fields.weekdays == fields.weekdays_was {
        return;
    }
    let Ok(predicted) = predicted(fields, settings) else {
        return;
    };
    if !daily(predicted.rule) {
        return;
    }
    let mut positions = irregular_positions(fields);
    for issue in predicted.issues.iter().filter(|issue| tickable(issue)) {
        let Some(day) = issue.published.map(weekday) else {
            continue;
        };
        match (
            fields.weekdays.contains(&day),
            fields.weekdays_was.contains(&day),
        ) {
            (true, false) => {
                positions.insert(issue.position);
            }
            (false, true) => {
                positions.remove(&issue.position);
            }
            _ => {}
        }
    }
    fields.irregular = positions.iter().map(ToString::to_string).collect();
}

fn row(t: &I18n, predicted: &Predicted<'_>, issue: &PreviewIssue, irregular: bool) -> PreviewRow {
    let weekday_index = issue.published.map(weekday);
    PreviewRow {
        position: issue.position,
        date: issue
            .published
            .map_or_else(|| t.get("subscriptions-no-date"), |day| shown(t, day)),
        weekday: weekday_index
            .map(|day| t.get(&format!("serial-weekday-short-{day}")))
            .unwrap_or_default(),
        weekday_index,
        number: number_of(
            t,
            Some(predicted.pattern),
            predicted.language,
            issue.values,
            issue.published.unwrap_or(predicted.first_issue),
        ),
        irregular,
        tickable: tickable(issue),
    }
}

/// The weekday boxes of a daily serial: each ticked when every issue on its day is
/// (item 9).
fn weekday_boxes(t: &I18n, rows: &[PreviewRow]) -> Vec<WeekdayBox> {
    WEEK.into_iter()
        .map(|index| {
            let on_day: Vec<_> = rows
                .iter()
                .filter(|row| row.tickable && row.weekday_index == Some(index))
                .collect();
            WeekdayBox {
                index,
                label: t.get(&format!("serial-weekday-{index}")),
                checked: !on_day.is_empty() && on_day.iter().all(|row| row.irregular),
            }
        })
        .collect()
}

/// The preview the fields give (items 8 to 12).
pub(super) fn build(t: &I18n, fields: &Fields, settings: &Settings) -> SubscriptionPreview {
    let predicted = match predicted(fields, settings) {
        Ok(predicted) => predicted,
        Err(mut missing) => {
            missing.dedup();
            let reasons = missing.into_iter().map(|key| t.get(key));
            let message = std::iter::once(t.get("subscription-preview-incomplete"))
                .chain(reasons)
                .collect::<Vec<_>>()
                .join(" ");
            // Nothing typed is lost while the preview cannot be drawn.
            return SubscriptionPreview {
                incomplete: Some(message),
                kept: fields.irregular.clone(),
                skip_numbers: fields.skip_numbers,
                ..SubscriptionPreview::default()
            };
        }
    };
    let positions = irregular_positions(fields);
    let rows: Vec<_> = predicted
        .issues
        .iter()
        .map(|issue| row(t, &predicted, issue, positions.contains(&issue.position)))
        .collect();
    let boxed: BTreeSet<_> = rows
        .iter()
        .filter(|row| row.tickable)
        .map(|row| row.position)
        .collect();
    SubscriptionPreview {
        weekdays: if daily(predicted.rule) {
            weekday_boxes(t, &rows)
        } else {
            Vec::new()
        },
        kept: positions
            .iter()
            .filter(|position| !boxed.contains(position))
            .map(ToString::to_string)
            .collect(),
        rows,
        incomplete: None,
        skip_numbers: fields.skip_numbers,
    }
}
