// SPDX-License-Identifier: GPL-3.0-or-later
//! What the Elzevir holds under Koha's numbers, read from the edge tables for
//! `elzevir verify-koha` (docs/specs/migration/koha-verification.md, item 2).

use elzevir_app::circulation_rules::DueNoticeOwner;
use elzevir_app::holds::Suspension;
use elzevir_app::item_status::StatusKind;
use elzevir_app::koha_verify::{
    Footprint, FoundHold, FoundItem, FoundLoan, FoundPatron, FoundSuggestion, HoldState, OverdueKey,
};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::language::Language;
use elzevir_domain::notice::OverdueLevel;
use elzevir_domain::suggestion::SuggestionStatus;
use std::collections::BTreeMap;

use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::StoreError;
use crate::koha_migration::Keyed;
use crate::places::Coded;

impl crate::ElzevirStore {
    /// The branches, patron categories, patrons, records and Items the Elzevir holds
    /// under Koha's numbers.
    ///
    /// # Errors
    /// The database could not be read.
    pub fn koha_footprint(&self) -> Result<Footprint, StoreError> {
        self.readers().read(|connection| {
            Ok(Footprint {
                branches: branches(connection)?,
                categories: categories(connection)?,
                patrons: patrons(connection)?,
                records: records(connection)?,
                items: items(connection)?,
                loans: loans(connection)?,
                holds: holds(connection)?,
                bookings: crate::koha_bookings::found(connection)?,
                kits: crate::koha_kits::found(connection)?,
                accounts: accounts(connection)?,
                returned: returned(connection)?,
                item_types: item_types(connection)?,
                rules: rules(connection)?,
                overdue_rules: overdue_rules(connection)?,
                holidays: holidays(connection)?,
                hours: hours(connection)?,
                attributes: attributes(connection)?,
                external_id: external_id(connection)?,
                status_names: status_names(connection)?,
                suggestions: suggestions(connection)?,
                currencies: crate::currencies::koha_currencies(connection)?,
                budgets: crate::koha_budgets::koha_budgets(connection)?,
                funds: crate::koha_budgets::koha_funds(connection)?,
                staff: crate::koha_budgets::staff_logins(connection)?,
                vendors: crate::koha_vendors::koha_vendors(connection)?,
                contracts: crate::koha_vendors::koha_contracts(connection)?,
                basket_groups: crate::koha_baskets::koha_basket_groups(connection)?,
                baskets: crate::koha_baskets::koha_baskets(connection)?,
                order_lines: crate::koha_order_lines::koha_order_lines(connection)?,
                invoices: crate::koha_invoices::koha_invoices(connection)?,
                adjustments: crate::koha_invoices::koha_adjustments(connection)?,
                receipts: crate::koha_receipts::koha_receipts(connection)?,
                frequencies: crate::koha_serials_verify::koha_frequencies(connection)?,
                patterns: crate::koha_serials_verify::koha_patterns(connection)?,
                subscriptions: crate::koha_serials_verify::koha_subscriptions(connection)?,
                issues: crate::koha_serials_verify::koha_issues(connection)?,
                histories: crate::koha_serials_verify::koha_histories(connection)?,
                alerts: crate::koha_serials_verify::koha_alerts(connection)?,
                staff_permissions: crate::koha_serials_verify::staff_permissions(connection)?,
                routing_lists: crate::koha_serials_verify::koha_routing_lists(connection)?,
                order_claims: crate::koha_order_claims::koha_order_claims(connection)?,
                fund_costs: crate::koha_budgets::koha_fund_costs(connection)?,
                notice_texts: crate::notices::notice_texts(connection)?,
                other_notice_texts: crate::notice_languages::texts(connection)?,
                branch_notice_texts: branch_notice_texts(connection)?,
            })
        })
    }
}

impl crate::ElzevirStore {
    /// The branches by their Koha codes, for the switch.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the read fails.
    pub fn koha_branch_codes(&self) -> Result<BTreeMap<String, BranchId>, StoreError> {
        self.readers().read(branch_codes)
    }
}

fn branch_codes(connection: &Connection) -> Result<BTreeMap<String, BranchId>, StoreError> {
    let codes = connection
        .prepare("SELECT code, local_id FROM koha_codes WHERE kind = ?1")?
        .query_map(params![Coded::Branch as i64], |row| {
            Ok((row.get(0)?, BranchId(row.get(1)?)))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(codes)
}

/// The texts of the branches that came from Koha, by the branches' codes.
fn branch_notice_texts(
    connection: &Connection,
) -> Result<Vec<elzevir_app::koha_verify::FoundBranchText>, StoreError> {
    let codes = branch_codes(connection)?;
    let texts = crate::branch_notice_texts::texts(connection)?;
    Ok(texts
        .into_iter()
        .filter_map(|(branch, language, kind, text)| {
            let (code, _) = codes.iter().find(|(_, known)| **known == branch)?;
            Some((code.clone(), language, kind, text))
        })
        .collect())
}

fn branches(connection: &Connection) -> Result<BTreeMap<String, String>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT k.code, b.name FROM koha_codes k JOIN branches b ON b.id = k.local_id
         WHERE k.kind = ?1",
    )?;
    let rows = statement
        .query_map(params![Coded::Branch as i64], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn categories(connection: &Connection) -> Result<std::collections::BTreeSet<String>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key FROM koha_keys k JOIN patron_categories c ON c.id = k.local_id
         WHERE k.kind = ?1",
    )?;
    let rows = statement
        .query_map(params![Keyed::Category as i64], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn patrons(connection: &Connection) -> Result<BTreeMap<String, FoundPatron>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key, p.cardnumber,
                (SELECT code FROM koha_codes WHERE kind = ?2 AND local_id = p.branch_id),
                (SELECT koha_key FROM koha_keys WHERE kind = ?3 AND local_id = p.category_id
                 ORDER BY koha_key LIMIT 1),
                p.anonymized_at IS NOT NULL, p.id, p.auto_renew,
                p.notice_language
         FROM koha_keys k JOIN patrons p ON p.id = k.local_id WHERE k.kind = ?1",
    )?;
    let rows = statement
        .query_map(
            params![
                Keyed::Patron as i64,
                Coded::Branch as i64,
                Keyed::Category as i64
            ],
            |row| {
                Ok((
                    row.get(0)?,
                    FoundPatron {
                        cardnumber: row.get(1)?,
                        branch: row.get(2)?,
                        category: row.get(3)?,
                        anonymized: row.get(4)?,
                        due_notices: crate::due_notices::read(
                            connection,
                            DueNoticeOwner::Patron(PatronId(row.get(5)?)),
                        )?,
                        auto_renew: row.get(6)?,
                        notice_language: row
                            .get::<_, Option<String>>(7)?
                            .and_then(|tag| Language::from_tag(&tag)),
                    },
                ))
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn records(connection: &Connection) -> Result<BTreeMap<String, Vec<Option<String>>>, StoreError> {
    use elzevir_app::import::{independent::source_digest, koha_sql::MAX_SQL_VALUE_BYTES};

    let mut statement = connection.prepare(
        "SELECT k.external_id, o.original FROM
            (SELECT DISTINCT external_id, instance_id FROM import_identities
             WHERE entity = 'instance' AND system = 'koha.biblionumber') k
         LEFT JOIN original_records o ON o.instance_id = k.instance_id
             AND o.serialization = 'MARCXML' AND length(o.original) <= ?1",
    )?;
    let mut records: BTreeMap<String, Vec<Option<String>>> = BTreeMap::new();
    let mut rows = statement.query([i64::try_from(MAX_SQL_VALUE_BYTES).unwrap_or(i64::MAX)])?;
    while let Some(row) = rows.next()? {
        let original: Option<Vec<u8>> = row.get(1)?;
        records
            .entry(row.get(0)?)
            .or_default()
            .push(original.as_deref().map(source_digest));
    }
    Ok(records)
}

fn items(connection: &Connection) -> Result<BTreeMap<String, Vec<FoundItem>>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT DISTINCT o.external_id,
                (SELECT external_id FROM import_identities
                 WHERE instance_id = i.instance_id AND entity = 'instance'
                   AND system = 'koha.biblionumber' ORDER BY external_id LIMIT 1),
                i.barcode,
                (SELECT code FROM koha_codes WHERE kind = ?1 AND local_id = i.home_branch),
                (SELECT code FROM koha_codes WHERE kind = ?1 AND local_id = i.holding_branch),
                (SELECT code FROM koha_codes WHERE kind = ?2 AND local_id = i.policy_id),
                i.id, i.lost_on, i.damaged_on, i.withdrawn_on
         FROM item_origins o JOIN items i ON i.id = o.item_id
         WHERE o.system = 'koha.itemnumber'
         ORDER BY 1",
    )?;
    let mut found: BTreeMap<String, Vec<FoundItem>> = BTreeMap::new();
    let mut rows = statement.query(params![Coded::Branch as i64, Coded::Policy as i64])?;
    while let Some(row) = rows.next()? {
        found.entry(row.get(0)?).or_default().push(FoundItem {
            biblionumber: row.get(1)?,
            barcode: row.get(2)?,
            home: row.get(3)?,
            holding: row.get(4)?,
            item_type: row.get(5)?,
            lost_on: row.get(7)?,
            damaged_on: row.get(8)?,
            withdrawn_on: row.get(9)?,
        });
    }
    Ok(found)
}

fn loans(connection: &Connection) -> Result<BTreeMap<String, Vec<FoundLoan>>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT DISTINCT o.external_id,
                (SELECT koha_key FROM koha_keys WHERE kind = ?1 AND local_id = l.patron_id),
                l.due, l.id, l.auto_renew, l.auto_renew_result
         FROM loans l JOIN item_origins o ON o.item_id = l.item_id
         WHERE o.system = 'koha.itemnumber'
         ORDER BY 1",
    )?;
    let mut found: BTreeMap<String, Vec<FoundLoan>> = BTreeMap::new();
    let mut rows = statement.query(params![Keyed::Patron as i64])?;
    while let Some(row) = rows.next()? {
        found.entry(row.get(0)?).or_default().push(FoundLoan {
            borrowernumber: row.get(1)?,
            due: row.get(2)?,
            auto_renew: row.get(4)?,
            auto_renew_result: row.get(5)?,
        });
    }
    Ok(found)
}

fn holds(connection: &Connection) -> Result<BTreeMap<String, Vec<FoundHold>>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT (SELECT external_id FROM import_identities
                 WHERE instance_id = h.instance_id AND entity = 'instance'
                   AND system = 'koha.biblionumber' ORDER BY external_id LIMIT 1) AS record,
                (SELECT koha_key FROM koha_keys WHERE kind = ?1 AND local_id = h.patron_id),
                h.found, h.priority, h.suspended, h.suspended_until, k.koha_key,
                h.recall_loan_id IS NOT NULL
         FROM holds h LEFT JOIN koha_keys k ON k.kind = ?2 AND k.local_id = h.id ORDER BY record, h.priority, h.id",
    )?;
    let mut found: BTreeMap<String, Vec<FoundHold>> = BTreeMap::new();
    let mut rows = statement.query(params![Keyed::Patron as i64, Keyed::ActiveHold as i64])?;
    while let Some(row) = rows.next()? {
        // A hold of a record that did not come from Koha has nothing to compare with.
        let Some(record) = row.get::<_, Option<String>>(0)? else {
            continue;
        };
        let state = match row.get::<_, Option<String>>(2)?.as_deref() {
            Some("W") => HoldState::Waiting,
            Some(_) => HoldState::InTransit,
            None => HoldState::Queued,
        };
        let number: Option<String> = row.get(6)?;
        found.entry(record).or_default().push(FoundHold {
            reserve_id: number.as_deref().and_then(|key| key.parse().ok()),
            recall_id: number.as_deref().and_then(crate::koha_recalls::recall_id),
            asks_back: row.get(7)?,
            borrowernumber: row.get(1)?,
            state,
            priority: row.get(3)?,
            suspended: match (row.get::<_, bool>(4)?, row.get::<_, Option<String>>(5)?) {
                (false, _) => None,
                (true, None) => Some(Suspension::Indefinite),
                (true, Some(day)) => Some(Suspension::Until(day.parse().map_err(
                    |error: jiff::Error| {
                        rusqlite::Error::FromSqlConversionFailure(5, Type::Text, error.into())
                    },
                )?)),
            },
        });
    }
    Ok(found)
}

fn accounts(connection: &Connection) -> Result<BTreeMap<String, (i64, usize)>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key, sum(a.outstanding), count(*)
         FROM account_lines a JOIN koha_keys k ON k.kind = ?1 AND k.local_id = a.patron_id
         GROUP BY k.koha_key",
    )?;
    let rows = statement
        .query_map(params![Keyed::Patron as i64], |row| {
            let count: i64 = row.get(2)?;
            Ok((
                row.get(0)?,
                (row.get(1)?, usize::try_from(count).unwrap_or(usize::MAX)),
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn returned(connection: &Connection) -> Result<BTreeMap<String, bool>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key, r.patron_id IS NOT NULL
         FROM koha_keys k JOIN returned_loans r ON r.id = k.local_id WHERE k.kind = ?1",
    )?;
    let rows = statement
        .query_map(params![Keyed::ReturnedLoan as i64], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn item_types(connection: &Connection) -> Result<std::collections::BTreeSet<String>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT k.code FROM koha_codes k JOIN circulation_policies p ON p.id = k.local_id
         WHERE k.kind = ?1",
    )?;
    let rows = statement
        .query_map(params![Coded::Policy as i64], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn rules(
    connection: &Connection,
) -> Result<BTreeMap<elzevir_app::koha_verify::RuleKey, String>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT CASE WHEN r.branch_id IS NULL THEN NULL ELSE coalesce(
                    (SELECT code FROM koha_codes WHERE kind = ?1 AND local_id = r.branch_id),
                    '#' || r.branch_id) END,
                CASE WHEN r.category_id IS NULL THEN NULL ELSE coalesce(
                    (SELECT koha_key FROM koha_keys WHERE kind = ?2 AND local_id = r.category_id
                     ORDER BY koha_key LIMIT 1),
                    '#' || r.category_id) END,
                CASE WHEN r.policy_id IS NULL THEN NULL ELSE coalesce(
                    (SELECT code FROM koha_codes WHERE kind = ?3 AND local_id = r.policy_id),
                    '#' || r.policy_id) END,
                r.kind, r.value
         FROM circulation_rules r",
    )?;
    let rows = statement
        .query_map(
            params![
                Coded::Branch as i64,
                Keyed::Category as i64,
                Coded::Policy as i64
            ],
            |row| {
                Ok((
                    (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?),
                    row.get(4)?,
                ))
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// The overdue notice rules, with their scopes named as those of [`rules`].
fn overdue_rules(
    connection: &Connection,
) -> rusqlite::Result<BTreeMap<OverdueKey, Vec<OverdueLevel>>> {
    let named = |sql: &str, kind: i64, id: i64| {
        connection
            .query_row(sql, params![kind, id], |row| row.get(0))
            .optional()
            .map(|code: Option<String>| code.unwrap_or_else(|| format!("#{id}")))
    };
    let mut rules = BTreeMap::new();
    for ((branch, category), levels) in crate::notices::read_rules(connection)? {
        let branch = branch
            .map(|id| {
                named(
                    "SELECT code FROM koha_codes WHERE kind = ?1 AND local_id = ?2",
                    Coded::Branch as i64,
                    id,
                )
            })
            .transpose()?;
        let category = named(
            "SELECT koha_key FROM koha_keys WHERE kind = ?1 AND local_id = ?2
             ORDER BY koha_key LIMIT 1",
            Keyed::Category as i64,
            category,
        )?;
        rules.insert((branch, category), levels);
    }
    Ok(rules)
}

/// The calendar of each branch that has a Koha code.
fn holidays(
    connection: &Connection,
) -> Result<BTreeMap<String, Vec<elzevir_app::calendar::Holiday>>, StoreError> {
    let mut all = BTreeMap::new();
    for (code, branch) in coded_branches(connection)? {
        let entries = crate::calendar::read_holidays(connection, branch)?;
        if !entries.is_empty() {
            all.insert(code, entries);
        }
    }
    Ok(all)
}

/// The opening hours of each branch that has a Koha code.
fn hours(
    connection: &Connection,
) -> Result<BTreeMap<String, elzevir_domain::due_date::LibraryHours>, StoreError> {
    coded_branches(connection)?
        .into_iter()
        .map(|(code, branch)| Ok((code, crate::calendar::read_hours(connection, branch)?)))
        .collect()
}

/// The branches with a Koha code, and their ids.
fn coded_branches(connection: &Connection) -> rusqlite::Result<Vec<(String, i64)>> {
    let mut statement = connection.prepare(
        "SELECT k.code, k.local_id FROM koha_codes k JOIN branches b ON b.id = k.local_id
         WHERE k.kind = ?1",
    )?;
    statement
        .query_map(params![Coded::Branch as i64], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect()
}

/// The fields that came from Koha's attribute types, by `code`, and how many values each
/// holds (docs/specs/circulation/patron-attributes.md, item 19).
fn attributes(connection: &Connection) -> rusqlite::Result<BTreeMap<String, usize>> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key,
                (SELECT count(*) FROM patron_field_values v WHERE v.field_id = k.local_id)
         FROM koha_keys k WHERE k.kind = 4",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get(0)?,
            usize::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
        ))
    })?;
    rows.collect()
}

/// The type whose values became external identifiers, and how many patrons have one
/// (patron-attributes.md, item 17a).
fn external_id(connection: &Connection) -> rusqlite::Result<Option<(String, usize)>> {
    connection
        .query_row(
            "SELECT code, (SELECT count(*) FROM patrons WHERE external_id IS NOT NULL)
             FROM koha_external_id_type",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    usize::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
                ))
            },
        )
        .optional()
}

/// The status names, by kind and number (docs/specs/circulation/lost-items.md, item 18).
fn status_names(connection: &Connection) -> rusqlite::Result<BTreeMap<(StatusKind, i64), String>> {
    let mut statement = connection.prepare("SELECT kind, number, label FROM item_status_names")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get(2)?))
    })?;
    let mut names = BTreeMap::new();
    for row in rows {
        let (kind, number, label) = row?;
        // The table's CHECK keeps the kind to the four codes.
        if let Some(kind) = StatusKind::from_code(&kind) {
            names.insert((kind, number), label);
        }
    }
    Ok(names)
}

/// The suggestions the switch brought, by `suggestionid`, with the `borrowernumber` of
/// their patron (docs/specs/acquisitions/suggestions.md, item 29) and the Koha number of
/// their fund, their price and its currency (budgets.md, item 22).
fn suggestions(connection: &Connection) -> rusqlite::Result<BTreeMap<String, FoundSuggestion>> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key, s.status, s.title,
                (SELECT p.koha_key FROM koha_keys p WHERE p.kind = 2 AND p.local_id = s.patron_id),
                (SELECT f.koha_key FROM koha_keys f WHERE f.kind = 14 AND f.local_id = c.fund_id),
                c.price, c.currency
         FROM koha_keys k JOIN suggestions s ON s.id = k.local_id
         LEFT JOIN suggestion_costs c ON c.suggestion_id = s.id
         WHERE k.kind = 11",
    )?;
    let mut rows = statement.query([])?;
    let mut found = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let status: String = row.get(1)?;
        // The table's CHECK keeps the status to the six names.
        let Some(status) = SuggestionStatus::from_name(&status) else {
            continue;
        };
        let bad = |column: usize, error: String| {
            rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
        };
        let price = row
            .get::<_, Option<i64>>(5)?
            .map(|price| Amount::from_millionths(price).map_err(|e| bad(5, e.to_string())))
            .transpose()?;
        let currency = row
            .get::<_, Option<String>>(6)?
            .map(|code| CurrencyCode::parse(&code).map_err(|e| bad(6, e.to_string())))
            .transpose()?;
        found.insert(
            row.get(0)?,
            FoundSuggestion {
                status,
                title: row.get(2)?,
                patron: row.get(3)?,
                fund: row.get(4)?,
                price,
                currency,
            },
        );
    }
    Ok(found)
}
