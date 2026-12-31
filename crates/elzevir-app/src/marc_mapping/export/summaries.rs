// SPDX-License-Identifier: GPL-3.0-or-later
//! The summaries after the first, back to `520` (docs/specs/catalog/marc21-mapping.md,
//! section 1.3).

use elzevir_domain::statement::{Description, Statement, Value, is_other_summary};
use elzevir_marc::Record;

use super::super::summaries::{is_summary, statement};
use super::fields::data_field;
use super::{mapped, rebuild};

/// Rewrites every `520` after the first summary when the summaries of the Work differ from
/// those of `before`. `first`, which is already there, has a field of its own.
pub(super) fn write(
    out: &mut Record,
    first: Option<&str>,
    work: &Description,
    before: Option<&Description>,
) {
    let wanted = of(work);
    if before.is_some_and(|before| of(before) == wanted) {
        return;
    }
    let mut skip = first.is_some();
    let current = mapped(out, &[b"520"], |_, field| {
        if !is_summary(field.indicators) || std::mem::take(&mut skip) {
            return None;
        }
        statement(field)
    });
    rebuild(
        out,
        &current,
        &wanted,
        |summary| {
            let text = match &summary.value {
                Value::Resource(summary) => summary.label.as_deref(),
                _ => None,
            };
            data_field(*b"520", *b"  ", &[(b'a', text.unwrap_or_default())])
        },
        |_, _| None,
    );
}

fn of(work: &Description) -> Vec<Statement> {
    work.statements
        .iter()
        .filter(|statement| is_other_summary(statement))
        .cloned()
        .collect()
}
