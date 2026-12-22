// SPDX-License-Identifier: GPL-3.0-or-later
//! The entities of the catalog and the branches, one line per field
//! (docs/specs/operations/reports.md, "Report model").

use elzevir_domain::catalog::{IdentifierKind, Vocabulary};

use super::super::projections::Owner;
use super::{
    CodeList, Entity, EntityId, EntryOf, Exposure, Field, FirstOf, FixedList, Kind, Link, Many,
    NoteOf, Pick, Relation, Rows, Scope, Source,
};
use crate::staff::Permission;

const POLICIES: Kind = named_rows("circulation_policies");
const LOCATIONS: Kind = named_rows("sublocations");
const COLLECTIONS: Kind = named_rows("collections");

/// A term of one cataloging vocabulary, by its name.
const fn terms(vocabulary: Vocabulary) -> Kind {
    Kind::Coded(CodeList {
        table: "terms",
        key: "id",
        label: "label",
        only: Some(("vocabulary", Pick::Number(vocabulary.code()))),
        zero_is_missing: false,
        like: None,
    })
}

/// A language by its code. One that is not three letters is no code.
const LANGUAGE_CODES: Kind = Kind::Coded(CodeList {
    table: "terms",
    key: "id",
    label: "code",
    only: Some(("vocabulary", Pick::Number(Vocabulary::Language.code()))),
    zero_is_missing: false,
    like: Some("[a-z][a-z][a-z]"),
});

/// A record the library creates, named by itself.
const fn named_rows(table: &'static str) -> Kind {
    Kind::Coded(CodeList {
        table,
        key: "id",
        label: "name",
        only: None,
        zero_is_missing: false,
        like: None,
    })
}

/// The names the library gives one kind of Item status. Zero is no status.
const fn status(kind: &'static str) -> Kind {
    Kind::Coded(CodeList {
        table: "item_status_names",
        key: "number",
        label: "label",
        only: Some(("kind", Pick::Text(kind))),
        zero_is_missing: true,
        like: None,
    })
}

const fn has_items(through: &'static [&'static str]) -> Field {
    Field::new("has_items", "studio-field-has-items", Kind::YesNo).rows(through)
}

/// Withdrawn Items included, as in the holdings of a record.
const fn item_count(through: &'static [&'static str]) -> Field {
    Field::new("item_count", "studio-item-count", Kind::Number).rows(through)
}

const fn withdrawn_count(through: &'static [&'static str]) -> Field {
    Field {
        source: Source::Rows(Rows {
            through,
            only: Some("withdrawn"),
        }),
        ..Field::new("withdrawn_count", "studio-withdrawn-count", Kind::Number)
    }
}

/// The identifier of one kind that is shown beside a title: the first on the record.
const fn identifier(name: &'static str, label: &'static str, kind: IdentifierKind) -> Field {
    Field::new(name, label, Kind::Text).from(Source::Entry(EntryOf {
        list: "identifiers",
        kind: "kind",
        is: kind.code(),
        value: "value",
    }))
}

const POSITION: Field = Field::new("position", "contents-field-position", Kind::Number);

const FIRST: Field = Field {
    source: Source::First,
    ..Field::new("first", "studio-field-first", Kind::YesNo)
};

/// The Work a row of one of its lists belongs to.
const OF_WORK: Relation = Relation {
    name: "work",
    label: "staff-fields-work",
    link: Link::Column("work_id"),
    target: EntityId::Work,
    optional: false,
};

pub(super) static ITEM: Entity = Entity {
    name: "item",
    label: "studio-entity-item",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    table: "items",
    key: &["id"],
    fields: &[
        Field::new("id", "studio-item", Kind::Identifier),
        Field::new("barcode", "items-column-barcode", Kind::Text).optional(),
        Field::new("inventory_number", "items-column-inventory", Kind::Text).optional(),
        Field::new("call_number", "items-column-call-number", Kind::CallNumber).optional(),
        Field::new(
            "main_class",
            "studio-field-main-class",
            Kind::Fixed(FixedList::MainClass),
        )
        .from(Source::MainClass("call_number")),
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
        Field::new("public_note", "item-batches-field-public_note", Kind::Text)
            .from(Source::Note(NoteOf::Public)),
        // Staff read it in the form of the Item, which only catalogers open.
        Field {
            exposure: Exposure::Restricted(Permission::Cataloguing),
            ..Field::new("staff_note", "item-batches-field-staff_note", Kind::Text)
        }
        .from(Source::Note(NoteOf::Staff)),
    ],
    relations: &[
        Relation {
            name: "instance",
            label: "staff-fields-instance",
            link: Link::Column("instance_id"),
            target: EntityId::Instance,
            optional: false,
        },
        Relation {
            name: "home_branch",
            label: "item-batches-field-home_branch",
            link: Link::Column("home_branch"),
            target: EntityId::Branch,
            optional: false,
        },
        Relation {
            name: "holding_branch",
            label: "item-batches-field-holding_branch",
            link: Link::Column("holding_branch"),
            target: EntityId::Branch,
            optional: false,
        },
    ],
    many: &[],
};

pub(super) static INSTANCE: Entity = Entity {
    name: "instance",
    label: "studio-entity-instance",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    table: "instances",
    key: &["id"],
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
        Field {
            source: Source::Year("date"),
            ..Field::new(
                "publication_year",
                "studio-field-publication-year",
                Kind::Number,
            )
        }
        .optional(),
        Field::new("extent", "staff-fields-extent", Kind::Text).optional(),
        Field::new("series", "staff-fields-series", Kind::Text).optional(),
        identifier("isbn", "staff-identifier-isbn", IdentifierKind::Isbn),
        identifier("issn", "staff-identifier-issn", IdentifierKind::Issn),
        Field::new(
            "content",
            "staff-fields-material",
            Kind::Fixed(FixedList::ContentKind),
        )
        .from(Source::Content),
        Field::new(
            "carrier",
            "staff-fields-carrier",
            Kind::Fixed(FixedList::CarrierKind),
        )
        .from(Source::Carrier),
        Field::new("opac_hidden", "staff-fields-opac-hidden", Kind::YesNo),
        item_count(&["items"]),
        withdrawn_count(&["items"]),
        has_items(&["items"]),
    ],
    relations: &[Relation {
        name: "work",
        label: "staff-fields-work",
        link: Link::Column("work_id"),
        target: EntityId::Work,
        optional: false,
    }],
    many: &[
        Many {
            name: "items",
            label: "staff-fields-items",
            target: EntityId::Item,
            column: "instance_id",
        },
        Many {
            name: "identifiers",
            label: "staff-fields-identifiers",
            target: EntityId::Identifier,
            column: "instance_id",
        },
    ],
};

pub(super) static WORK: Entity = Entity {
    name: "work",
    label: "studio-entity-work",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    table: "works",
    key: &["id"],
    fields: &[
        Field::new("id", "studio-work", Kind::Identifier),
        Field::new("title", "staff-fields-preferred-title", Kind::Text),
        Field::new(
            "classification",
            "staff-fields-classification",
            Kind::CallNumber,
        )
        .optional(),
        Field::new(
            "classification_scheme",
            "studio-field-classification-scheme",
            terms(Vocabulary::ClassificationScheme),
        )
        .optional(),
        Field::new("summary", "staff-fields-summary", Kind::Text).optional(),
        Field::new("audience", "staff-fields-audience", Kind::Text).optional(),
        Field::new("instance_count", "studio-instance-count", Kind::Number).rows(&["instances"]),
        item_count(&["instances", "items"]),
        withdrawn_count(&["instances", "items"]),
        has_items(&["instances", "items"]),
    ],
    relations: &[
        Relation {
            name: "hub",
            label: "studio-entity-hub",
            link: Link::Column("hub_id"),
            target: EntityId::Hub,
            optional: true,
        },
        // `bf:PrimaryContribution`: the main entry, which a Work can lack.
        Relation {
            name: "primary_agent",
            label: "studio-relation-primary-agent",
            link: Link::First(FirstOf {
                table: "contributions",
                from: "work_id",
                to: "agent_id",
                flag: "is_primary",
                order: "position",
            }),
            target: EntityId::Agent,
            optional: true,
        },
    ],
    many: &[
        Many {
            name: "instances",
            label: "studio-many-instances",
            target: EntityId::Instance,
            column: "work_id",
        },
        Many {
            name: "contributions",
            label: "staff-fields-contributions",
            target: EntityId::Contribution,
            column: "work_id",
        },
        Many {
            name: "subjects",
            label: "staff-fields-subjects",
            target: EntityId::WorkSubject,
            column: "work_id",
        },
        Many {
            name: "languages",
            label: "staff-fields-languages",
            target: EntityId::WorkLanguage,
            column: "work_id",
        },
        Many {
            name: "relations",
            label: "staff-fields-relations",
            target: EntityId::WorkRelation,
            column: "work_id",
        },
    ],
};

pub(super) static HUB: Entity = Entity {
    name: "hub",
    label: "studio-entity-hub",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    table: "hubs",
    key: &["id"],
    fields: &[
        Field::new("id", "studio-hub-id", Kind::Identifier),
        Field::new("title", "staff-fields-title", Kind::Text),
        Field::new("work_count", "studio-work-count", Kind::Number).rows(&["works"]),
        Field::new("instance_count", "studio-instance-count", Kind::Number)
            .rows(&["works", "instances"]),
        item_count(&["works", "instances", "items"]),
        withdrawn_count(&["works", "instances", "items"]),
        Field::new("has_works", "studio-field-has-works", Kind::YesNo).rows(&["works"]),
        has_items(&["works", "instances", "items"]),
    ],
    relations: &[],
    many: &[Many {
        name: "works",
        label: "works-dialog",
        target: EntityId::Work,
        column: "hub_id",
    }],
};

pub(super) static AGENT: Entity = Entity {
    name: "agent",
    label: "studio-entity-agent",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    table: "agents",
    key: &["id"],
    fields: &[
        Field::new("id", "studio-agent-id", Kind::Identifier),
        Field::new("heading", "edit-column-heading", Kind::Text),
        Field::new(
            "kind",
            "studio-field-agent-kind",
            Kind::Fixed(FixedList::AgentKind),
        ),
        Field::new(
            "has_contributions",
            "studio-field-has-contributions",
            Kind::YesNo,
        )
        .rows(&["contributions"]),
    ],
    relations: &[],
    many: &[Many {
        name: "contributions",
        label: "staff-fields-contributions",
        target: EntityId::Contribution,
        column: "agent_id",
    }],
};

pub(super) static SUBJECT: Entity = Entity {
    name: "subject",
    label: "studio-entity-subject",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    table: "subjects",
    key: &["id"],
    fields: &[
        Field::new("id", "studio-subject-id", Kind::Identifier),
        // As the library writes it, its subdivisions after ` -- `.
        Field::new("heading", "edit-column-heading", Kind::Text),
        Field::new(
            "kind",
            "studio-field-subject-kind",
            Kind::Fixed(FixedList::SubjectKind),
        ),
        Field::new(
            "thesaurus",
            "edit-column-thesaurus",
            terms(Vocabulary::Thesaurus),
        )
        .optional(),
        Field::new("uncontrolled", "edit-column-uncontrolled", Kind::YesNo),
        Field::new(
            "has_assignments",
            "studio-field-has-assignments",
            Kind::YesNo,
        )
        .rows(&["assignments"]),
    ],
    relations: &[],
    many: &[Many {
        name: "assignments",
        label: "studio-many-assignments",
        target: EntityId::WorkSubject,
        column: "subject_id",
    }],
};

pub(super) static CONTRIBUTION: Entity = Entity {
    name: "contribution",
    label: "studio-entity-contribution",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    table: "contributions",
    key: &["work_id", "position"],
    fields: &[
        POSITION,
        Field::new("role", "edit-column-role", terms(Vocabulary::Relator)).optional(),
        // What the record says when no code of the vocabulary fits.
        Field::new("role_term", "studio-field-role-term", Kind::Text).optional(),
        Field::new("is_primary", "studio-relation-primary-agent", Kind::YesNo),
    ],
    relations: &[
        OF_WORK,
        Relation {
            name: "agent",
            label: "studio-entity-agent",
            link: Link::Column("agent_id"),
            target: EntityId::Agent,
            optional: false,
        },
    ],
    many: &[],
};

pub(super) static WORK_SUBJECT: Entity = Entity {
    name: "work_subject",
    label: "studio-entity-work-subject",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    table: "work_subjects",
    key: &["work_id", "position"],
    fields: &[POSITION],
    relations: &[
        OF_WORK,
        Relation {
            name: "subject",
            label: "studio-entity-subject",
            link: Link::Column("subject_id"),
            target: EntityId::Subject,
            optional: false,
        },
    ],
    many: &[],
};

pub(super) static WORK_LANGUAGE: Entity = Entity {
    name: "work_language",
    label: "studio-entity-work-language",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    table: "work_languages",
    key: &["work_id", "position"],
    fields: &[
        POSITION,
        Field::new(
            "language",
            "edit-column-language",
            terms(Vocabulary::Language),
        ),
        Field::new(
            "language_code",
            "studio-field-language-code",
            LANGUAGE_CODES,
        )
        .column("language")
        .optional(),
        FIRST,
    ],
    relations: &[OF_WORK],
    many: &[],
};

pub(super) static WORK_RELATION: Entity = Entity {
    name: "work_relation",
    label: "studio-entity-work-relation",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    table: "work_relations",
    key: &["work_id", "position"],
    fields: &[
        POSITION,
        Field::new(
            "kind",
            "edit-column-kind",
            Kind::Fixed(FixedList::WorkRelationKind),
        ),
        Field::new(
            "property",
            "studio-field-bibframe-property",
            Kind::Fixed(FixedList::WorkRelationProperty),
        )
        .column("kind")
        .optional(),
    ],
    relations: &[
        OF_WORK,
        Relation {
            name: "related_work",
            label: "studio-relation-related-work",
            link: Link::Column("related_work_id"),
            target: EntityId::Work,
            optional: false,
        },
    ],
    many: &[],
};

pub(super) static IDENTIFIER: Entity = Entity {
    name: "identifier",
    label: "studio-entity-identifier",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    table: "instance_identifiers",
    key: &["instance_id", "position"],
    fields: &[
        POSITION,
        Field::new(
            "kind",
            "edit-column-kind",
            Kind::Fixed(FixedList::IdentifierKind),
        ),
        Field::new(
            "class",
            "studio-field-bibframe-class",
            Kind::Fixed(FixedList::IdentifierClass),
        )
        .column("kind")
        .optional(),
        Field::new("value", "edit-column-value", Kind::Text),
        Field::new("qualifier", "edit-column-qualifier", Kind::Text).optional(),
        FIRST,
    ],
    relations: &[Relation {
        name: "instance",
        label: "staff-fields-instance",
        link: Link::Column("instance_id"),
        target: EntityId::Instance,
        optional: false,
    }],
    many: &[],
};

pub(super) static BRANCH: Entity = Entity {
    name: "branch",
    label: "studio-entity-branch",
    owner: Owner::Institution,
    scope: Scope::Institution,
    table: "branches",
    key: &["id"],
    fields: &[
        Field::new("id", "studio-field-branch-id", Kind::Identifier),
        Field::new("name", "registries-name", Kind::Text),
        Field::new("address", "registries-address", Kind::Text).optional(),
        Field::new("phone", "registries-phone", Kind::Text).optional(),
        Field::new("email", "registries-email", Kind::Text).optional(),
        Field::new("url", "registries-url", Kind::Text).optional(),
    ],
    relations: &[],
    many: &[],
};
