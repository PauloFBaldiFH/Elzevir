// SPDX-License-Identifier: GPL-3.0-or-later
//! The entities of the catalog, the branches, the loans, and the patrons, one line per field
//! (docs/specs/operations/reports.md, "Report model").

use elzevir_data::module::Module;
use elzevir_domain::catalog::{IdentifierKind, Vocabulary};

use super::super::projections::Owner;
use super::{
    AnswerOf, Arm, CodeList, Entity, EntityId, EntryOf, Exposure, Field, FirstOf, FixedList, Kind,
    Link, Many, NoteOf, Pick, Relation, Rows, Scope, Source, Stored,
};
use crate::staff::Permission;

const CATEGORIES: Kind = named_rows("patron_categories");
pub(super) const POLICIES: Kind = named_rows("circulation_policies");
pub(super) const LOCATIONS: Kind = named_rows("sublocations");
pub(super) const COLLECTIONS: Kind = named_rows("collections");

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

/// A staff account, by its login.
const STAFF: Kind = Kind::Coded(CodeList {
    table: "staff_accounts",
    key: "id",
    label: "login",
    only: None,
    zero_is_missing: false,
    like: None,
});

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
            whole: false,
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

/// The loans of an Item or of a patron. Whoever sees the Item in the catalog, or the record of
/// the patron, sees whether there are any, so this says nothing that the row does not.
const fn lent(
    name: &'static str,
    label: &'static str,
    kind: Kind,
    only: Option<&'static str>,
) -> Field {
    Field {
        source: Source::Rows(Rows {
            through: &["loans"],
            only,
            whole: true,
        }),
        ..Field::new(name, label, kind)
    }
}

pub(super) const POSITION: Field = Field::new("position", "contents-field-position", Kind::Number);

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
    whole: false,
};

pub(super) static ITEM: Entity = Entity {
    name: "item",
    label: "studio-entity-item",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    needs: &[],
    stored: Stored::Table("items"),
    key: &["id"],
    erased: None,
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
        Field::new("came_from", "item-batches-field-came_from", Kind::Text).optional(),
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
        Field::new(
            "replacement_price_on",
            "item-batches-field-replacement_price_on",
            Kind::Date,
        )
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
        Field::new(
            "restricted_status",
            "studio-field-restricted-status",
            status("restricted"),
        )
        .column("restricted")
        .optional(),
        Field::new("public_note", "item-batches-field-public_note", Kind::Text)
            .from(Source::Note(NoteOf::Public)),
        // Staff read it in the form of the Item, which only catalogers open.
        Field {
            exposure: Exposure::Restricted(Permission::Cataloguing),
            ..Field::new("staff_note", "item-batches-field-staff_note", Kind::Text)
        }
        .from(Source::Note(NoteOf::Staff)),
        lent("on_loan", "studio-field-on-loan", Kind::YesNo, Some("open")),
        lent("loan_count", "studio-field-loan-count", Kind::Number, None),
    ],
    relations: &[
        Relation {
            name: "instance",
            label: "staff-fields-instance",
            link: Link::Column("instance_id"),
            target: EntityId::Instance,
            optional: false,
            whole: false,
        },
        Relation {
            name: "home_branch",
            label: "item-batches-field-home_branch",
            link: Link::Column("home_branch"),
            target: EntityId::Branch,
            optional: false,
            whole: false,
        },
        Relation {
            name: "holding_branch",
            label: "item-batches-field-holding_branch",
            link: Link::Column("holding_branch"),
            target: EntityId::Branch,
            optional: false,
            whole: false,
        },
    ],
    many: &[
        Many {
            name: "loans",
            label: "studio-many-loans",
            target: EntityId::Loan,
            column: "item_id",
        },
        Many {
            name: "courses",
            label: "studio-many-item-courses",
            target: EntityId::CourseItem,
            column: "item_id",
        },
        Many {
            name: "partner_requests",
            label: "studio-many-item-requests",
            target: EntityId::InterlibraryRequest,
            column: "item_id",
        },
    ],
};

pub(super) static INSTANCE: Entity = Entity {
    name: "instance",
    label: "studio-entity-instance",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    needs: &[],
    stored: Stored::Table("instances"),
    key: &["id"],
    erased: None,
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
        whole: false,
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
        Many {
            name: "order_lines",
            label: "studio-many-order-lines",
            target: EntityId::OrderLine,
            column: "instance_id",
        },
        Many {
            name: "suggestions",
            label: "studio-many-suggestions",
            target: EntityId::Suggestion,
            column: "instance_id",
        },
        Many {
            name: "subscriptions",
            label: "studio-many-subscriptions",
            target: EntityId::Subscription,
            column: "instance_id",
        },
        Many {
            name: "holds",
            label: "studio-many-holds",
            target: EntityId::Hold,
            column: "instance_id",
        },
    ],
};

pub(super) static WORK: Entity = Entity {
    name: "work",
    label: "studio-entity-work",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    needs: &[],
    stored: Stored::Table("works"),
    key: &["id"],
    erased: None,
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
        Field {
            source: Source::Thesis,
            ..Field::new("thesis", "studio-field-thesis", Kind::YesNo)
        },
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
            whole: false,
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
            whole: false,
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
    needs: &[],
    stored: Stored::Table("hubs"),
    key: &["id"],
    erased: None,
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
    needs: &[],
    stored: Stored::Table("agents"),
    key: &["id"],
    erased: None,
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
    needs: &[],
    stored: Stored::Table("subjects"),
    key: &["id"],
    erased: None,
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
    needs: &[],
    stored: Stored::Table("contributions"),
    key: &["work_id", "position"],
    erased: None,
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
            whole: false,
        },
    ],
    many: &[],
};

pub(super) static WORK_SUBJECT: Entity = Entity {
    name: "work_subject",
    label: "studio-entity-work-subject",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    needs: &[],
    stored: Stored::Table("work_subjects"),
    key: &["work_id", "position"],
    erased: None,
    fields: &[POSITION],
    relations: &[
        OF_WORK,
        Relation {
            name: "subject",
            label: "studio-entity-subject",
            link: Link::Column("subject_id"),
            target: EntityId::Subject,
            optional: false,
            whole: false,
        },
    ],
    many: &[],
};

pub(super) static WORK_LANGUAGE: Entity = Entity {
    name: "work_language",
    label: "studio-entity-work-language",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    needs: &[],
    stored: Stored::Table("work_languages"),
    key: &["work_id", "position"],
    erased: None,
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
    needs: &[],
    stored: Stored::Table("work_relations"),
    key: &["work_id", "position"],
    erased: None,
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
            whole: false,
        },
    ],
    many: &[],
};

pub(super) static IDENTIFIER: Entity = Entity {
    name: "identifier",
    label: "studio-entity-identifier",
    owner: Owner::Catalog,
    scope: Scope::Institution,
    needs: &[],
    stored: Stored::Table("instance_identifiers"),
    key: &["instance_id", "position"],
    erased: None,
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
        whole: false,
    }],
    many: &[],
};

pub(super) static BRANCH: Entity = Entity {
    name: "branch",
    label: "studio-entity-branch",
    owner: Owner::Institution,
    scope: Scope::Institution,
    needs: &[],
    stored: Stored::Table("branches"),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-branch-id", Kind::Identifier),
        Field::new("name", "registries-name", Kind::Text),
        Field::new("address", "registries-address", Kind::Text).optional(),
        Field::new("phone", "registries-phone", Kind::Text).optional(),
        Field::new("email", "registries-email", Kind::Text).optional(),
        Field::new("url", "registries-url", Kind::Text).optional(),
        Field {
            source: Source::Granted,
            ..Field::new("granted", "studio-field-branch-granted", Kind::YesNo)
        },
    ],
    relations: &[],
    many: &[
        Many {
            name: "movements",
            label: "studio-many-movements",
            target: EntityId::Movement,
            column: "branch_id",
        },
        Many {
            name: "patrons",
            label: "studio-many-patrons",
            target: EntityId::Patron,
            column: "branch_id",
        },
    ],
};

/// The categories the library gives its patrons, with the patrons of each.
pub(super) static DESK_EXCEPTION: Entity = Entity {
    name: "desk_exception",
    label: "studio-entity-desk-exception",
    owner: Owner::Circulation,
    scope: Scope::GrantedBranch(&["branch_id"]),
    needs: &[Permission::OperateDesk],
    stored: Stored::Table("desk_exceptions"),
    key: &["id"],
    erased: None,
    fields: &[
        // A checkout or a renewal: nothing else opens one.
        Field::new(
            "kind",
            "studio-field-exception-kind",
            Kind::Fixed(FixedList::MovementKind),
        ),
        Field::new("opened_on", "studio-field-exception-on", Kind::Date).clock("opened_at"),
        Field::new("opened_at", "studio-field-exception-at", Kind::Moment).clock("opened_at"),
        // While the register offers no reason, the desk writes one, which is not offered.
        Field::new(
            "reason",
            "studio-field-exception-reason",
            named_rows("desk_exception_reasons"),
        )
        .column("reason_id")
        .optional(),
        // What each colleague did is for whoever looks after their accounts.
        Field {
            exposure: Exposure::Restricted(Permission::StaffAccounts),
            ..Field::new("staff", "studio-field-exception-staff", STAFF)
        }
        .column("staff_id")
        .optional(),
    ],
    relations: &[
        // An Item can leave the catalog afterwards.
        Relation {
            name: "item",
            label: "studio-entity-item",
            link: Link::Column("item_id"),
            target: EntityId::Item,
            optional: true,
            whole: false,
        },
        Relation {
            name: "branch",
            label: "studio-relation-exception-branch",
            link: Link::Column("branch_id"),
            target: EntityId::Branch,
            optional: false,
            whole: false,
        },
    ],
    many: &[],
};

pub(super) static OPAC_SIGN_INS: Entity = Entity {
    name: "opac_sign_ins",
    label: "studio-entity-opac-sign-ins",
    owner: Owner::Patrons,
    scope: Scope::GrantedBranch(&["branch_id"]),
    needs: &[Permission::OperateDesk],
    stored: Stored::Table("opac_sign_ins"),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("day", "studio-field-sign-ins-day", Kind::Date),
        Field::new("category", "studio-field-sign-ins-category", CATEGORIES)
            .column("category_id")
            .optional(),
        Field::new("sign_ins", "studio-field-sign-ins", Kind::Number),
    ],
    relations: &[Relation {
        name: "branch",
        label: "patron-branch",
        link: Link::Column("branch_id"),
        target: EntityId::Branch,
        optional: true,
        whole: false,
    }],
    many: &[],
};

pub(super) static PATRON_CATEGORY: Entity = Entity {
    name: "patron_category",
    label: "patron-category",
    owner: Owner::Institution,
    scope: Scope::Institution,
    needs: &[],
    stored: Stored::Table("patron_categories"),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-patron-category-id", Kind::Identifier),
        Field::new("name", "registries-name", Kind::Text),
    ],
    relations: &[],
    many: &[Many {
        name: "patrons",
        label: "studio-many-patrons",
        target: EntityId::Patron,
        column: "category_id",
    }],
};

/// Open loans are in one table and returned ones in another, so a loan is a row of either.
pub(super) static LOAN: Entity = Entity {
    name: "loan",
    label: "studio-entity-loan",
    owner: Owner::Circulation,
    // Of the branch that lent it and, once it is back, of the one that received it, as in the
    // lists of open loans and of daily returns.
    scope: Scope::GrantedBranch(&["branch_id", "return_branch_id"]),
    needs: &[Permission::OperateDesk],
    stored: Stored::Arms(&[
        Arm {
            table: "loans",
            columns: &[
                ("id", "id"),
                ("open", "1"),
                ("item_id", "item_id"),
                ("branch_id", "branch_id"),
                ("issued_at", "issued_at"),
                ("due", "due"),
                ("renewals", "renewals"),
                ("renewed_at", "renewed_at"),
                ("auto_renew", "auto_renew"),
                ("on_site", "on_site"),
                ("offline", MADE_OFFLINE),
                ("patron_id", "patron_id"),
                ("category_id", CATEGORY_NOW),
                ("returned_at", "NULL"),
                ("return_branch_id", "NULL"),
            ],
        },
        Arm {
            table: "returned_loans",
            columns: &[
                // It keeps the number it had while open. One brought from another system
                // already returned never had one, and takes its place in the history, negative
                // so that it is no other loan's.
                ("id", "coalesce(loan_id, -id)"),
                ("open", "0"),
                ("item_id", "item_id"),
                ("branch_id", "branch_id"),
                ("issued_at", "issued_at"),
                ("due", "due"),
                ("renewals", "renewals"),
                ("renewed_at", "renewed_at"),
                ("auto_renew", "NULL"),
                ("on_site", "on_site"),
                ("offline", RETURNED_MADE_OFFLINE),
                ("patron_id", "patron_id"),
                ("category_id", "category_id"),
                ("returned_at", "returned_at"),
                ("return_branch_id", "return_branch_id"),
            ],
        },
    ]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-loan-id", Kind::Identifier),
        Field::new("open", "studio-field-loan-open", Kind::YesNo),
        Field::new("issued_on", "studio-field-issued-on", Kind::Date).clock("issued_at"),
        Field::new("issued_at", "studio-field-issued-at", Kind::Moment).clock("issued_at"),
        Field::new("issued_hour", "studio-field-issued-hour", Kind::Number).clock("issued_at"),
        Field::new("due_on", "studio-field-due-on", Kind::Date).clock("due"),
        Field::new("due_at", "studio-field-due-at", Kind::Moment).clock("due"),
        Field {
            source: Source::Overdue,
            ..Field::new("overdue", "studio-field-overdue", Kind::YesNo)
        },
        Field {
            source: Source::Overdue,
            ..Field::new("days_overdue", "studio-field-days-overdue", Kind::Number)
        },
        Field::new("returned_on", "studio-field-returned-on", Kind::Date)
            .clock("returned_at")
            .optional(),
        Field::new("returned_at", "studio-field-returned-at", Kind::Moment)
            .clock("returned_at")
            .optional(),
        Field::new("returned_hour", "studio-field-returned-hour", Kind::Number)
            .clock("returned_at")
            .optional(),
        Field::new("renewals", "studio-field-renewals", Kind::Number),
        Field::new("renewed_on", "studio-field-renewed-on", Kind::Date)
            .clock("renewed_at")
            .optional(),
        Field::new("renewed_at", "studio-field-renewed-at", Kind::Moment)
            .clock("renewed_at")
            .optional(),
        // Only an open loan can still be renewed.
        Field::new("auto_renew", "studio-field-auto-renew", Kind::YesNo).optional(),
        Field::new("on_site", "studio-field-on-site", Kind::YesNo),
        Field::new("offline", "studio-field-offline", Kind::YesNo).of_module(Module::Offline),
        // The one the patron has now, or had when the loan ended (item 2 of the fixed reports).
        Field::new("category", "studio-field-loan-category", CATEGORIES)
            .column("category_id")
            .optional(),
    ],
    relations: &[
        // The Item of a returned loan can be gone from the catalog.
        Relation {
            name: "item",
            label: "studio-entity-item",
            link: Link::Column("item_id"),
            target: EntityId::Item,
            optional: true,
            whole: false,
        },
        // Whoever has the Item, or had it and keeps a reading history: the desk that lent it
        // knows them, wherever they are registered.
        Relation {
            name: "patron",
            label: "studio-entity-patron",
            link: Link::Column("patron_id"),
            target: EntityId::Patron,
            optional: true,
            whole: true,
        },
        Relation {
            name: "branch",
            label: "studio-relation-loan-branch",
            link: Link::Column("branch_id"),
            target: EntityId::Branch,
            optional: false,
            whole: false,
        },
        Relation {
            name: "return_branch",
            label: "studio-relation-return-branch",
            link: Link::Column("return_branch_id"),
            target: EntityId::Branch,
            optional: true,
            whole: false,
        },
    ],
    many: &[],
};

/// The category the patron of an open loan has today.
const CATEGORY_NOW: &str = "(SELECT p.category_id FROM patrons p WHERE p.id = loans.patron_id)";
/// Whether an open loan came from the file of a desk without the server
/// (docs/specs/circulation/offline.md, item 35).
const MADE_OFFLINE: &str = "CAST(EXISTS (SELECT 1 FROM offline_lines o \
     WHERE o.loan_id = loans.id AND o.act = 'checkout' AND o.state = 'applied') AS INTEGER)";
/// The same of a loan that ended.
const RETURNED_MADE_OFFLINE: &str = "CAST(EXISTS (SELECT 1 FROM offline_lines o \
     WHERE o.loan_id = returned_loans.loan_id AND o.act = 'checkout' AND o.state = 'applied') \
     AS INTEGER)";
/// The patron of the loan a renewal is of, which is open or ended.
const RENEWED_PATRON: &str = "coalesce((SELECT l.patron_id FROM loans l \
     WHERE l.id = loan_renewals.loan_id), \
     (SELECT r.patron_id FROM returned_loans r WHERE r.item_id = loan_renewals.item_id \
     AND coalesce(r.loan_id, -r.id) = loan_renewals.loan_id))";
/// The category that loan counts for, as in the arms of the loans.
const RENEWED_CATEGORY: &str = "coalesce((SELECT p.category_id \
     FROM loans l JOIN patrons p ON p.id = l.patron_id WHERE l.id = loan_renewals.loan_id), \
     (SELECT r.category_id FROM returned_loans r WHERE r.item_id = loan_renewals.item_id \
     AND coalesce(r.loan_id, -r.id) = loan_renewals.loan_id))";

/// What the desk did, each checkout, return, renewal, and in-house use a row, so a report can
/// count them side by side by day and branch.
pub(super) static MOVEMENT: Entity = Entity {
    name: "movement",
    label: "studio-entity-movement",
    owner: Owner::Circulation,
    scope: Scope::GrantedBranch(&["of_branch"]),
    needs: &[Permission::OperateDesk],
    stored: Stored::Arms(&[
        Arm {
            table: "loans",
            columns: &[
                ("kind", "1"),
                ("number", "id"),
                ("item_id", "item_id"),
                ("branch_id", "branch_id"),
                ("of_branch", "branch_id"),
                ("happened_at", "issued_at"),
                ("patron_id", "patron_id"),
                ("category_id", CATEGORY_NOW),
                ("on_site", "on_site"),
                ("channel", "NULL"),
            ],
        },
        Arm {
            table: "returned_loans",
            columns: &[
                ("kind", "1"),
                ("number", "coalesce(loan_id, -id)"),
                ("item_id", "item_id"),
                ("branch_id", "branch_id"),
                ("of_branch", "branch_id"),
                ("happened_at", "issued_at"),
                ("patron_id", "patron_id"),
                ("category_id", "category_id"),
                ("on_site", "on_site"),
                ("channel", "NULL"),
            ],
        },
        Arm {
            table: "returned_loans",
            columns: &[
                ("kind", "2"),
                ("number", "coalesce(loan_id, -id)"),
                ("item_id", "item_id"),
                ("branch_id", "return_branch_id"),
                ("of_branch", "return_branch_id"),
                ("happened_at", "returned_at"),
                ("patron_id", "patron_id"),
                ("category_id", "category_id"),
                ("on_site", "on_site"),
                ("channel", "NULL"),
            ],
        },
        Arm {
            table: "loan_renewals",
            columns: &[
                ("kind", "3"),
                ("number", "id"),
                ("item_id", "item_id"),
                ("branch_id", "counted_id"),
                ("of_branch", "branch_id"),
                ("happened_at", "renewed_at"),
                ("patron_id", RENEWED_PATRON),
                ("category_id", RENEWED_CATEGORY),
                ("on_site", "NULL"),
                ("channel", "channel"),
            ],
        },
        Arm {
            table: "local_uses",
            columns: &[
                ("kind", "4"),
                ("number", "id"),
                ("item_id", "item_id"),
                ("branch_id", "branch_id"),
                ("of_branch", "branch_id"),
                ("happened_at", "used_at"),
                ("patron_id", "NULL"),
                ("category_id", "NULL"),
                ("on_site", "NULL"),
                ("channel", "NULL"),
            ],
        },
    ]),
    key: &["kind", "number"],
    erased: None,
    fields: &[
        Field::new(
            "kind",
            "studio-field-movement-kind",
            Kind::Fixed(FixedList::MovementKind),
        ),
        Field::new("happened_on", "studio-field-happened-on", Kind::Date).clock("happened_at"),
        Field::new("happened_at", "studio-field-happened-at", Kind::Moment).clock("happened_at"),
        Field::new("happened_hour", "studio-field-happened-hour", Kind::Number)
            .clock("happened_at"),
        // Nobody says who used an Item in the library.
        Field::new("category", "studio-field-loan-category", CATEGORIES)
            .column("category_id")
            .optional(),
        Field::new("on_site", "studio-field-on-site", Kind::YesNo).optional(),
        Field::new(
            "renewed_by",
            "studio-field-renewed-by",
            Kind::Fixed(FixedList::RenewalChannel),
        )
        .column("channel")
        .optional(),
    ],
    relations: &[
        Relation {
            name: "item",
            label: "studio-entity-item",
            link: Link::Column("item_id"),
            target: EntityId::Item,
            optional: true,
            whole: false,
        },
        // As the patron of the loan.
        Relation {
            name: "patron",
            label: "studio-entity-patron",
            link: Link::Column("patron_id"),
            target: EntityId::Patron,
            optional: true,
            whole: true,
        },
        // None for a renewal the network counts for no branch.
        Relation {
            name: "branch",
            label: "studio-relation-movement-branch",
            link: Link::Column("branch_id"),
            target: EntityId::Branch,
            optional: true,
            whole: false,
        },
    ],
    many: &[],
};

pub(super) static PATRON: Entity = Entity {
    name: "patron",
    label: "studio-entity-patron",
    owner: Owner::Patrons,
    scope: Scope::GrantedBranch(&["branch_id"]),
    needs: &[Permission::SeePatrons],
    stored: Stored::Table("patrons"),
    key: &["id"],
    erased: Some("anonymized_at"),
    fields: &[
        Field::new("id", "studio-field-patron-id", Kind::Identifier),
        Field::new("name", "studio-field-patron-name", Kind::Text)
            .from(Source::Name("surname", "preferred_name", "first_name"))
            .personal(),
        Field::new("surname", "patron-surname", Kind::Text).personal(),
        Field::new("first_name", "patron-first-name", Kind::Text).personal(),
        Field::new("preferred_name", "patron-preferred-name", Kind::Text).personal(),
        Field::new("card_number", "patron-cardnumber", Kind::Text)
            .column("cardnumber")
            .personal(),
        Field::new("external_id", "patron-external-id", Kind::Text).personal(),
        Field::new("date_of_birth", "patron-date-of-birth", Kind::Date).personal(),
        Field::new("email", "patron-email", Kind::Text).personal(),
        Field::new("second_email", "patron-second-email", Kind::Text).personal(),
        Field::new("phone", "patron-phone", Kind::Text).personal(),
        Field::new("mobile_number", "patron-mobile-number", Kind::Text).personal(),
        Field::new("address", "patron-address", Kind::Text).personal(),
        Field::new("category", "patron-category", CATEGORIES).column("category_id"),
        Field::new("enrolled_on", "patron-enrolled", Kind::Date).column("enrolled"),
        Field::new("expires_on", "patron-expires", Kind::Date).column("expires"),
        Field::new("last_issued_on", "studio-field-last-issued-on", Kind::Date).optional(),
        Field::new("last_active_on", "patron-last-active", Kind::Date).optional(),
        lent(
            "open_loan_count",
            "studio-field-open-loan-count",
            Kind::Number,
            Some("open"),
        ),
        Field::new("reading_history", "patron-reading-history", Kind::YesNo),
        Field::new("anonymized", "studio-field-anonymized", Kind::YesNo).set("anonymized_at"),
    ],
    relations: &[Relation {
        name: "branch",
        label: "patron-branch",
        link: Link::Column("branch_id"),
        target: EntityId::Branch,
        optional: false,
        whole: false,
    }],
    many: &[
        Many {
            name: "loans",
            label: "studio-many-loans",
            target: EntityId::Loan,
            column: "patron_id",
        },
        Many {
            name: "holds",
            label: "studio-many-holds",
            target: EntityId::Hold,
            column: "patron_id",
        },
        Many {
            name: "account_lines",
            label: "studio-many-account-lines",
            target: EntityId::AccountLine,
            column: "patron_id",
        },
        Many {
            name: "additional_fields",
            label: "patron-group-extra",
            target: EntityId::PatronFieldValue,
            column: "patron_id",
        },
    ],
};

/// The fields a library adds are rows, so a report names one of them by a filter on `field`.
pub(super) static PATRON_FIELD_VALUE: Entity = PATRON_FIELD_VALUE_BASE;

const PATRON_FIELD_VALUE_BASE: Entity = Entity {
    name: "patron_field_value",
    label: "studio-entity-patron-field-value",
    owner: Owner::Patrons,
    scope: Scope::PartOf("patron"),
    needs: &[Permission::SeePatrons],
    stored: Stored::Table("patron_field_values"),
    key: &["id"],
    // Its rows are deleted when the patron is anonymized.
    erased: None,
    fields: &[
        Field::new("id", "studio-field-patron-field-value-id", Kind::Identifier),
        Field::new(
            "field",
            "studio-field-patron-field",
            named_rows("patron_fields"),
        )
        .column("field_id"),
        Field::new("value", "studio-field-patron-field-value", Kind::Text)
            .from(Source::Answer(AnswerOf {
                typed: "text",
                picked: "option_id",
                table: "patron_field_options",
                label: "label",
            }))
            .personal(),
    ],
    relations: &[Relation {
        name: "patron",
        label: "studio-entity-patron",
        link: Link::Column("patron_id"),
        target: EntityId::Patron,
        optional: false,
        whole: false,
    }],
    many: &[],
};

/// The values of the fields marked as sensitive data: a report names them apart, and only for
/// who may see them (docs/specs/circulation/patron-attributes.md, item 30).
pub(super) static PATRON_SENSITIVE_VALUE: Entity = Entity {
    name: "patron_sensitive_value",
    label: "studio-entity-patron-sensitive-value",
    // One of several would do, so only this one: the value asks for the patrons too.
    needs: &[Permission::SensitivePatronData],
    ..PATRON_FIELD_VALUE_BASE
};

/// Active holds are in one table and ended ones in another, so a hold is a row of either.
pub(super) static HOLD: Entity = Entity {
    name: "hold",
    label: "studio-entity-hold",
    owner: Owner::Circulation,
    // Of the branch where it is picked up, which works on it.
    scope: Scope::GrantedBranch(&["pickup_id"]),
    needs: &[Permission::Holds],
    stored: Stored::Arms(&[
        Arm {
            table: "holds",
            columns: &[
                ("id", "id"),
                ("active", "1"),
                ("patron_id", "patron_id"),
                ("instance_id", "instance_id"),
                ("item_id", "item_id"),
                ("pickup_id", "pickup_id"),
                (
                    "standing",
                    "CAST(CASE WHEN found = 'W' THEN 4 WHEN found = 'T' THEN 3 \
                     WHEN suspended <> 0 THEN 2 ELSE 1 END AS INTEGER)",
                ),
                // Set aside for the patron, it has left the queue.
                ("position", "CAST(nullif(priority, 0) AS INTEGER)"),
                ("item_level", "item_level"),
                ("channel", "channel"),
                ("volume", "volume"),
                ("placed_on", "placed_on"),
                ("suspended_until", "suspended_until"),
                ("waiting_since", "waiting_since"),
                // Which desk of the branch keeps it, by its name.
                (
                    "waits_at_desk",
                    "CAST((SELECT d.name FROM branch_desks d WHERE d.id = holds.branch_desk_id) \
                     AS TEXT)",
                ),
                ("expires_on", "expires_on"),
                // The day it asked for a loan to be returned sooner (recall.md).
                (
                    "asked_back_on",
                    "CAST(substr(recall_asked_at, 1, 10) AS TEXT)",
                ),
                ("starts_on", "starts_on"),
                ("wanted_until", "wanted_until"),
                (
                    "cancel_requested",
                    "CAST(EXISTS (SELECT 1 FROM hold_cancellation_requests r \
                     WHERE r.hold_id = holds.id) AS INTEGER)",
                ),
                ("ended_at", "NULL"),
                ("cancellation_reason", "NULL"),
            ],
        },
        Arm {
            table: "ended_holds",
            columns: &[
                // The numbers of the two tables are apart, so an ended hold's is negative.
                ("id", "-id"),
                ("active", "0"),
                ("patron_id", "patron_id"),
                ("instance_id", "instance_id"),
                ("item_id", "item_id"),
                ("pickup_id", "pickup_id"),
                (
                    "standing",
                    "CAST(CASE WHEN outcome = 'FILLED' THEN 5 ELSE 6 END AS INTEGER)",
                ),
                ("position", "NULL"),
                ("item_level", "NULL"),
                ("channel", "channel"),
                ("volume", "volume"),
                ("placed_on", "placed_on"),
                ("suspended_until", "NULL"),
                ("waiting_since", "NULL"),
                ("waits_at_desk", "NULL"),
                ("expires_on", "NULL"),
                ("asked_back_on", "NULL"),
                ("starts_on", "NULL"),
                ("wanted_until", "NULL"),
                ("cancel_requested", "NULL"),
                ("ended_at", "ended_at"),
                ("cancellation_reason", "cancellation_reason"),
            ],
        },
    ]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-hold-id", Kind::Identifier),
        Field::new("active", "studio-field-hold-active", Kind::YesNo),
        Field::new(
            "standing",
            "studio-field-hold-standing",
            Kind::Fixed(FixedList::HoldStanding),
        ),
        Field::new(
            "channel",
            "studio-field-hold-channel",
            Kind::Fixed(FixedList::HoldChannel),
        )
        .optional(),
        Field::new("volume", "studio-field-hold-volume", Kind::Text).optional(),
        Field::new("placed_on", "studio-field-placed-on", Kind::Date),
        Field::new("position", "studio-field-hold-position", Kind::Number).optional(),
        Field::new("item_level", "studio-field-item-level", Kind::YesNo).optional(),
        Field::new(
            "suspended_until",
            "studio-field-suspended-until",
            Kind::Date,
        )
        .optional(),
        Field::new("waiting_since", "studio-field-waiting-since", Kind::Date).optional(),
        Field::new("waits_at_desk", "studio-field-waits-at-desk", Kind::Text).optional(),
        Field::new("expires_on", "studio-field-pickup-by", Kind::Date).optional(),
        Field::new("asked_back_on", "studio-field-asked-back-on", Kind::Date).optional(),
        Field::new("starts_on", "studio-field-hold-starts-on", Kind::Date).optional(),
        Field::new("wanted_until", "studio-field-hold-wanted-until", Kind::Date).optional(),
        Field::new(
            "cancel_requested",
            "studio-field-cancel-requested",
            Kind::YesNo,
        )
        .optional(),
        Field::new("ended_on", "studio-field-hold-ended-on", Kind::Date)
            .clock("ended_at")
            .optional(),
        Field::new("ended_at", "studio-field-hold-ended-at", Kind::Moment)
            .clock("ended_at")
            .optional(),
        Field::new(
            "cancellation_reason",
            "studio-field-cancellation-reason",
            Kind::Text,
        )
        .optional(),
    ],
    relations: &[
        // An ended hold stays when its title or its Item leaves the catalog.
        Relation {
            name: "instance",
            label: "studio-entity-instance",
            link: Link::Column("instance_id"),
            target: EntityId::Instance,
            optional: true,
            whole: false,
        },
        Relation {
            name: "item",
            label: "studio-entity-item",
            link: Link::Column("item_id"),
            target: EntityId::Item,
            optional: true,
            whole: false,
        },
        // The branch where the Item is picked up calls the patron, wherever they are
        // registered.
        Relation {
            name: "patron",
            label: "studio-entity-patron",
            link: Link::Column("patron_id"),
            target: EntityId::Patron,
            optional: true,
            whole: true,
        },
        Relation {
            name: "pickup_branch",
            label: "studio-relation-pickup-branch",
            link: Link::Column("pickup_id"),
            target: EntityId::Branch,
            optional: false,
            whole: false,
        },
    ],
    many: &[],
};

/// One table, read through expressions: a line has its type in one of two columns.
pub(super) static ACCOUNT_LINE: Entity = Entity {
    name: "account_line",
    label: "studio-entity-account-line",
    owner: Owner::Circulation,
    // Of the branch that made it, and of the one where the patron is registered: that one has
    // the whole account, with the lines that name no branch.
    scope: Scope::GrantedBranch(&["branch_id", "home_branch_id"]),
    needs: &[Permission::OperateDesk],
    stored: Stored::Arms(&[Arm {
        table: "account_lines",
        columns: &[
            ("id", "id"),
            ("patron_id", "patron_id"),
            ("item_id", "item_id"),
            ("branch_id", "branch_id"),
            (
                "home_branch_id",
                "(SELECT p.branch_id FROM patrons p WHERE p.id = account_lines.patron_id)",
            ),
            (
                "debit",
                "CAST(CASE WHEN debit_type IS NOT NULL THEN 1 ELSE 0 END AS INTEGER)",
            ),
            (
                "kind",
                "CAST(coalesce(CASE debit_type WHEN 'ACCOUNT' THEN 1 WHEN 'ACCOUNT_RENEW' \
                 THEN 2 WHEN 'ARTICLE_REQUEST' THEN 3 WHEN 'LOST' THEN 4 WHEN 'MANUAL' THEN 5 \
                 WHEN 'NEW_CARD' THEN 6 WHEN 'OVERDUE' THEN 7 WHEN 'PAYOUT' THEN 8 WHEN \
                 'PROCESSING' THEN 9 WHEN 'RENT' THEN 10 WHEN 'RENT_DAILY' THEN 11 WHEN \
                 'RENT_DAILY_RENEW' THEN 12 WHEN 'RENT_RENEW' THEN 13 WHEN 'RESERVE' THEN 14 \
                 WHEN 'RESERVE_EXPIRED' THEN 15 WHEN 'VOID' THEN 16 WHEN 'SALE' THEN 17 END, CASE credit_type \
                 WHEN 'CANCELLATION' THEN 101 WHEN 'COMPENSATION' THEN 102 WHEN 'CREDIT' THEN \
                 103 WHEN 'DISCOUNT' THEN 104 WHEN 'FORGIVEN' THEN 105 WHEN 'LOST_FOUND' THEN \
                 106 WHEN 'OVERPAYMENT' THEN 107 WHEN 'PAYMENT' THEN 108 WHEN \
                 'PROCESSING_FOUND' THEN 109 WHEN 'PURCHASE' THEN 110 WHEN 'REFUND' THEN 111 \
                 WHEN 'REPLACEMENT' THEN 112 WHEN 'WRITEOFF' THEN 113 END) AS INTEGER)",
            ),
            (
                "void",
                "CAST(CASE WHEN status = 'VOID' THEN 1 ELSE 0 END AS INTEGER)",
            ),
            ("amount", "amount"),
            ("outstanding", "outstanding"),
            (
                "owed",
                "CAST(CASE WHEN debit_type IS NOT NULL THEN outstanding ELSE 0 END AS INTEGER)",
            ),
            ("created_at", "created_at"),
            ("updated_at", "updated_at"),
            ("payment_method", "payment_method"),
            ("receipt_number", "receipt_number"),
        ],
    }]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-line-id", Kind::Identifier),
        Field::new("debit", "studio-field-line-debit", Kind::YesNo),
        // A line of a type this version does not know has none, as on the patron record.
        Field::new(
            "kind",
            "studio-field-line-kind",
            Kind::Fixed(FixedList::AccountLineKind),
        )
        .optional(),
        Field::new("void", "studio-field-line-void", Kind::YesNo),
        Field::new("amount", "studio-field-line-amount", Kind::Money),
        Field::new("outstanding", "studio-field-line-outstanding", Kind::Money),
        Field::new("owed", "studio-field-line-owed", Kind::Money),
        Field::new("created_on", "studio-field-line-created-on", Kind::Date).clock("created_at"),
        Field::new("created_at", "studio-field-line-created-at", Kind::Moment).clock("created_at"),
        Field::new("changed_on", "studio-field-line-changed-on", Kind::Date).clock("updated_at"),
        // The name the method had, which the library may have taken off its list since.
        Field::new(
            "payment_method",
            "studio-field-line-payment-method",
            Kind::Text,
        )
        .optional(),
        Field::new(
            "receipt_number",
            "studio-field-line-receipt-number",
            Kind::Text,
        )
        .optional(),
    ],
    relations: &[
        // Whoever has the account, wherever they are registered, as with a loan. What was sold at the desk
        // to nobody in particular has none.
        Relation {
            name: "patron",
            label: "studio-entity-patron",
            link: Link::Column("patron_id"),
            target: EntityId::Patron,
            optional: true,
            whole: true,
        },
        // The Item it is about can be gone from the catalog.
        Relation {
            name: "item",
            label: "studio-entity-item",
            link: Link::Column("item_id"),
            target: EntityId::Item,
            optional: true,
            whole: false,
        },
        Relation {
            name: "branch",
            label: "studio-relation-line-branch",
            link: Link::Column("branch_id"),
            target: EntityId::Branch,
            optional: true,
            whole: false,
        },
    ],
    many: &[],
};

pub(super) static TRANSFER: Entity = Entity {
    name: "transfer",
    label: "studio-entity-transfer",
    owner: Owner::Circulation,
    // Of the branch that sent it and of the one that waits for it.
    scope: Scope::GrantedBranch(&["from_branch", "to_branch"]),
    needs: &[Permission::CirculationBackOffice],
    stored: Stored::Arms(&[Arm {
        table: "transfers",
        columns: &[
            ("id", "id"),
            ("item_id", "item_id"),
            ("from_branch", "from_branch"),
            ("to_branch", "to_branch"),
            (
                "reason",
                "CAST(CASE reason WHEN 'Manual' THEN 1 WHEN 'ReturnToHome' THEN 2 \
                 WHEN 'ReturnToHolding' THEN 3 WHEN 'Reserve' THEN 4 WHEN 'CancelReserve' \
                 THEN 5 WHEN 'StockrotationAdvance' THEN 6 \
                 WHEN 'StockrotationRepatriation' THEN 7 WHEN 'LibraryFloatLimit' THEN 8 \
                 END AS INTEGER)",
            ),
            (
                "in_transit",
                "CAST(CASE WHEN arrived_at IS NULL THEN 1 ELSE 0 END AS INTEGER)",
            ),
            ("sent_at", "sent_at"),
            ("arrived_at", "arrived_at"),
        ],
    }]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-transfer-id", Kind::Identifier),
        Field::new("in_transit", "studio-field-in-transit", Kind::YesNo),
        // Another system can have reasons this one does not name.
        Field::new(
            "reason",
            "transfer-reason",
            Kind::Fixed(FixedList::TransferWhy),
        )
        .optional(),
        Field::new("sent_on", "studio-field-sent-on", Kind::Date).clock("sent_at"),
        Field::new("sent_at", "studio-field-sent-at", Kind::Moment).clock("sent_at"),
        Field::new("arrived_on", "studio-field-arrived-on", Kind::Date)
            .clock("arrived_at")
            .optional(),
        Field::new("arrived_at", "studio-field-arrived-at", Kind::Moment)
            .clock("arrived_at")
            .optional(),
    ],
    relations: &[
        // An Item can leave the catalog after it arrived.
        Relation {
            name: "item",
            label: "studio-entity-item",
            link: Link::Column("item_id"),
            target: EntityId::Item,
            optional: true,
            whole: false,
        },
        Relation {
            name: "from_branch",
            label: "studio-relation-from-branch",
            link: Link::Column("from_branch"),
            target: EntityId::Branch,
            optional: false,
            whole: false,
        },
        Relation {
            name: "to_branch",
            label: "studio-relation-to-branch",
            link: Link::Column("to_branch"),
            target: EntityId::Branch,
            optional: false,
            whole: false,
        },
    ],
    many: &[],
};

pub(super) static NOTICE: Entity = Entity {
    name: "notice",
    label: "studio-entity-notice",
    owner: Owner::Circulation,
    scope: Scope::GrantedBranch(&["branch_id"]),
    needs: &[Permission::OperateDesk],
    stored: Stored::Arms(&[Arm {
        table: "notices",
        columns: &[
            ("id", "id"),
            ("patron_id", "patron_id"),
            ("branch_id", "branch_id"),
            (
                "kind",
                "CAST(CASE kind || coalesce(level, '') WHEN 'CHECKOUT' THEN 1 WHEN 'RENEWED' \
                 THEN 2 WHEN 'CHECKOUT_NOTE' THEN 3 WHEN 'CHECKIN' THEN 4 WHEN 'ADVANCE' THEN 5 \
                 WHEN 'DUE' THEN 6 WHEN 'RENEWAL' THEN 7 WHEN 'OVERDUE1' THEN 8 WHEN 'OVERDUE2' \
                 THEN 9 WHEN 'OVERDUE3' THEN 10 WHEN 'HOLD' THEN 11 WHEN 'HOLDPLACED_PATRON' \
                 THEN 12 WHEN 'HOLDPLACED' THEN 13 WHEN 'HOLD_CANCELLATION' THEN 14 WHEN \
                 'HOLD_REMINDER' THEN 15 WHEN 'MEMBERSHIP_EXPIRY' THEN 16 WHEN 'WELCOME' THEN \
                 17 WHEN 'PASSWORD_CHANGE' THEN 18 WHEN 'ACCOUNT_PAYMENT' THEN 19 WHEN \
                 'ACCOUNT_WRITEOFF' THEN 20 WHEN 'SUGGESTION_ACCEPTED' THEN 21 WHEN \
                 'SUGGESTION_REJECTED' THEN 22 WHEN 'SUGGESTION_ORDERED' THEN 23 WHEN \
                 'SUGGESTION_AVAILABLE' THEN 24 WHEN 'SERIAL_ALERT' THEN 26 WHEN \
                 'MEMBERSHIP_RENEWED' THEN 29 WHEN 'ILL_PICKUP_READY' THEN 30 WHEN \
                 'ILL_REQUEST_UNAVAIL' THEN 31 WHEN 'ILL_REQUEST_UPDATE' THEN 32 WHEN \
                 'ILL_REQUEST_CANCEL' THEN 33 WHEN 'ILL_REQUEST_MODIFIED' THEN 34 WHEN \
                 'RETURN_RECALLED_ITEM' THEN 36 WHEN 'BOOKING_CONFIRMATION' THEN 37 WHEN \
                 'BOOKING_MODIFICATION' THEN 38 WHEN 'BOOKING_CANCELLATION' THEN 39 WHEN \
                 'WORK_RECEIVED' THEN 40 WHEN 'WORK_TO_CORRECT' THEN 41 WHEN \
                 'WORK_APPROVED' THEN 42 WHEN 'WORK_REFUSED' THEN 43 WHEN \
                 'WORK_OPENED' THEN 44 WHEN \
                 'AR_REQUESTED' THEN 45 WHEN 'AR_PENDING' THEN 46 WHEN 'AR_PROCESSING' THEN 47 \
                 WHEN 'AR_COMPLETED' THEN 48 WHEN 'AR_CANCELED' THEN 49 END AS INTEGER)",
            ),
            (
                "channel",
                "CAST(CASE transport WHEN 'email' THEN 1 WHEN 'mobile' THEN 2 ELSE 3 END \
                 AS INTEGER)",
            ),
            (
                "state",
                "CAST(CASE WHEN status = 'sent' THEN 3 WHEN status = 'failed' THEN 4 \
                 WHEN transport = 'print' THEN 2 ELSE 1 END AS INTEGER)",
            ),
            ("day", "day"),
            (
                "sent_at",
                "CAST(CASE WHEN status = 'sent' THEN sent_at END AS TEXT)",
            ),
        ],
    }]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-notice-id", Kind::Identifier),
        // A notice of a kind this version does not know has none.
        Field::new(
            "kind",
            "studio-field-notice-kind",
            Kind::Fixed(FixedList::NoticeKind),
        )
        .optional(),
        Field::new(
            "channel",
            "studio-field-notice-channel",
            Kind::Fixed(FixedList::NoticeChannel),
        ),
        Field::new(
            "state",
            "studio-field-notice-state",
            Kind::Fixed(FixedList::NoticeState),
        ),
        Field::new("queued_on", "studio-field-queued-on", Kind::Date).column("day"),
        Field::new("sent_on", "studio-field-sent-on", Kind::Date)
            .clock("sent_at")
            .optional(),
        Field::new("sent_at", "studio-field-sent-at", Kind::Moment)
            .clock("sent_at")
            .optional(),
    ],
    relations: &[
        // The branch that wrote to the patron knows whom, wherever they are registered.
        Relation {
            name: "patron",
            label: "studio-entity-patron",
            link: Link::Column("patron_id"),
            target: EntityId::Patron,
            optional: false,
            whole: true,
        },
        Relation {
            name: "branch",
            label: "studio-relation-notice-branch",
            link: Link::Column("branch_id"),
            target: EntityId::Branch,
            optional: false,
            whole: false,
        },
    ],
    many: &[],
};

pub(super) static SUBSCRIPTION: Entity = Entity {
    name: "subscription",
    label: "studio-entity-subscription",
    owner: Owner::Serials,
    scope: Scope::GrantedBranch(&["branch_id"]),
    needs: &[Permission::ReceiveIssues],
    stored: Stored::Arms(&[Arm {
        table: "subscriptions",
        columns: &[
            ("id", "id"),
            ("instance_id", "instance_id"),
            ("branch_id", "branch_id"),
            ("sublocation_id", "sublocation_id"),
            ("collection_id", "collection_id"),
            ("call_number", "call_number"),
            ("adds_items", "adds_items"),
            ("start_date", "start_date"),
            ("end_date", "end_date"),
            ("grace_days", "grace_days"),
            ("note", "note"),
            ("staff_note", "staff_note"),
            ("closed", "closed"),
            (
                "renewed_on",
                "CAST((SELECT r.renewed_on FROM subscription_renewals r \
                 WHERE r.subscription_id = subscriptions.id) AS TEXT)",
            ),
            (
                "vendor_id",
                "(SELECT v.vendor_id FROM subscription_vendors v \
                 WHERE v.subscription_id = subscriptions.id)",
            ),
        ],
    }]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-subscription-id", Kind::Identifier),
        Field::new("closed", "studio-field-subscription-closed", Kind::YesNo),
        Field::new("starts_on", "studio-field-starts-on", Kind::Date).column("start_date"),
        Field::new("ends_on", "studio-field-ends-on", Kind::Date)
            .column("end_date")
            .optional(),
        Field::new("renewed_on", "studio-field-renewed-on", Kind::Date).optional(),
        Field::new("grace_days", "studio-field-grace-days", Kind::Number),
        Field::new("adds_items", "studio-field-adds-items", Kind::YesNo),
        Field::new("call_number", "items-column-call-number", Kind::CallNumber).optional(),
        Field::new("location", "item-batches-field-location", LOCATIONS)
            .column("sublocation_id")
            .optional(),
        Field::new("collection", "item-batches-field-collection", COLLECTIONS)
            .column("collection_id")
            .optional(),
        Field::new("note", "studio-field-subscription-note", Kind::Text).optional(),
        Field::new(
            "staff_note",
            "studio-field-subscription-staff-note",
            Kind::Text,
        )
        .optional(),
        // An issue is of the branch of its subscription, so whoever reads the one counts the other.
        Field {
            source: Source::Rows(Rows {
                through: &["issues"],
                only: None,
                whole: true,
            }),
            ..Field::new("issue_count", "studio-field-issue-count", Kind::Number)
        },
    ],
    relations: &[
        Relation {
            name: "instance",
            label: "studio-entity-instance",
            link: Link::Column("instance_id"),
            target: EntityId::Instance,
            optional: false,
            whole: false,
        },
        Relation {
            name: "vendor",
            label: "studio-entity-vendor",
            link: Link::Column("vendor_id"),
            target: EntityId::Vendor,
            optional: true,
            whole: false,
        },
        Relation {
            name: "branch",
            label: "studio-relation-subscription-branch",
            link: Link::Column("branch_id"),
            target: EntityId::Branch,
            optional: false,
            whole: false,
        },
    ],
    many: &[Many {
        name: "issues",
        label: "studio-many-issues",
        target: EntityId::SerialIssue,
        column: "subscription_id",
    }],
};

pub(super) static SERIAL_ISSUE: Entity = Entity {
    name: "serial_issue",
    label: "studio-entity-serial-issue",
    owner: Owner::Serials,
    // Of the branch of its subscription.
    scope: Scope::GrantedBranch(&["branch_id"]),
    needs: &[Permission::ReceiveIssues],
    stored: Stored::Arms(&[Arm {
        table: "serial_issues",
        columns: &[
            ("id", "id"),
            ("subscription_id", "subscription_id"),
            (
                "branch_id",
                "(SELECT s.branch_id FROM subscriptions s \
                 WHERE s.id = serial_issues.subscription_id)",
            ),
            (
                "state",
                "CAST(CASE status WHEN 'expected' THEN 1 WHEN 'arrived' THEN 2 WHEN \
                 'circulating' THEN 3 WHEN 'out_for_binding' THEN 4 WHEN 'bound' THEN 5 WHEN \
                 'late' THEN 6 WHEN 'missing' THEN 7 WHEN 'missing_never_received' THEN 8 \
                 WHEN 'missing_sold_out' THEN 9 WHEN 'missing_damaged' THEN 10 WHEN \
                 'missing_lost' THEN 11 WHEN 'claimed' THEN 12 WHEN 'not_issued' THEN 13 WHEN \
                 'stopped' THEN 14 ELSE 0 END AS INTEGER)",
            ),
            ("planned", "planned"),
            ("published", "published"),
            ("published_on", "published_on"),
            ("number", "number"),
            ("note", "note"),
            ("claims", "claims"),
            ("claimed_on", "claimed_on"),
        ],
    }]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-issue-id", Kind::Identifier),
        Field::new(
            "state",
            "studio-field-issue-state",
            Kind::Fixed(FixedList::IssueState),
        ),
        Field::new("planned_on", "studio-field-issue-planned-on", Kind::Date)
            .column("planned")
            .optional(),
        Field::new(
            "published_on",
            "studio-field-issue-published-on",
            Kind::Date,
        )
        .column("published")
        .optional(),
        Field::new(
            "printed_date",
            "studio-field-issue-printed-date",
            Kind::Text,
        )
        .column("published_on")
        .optional(),
        Field::new(
            "written_number",
            "studio-field-issue-written-number",
            Kind::Text,
        )
        .column("number")
        .optional(),
        Field::new("claims", "studio-field-issue-claims", Kind::Number),
        Field::new("claimed_on", "studio-field-issue-claimed-on", Kind::Date).optional(),
        Field::new("note", "studio-field-issue-note", Kind::Text).optional(),
    ],
    relations: &[Relation {
        name: "subscription",
        label: "studio-entity-subscription",
        link: Link::Column("subscription_id"),
        target: EntityId::Subscription,
        optional: false,
        whole: false,
    }],
    many: &[],
};
