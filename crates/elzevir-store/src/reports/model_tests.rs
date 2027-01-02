// SPDX-License-Identifier: GPL-3.0-or-later
//! The report model against the migrated schema (docs/specs/operations/reports.md, "Report
//! model"): what it names exists with the type it says, and no column of its tables is left
//! out of reports without a reason written here.

use std::collections::BTreeMap;

use elzevir_app::reports::model::{
    Entity, EntityId, Exposure, FixedList, Kind, Link, Scope, Source, Stored,
};
use rusqlite::Connection;

/// The number of an issue is written from these in the language of the screen.
const COUNTER: &str = "where the numbering of the issues stands";
/// A choice of how its pages work.
const SCREEN: &str = "how its pages show it, and nothing of the subscription";
/// What the last day of a subscription is worked out from.
const LENGTH: &str = "how the last day was given, which the report has";

const TAX: &str = "the same price is offered with the tax and without it";
const TYPED: &str = "what was typed on the form; the prices say what came of it";
const RETAIL: &str = "the list price before the discount, in the currency of the library";

/// Columns no report field offers, each with why.
const LEFT_OUT: &[(&str, &str, &str)] = &[
    ("items", "row_version", "edit control"),
    (
        "desk_exceptions",
        "id",
        "the number of its row, which nothing else shows",
    ),
    (
        "opac_sign_ins",
        "id",
        "the number of its row, which nothing else shows",
    ),
    (
        "loan_renewals",
        "branch_id",
        "whose reports have it: the branch it counts for, or the one that lent the Item",
    ),
    (
        "local_uses",
        "id",
        "the number of its row, which nothing else shows",
    ),
    ("instances", "row_version", "edit control"),
    ("works", "row_version", "edit control"),
    ("works", "sort_key", "computed from the title for sorting"),
    ("works", "nonsort", "part of how the title is sorted"),
    ("instances", "nonsort", "part of how the title is sorted"),
    ("hubs", "nonsort", "part of how the title is sorted"),
    ("hubs", "title_key", "computed from the title for finding"),
    ("hubs", "row_version", "edit control"),
    ("hubs", "sort_key", "computed from the title for sorting"),
    ("agents", "row_version", "edit control"),
    ("agents", "name_parts", "what each part of the heading is"),
    (
        "agents",
        "identity",
        "tells apart equal headings when linking",
    ),
    ("subjects", "row_version", "edit control"),
    (
        "subjects",
        "subdivisions",
        "what each part of the heading is",
    ),
    ("subjects", "name_parts", "what each part of the heading is"),
    (
        "subjects",
        "identity",
        "tells apart equal headings when linking",
    ),
    (
        "branches",
        "requests_email",
        "where the messages about requests go, a setting of the branch",
    ),
    ("branches", "row_version", "edit control"),
    (
        "branches",
        "registration_offered",
        "a rule of who enrols on the OPAC, not of what is reported",
    ),
    ("patron_categories", "row_version", "edit control"),
    (
        "patron_categories",
        "enrolment_months",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "enrolment_until",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "guarantee",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "may_guarantee",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "guarantees_limit",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "family_limit",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "tell_enrolment_end",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "age_from",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "age_to",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "next_category_id",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "shelf_pickup_allowed",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "registration_waits",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "may_suggest",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "sends_works",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "self_renewal",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "self_renewal_before",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "self_renewal_after",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "long_overdue_spared",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "self_renewal_debt",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "self_renewal_questions",
        "a rule of the category, not of what is reported",
    ),
    (
        "patron_categories",
        "self_renewal_refusal",
        "a rule of the category, not of what is reported",
    ),
    (
        "notices",
        "to_address",
        "where one message went; the patron leads to the address and number of today",
    ),
    ("notices", "created_at", "the day it was written says it"),
    (
        "notices",
        "hold_until",
        "part of the text of a hold notice; the hold has the day",
    ),
    (
        "notices",
        "expires",
        "part of the text of an enrolment notice; the patron has the day",
    ),
    (
        "notices",
        "guarantors",
        "to how many guarantors the copy went, which the notice centre says",
    ),
    (
        "subscriptions",
        "frequency_id",
        "a frequency of the product has its name in the language of the screen",
    ),
    (
        "subscriptions",
        "pattern_id",
        "a pattern of the product has its name in the language of the screen",
    ),
    (
        "subscriptions",
        "language",
        "the language its issues are numbered in",
    ),
    ("funds", "code_key", "the code as it is compared"),
    (
        "funds",
        "warn_percent",
        "in hundredths of a percent; the budget page says when it is passed",
    ),
    (
        "funds",
        "owner_id",
        "a staff account; it decides who may use the fund",
    ),
    (
        "funds",
        "access",
        "who may use the fund, which the report already follows",
    ),
    ("vendors", "row_version", "edit control"),
    ("baskets", "row_version", "edit control"),
    (
        "baskets",
        "items_made",
        "when its Items are made, a choice about the work",
    ),
    ("baskets", "creator_id", "a staff account"),
    ("order_lines", "row_version", "edit control"),
    (
        "order_lines",
        "deleted_instance_id",
        "the number of a record that is gone",
    ),
    (
        "order_lines",
        "rate",
        "the prices are already in the currency of the library",
    ),
    ("order_lines", "list_includes_tax", TAX),
    ("order_lines", "estimated", TAX),
    ("order_lines", "unit", TAX),
    (
        "order_lines",
        "discount",
        "the estimated cost already has it",
    ),
    ("order_lines", "tax_rate", "the tax is offered as an amount"),
    ("order_lines", "typed_replacement", TYPED),
    ("order_lines", "typed_unit", TYPED),
    ("order_lines", "retail", RETAIL),
    ("order_lines", "retail_tax_included", RETAIL),
    ("order_lines", "retail_tax_excluded", RETAIL),
    ("order_lines", "creator_id", "a staff account"),
    ("invoices", "row_version", "edit control"),
    ("invoices", "number_key", "the number as it is compared"),
    (
        "suggestions",
        "note",
        "what a patron wrote to the library, personal data",
    ),
    (
        "suggestions",
        "changed_on",
        "the last edit, which the History tells",
    ),
    ("suggestions", "created_by", "a staff account"),
    ("suggestions", "managed_by", "a staff account"),
    ("suggestions", "accepted_by", "a staff account"),
    ("suggestions", "rejected_by", "a staff account"),
    ("suggestions", "changed_by", "a staff account"),
    ("suggestions", "manager_id", "a staff account"),
    ("subscriptions", "value_x", COUNTER),
    ("subscriptions", "value_y", COUNTER),
    ("subscriptions", "value_z", COUNTER),
    ("subscriptions", "inner_x", COUNTER),
    ("subscriptions", "inner_y", COUNTER),
    ("subscriptions", "inner_z", COUNTER),
    ("subscriptions", "in_unit", COUNTER),
    ("subscriptions", "first_issue", COUNTER),
    ("subscriptions", "skip_numbers", COUNTER),
    ("subscriptions", "length_unit", LENGTH),
    ("subscriptions", "length", LENGTH),
    ("subscriptions", "typed_end", LENGTH),
    ("subscriptions", "row_version", "edit control"),
    ("subscriptions", "opac_issue_count", SCREEN),
    ("subscriptions", "staff_issue_count", SCREEN),
    ("subscriptions", "manual_history", SCREEN),
    ("subscriptions", "offers_alerts", SCREEN),
    ("serial_issues", "in_unit", COUNTER),
    ("serial_issues", "value_x", COUNTER),
    ("serial_issues", "value_y", COUNTER),
    ("serial_issues", "value_z", COUNTER),
    ("serial_issues", "row_version", "edit control"),
    (
        "account_lines",
        "loan_id",
        "the Item says what was lent, and a line can outlive its loan",
    ),
    (
        "account_lines",
        "staff_id",
        "who posted it, which the History tells",
    ),
    (
        "account_lines",
        "note",
        "what the staff wrote about the line, in free words",
    ),
    (
        "account_lines",
        "counts_to_loans",
        "what Koha said of a charge of a type the library made there, for the limit of loans",
    ),
    (
        "account_lines",
        "sale_id",
        "the sale it was made in, which has a page of its own",
    ),
    (
        "account_lines",
        "send_id",
        "keeps one form from being recorded twice",
    ),
    (
        "holds",
        "created_at",
        "the moment of `placed_on`, which an ended hold does not keep",
    ),
    (
        "holds",
        "note",
        "what was written with the hold, in free words",
    ),
    (
        "holds",
        "passed_on",
        "tells the desk the hold took over the Item of an expired one",
    ),
    (
        "holds",
        "request_id",
        "what joins the holds of one request, a number with no name of its own",
    ),
    (
        "holds",
        "recall_loan_id",
        "the loan it asked for, which its Item already leads to",
    ),
    (
        "holds",
        "recall_due_before",
        "tells the desk when the loan was due before, while the request is open",
    ),
    (
        "loans",
        "auto_renew_result",
        "what the last automatic run answered, a code of the desk",
    ),
    ("interlibrary_requests", "row_version", "edit control"),
    (
        "interlibrary_requests",
        "searched",
        "the words the queue finds it by",
    ),
    (
        "interlibrary_requests",
        "note",
        "what the staff wrote of the request, in free words",
    ),
    (
        "interlibrary_requests",
        "patron_note",
        "what the patron wrote to the library",
    ),
    (
        "interlibrary_requests",
        "edition",
        "part of the description, on the page of the request",
    ),
    (
        "interlibrary_requests",
        "volume",
        "part of the description, on the page of the request",
    ),
    (
        "interlibrary_requests",
        "issue",
        "part of the description, on the page of the request",
    ),
    (
        "interlibrary_requests",
        "pages",
        "part of the description, on the page of the request",
    ),
    (
        "interlibrary_requests",
        "public_label",
        "what the patron reads of the name the library gave",
    ),
    (
        "interlibrary_requests",
        "cancel_asked_on",
        "a step of the queue, which ends with the request",
    ),
    (
        "interlibrary_requests",
        "terms_id",
        "the text the patron accepted, on the page of the request",
    ),
    (
        "interlibrary_requests",
        "terms_answer",
        "what the patron answered to the text",
    ),
    (
        "interlibrary_requests",
        "terms_on",
        "when the patron accepted the text",
    ),
    (
        "interlibrary_requests",
        "shelf",
        "tells the copies of our own shelves, which are rows of another entity",
    ),
    (
        "article_copies",
        "files",
        "the addresses of the files, on the page of the copy",
    ),
    ("partner_libraries", "row_version", "edit control"),
    ("partner_libraries", "contact", "whom to talk to there"),
    ("partner_libraries", "email", "whom to talk to there"),
    ("partner_libraries", "phone", "whom to talk to there"),
    ("partner_libraries", "address", "on the page of the partner"),
    (
        "partner_libraries",
        "note",
        "what the staff wrote of the partner, in free words",
    ),
    ("course_offerings", "row_version", "edit control"),
    (
        "course_offerings",
        "staff_note",
        "what the staff wrote about the period, in free words",
    ),
    (
        "course_offerings",
        "public_note",
        "what the public reads with the list, in free words",
    ),
    (
        "course_entries",
        "had_record",
        "whether a record was deleted, which the page of the list says",
    ),
    (
        "course_entries",
        "staff_note",
        "what the staff wrote about the title, in free words",
    ),
    (
        "course_entries",
        "public_note",
        "what the public reads with the title, in free words",
    ),
    ("patrons", "cpf", "shown one at a time, each time noted"),
    ("patrons", "password_hash", "a secret"),
    (
        "patrons",
        "password_set_by_staff",
        "whose password the staff know, which is as good as the secret",
    ),
    (
        "patrons",
        "staff_note",
        "what the staff wrote about the person, in free words",
    ),
    (
        "patrons",
        "notice_language",
        "how to write to the patron, not who they are",
    ),
    ("patrons", "row_version", "edit control"),
    (
        "patrons",
        "auto_renew",
        "a choice of the patron, read by the renewal",
    ),
    (
        "patrons",
        "guarantor_sees_checkouts",
        "a choice of the patron about the guarantor",
    ),
    (
        "patrons",
        "guarantor_sees_fines",
        "a choice of the patron about the guarantor",
    ),
];

#[derive(Debug, Clone)]
struct Column {
    stored: String,
    required: bool,
    key: bool,
}

fn columns(db: &Connection, table: &str) -> BTreeMap<String, Column> {
    let mut statement = db
        .prepare("SELECT name, type, \"notnull\", pk FROM pragma_table_info(?1)")
        .unwrap();
    statement
        .query_map([table], |row| {
            let key = row.get::<_, i64>(3)? != 0;
            Ok((
                row.get(0)?,
                Column {
                    stored: row.get(1)?,
                    required: row.get::<_, bool>(2)? || key,
                    key,
                },
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn the_model_names_the_schema_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::schema::open_writer(&dir.path().join("model.db")).unwrap();
    for id in EntityId::ALL {
        let entity = id.entity();
        let stored = columns_of(&db, entity);
        let at = |column: &str| {
            stored
                .get(column)
                .unwrap_or_else(|| panic!("{} has no column {column}", entity.name))
        };
        let key = key(&stored);
        assert_eq!(key, sorted(entity.key), "{}", entity.name);
        if let Scope::GrantedBranch(columns) = entity.scope {
            for column in columns {
                let kept = entity.relations.iter().any(|relation| {
                    relation.link == Link::Column(column)
                        && KEPT_NUMBERS.contains(&(entity.name, relation.name))
                });
                let branch = EntityId::Branch.entity();
                assert!(kept || references(&db, entity, column, branch), "{column}");
            }
        }
        if let Some(erased) = entity.erased {
            assert!(!at(erased).required, "{}", entity.name);
        }
        fields_are_kept_as_said(&db, entity, &stored);
        relations_lead_as_said(&db, entity, &stored);
    }
}

fn fields_are_kept_as_said(db: &Connection, entity: &Entity, stored: &BTreeMap<String, Column>) {
    let at = |column: &str| {
        stored
            .get(column)
            .unwrap_or_else(|| panic!("{} has no column {column}", entity.name))
    };
    let key = key(stored);
    for field in entity.fields {
        let name = format!("{}.{}", entity.name, field.name);
        if let Source::Year(source) | Source::MainClass(source) = field.source {
            assert_eq!(at(source).stored, "TEXT", "{name}");
            // Not every date has a year, nor every call number a class.
            assert!(field.optional, "{name}");
            continue;
        }
        // `flaws` checks what these follow; nothing says the record has one.
        if matches!(
            field.source,
            Source::Entry(_) | Source::Content | Source::Carrier | Source::Note(_)
        ) {
            assert!(field.optional, "{name}");
            continue;
        }
        if let Source::Clock(source) = field.source {
            assert_eq!(at(source).stored, "TEXT", "{name}");
            assert_eq!(field.optional, !at(source).required, "{name}");
            continue;
        }
        if let Source::Set(source) = field.source {
            assert!(!at(source).required && !field.optional, "{name}");
            continue;
        }
        if let Source::Answer(answer) = field.source {
            assert_eq!(at(answer.typed).stored, "TEXT", "{name}");
            assert_eq!(at(answer.picked).stored, "INTEGER", "{name}");
            let choices = columns(db, answer.table);
            assert_eq!(choices[answer.label].stored, "TEXT", "{name}");
            assert_eq!(self::key(&choices), ["id"], "{name}");
            assert!(field.optional, "{name}");
            continue;
        }
        if let Source::Name(surname, preferred, first) = field.source {
            assert_eq!(
                [at(surname), at(preferred), at(first)].map(|column| column.stored.as_str()),
                ["TEXT"; 3]
            );
            assert!(field.optional, "{name}");
            continue;
        }
        let Source::Column(source) = field.source else {
            // Computed, so it always has a value; `flaws` checks what it follows.
            assert!(!field.optional, "{name}");
            continue;
        };
        let column = at(source);
        let kept_as = match field.kind {
            Kind::Text | Kind::CallNumber | Kind::Date | Kind::Moment => "TEXT",
            Kind::Identifier
            | Kind::Number
            | Kind::Money
            | Kind::Price
            | Kind::YesNo
            | Kind::Coded(_)
            | Kind::Fixed(_) => "INTEGER",
        };
        assert_eq!(column.stored, kept_as, "{name}");
        let identifies = key == [source];
        assert_eq!(field.kind == Kind::Identifier, identifies, "{name}");
        let can_be_missing = match field.kind {
            Kind::Coded(list) => {
                let names = columns(db, list.table);
                assert!(names.contains_key(list.key), "{name}: {list:?}");
                assert!(names.contains_key(list.label), "{name}: {list:?}");
                if let Some((column, _)) = list.only {
                    assert!(names.contains_key(column), "{name}: {list:?}");
                }
                list.zero_is_missing || list.like.is_some()
            }
            Kind::Fixed(FixedList::IdentifierClass | FixedList::WorkRelationProperty) => true,
            _ => false,
        };
        // Personal data goes with the anonymization, whatever the column asks for.
        let can_be_lost = matches!(field.exposure, Exposure::Personal(_));
        assert_eq!(
            field.optional,
            !column.required || can_be_missing || can_be_lost,
            "{name}"
        );
    }
}

fn relations_lead_as_said(db: &Connection, entity: &Entity, stored: &BTreeMap<String, Column>) {
    let at = |column: &str| {
        stored
            .get(column)
            .unwrap_or_else(|| panic!("{} has no column {column}", entity.name))
    };
    for relation in entity.relations {
        let name = format!("{}.{}", entity.name, relation.name);
        let target = relation.target.entity();
        match relation.link {
            Link::Column(column) => {
                // A row that keeps the number of what is gone refers to nothing.
                let leads = references(db, entity, column, target);
                assert_eq!(relation.optional, !at(column).required || !leads, "{name}");
                let kept = KEPT_NUMBERS.contains(&(entity.name, relation.name));
                assert_ne!(leads, kept, "{name}");
            }
            Link::First(first) => {
                // The two columns are the primary key, so one row comes first.
                let joining = columns(db, first.table);
                let from = sorted(&[first.from, first.order]);
                assert_eq!(key(&joining), from, "{name}");
                assert!(joining.contains_key(first.flag), "{name}");
                assert!(refers(db, first.table, first.from, entity), "{name}");
                assert!(refers(db, first.table, first.to, target), "{name}");
                assert!(relation.optional, "{name}: nothing says a row exists");
            }
        }
    }
    for many in entity.many {
        let list = many.target.entity();
        let name = format!("{}.{}", entity.name, many.name);
        let kept = list.relations.iter().any(|relation| {
            relation.link == Link::Column(many.column)
                && KEPT_NUMBERS.contains(&(list.name, relation.name))
        });
        assert!(references(db, list, many.column, entity) || kept, "{name}");
    }
}

fn sorted<'a>(names: &[&'a str]) -> Vec<&'a str> {
    let mut names = names.to_vec();
    names.sort_unstable();
    names
}

/// The columns of the primary key, by name.
fn key(columns: &BTreeMap<String, Column>) -> Vec<&str> {
    (columns.iter())
        .filter(|(_, column)| column.key)
        .map(|(name, _)| name.as_str())
        .collect()
}

/// The columns of an entity and what each is in one table.
type ArmColumns = &'static [(&'static str, &'static str)];

/// The tables of an entity, each with what a column of the entity is there.
fn tables(entity: &Entity) -> Vec<(&'static str, Option<ArmColumns>)> {
    match entity.stored {
        Stored::Table(table) => vec![(table, None)],
        Stored::Arms(arms) => (arms.iter())
            .map(|arm| (arm.table, Some(arm.columns)))
            .collect(),
    }
}

/// The type an expression says at its end, empty when it says none.
fn written_type(is: &str) -> &str {
    let types = ["INTEGER", "TEXT"].into_iter();
    let mut said = types.filter(|kept_as| is.ends_with(&format!(" AS {kept_as})")));
    said.next().unwrap_or_default()
}

/// The columns of an entity. In several tables, a value is there when each of them has it,
/// and is of the type of the first that keeps it as it is.
fn columns_of(db: &Connection, entity: &Entity) -> BTreeMap<String, Column> {
    let mut together = BTreeMap::<String, Column>::new();
    for (table, arm) in tables(entity) {
        let stored = columns(db, table);
        let Some(arm) = arm else { return stored };
        // The database reads every expression of the declaration.
        let read: Vec<_> = arm.iter().map(|(_, is)| *is).collect();
        db.prepare(&format!("SELECT {} FROM {table}", read.join(", ")))
            .unwrap();
        for (name, is) in arm {
            let key = entity.key.contains(name);
            let kept = stored.get(*is).cloned().or_else(|| of_the_request(db, is));
            let column = kept.unwrap_or_else(|| Column {
                // An expression that says its type says it at the end.
                stored: written_type(is).to_owned(),
                required: key
                    || is.parse::<u8>().is_ok()
                    || [" ELSE ", "SELECT count("]
                        .iter()
                        .any(|always| is.contains(always))
                    || is.ends_with(", 0) AS INTEGER)")
                    // Whether something exists is always a yes or a no.
                    || is.starts_with("CAST(EXISTS ("),
                key,
            });
            let number = if is.parse::<u8>().is_ok() {
                "INTEGER"
            } else {
                ""
            };
            let known = together.entry((*name).to_owned()).or_insert(Column {
                stored: number.to_owned(),
                required: true,
                key,
            });
            known.required &= column.required;
            if known.stored.is_empty() {
                known.stored = column.stored;
            }
        }
    }
    together
}

/// What a copy takes as it is from its request, which is always there: it goes with it.
fn of_the_request(db: &Connection, is: &str) -> Option<Column> {
    let column = (is.strip_prefix("(SELECT r."))?
        .strip_suffix(" FROM interlibrary_requests r WHERE r.id = article_copies.request_id)")?;
    let found = columns(db, "interlibrary_requests").remove(column)?;
    Some(Column {
        key: false,
        ..found
    })
}

/// Relations from a number a row keeps after what it names was deleted.
const KEPT_NUMBERS: [(&str, &str); 8] = [
    ("loan", "item"),
    ("movement", "item"),
    ("hold", "instance"),
    ("hold", "item"),
    ("account_line", "item"),
    ("account_line", "branch"),
    ("transfer", "item"),
    ("desk_exception", "item"),
];

/// Links that are in another table, with its column.
const OF_ANOTHER: [(&str, &str, &str); 10] = [
    (
        "(SELECT r.patron_id FROM interlibrary_requests r WHERE r.id = article_copies.request_id)",
        "interlibrary_requests",
        "patron_id",
    ),
    (
        "(SELECT r.branch_id FROM interlibrary_requests r WHERE r.id = article_copies.request_id)",
        "interlibrary_requests",
        "branch_id",
    ),
    (
        "(SELECT s.item_id FROM interlibrary_sendings s \
         WHERE s.request_id = interlibrary_requests.id)",
        "interlibrary_sendings",
        "item_id",
    ),
    (
        "(SELECT r.branch_id FROM interlibrary_requests r \
         WHERE r.id = interlibrary_asks.request_id)",
        "interlibrary_requests",
        "branch_id",
    ),
    (
        "coalesce((SELECT l.patron_id FROM loans l WHERE l.id = loan_renewals.loan_id), \
         (SELECT r.patron_id FROM returned_loans r WHERE r.item_id = loan_renewals.item_id \
         AND coalesce(r.loan_id, -r.id) = loan_renewals.loan_id))",
        "returned_loans",
        "patron_id",
    ),
    (
        "(SELECT v.vendor_id FROM subscription_vendors v \
         WHERE v.subscription_id = subscriptions.id)",
        "subscription_vendors",
        "vendor_id",
    ),
    (
        "(SELECT r.invoice_id FROM order_line_receipts r WHERE r.line_id = order_lines.id)",
        "order_line_receipts",
        "invoice_id",
    ),
    (
        "(SELECT p.subscription_id FROM order_line_subscriptions p WHERE p.line_id = order_lines.id)",
        "order_line_subscriptions",
        "subscription_id",
    ),
    (
        "(SELECT o.line_id FROM order_line_suggestions o \
         WHERE o.suggestion_id = suggestions.id)",
        "order_line_suggestions",
        "line_id",
    ),
    (
        "coalesce(work_id, (SELECT n.work_id FROM instances n \
         WHERE n.id = course_entries.instance_id))",
        "instances",
        "work_id",
    ),
];

/// Whether a foreign key leads from this column to the entity, wherever the column is stored.
fn references(db: &Connection, entity: &Entity, column: &str, target: &Entity) -> bool {
    tables(entity).into_iter().all(|(table, arm)| {
        let is = arm.map_or(Some(column), |arm| {
            (arm.iter()).find_map(|(name, is)| (*name == column).then_some(*is))
        });
        // The home branch of the patron the row is about.
        let of_patron =
            format!("(SELECT p.branch_id FROM patrons p WHERE p.id = {table}.patron_id)");
        // The branch of the subscription an issue is of.
        let of_subscription = format!(
            "(SELECT s.branch_id FROM subscriptions s WHERE s.id = {table}.subscription_id)"
        );
        // What another table says of the row: that column leads to the entity.
        let elsewhere = OF_ANOTHER.iter().any(|(expression, table, column)| {
            is == Some(expression) && refers(db, table, column, target)
        });
        is == Some("NULL")
            || elsewhere
            || is == Some(&of_patron) && refers(db, "patrons", "branch_id", target)
            || is == Some(&of_subscription) && refers(db, "subscriptions", "branch_id", target)
            || is.is_some_and(|is| refers(db, table, is, target))
    })
}

fn refers(db: &Connection, table: &str, column: &str, target: &Entity) -> bool {
    let of = match target.stored {
        Stored::Table(table) => table,
        Stored::Arms([arm]) => arm.table,
        Stored::Arms(_) => return false,
    };
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_foreign_key_list(?1)
         WHERE \"from\" = ?2 AND \"table\" = ?3 AND \"to\" = ?4)",
        [table, column, of, target.key[0]],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn a_column_a_report_cannot_read_has_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::schema::open_writer(&dir.path().join("model.db")).unwrap();
    // A table can have the rows of two entities, and a column is offered when either has it.
    let mut offers = BTreeMap::new();
    for id in EntityId::ALL {
        let entity = id.entity();
        let offered = |column: &str| {
            let read = |source| match source {
                Source::Column(source) | Source::Clock(source) | Source::Set(source) => {
                    source == column
                }
                Source::Answer(answer) => [answer.typed, answer.picked].contains(&column),
                _ => false,
            };
            (entity.fields.iter()).any(|field| read(field.source))
                || (entity.relations.iter())
                    .any(|relation| matches!(relation.link, Link::Column(link) if link == column))
        };
        for (stored, arm) in tables(entity) {
            for column in columns(&db, stored).into_keys() {
                let offered = arm.map_or_else(
                    || offered(&column),
                    |arm| {
                        // By itself, or in what stands for a column of the entity here.
                        let words = |is: &str| {
                            is.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                                .any(|word| word == column)
                        };
                        arm.iter().any(|(name, is)| words(is) && offered(name))
                    },
                );
                *offers.entry((stored, column)).or_insert(false) |= offered;
            }
        }
    }
    let mut unexplained = Vec::new();
    let mut explained = 0;
    for ((stored, column), offered) in offers {
        let left_out = LEFT_OUT
            .iter()
            .any(|(table, name, _)| *table == stored && *name == column);
        explained += usize::from(left_out && !offered);
        if offered == left_out {
            unexplained.push(format!("{stored}.{column}"));
        }
    }
    assert_eq!(
        unexplained,
        Vec::<String>::new(),
        "declare the column in the report model or give the reason in LEFT_OUT, never both"
    );
    assert_eq!(
        explained,
        LEFT_OUT.len(),
        "LEFT_OUT names an unknown column"
    );
}
