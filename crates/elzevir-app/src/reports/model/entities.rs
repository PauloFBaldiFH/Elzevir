// SPDX-License-Identifier: GPL-3.0-or-later
//! The entities of the catalog, one line per field
//! (docs/specs/operations/reports.md, "Report model").

use super::super::projections::Owner;
use super::{CodeList, Entity, EntityId, Field, Kind, Relation, Scope};

const POLICIES: Kind = named_rows("circulation_policies");
const LOCATIONS: Kind = named_rows("sublocations");
const COLLECTIONS: Kind = named_rows("collections");

const CLASSIFICATION_SCHEMES: Kind = Kind::Coded(CodeList {
    table: "terms",
    key: "id",
    label: "label",
    only: None,
    zero_is_missing: false,
});

/// A record the library creates, named by itself.
const fn named_rows(table: &'static str) -> Kind {
    Kind::Coded(CodeList {
        table,
        key: "id",
        label: "name",
        only: None,
        zero_is_missing: false,
    })
}

/// The names the library gives one kind of Item status. Zero is no status.
const fn status(kind: &'static str) -> Kind {
    Kind::Coded(CodeList {
        table: "item_status_names",
        key: "number",
        label: "label",
        only: Some(("kind", kind)),
        zero_is_missing: true,
    })
}

pub(super) static ITEM: Entity = Entity {
    name: "item",
    label: "studio-entity-item",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    table: "items",
    key: "id",
    fields: &[
        Field::new("id", "studio-item", Kind::Identifier),
        Field::new("barcode", "items-column-barcode", Kind::Text).optional(),
        Field::new("inventory_number", "items-column-inventory", Kind::Text).optional(),
        Field::new("call_number", "items-column-call-number", Kind::Text).optional(),
        Field::new("copy_number", "item-batches-field-copy_number", Kind::Text).optional(),
        Field::new("policy", "item-batches-field-policy", POLICIES).column("policy_id"),
        Field::new("location", "item-batches-field-location", LOCATIONS)
            .column("sublocation_id")
            .optional(),
        Field::new("collection", "item-batches-field-collection", COLLECTIONS)
            .column("collection_id")
            .optional(),
        Field::new("acquired_on", "item-batches-field-acquired_on", Kind::Date).optional(),
        Field::new("last_seen", "studio-field-last-seen", Kind::Date).optional(),
        Field::new("price", "item-batches-field-price", Kind::Money)
            .column("price_cents")
            .optional(),
        Field::new(
            "replacement_price",
            "item-batches-field-replacement_price",
            Kind::Money,
        )
        .column("replacement_price_cents")
        .optional(),
        Field::new("lost", "item-batches-field-lost", Kind::YesNo),
        Field::new("lost_status", "studio-field-lost-status", status("lost"))
            .column("lost")
            .optional(),
        Field::new("lost_on", "studio-field-lost-on", Kind::Date).optional(),
        Field::new("damaged", "item-batches-field-damaged", Kind::YesNo),
        Field::new(
            "damaged_status",
            "studio-field-damaged-status",
            status("damaged"),
        )
        .column("damaged")
        .optional(),
        Field::new("damaged_on", "studio-field-damaged-on", Kind::Date).optional(),
        Field::new("withdrawn", "item-batches-field-withdrawn", Kind::YesNo),
        Field::new(
            "withdrawn_status",
            "studio-field-withdrawn-status",
            status("withdrawn"),
        )
        .column("withdrawn")
        .optional(),
        Field::new("withdrawn_on", "studio-field-withdrawn-on", Kind::Date).optional(),
        Field::new(
            "not_for_loan",
            "item-batches-field-not_for_loan",
            Kind::YesNo,
        ),
        Field::new(
            "not_for_loan_status",
            "studio-field-not-for-loan-status",
            status("not_for_loan"),
        )
        .column("not_for_loan")
        .optional(),
        Field::new("restricted", "item-batches-field-restricted", Kind::YesNo),
    ],
    relations: &[Relation {
        name: "instance",
        label: "staff-fields-instance",
        column: "instance_id",
        target: EntityId::Instance,
        optional: false,
    }],
};

pub(super) static INSTANCE: Entity = Entity {
    name: "instance",
    label: "studio-entity-instance",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    table: "instances",
    key: "id",
    fields: &[
        Field::new("id", "studio-instance", Kind::Identifier),
        Field::new("title", "staff-fields-title", Kind::Text),
        Field::new("edition", "staff-fields-edition", Kind::Text).optional(),
        Field::new("place", "staff-fields-place", Kind::Text).optional(),
        Field::new("publisher", "staff-fields-publisher", Kind::Text).optional(),
        // As written on the publication ("c1998"), so it is text and not a day.
        Field::new("publication_date", "staff-fields-date", Kind::Text)
            .column("date")
            .optional(),
        Field::new("extent", "staff-fields-extent", Kind::Text).optional(),
        Field::new("series", "staff-fields-series", Kind::Text).optional(),
        Field::new("opac_hidden", "staff-fields-opac-hidden", Kind::YesNo),
    ],
    relations: &[Relation {
        name: "work",
        label: "staff-fields-work",
        column: "work_id",
        target: EntityId::Work,
        optional: false,
    }],
};

pub(super) static WORK: Entity = Entity {
    name: "work",
    label: "studio-entity-work",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    table: "works",
    key: "id",
    fields: &[
        Field::new("id", "studio-work", Kind::Identifier),
        Field::new("title", "staff-fields-preferred-title", Kind::Text),
        Field::new("classification", "staff-fields-classification", Kind::Text).optional(),
        Field::new(
            "classification_scheme",
            "studio-field-classification-scheme",
            CLASSIFICATION_SCHEMES,
        )
        .optional(),
        Field::new("summary", "staff-fields-summary", Kind::Text).optional(),
        Field::new("audience", "staff-fields-audience", Kind::Text).optional(),
    ],
    relations: &[],
};
