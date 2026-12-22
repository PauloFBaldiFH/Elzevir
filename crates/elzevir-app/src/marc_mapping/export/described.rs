// SPDX-License-Identifier: GPL-3.0-or-later
//! Fields that hold statements of the Work and of the Instance, such as other titles and
//! typed notes (bibframe-completo.md, item 29).

use elzevir_domain::statement::{Description, Statement};
use elzevir_marc::{Field, Record};

use super::super::DataField;
use super::super::titles::Owner;
use super::fields::data_field;
use super::{mapped, rebuild};

/// How a group of fields maps to statements and back.
pub(super) struct StatementFields {
    /// The tags of the group, in tag order.
    pub(super) tags: &'static [&'static [u8; 3]],
    /// The statement one field gives, with its entity.
    pub(super) read: fn([u8; 3], DataField<'_>) -> Option<(Owner, Statement)>,
    /// The field a statement is written as; `None` for a statement of another group.
    pub(super) write: fn(Owner, &Statement) -> Option<Field>,
}

/// Rewrites the group's fields when its statements differ from those of `before`. A
/// statement that did not change keeps its original field, even where a new one would go
/// to another tag (a `787` with a title alone says what a `740` says).
pub(super) fn write(
    out: &mut Record,
    group: &StatementFields,
    work: &Description,
    instance: &Description,
    before: Option<(&Description, &Description)>,
) {
    let wanted = of_group(group, work, instance);
    if before.is_some_and(|(work, instance)| of_group(group, work, instance) == wanted) {
        return;
    }
    let tags = tags_of(group, &mapped(out, group.tags, group.read), &wanted);
    for tag in group.tags {
        let current = mapped(out, &[tag], group.read);
        let of_tag: Vec<(Owner, Statement)> = wanted
            .iter()
            .zip(&tags)
            .filter(|(_, of)| *of == *tag)
            .map(|(entry, _)| entry.clone())
            .collect();
        rebuild(
            out,
            &current,
            &of_tag,
            |(owner, statement)| {
                (group.write)(*owner, statement).unwrap_or_else(|| data_field(**tag, *b"  ", &[]))
            },
            |_, _| None,
        );
    }
}

/// The tag each of `wanted` goes to: that of the original field that says it, each field
/// counted once, or else that of the field it is written as.
fn tags_of(
    group: &StatementFields,
    originals: &[(usize, (Owner, Statement), Field)],
    wanted: &[(Owner, Statement)],
) -> Vec<[u8; 3]> {
    let mut used = vec![false; originals.len()];
    wanted
        .iter()
        .filter_map(|entry| {
            let original = originals
                .iter()
                .zip(used.iter_mut())
                .find(|((_, said, _), used)| !**used && said == entry);
            if let Some(((_, _, field), used)) = original {
                *used = true;
                return Some(*field.tag().as_bytes());
            }
            (group.write)(entry.0, &entry.1).map(|field| *field.tag().as_bytes())
        })
        .collect()
}

fn of_group(
    group: &StatementFields,
    work: &Description,
    instance: &Description,
) -> Vec<(Owner, Statement)> {
    [(Owner::Work, work), (Owner::Instance, instance)]
        .into_iter()
        .flat_map(|(owner, description)| {
            description
                .statements
                .iter()
                .filter(move |statement| (group.write)(owner, statement).is_some())
                .map(move |statement| (owner, statement.clone()))
        })
        .collect()
}
