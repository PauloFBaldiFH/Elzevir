// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library buys, from whom, and with what money (docs/specs/operations/reports.md,
//! "Acquisitions in a report").

use super::{
    Arm, Charge, CodeList, Entity, EntityId, Exposure, Field, FixedList, Kind, Link, Many,
    Relation, Scope, Source, Stored,
};
use crate::reports::projections::Owner;
use crate::staff::Permission;

/// Whoever opens the budgets (docs/specs/acquisitions/budgets.md, item 15).
const BUDGETS: &[Permission] = &[Permission::Budgets, Permission::Funds, Permission::AllFunds];

/// Whoever opens the baskets (docs/specs/acquisitions/orders.md, item 4).
const ORDERS: &[Permission] = &[Permission::Orders, Permission::AllOrders];

/// Whoever opens the invoices (docs/specs/acquisitions/receiving.md, item 2).
const INVOICES: &[Permission] = &[
    Permission::Invoices,
    Permission::Vendors,
    Permission::Contracts,
    Permission::Budgets,
    Permission::Funds,
    Permission::AllFunds,
    Permission::Orders,
    Permission::AllOrders,
    Permission::ReopenInvoices,
    Permission::MergeInvoices,
    Permission::DeleteInvoices,
    Permission::ReceiveOrders,
];

/// Rows of another table of Acquisitions, by their name.
const fn named(table: &'static str) -> Kind {
    Kind::Coded(CodeList {
        table,
        key: "id",
        label: "name",
        only: None,
        zero_is_missing: false,
        like: None,
    })
}

/// What a fund was charged, or a line charges it.
const fn charged(name: &'static str, label: &'static str, charge: Charge) -> Field {
    let field = Field::new(name, label, Kind::Price);
    Field {
        source: Source::Charged(charge),
        ..field
    }
}

/// Its name is on every order, invoice, and subscription, so whoever reads those may read it. The
/// people who answer for it are not offered.
pub(in crate::reports) static VENDOR: Entity = Entity {
    name: "vendor",
    label: "studio-entity-vendor",
    owner: Owner::Acquisitions,
    scope: Scope::Institution,
    needs: &[],
    stored: Stored::Table("vendors"),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-vendor-id", Kind::Identifier),
        Field::new("name", "vendors-name", Kind::Text),
        Field::new("active", "studio-field-vendor-active", Kind::YesNo),
        Field {
            exposure: Exposure::Restricted(Permission::Vendors),
            ..Field::new("notes", "vendor-notes", Kind::Text)
        },
    ],
    relations: &[],
    many: &[
        Many {
            name: "baskets",
            label: "baskets-title",
            target: EntityId::Basket,
            column: "vendor_id",
        },
        Many {
            name: "invoices",
            label: "invoices-title",
            target: EntityId::Invoice,
            column: "vendor_id",
        },
    ],
};

pub(in crate::reports) static BUDGET: Entity = Entity {
    name: "budget",
    label: "studio-entity-budget",
    owner: Owner::Acquisitions,
    scope: Scope::Institution,
    needs: BUDGETS,
    stored: Stored::Table("budgets"),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-budget-id", Kind::Identifier),
        Field::new("description", "budgets-description", Kind::Text),
        Field::new("first_day", "budgets-first-day", Kind::Date),
        Field::new("last_day", "budgets-last-day", Kind::Date),
        Field::new("total", "budgets-total", Kind::Price).optional(),
        Field::new("active", "budgets-active", Kind::YesNo),
        Field::new("locked", "budgets-locked", Kind::YesNo),
    ],
    relations: &[],
    many: &[Many {
        name: "funds",
        label: "funds-title",
        target: EntityId::Fund,
        column: "budget_id",
    }],
};

/// What it was charged is its own, without the funds below it.
pub(in crate::reports) static FUND: Entity = Entity {
    name: "fund",
    label: "studio-entity-fund",
    owner: Owner::Acquisitions,
    scope: Scope::NamedFund("id"),
    needs: BUDGETS,
    stored: Stored::Arms(&[Arm {
        table: "funds",
        columns: &[
            ("id", "id"),
            ("budget_id", "budget_id"),
            ("parent_id", "parent_id"),
            ("code", "code"),
            ("name", "name"),
            ("branch_id", "branch_id"),
            ("allocated", "allocated"),
            ("warn_amount", "warn_amount"),
            ("notes", "CAST(nullif(notes, '') AS TEXT)"),
        ],
    }]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-fund-id", Kind::Identifier),
        Field::new("code", "funds-code", Kind::Text),
        Field::new("name", "funds-name", Kind::Text),
        Field::new("allocated_amount", "funds-allocated", Kind::Price).column("allocated"),
        charged("ordered_amount", "funds-ordered", Charge::Ordered),
        charged("spent_amount", "funds-spent", Charge::Spent),
        charged("available_amount", "funds-available", Charge::Available),
        Field::new("warn_amount", "studio-field-warn-amount", Kind::Price).optional(),
        Field::new("notes", "studio-field-fund-notes", Kind::Text).optional(),
    ],
    relations: &[
        Relation {
            name: "budget",
            label: "studio-entity-budget",
            link: Link::Column("budget_id"),
            target: EntityId::Budget,
            optional: false,
            whole: false,
        },
        Relation {
            name: "parent",
            label: "studio-relation-parent-fund",
            link: Link::Column("parent_id"),
            target: EntityId::Fund,
            optional: true,
            whole: false,
        },
        Relation {
            name: "branch",
            label: "funds-branch",
            link: Link::Column("branch_id"),
            target: EntityId::Branch,
            optional: true,
            whole: false,
        },
    ],
    many: &[
        Many {
            name: "children",
            label: "studio-many-funds-below",
            target: EntityId::Fund,
            column: "parent_id",
        },
        Many {
            name: "lines",
            label: "studio-many-order-lines",
            target: EntityId::OrderLine,
            column: "fund_id",
        },
    ],
};

pub(in crate::reports) static BASKET: Entity = Entity {
    name: "basket",
    label: "studio-entity-basket",
    owner: Owner::Acquisitions,
    scope: Scope::Institution,
    needs: ORDERS,
    stored: Stored::Arms(&[Arm {
        table: "baskets",
        columns: &[
            ("id", "id"),
            ("vendor_id", "vendor_id"),
            ("name", "name"),
            ("note", "CAST(nullif(note, '') AS TEXT)"),
            ("vendor_note", "CAST(nullif(vendor_note, '') AS TEXT)"),
            ("billing_branch_id", "billing_branch_id"),
            ("delivery_branch_id", "delivery_branch_id"),
            ("managing_branch_id", "managing_branch_id"),
            ("standing", "standing"),
            ("contract_id", "contract_id"),
            (
                "group_id",
                "CAST((SELECT g.group_id FROM basket_group_baskets g
                       WHERE g.basket_id = baskets.id) AS INTEGER)",
            ),
            ("created_on", "created_on"),
            ("closed_on", "closed_on"),
        ],
    }]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-basket-id", Kind::Identifier),
        Field::new("name", "basket-name", Kind::Text),
        Field::new("created_on", "basket-created", Kind::Date),
        Field::new("closed", "studio-field-basket-closed", Kind::YesNo).set("closed_on"),
        Field::new("closed_on", "basket-closed", Kind::Date).optional(),
        Field::new("standing", "basket-standing", Kind::YesNo),
        Field::new(
            "basket_group",
            "basket-group-record",
            named("basket_groups"),
        )
        .column("group_id")
        .optional(),
        Field::new("contract", "basket-contract", named("vendor_contracts"))
            .column("contract_id")
            .optional(),
        Field::new("note", "basket-note", Kind::Text).optional(),
        Field::new("vendor_note", "basket-vendor-note", Kind::Text).optional(),
    ],
    relations: &[
        Relation {
            name: "vendor",
            label: "studio-entity-vendor",
            link: Link::Column("vendor_id"),
            target: EntityId::Vendor,
            optional: false,
            whole: false,
        },
        Relation {
            name: "billing_branch",
            label: "basket-billing-branch",
            link: Link::Column("billing_branch_id"),
            target: EntityId::Branch,
            optional: true,
            whole: false,
        },
        Relation {
            name: "delivery_branch",
            label: "basket-delivery-branch",
            link: Link::Column("delivery_branch_id"),
            target: EntityId::Branch,
            optional: true,
            whole: false,
        },
        Relation {
            name: "managing_branch",
            label: "basket-managing-branch",
            link: Link::Column("managing_branch_id"),
            target: EntityId::Branch,
            optional: true,
            whole: false,
        },
    ],
    many: &[Many {
        name: "lines",
        label: "studio-many-order-lines",
        target: EntityId::OrderLine,
        column: "basket_id",
    }],
};

/// One table, with what others say of a line: what was received of it, cancelled, and claimed.
pub(in crate::reports) static ORDER_LINE: Entity = Entity {
    name: "order_line",
    label: "studio-entity-order-line",
    owner: Owner::Acquisitions,
    scope: Scope::Institution,
    needs: ORDERS,
    stored: Stored::Arms(&[Arm {
        table: "order_lines",
        columns: &[
            ("id", "id"),
            ("basket_id", "basket_id"),
            ("instance_id", "instance_id"),
            ("fund_id", "fund_id"),
            (
                "invoice_id",
                "(SELECT r.invoice_id FROM order_line_receipts r WHERE r.line_id = order_lines.id)",
            ),
            (
                "subscription_id",
                "(SELECT p.subscription_id FROM order_line_subscriptions p WHERE p.line_id = order_lines.id)",
            ),
            ("quantity", "quantity"),
            ("received", "received"),
            (
                "status",
                "CAST(CASE status WHEN 'new' THEN 1 WHEN 'ordered' THEN 2 WHEN 'partial' THEN 3 WHEN 'complete' THEN 4 ELSE 5 END AS INTEGER)",
            ),
            ("currency", "currency"),
            ("list_price", "list_price"),
            ("estimated_tax_included", "estimated_tax_included"),
            ("estimated_tax_excluded", "estimated_tax_excluded"),
            ("unit_tax_included", "unit_tax_included"),
            ("unit_tax_excluded", "unit_tax_excluded"),
            ("tax_value", "tax_value"),
            ("replacement", "replacement"),
            ("uncertain", "uncertain"),
            ("note", "CAST(nullif(note, '') AS TEXT)"),
            ("vendor_note", "CAST(nullif(vendor_note, '') AS TEXT)"),
            ("created_on", "created_on"),
            ("delivery_on", "delivery_on"),
            (
                "received_on",
                "CAST((SELECT r.received_on FROM order_line_receipts r WHERE r.line_id = order_lines.id) AS TEXT)",
            ),
            (
                "cancelled_on",
                "CAST((SELECT c.cancelled_on FROM order_line_cancellations c WHERE c.line_id = order_lines.id) AS TEXT)",
            ),
            (
                "cancel_reason",
                "CAST((SELECT c.reason FROM order_line_cancellations c WHERE c.line_id = order_lines.id) AS TEXT)",
            ),
            (
                "vendor_said",
                "CAST((SELECT nullif(s.said, '') FROM order_line_vendor_says s WHERE s.line_id = order_lines.id) AS TEXT)",
            ),
            (
                "claims",
                "CAST((SELECT count(*) FROM order_line_claims c WHERE c.line_id = order_lines.id) AS INTEGER)",
            ),
            (
                "claimed_on",
                "CAST((SELECT max(c.claimed_on) FROM order_line_claims c WHERE c.line_id = order_lines.id) AS TEXT)",
            ),
        ],
    }]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-order-line-id", Kind::Identifier),
        Field::new(
            "status",
            "order-line-status",
            Kind::Fixed(FixedList::LineStatus),
        ),
        Field::new("quantity", "order-line-quantity", Kind::Number),
        Field::new("received", "studio-field-received", Kind::Number),
        charged("ordered_amount", "funds-ordered", Charge::Ordered),
        charged("spent_amount", "funds-spent", Charge::Spent),
        charged(
            "cost_with_tax",
            "studio-field-cost-with-tax",
            Charge::Cost { taxed: true },
        ),
        charged(
            "cost_without_tax",
            "studio-field-cost-without-tax",
            Charge::Cost { taxed: false },
        ),
        Field::new("list_price", "studio-field-list-price", Kind::Price),
        // Without one, the prices are in the currency of the library.
        Field::new("currency", "studio-field-line-currency", Kind::Text).optional(),
        Field::new(
            "estimated_with_tax",
            "studio-field-estimated-with-tax",
            Kind::Price,
        )
        .column("estimated_tax_included"),
        Field::new(
            "estimated_without_tax",
            "studio-field-estimated-without-tax",
            Kind::Price,
        )
        .column("estimated_tax_excluded"),
        Field::new("unit_with_tax", "studio-field-unit-with-tax", Kind::Price)
            .column("unit_tax_included"),
        Field::new(
            "unit_without_tax",
            "studio-field-unit-without-tax",
            Kind::Price,
        )
        .column("unit_tax_excluded"),
        Field::new("tax", "studio-field-line-tax", Kind::Price).column("tax_value"),
        Field::new("replacement", "order-line-replacement", Kind::Price),
        Field::new("uncertain", "order-line-uncertain", Kind::YesNo),
        Field::new("created_on", "order-line-created", Kind::Date),
        Field::new("delivery_on", "order-line-delivery", Kind::Date).optional(),
        Field::new("received_on", "studio-field-received-on", Kind::Date).optional(),
        Field::new("cancelled_on", "studio-field-cancelled-on", Kind::Date).optional(),
        Field::new("cancel_reason", "studio-field-cancel-reason", Kind::Text).optional(),
        Field::new("claims", "late-orders-claims", Kind::Number),
        Field::new("claimed_on", "studio-field-line-claimed-on", Kind::Date).optional(),
        Field::new("note", "order-line-note", Kind::Text).optional(),
        Field::new("vendor_note", "basket-vendor-note", Kind::Text).optional(),
    ],
    relations: &[
        Relation {
            name: "basket",
            label: "studio-entity-basket",
            link: Link::Column("basket_id"),
            target: EntityId::Basket,
            optional: false,
            whole: false,
        },
        // Its record can be gone from the catalog.
        Relation {
            name: "instance",
            label: "studio-entity-instance",
            link: Link::Column("instance_id"),
            target: EntityId::Instance,
            optional: true,
            whole: false,
        },
        Relation {
            name: "fund",
            label: "studio-entity-fund",
            link: Link::Column("fund_id"),
            target: EntityId::Fund,
            optional: false,
            whole: false,
        },
        Relation {
            name: "invoice",
            label: "studio-entity-invoice",
            link: Link::Column("invoice_id"),
            target: EntityId::Invoice,
            optional: true,
            whole: false,
        },
        // The one it pays for (orders.md, item 25).
        Relation {
            name: "subscription",
            label: "studio-entity-subscription",
            link: Link::Column("subscription_id"),
            target: EntityId::Subscription,
            optional: true,
            whole: false,
        },
    ],
    many: &[],
};

pub(in crate::reports) static INVOICE: Entity = Entity {
    name: "invoice",
    label: "studio-entity-invoice",
    owner: Owner::Acquisitions,
    scope: Scope::Institution,
    needs: INVOICES,
    stored: Stored::Arms(&[Arm {
        table: "invoices",
        columns: &[
            ("id", "id"),
            ("vendor_id", "vendor_id"),
            ("number", "number"),
            ("shipped_on", "shipped_on"),
            ("billed_on", "billed_on"),
            ("closed_on", "closed_on"),
            ("shipping", "shipping"),
            ("shipping_fund_id", "shipping_fund_id"),
            (
                "adjustments",
                "CAST(coalesce((SELECT sum(a.amount) FROM invoice_adjustments a WHERE a.invoice_id = invoices.id), 0) AS INTEGER)",
            ),
            (
                "line_count",
                "CAST((SELECT count(*) FROM order_line_receipts r WHERE r.invoice_id = invoices.id) AS INTEGER)",
            ),
        ],
    }]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-invoice-id", Kind::Identifier),
        Field::new("number", "studio-field-invoice-number", Kind::Text),
        Field::new("shipped_on", "invoice-shipped", Kind::Date).optional(),
        Field::new("billed_on", "invoice-billed", Kind::Date).optional(),
        Field::new("closed", "studio-field-invoice-closed", Kind::YesNo).set("closed_on"),
        Field::new("closed_on", "studio-field-invoice-closed-on", Kind::Date).optional(),
        Field::new("shipping", "invoice-shipping", Kind::Price).optional(),
        Field::new("adjustments", "studio-field-adjustments", Kind::Price),
        // Counted here: from a line to its invoice there is a relation, and no index back.
        Field::new("line_count", "studio-field-invoice-lines", Kind::Number),
    ],
    relations: &[
        Relation {
            name: "vendor",
            label: "studio-entity-vendor",
            link: Link::Column("vendor_id"),
            target: EntityId::Vendor,
            optional: false,
            whole: false,
        },
        Relation {
            name: "shipping_fund",
            label: "invoice-shipping-fund",
            link: Link::Column("shipping_fund_id"),
            target: EntityId::Fund,
            optional: true,
            whole: false,
        },
    ],
    many: &[],
};

pub(in crate::reports) static SUGGESTION: Entity = Entity {
    name: "suggestion",
    label: "studio-entity-suggestion",
    owner: Owner::Acquisitions,
    scope: Scope::Institution,
    needs: &[Permission::PurchaseSuggestions],
    stored: Stored::Arms(&[Arm {
        table: "suggestions",
        columns: &[
            ("id", "id"),
            ("patron_id", "patron_id"),
            ("title", "title"),
            ("author", "author"),
            ("publisher", "publisher"),
            ("place", "place"),
            ("series", "series"),
            ("isbn", "isbn"),
            ("year", "year"),
            ("quantity", "quantity"),
            ("format", "format"),
            ("reader_reason", "reader_reason"),
            ("branch_id", "branch_id"),
            ("instance_id", "instance_id"),
            (
                "status",
                "CAST(CASE status WHEN 'pending' THEN 1 WHEN 'checked' THEN 2 WHEN 'accepted' THEN 3 WHEN 'rejected' THEN 4 WHEN 'ordered' THEN 5 ELSE 6 END AS INTEGER)",
            ),
            ("suggested_on", "suggested_on"),
            ("managed_on", "managed_on"),
            ("accepted_on", "accepted_on"),
            ("rejected_on", "rejected_on"),
            ("staff_reason", "staff_reason"),
            ("staff_note", "staff_note"),
            ("archived", "archived"),
            (
                "total",
                "CAST((SELECT c.total FROM suggestion_costs c WHERE c.suggestion_id = suggestions.id) AS INTEGER)",
            ),
            (
                "line_id",
                "(SELECT o.line_id FROM order_line_suggestions o WHERE o.suggestion_id = suggestions.id)",
            ),
        ],
    }]),
    key: &["id"],
    erased: None,
    fields: &[
        Field::new("id", "studio-field-suggestion-id", Kind::Identifier),
        Field::new(
            "status",
            "studio-field-suggestion-status",
            Kind::Fixed(FixedList::SuggestionStatus),
        ),
        Field::new("title", "suggestion-field-title", Kind::Text),
        Field::new("author", "suggestion-field-author", Kind::Text).optional(),
        Field::new("publisher", "suggestion-field-publisher", Kind::Text).optional(),
        Field::new("place", "suggestion-field-place", Kind::Text).optional(),
        Field::new("series", "suggestion-field-series", Kind::Text).optional(),
        Field::new("isbn", "suggestion-field-isbn", Kind::Text).optional(),
        Field::new("year", "suggestion-field-year", Kind::Number).optional(),
        Field::new("quantity", "suggestion-field-quantity", Kind::Number).optional(),
        Field::new("format", "suggestion-field-format", Kind::Text).optional(),
        Field::new("reader_reason", "suggestion-field-reason", Kind::Text).optional(),
        Field::new("total_cost", "studio-field-suggestion-cost", Kind::Price)
            .column("total")
            .optional(),
        Field::new("suggested_on", "studio-field-suggested-on", Kind::Date),
        Field::new("managed_on", "studio-field-managed-on", Kind::Date).optional(),
        Field::new("accepted_on", "studio-field-accepted-on", Kind::Date).optional(),
        Field::new("rejected_on", "studio-field-rejected-on", Kind::Date).optional(),
        Field::new("staff_reason", "studio-field-staff-reason", Kind::Text).optional(),
        Field::new(
            "staff_note",
            "studio-field-suggestion-staff-note",
            Kind::Text,
        )
        .optional(),
        Field::new("archived", "studio-field-archived", Kind::YesNo),
    ],
    relations: &[
        // The branches decide on suggestions together, whoever made them.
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
            label: "suggestion-field-branch",
            link: Link::Column("branch_id"),
            target: EntityId::Branch,
            optional: true,
            whole: false,
        },
        Relation {
            name: "instance",
            label: "studio-entity-instance",
            link: Link::Column("instance_id"),
            target: EntityId::Instance,
            optional: true,
            whole: false,
        },
        Relation {
            name: "order_line",
            label: "studio-entity-order-line",
            link: Link::Column("line_id"),
            target: EntityId::OrderLine,
            optional: true,
            whole: false,
        },
    ],
    many: &[],
};
