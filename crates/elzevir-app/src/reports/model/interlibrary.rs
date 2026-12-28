// SPDX-License-Identifier: GPL-3.0-or-later
//! The requests between libraries, each time a partner was asked, and the partners
//! (docs/specs/operations/reports.md, "Requests to other libraries in a report").

use super::super::projections::Owner;
use super::{
    Arm, Entity, EntityId, Field, FixedList, Kind, Link, Many, Relation, Rows, Scope, Source,
    Stored,
};
use crate::staff::Permission;

/// Whoever opens the queue (docs/specs/circulation/interlibrary-loan.md, item 26).
const REQUESTS: &[Permission] = &[
    Permission::InterlibraryView,
    Permission::InterlibraryRequests,
];
/// Whoever opens the queue or keeps the partners (items 11 and 26 of the same).
const PARTNERS: &[Permission] = &[
    Permission::InterlibraryPartners,
    Permission::InterlibraryView,
    Permission::InterlibraryRequests,
];

const BRANCH: Relation = Relation {
    name: "branch",
    label: "studio-relation-ill-branch",
    link: Link::Column("branch_id"),
    target: EntityId::Branch,
    optional: false,
    whole: false,
};

/// How many times partners were asked, by any branch, for a row that has them in a list.
const fn asks(label: &'static str) -> Field {
    Field {
        source: Source::Rows(Rows {
            through: &["asks"],
            only: None,
            whole: true,
        }),
        ..Field::new("ask_count", label, Kind::Number)
    }
}

/// One request. It leads to the patron as a loan does, until they are forgotten.
pub(super) static INTERLIBRARY_REQUEST: Entity = Entity {
    name: "interlibrary_request",
    label: "studio-entity-ill-request",
    owner: Owner::Circulation,
    scope: Scope::GrantedBranch(&["branch_id"]),
    needs: REQUESTS,
    stored: Stored::Arms(&[Arm {
        table: "interlibrary_requests",
        columns: &[
            ("id", "id"),
            (
                "direction",
                "CAST(CASE direction WHEN 'ours' THEN 1 ELSE 2 END AS INTEGER)",
            ),
            (
                "kind",
                "CAST(CASE kind WHEN 'loan' THEN 1 ELSE 2 END AS INTEGER)",
            ),
            ("state", STATE),
            ("status_name", "CAST(nullif(label, '') AS TEXT)"),
            ("patron_id", "patron_id"),
            ("partner_id", "partner_id"),
            ("branch_id", "branch_id"),
            ("item_id", OUR_ITEM),
            ("batch", BATCH),
            ("title", "title"),
            ("author", "CAST(nullif(author, '') AS TEXT)"),
            ("publisher", "CAST(nullif(publisher, '') AS TEXT)"),
            ("year", "CAST(nullif(year, '') AS TEXT)"),
            ("standard_number", "CAST(nullif(number, '') AS TEXT)"),
            ("container", "CAST(nullif(container, '') AS TEXT)"),
            ("reference", "CAST(nullif(reference, '') AS TEXT)"),
            ("asked_on", "asked_on"),
            ("needed_by", "needed_by"),
            ("supplied_on", SUPPLIED),
            ("supply_days", SUPPLY_DAYS),
            ("wanted_back_on", WANTED_BACK),
            ("finished_on", "finished_on"),
            ("reason", "CAST(nullif(reason, '') AS TEXT)"),
            ("from_portal", "from_portal"),
            ("over_limit", "over_limit"),
            ("cost", "cost"),
            ("paid", "paid"),
        ],
    }]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-ill-id", Kind::Identifier),
        Field::new(
            "direction",
            "studio-field-ill-direction",
            Kind::Fixed(FixedList::RequestDirection),
        ),
        Field::new("kind", "ill-kind", Kind::Fixed(FixedList::RequestKind)),
        Field::new("state", "ill-state", Kind::Fixed(FixedList::RequestState)),
        Field::new("status_name", "studio-field-ill-status-name", Kind::Text).optional(),
        Field::new("batch", "studio-field-ill-batch", Kind::Text).optional(),
        Field::new("title", "studio-field-ill-title", Kind::Text),
        Field::new("author", "studio-field-ill-author", Kind::Text).optional(),
        Field::new("publisher", "studio-field-ill-publisher", Kind::Text).optional(),
        Field::new("year", "studio-field-ill-year", Kind::Text).optional(),
        Field::new("standard_number", "studio-field-ill-number", Kind::Text).optional(),
        Field::new("container", "studio-field-ill-container", Kind::Text).optional(),
        Field::new("reference", "studio-field-ill-reference", Kind::Text).optional(),
        Field::new("asked_on", "studio-field-ill-asked-on", Kind::Date),
        Field::new("needed_by", "studio-field-ill-needed-by", Kind::Date).optional(),
        Field {
            source: Source::Set("supplied_on"),
            ..Field::new("supplied", "studio-field-ill-supplied", Kind::YesNo)
        },
        Field::new("supplied_on", "studio-field-ill-supplied-on", Kind::Date).optional(),
        Field::new("supply_days", "studio-field-ill-supply-days", Kind::Number).optional(),
        Field::new(
            "wanted_back_on",
            "studio-field-ill-wanted-back-on",
            Kind::Date,
        )
        .optional(),
        Field {
            source: Source::Set("finished_on"),
            ..Field::new("finished", "studio-field-ill-finished", Kind::YesNo)
        },
        Field::new("finished_on", "studio-field-ill-finished-on", Kind::Date).optional(),
        Field::new("reason", "studio-field-ill-reason", Kind::Text).optional(),
        Field::new("made_on_opac", "studio-field-ill-on-opac", Kind::YesNo).column("from_portal"),
        Field::new("over_limit", "studio-field-ill-over-limit", Kind::YesNo),
        Field::new("cost", "studio-field-ill-cost", Kind::Money).optional(),
        Field::new("paid", "studio-field-ill-paid", Kind::Money).optional(),
        asks("studio-field-ill-asks"),
    ],
    relations: &[
        // The one that asks, or the last one that was asked.
        Relation {
            name: "partner",
            label: "studio-entity-ill-partner",
            link: Link::Column("partner_id"),
            target: EntityId::PartnerLibrary,
            optional: true,
            whole: false,
        },
        BRANCH,
        // The branch of the request knows for whom it is, wherever they are registered.
        Relation {
            name: "patron",
            label: "studio-entity-patron",
            link: Link::Column("patron_id"),
            target: EntityId::Patron,
            optional: true,
            whole: true,
        },
        // Only a book of ours: that of a partner is in the catalog to be lent, and leaves it.
        Relation {
            name: "item",
            label: "studio-relation-ill-item",
            link: Link::Column("item_id"),
            target: EntityId::Item,
            optional: true,
            whole: false,
        },
    ],
    many: &[Many {
        name: "asks",
        label: "studio-many-ill-asks",
        target: EntityId::InterlibraryAsk,
        column: "request_id",
    }],
};

/// `elzevir_domain::interlibrary::RequestState::code`, whose order a test compares.
const STATE: &str = "CAST(CASE state WHEN 'asked' THEN 1 WHEN 'approved' THEN 2 WHEN 'sent' \
     THEN 3 WHEN 'promised' THEN 4 WHEN 'received' THEN 5 WHEN 'sent_back' THEN 6 WHEN \
     'at_partner' THEN 7 WHEN 'came_back' THEN 8 WHEN 'delivered' THEN 9 WHEN 'refused' THEN 10 \
     ELSE 11 END AS INTEGER)";
const OUR_ITEM: &str = "(SELECT s.item_id FROM interlibrary_sendings s \
     WHERE s.request_id = interlibrary_requests.id)";
const BATCH: &str = "CAST((SELECT g.name FROM interlibrary_batches g \
     WHERE g.id = interlibrary_requests.batch_id) AS TEXT)";
/// The day the book of the partner arrived, ours left, or the copy was delivered.
const SUPPLIED: &str = "CAST(coalesce((SELECT a.received_on FROM interlibrary_arrivals a \
     WHERE a.request_id = interlibrary_requests.id), (SELECT substr(s.sent_at, 1, 10) \
     FROM interlibrary_sendings s WHERE s.request_id = interlibrary_requests.id), \
     CASE state WHEN 'delivered' THEN finished_on END) AS TEXT)";
/// How many days that took from the day it was asked for.
const SUPPLY_DAYS: &str = "CAST(julianday(coalesce((SELECT a.received_on \
     FROM interlibrary_arrivals a WHERE a.request_id = interlibrary_requests.id), \
     (SELECT substr(s.sent_at, 1, 10) FROM interlibrary_sendings s \
     WHERE s.request_id = interlibrary_requests.id), \
     CASE state WHEN 'delivered' THEN finished_on END)) - julianday(asked_on) AS INTEGER)";
/// The day the partner wants its book back, or we want ours.
const WANTED_BACK: &str = "CAST(coalesce((SELECT a.wanted_back FROM interlibrary_arrivals a \
     WHERE a.request_id = interlibrary_requests.id), (SELECT substr(s.due, 1, 10) \
     FROM interlibrary_sendings s WHERE s.request_id = interlibrary_requests.id)) AS TEXT)";

/// One time one partner was asked for one request (item 21 of the same), so that a partner is
/// known by what it answered and how long that took.
pub(super) static INTERLIBRARY_ASK: Entity = Entity {
    name: "interlibrary_ask",
    label: "studio-entity-ill-ask",
    owner: Owner::Circulation,
    scope: Scope::GrantedBranch(&["branch_id"]),
    needs: REQUESTS,
    stored: Stored::Arms(&[Arm {
        table: "interlibrary_asks",
        columns: &[
            ("request_id", "request_id"),
            ("position", "position"),
            ("partner_id", "partner_id"),
            ("branch_id", ASK_BRANCH),
            ("asked_on", "asked_on"),
            ("answered_on", "answered_on"),
            (
                "answer_days",
                "CAST(julianday(answered_on) - julianday(asked_on) AS INTEGER)",
            ),
            ("accepted", "accepted"),
            ("reason", "CAST(nullif(reason, '') AS TEXT)"),
            ("reference", "CAST(nullif(reference, '') AS TEXT)"),
            (
                "by_mail",
                "CAST(EXISTS (SELECT 1 WHERE mailed_to <> '') AS INTEGER)",
            ),
            (
                "by_system",
                "CAST(EXISTS (SELECT 1 WHERE system_number <> '') AS INTEGER)",
            ),
        ],
    }]),
    key: &["request_id", "position"],
    erased: None,
    fields: &[
        super::entities::POSITION,
        Field::new("asked_on", "studio-field-ill-ask-asked-on", Kind::Date),
        Field {
            source: Source::Set("answered_on"),
            ..Field::new("answered", "studio-field-ill-ask-answered", Kind::YesNo)
        },
        Field::new(
            "answered_on",
            "studio-field-ill-ask-answered-on",
            Kind::Date,
        )
        .optional(),
        Field::new("answer_days", "studio-field-ill-ask-days", Kind::Number).optional(),
        Field::new("accepted", "studio-field-ill-ask-accepted", Kind::YesNo).optional(),
        Field::new("reason", "studio-field-ill-ask-reason", Kind::Text).optional(),
        Field::new("reference", "studio-field-ill-reference", Kind::Text).optional(),
        Field::new("by_mail", "studio-field-ill-ask-by-mail", Kind::YesNo),
        Field::new("by_system", "studio-field-ill-ask-by-system", Kind::YesNo),
    ],
    relations: &[
        Relation {
            name: "request",
            label: "studio-entity-ill-request",
            link: Link::Column("request_id"),
            target: EntityId::InterlibraryRequest,
            optional: false,
            whole: false,
        },
        Relation {
            name: "partner",
            label: "studio-entity-ill-partner",
            link: Link::Column("partner_id"),
            target: EntityId::PartnerLibrary,
            optional: false,
            whole: false,
        },
        Relation {
            optional: true,
            ..BRANCH
        },
    ],
    many: &[],
};

const ASK_BRANCH: &str = "(SELECT r.branch_id FROM interlibrary_requests r \
     WHERE r.id = interlibrary_asks.request_id)";

/// One partner library. Whom to talk to there is on its page alone.
pub(super) static PARTNER_LIBRARY: Entity = Entity {
    name: "partner_library",
    label: "studio-entity-ill-partner",
    owner: Owner::Circulation,
    scope: Scope::Institution,
    needs: PARTNERS,
    stored: Stored::Arms(&[Arm {
        table: "partner_libraries",
        columns: &[
            ("id", "id"),
            ("name", "name"),
            ("code", "CAST(nullif(code, '') AS TEXT)"),
            ("lends_books", "lends_books"),
            ("sends_copies", "sends_copies"),
            ("loan_days", "loan_days"),
            ("borrow_days", "borrow_days"),
            ("in_use", "in_use"),
        ],
    }]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-ill-partner-id", Kind::Identifier),
        Field::new("name", "studio-field-ill-partner-name", Kind::Text),
        Field::new("code", "studio-field-ill-partner-code", Kind::Text).optional(),
        Field::new("lends_books", "studio-field-ill-partner-lends", Kind::YesNo),
        Field::new(
            "sends_copies",
            "studio-field-ill-partner-copies",
            Kind::YesNo,
        ),
        Field::new("loan_days", "studio-field-ill-partner-days", Kind::Number).optional(),
        Field::new(
            "borrow_days",
            "studio-field-ill-partner-borrow-days",
            Kind::Number,
        )
        .optional(),
        Field::new("in_use", "studio-field-ill-partner-in-use", Kind::YesNo),
        asks("studio-field-ill-partner-asks"),
    ],
    relations: &[],
    many: &[
        Many {
            name: "requests",
            label: "studio-many-ill-requests",
            target: EntityId::InterlibraryRequest,
            column: "partner_id",
        },
        Many {
            name: "asks",
            label: "studio-many-ill-asks",
            target: EntityId::InterlibraryAsk,
            column: "partner_id",
        },
    ],
};
