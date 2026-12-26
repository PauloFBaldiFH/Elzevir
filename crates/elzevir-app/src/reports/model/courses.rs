// SPDX-License-Identifier: GPL-3.0-or-later
//! The periods of the courses, the Items set aside for them, and the titles they ask for
//! (docs/specs/operations/reports.md, "Courses in a report").
//!
//! A course has nothing of its own but its name, its number and its department, so a period says
//! them, and nobody has to go from a period to its course.

use super::super::projections::Owner;
use super::entities::{COLLECTIONS, LOCATIONS, POLICIES, POSITION};
use super::{
    Arm, Entity, EntityId, Field, Kind, Link, Many, Relation, Rows, Scope, Source, Stored,
};
use crate::staff::Permission;

/// Whoever opens the pages of the courses (docs/specs/circulation/course-reserves.md, item 20).
const NEEDS: &[Permission] = &[
    Permission::CourseReserves,
    Permission::CourseItemsAdd,
    Permission::CourseItemsRemove,
];

/// The period a row belongs to.
const PERIOD: Relation = Relation {
    name: "period",
    label: "studio-entity-course-period",
    link: Link::Column("offering_id"),
    target: EntityId::CoursePeriod,
    optional: false,
    whole: false,
};

/// How many rows a period has.
const fn count(name: &'static str, label: &'static str, list: &'static [&'static str]) -> Field {
    Field {
        source: Source::Rows(Rows {
            through: list,
            only: None,
            whole: true,
        }),
        ..Field::new(name, label, Kind::Number)
    }
}

pub(super) static COURSE_PERIOD: Entity = Entity {
    name: "course_period",
    label: "studio-entity-course-period",
    owner: Owner::Circulation,
    scope: Scope::Institution,
    needs: NEEDS,
    stored: Stored::Arms(&[Arm {
        table: "course_offerings",
        columns: &[
            ("id", "id"),
            ("course", COURSE),
            ("number", NUMBER),
            ("department", DEPARTMENT),
            ("term", "CAST(nullif(term, '') AS TEXT)"),
            ("class", "CAST(nullif(class, '') AS TEXT)"),
            ("instructors", INSTRUCTORS),
            ("first_day", "first_day"),
            ("last_day", "last_day"),
            ("is_on", "is_on"),
            ("places", "places"),
        ],
    }]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-course-period-id", Kind::Identifier),
        Field::new("course", "courses-course", Kind::Text).optional(),
        Field::new("number", "studio-field-course-number", Kind::Text).optional(),
        Field::new("department", "courses-department", Kind::Text).optional(),
        Field::new("term", "courses-term", Kind::Text).optional(),
        Field::new("class", "courses-class", Kind::Text).optional(),
        Field::new("instructors", "courses-instructors", Kind::Text).optional(),
        Field::new("first_day", "courses-first-day", Kind::Date),
        Field::new("last_day", "courses-last-day", Kind::Date).optional(),
        Field::new("switched_on", "studio-field-course-on", Kind::YesNo).column("is_on"),
        Field::new("places", "courses-places", Kind::Number).optional(),
        count("item_count", "studio-field-course-items", &["items"]),
        count("entry_count", "studio-field-course-entries", &["entries"]),
    ],
    relations: &[],
    many: &[
        Many {
            name: "items",
            label: "studio-many-course-items",
            target: EntityId::CourseItem,
            column: "offering_id",
        },
        Many {
            name: "entries",
            label: "studio-many-course-entries",
            target: EntityId::CourseEntry,
            column: "offering_id",
        },
    ],
};

const COURSE: &str =
    "CAST((SELECT c.name FROM courses c WHERE c.id = course_offerings.course_id) AS TEXT)";
const NUMBER: &str =
    "CAST((SELECT c.number FROM courses c WHERE c.id = course_offerings.course_id) AS TEXT)";
const DEPARTMENT: &str =
    "CAST((SELECT c.department FROM courses c WHERE c.id = course_offerings.course_id) AS TEXT)";
/// The names in the order of the period, in one text.
const INSTRUCTORS: &str = "CAST((SELECT group_concat(t.name, '; ') FROM (SELECT i.name \
     FROM course_instructors i WHERE i.offering_id = course_offerings.id ORDER BY i.position) t) \
     AS TEXT)";

/// One Item set aside for one period. The Item itself says its own policy and place, so a report
/// can show both side by side.
pub(super) static COURSE_ITEM: Entity = Entity {
    name: "course_item",
    label: "studio-entity-course-item",
    owner: Owner::Circulation,
    scope: Scope::Institution,
    needs: NEEDS,
    stored: Stored::Arms(&[Arm {
        table: "course_item_rules",
        columns: &[
            ("offering_id", "offering_id"),
            ("item_id", "item_id"),
            ("policy_id", "policy_id"),
            ("sublocation_id", "sublocation_id"),
            ("collection_id", "collection_id"),
            ("put_back_on", "put_back_on"),
            ("loan_count", LENT_IN_THE_PERIOD),
        ],
    }]),
    key: &["offering_id", "item_id"],
    erased: None,
    fields: &[
        Field::new("policy", "studio-field-course-policy", POLICIES)
            .column("policy_id")
            .optional(),
        Field::new("location", "studio-field-course-location", LOCATIONS)
            .column("sublocation_id")
            .optional(),
        Field::new("collection", "studio-field-course-collection", COLLECTIONS)
            .column("collection_id")
            .optional(),
        Field::new("put_back_on", "studio-field-course-put-back", Kind::Date).optional(),
        Field::new("loan_count", "studio-field-course-loans", Kind::Number),
    ],
    relations: &[
        PERIOD,
        Relation {
            name: "item",
            label: "studio-entity-item",
            link: Link::Column("item_id"),
            target: EntityId::Item,
            optional: false,
            whole: false,
        },
    ],
    many: &[],
};

/// The loans of the Item made on a day of the period, open or returned. A loan is made by the
/// rule of its own day, and keeps it (docs/specs/circulation/course-reserves.md, item 7).
const LENT_IN_THE_PERIOD: &str = "CAST((SELECT (SELECT count(*) FROM loans l \
     WHERE l.item_id = course_item_rules.item_id AND substr(l.issued_at, 1, 10) \
     BETWEEN o.first_day AND coalesce(o.last_day, '9999-12-31')) \
     + (SELECT count(*) FROM returned_loans r \
     WHERE r.item_id = course_item_rules.item_id AND substr(r.issued_at, 1, 10) \
     BETWEEN o.first_day AND coalesce(o.last_day, '9999-12-31')) \
     FROM course_offerings o WHERE o.id = course_item_rules.offering_id) AS INTEGER)";

/// One title a period asks for.
pub(super) static COURSE_ENTRY: Entity = Entity {
    name: "course_entry",
    label: "studio-entity-course-entry",
    owner: Owner::Circulation,
    scope: Scope::Institution,
    needs: NEEDS,
    stored: Stored::Arms(&[Arm {
        table: "course_entries",
        columns: &[
            ("id", "id"),
            ("offering_id", "offering_id"),
            ("title", "title"),
            ("complementary", "complementary"),
            ("position", "position"),
            (
                "any_edition",
                "CAST(EXISTS (SELECT 1 WHERE work_id IS NOT NULL) AS INTEGER)",
            ),
            ("instance_id", "instance_id"),
            ("work_id", WORK),
            ("copy_count", COPIES),
            ("aside_count", ASIDE),
        ],
    }]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-course-entry-id", Kind::Identifier),
        Field::new("title", "studio-field-course-title", Kind::Text),
        Field::new(
            "complementary",
            "studio-field-course-complementary",
            Kind::YesNo,
        ),
        POSITION,
        Field::new(
            "any_edition",
            "studio-field-course-any-edition",
            Kind::YesNo,
        ),
        Field::new("copy_count", "studio-field-course-copies", Kind::Number),
        Field::new("aside_count", "studio-field-course-aside", Kind::Number),
    ],
    relations: &[
        PERIOD,
        // An entry for any edition, or for a book that is not in the catalog, has none.
        Relation {
            name: "instance",
            label: "staff-fields-instance",
            link: Link::Column("instance_id"),
            target: EntityId::Instance,
            optional: true,
            whole: false,
        },
        Relation {
            name: "work",
            label: "staff-fields-work",
            link: Link::Column("work_id"),
            target: EntityId::Work,
            optional: true,
            whole: false,
        },
    ],
    many: &[],
};

/// The Work of the entry, or that of the edition it asks for.
const WORK: &str = "coalesce(work_id, (SELECT n.work_id FROM instances n \
     WHERE n.id = course_entries.instance_id))";
/// The Items of the edition, or of every edition when any serves, but the lost and withdrawn.
const COPIES: &str = "CAST((SELECT count(*) FROM items i WHERE i.lost = 0 AND i.withdrawn = 0 \
     AND i.instance_id IN (SELECT n.id FROM instances n \
     WHERE n.id = course_entries.instance_id OR n.work_id = course_entries.work_id)) AS INTEGER)";
/// Those of them the period has aside.
const ASIDE: &str = "CAST((SELECT count(*) FROM course_item_rules r JOIN items i ON i.id = r.item_id \
     WHERE r.offering_id = course_entries.offering_id AND i.lost = 0 AND i.withdrawn = 0 \
     AND i.instance_id IN (SELECT n.id FROM instances n \
     WHERE n.id = course_entries.instance_id OR n.work_id = course_entries.work_id)) AS INTEGER)";
