// SPDX-License-Identifier: GPL-3.0-or-later
//! Fields that hold statements of the Work and of the Instance, such as other titles and
//! typed notes (bibframe-completo.md, item 29).

use elzevir_domain::statement::{Description, Statement};
use elzevir_marc::{Field, Record, Tag};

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
    /// Fields that say the same kind of statement in the same form: a statement goes to the
    /// first, and to the second when it takes the place of one that was there.
    pub(super) twins: &'static [([u8; 3], [u8; 3])],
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
                (group.write)(*owner, statement).map_or_else(
                    || data_field(**tag, *b"  ", &[]),
                    |field| with_tag(field, **tag),
                )
            },
            |_, _| None,
        );
    }
}

/// `field` under `tag`, which is another only for the twins of a group.
fn with_tag(mut field: Field, tag: [u8; 3]) -> Field {
    if let Field::Data { tag: own, .. } = &mut field {
        *own = Tag::new(tag);
    }
    field
}

/// The tag each of `wanted` goes to: that of the original field that says it, each field
/// counted once, or else that of the field it is written as. A changed statement takes the
/// tag of the twin it was read from.
fn tags_of(
    group: &StatementFields,
    originals: &[(usize, (Owner, Statement), Field)],
    wanted: &[(Owner, Statement)],
) -> Vec<[u8; 3]> {
    let mut used = vec![false; originals.len()];
    let mut take = |fits: &dyn Fn(&(Owner, Statement), &Field) -> bool| {
        let ((_, _, field), used) = originals
            .iter()
            .zip(used.iter_mut())
            .find(|((_, said, field), used)| !**used && fits(said, field))?;
        *used = true;
        Some(*field.tag().as_bytes())
    };
    // Every unchanged statement first, so that a changed one takes only what is left.
    let kept: Vec<Option<[u8; 3]>> = wanted
        .iter()
        .map(|entry| take(&|said, _| said == entry))
        .collect();
    wanted
        .iter()
        .zip(kept)
        .filter_map(|(entry, kept)| {
            kept.or_else(|| {
                let tag = *(group.write)(entry.0, &entry.1)?.tag().as_bytes();
                let twin = (group.twins.iter())
                    .find(|(first, _)| *first == tag)
                    .and_then(|(first, second)| {
                        take(&|_, field| {
                            [first, second].contains(&field.tag().as_bytes())
                        })
                    });
                Some(twin.unwrap_or(tag))
            })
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
