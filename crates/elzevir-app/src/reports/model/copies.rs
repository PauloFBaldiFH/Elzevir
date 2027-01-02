// SPDX-License-Identifier: GPL-3.0-or-later
//! The copies of articles made from the shelves of the library
//! (docs/specs/operations/reports.md, "Copies of articles in a report").

use super::super::projections::Owner;
use super::{Arm, Entity, EntityId, Field, FixedList, Kind, Link, Relation, Scope, Source, Stored};
use crate::staff::Permission;

/// What the request of the copy says in this column.
macro_rules! request {
    ($column:literal) => {
        concat!(
            "(SELECT r.",
            $column,
            " FROM interlibrary_requests r WHERE r.id = article_copies.request_id)"
        )
    };
}

/// The same of a text, which is missing when it is empty.
macro_rules! said {
    ($column:literal) => {
        concat!(
            "CAST((SELECT nullif(r.",
            $column,
            ", '') FROM interlibrary_requests r WHERE r.id = article_copies.request_id) AS TEXT)"
        )
    };
}

/// `elzevir_domain::interlibrary::RequestState::code`, of those a copy goes through.
const STATE: &str = "CAST((SELECT CASE r.state WHEN 'asked' THEN 1 WHEN 'approved' THEN 2 \
     WHEN 'promised' THEN 4 WHEN 'delivered' THEN 9 WHEN 'refused' THEN 10 ELSE 11 END \
     FROM interlibrary_requests r WHERE r.id = article_copies.request_id) AS INTEGER)";
const DAYS: &str = "CAST((SELECT julianday(r.finished_on) - julianday(r.asked_on) \
     FROM interlibrary_requests r WHERE r.id = article_copies.request_id \
     AND r.state = 'delivered') AS INTEGER)";

/// One copy asked for (docs/specs/circulation/article-copies.md).
pub(super) static ARTICLE_COPY: Entity = Entity {
    name: "article_copy",
    label: "studio-entity-copy",
    owner: Owner::Circulation,
    scope: Scope::GrantedBranch(&["branch_id"]),
    needs: &[Permission::ArticleCopies],
    stored: Stored::Arms(&[Arm {
        table: "article_copies",
        columns: &[
            ("id", "request_id"),
            ("state", STATE),
            (
                "format",
                "CAST(CASE format WHEN 'paper' THEN 1 ELSE 2 END AS INTEGER)",
            ),
            ("patron_id", request!("patron_id")),
            ("branch_id", request!("branch_id")),
            ("instance_id", "instance_id"),
            ("item_id", "item_id"),
            ("record", "title"),
            ("title", request!("title")),
            ("author", said!("author")),
            ("volume", said!("volume")),
            ("issue", said!("issue")),
            ("date", said!("year")),
            ("pages", said!("pages")),
            ("chapters", "CAST(nullif(chapters, '') AS TEXT)"),
            ("contents_only", "contents_only"),
            ("asked_on", request!("asked_on")),
            ("finished_on", request!("finished_on")),
            ("days", DAYS),
            ("reason", said!("reason")),
            ("from_portal", request!("from_portal")),
        ],
    }]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-copy-id", Kind::Identifier),
        Field::new(
            "state",
            "studio-field-copy-state",
            Kind::Fixed(FixedList::CopyState),
        ),
        Field::new(
            "format",
            "studio-field-copy-format",
            Kind::Fixed(FixedList::CopyFormat),
        ),
        Field::new("record", "studio-field-copy-record", Kind::Text),
        Field::new("title", "studio-field-copy-title", Kind::Text),
        Field::new("author", "studio-field-copy-author", Kind::Text).optional(),
        Field::new("volume", "studio-field-copy-volume", Kind::Text).optional(),
        Field::new("issue", "studio-field-copy-issue", Kind::Text).optional(),
        Field::new("date", "studio-field-copy-date", Kind::Text).optional(),
        Field::new("pages", "studio-field-copy-pages", Kind::Text).optional(),
        Field::new("chapters", "studio-field-copy-chapters", Kind::Text).optional(),
        Field::new("contents_only", "studio-field-copy-contents", Kind::YesNo),
        Field::new("asked_on", "studio-field-copy-asked-on", Kind::Date),
        Field {
            source: Source::Set("finished_on"),
            ..Field::new("finished", "studio-field-copy-finished", Kind::YesNo)
        },
        Field::new("finished_on", "studio-field-copy-finished-on", Kind::Date).optional(),
        Field::new("days", "studio-field-copy-days", Kind::Number).optional(),
        Field::new("reason", "studio-field-copy-reason", Kind::Text).optional(),
        Field::new("made_on_opac", "studio-field-copy-on-opac", Kind::YesNo).column("from_portal"),
    ],
    relations: &[
        Relation {
            name: "instance",
            label: "studio-relation-copy-instance",
            link: Link::Column("instance_id"),
            target: EntityId::Instance,
            optional: true,
            whole: false,
        },
        Relation {
            name: "item",
            label: "studio-relation-copy-item",
            link: Link::Column("item_id"),
            target: EntityId::Item,
            optional: true,
            whole: false,
        },
        Relation {
            name: "branch",
            label: "studio-relation-copy-branch",
            link: Link::Column("branch_id"),
            target: EntityId::Branch,
            optional: false,
            whole: false,
        },
        // The branch of the copy knows for whom it is, wherever they are registered.
        Relation {
            name: "patron",
            label: "studio-entity-patron",
            link: Link::Column("patron_id"),
            target: EntityId::Patron,
            optional: true,
            whole: true,
        },
    ],
    many: &[],
};
