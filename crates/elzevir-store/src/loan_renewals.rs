// SPDX-License-Identifier: GPL-3.0-or-later
//! Each renewal of a loan, kept as a row (docs/specs/circulation/renewal.md, item 6c).

use elzevir_app::loans::{RenewRequest, RenewalChannel};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::rule_branch::LoanPlaces;
use rusqlite::{Connection, params};

/// Who renewed a loan by this command.
pub(crate) const fn channel(request: &RenewRequest) -> RenewalChannel {
    match (request.by_patron, request.self_check) {
        (Some(_), _) => RenewalChannel::Patron,
        (None, true) => RenewalChannel::SelfCheck,
        (None, false) => RenewalChannel::Staff,
    }
}

/// The branch a renewal belongs to, and the one it is counted for.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Counted {
    /// The branch whose staff read it: the one it is counted for, or the one that lent the
    /// Item when it is counted for none.
    pub(crate) of: BranchId,
    /// The one it is counted for.
    pub(crate) counted: Option<BranchId>,
}

impl Counted {
    /// Of `branch`, and counted for it.
    pub(crate) const fn at(branch: BranchId) -> Self {
        Self {
            of: branch,
            counted: Some(branch),
        }
    }
}

/// Where a renewal the patron makes, in the OPAC or through the API, is counted. The session
/// of the API is the patron's own, so the branch of the account is the patron's. With one
/// branch, it is counted there whatever the choice says.
///
/// Koha: `Koha::Item::renewal_branchcode`.
pub(crate) fn by_patron(
    connection: &Connection,
    loan: &LoanPlaces,
    through_api: bool,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Counted> {
    let choice = if through_api {
        policy.api_renewals_for().value
    } else {
        policy.opac_renewals_for().value
    };
    let counted = choice.branch(loan.item.home, loan.patron, loan.lent_at, Some(loan.patron));
    let several: bool = connection
        .prepare_cached("SELECT count(*) > 1 FROM (SELECT 1 FROM branches LIMIT 2)")?
        .query_row([], |row| row.get(0))?;
    Ok(Counted {
        of: counted.unwrap_or(loan.lent_at),
        counted: counted.or((!several).then_some(loan.lent_at)),
    })
}

/// Keeps a renewal of this loan of this Item. A loan renewed twice in one moment was renewed
/// once.
pub(crate) fn note(
    connection: &Connection,
    (loan, item, branch): (i64, i64, Counted),
    at: &str,
    channel: RenewalChannel,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT OR IGNORE INTO loan_renewals (loan_id, item_id, branch_id, renewed_at, channel,
                                              counted_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            loan,
            item,
            branch.of.0,
            at,
            channel.code(),
            branch.counted.map(|branch| branch.0)
        ],
    )?;
    Ok(())
}

/// Migration 423: the choices, and the branch each renewal is counted for. One from before is
/// counted for the branch it was written with. Running it again changes nothing.
pub(crate) fn add_counted_branch(connection: &Connection) -> rusqlite::Result<()> {
    crate::circulation_columns::add_renewal_branch_columns(connection)?;
    let there: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('loan_renewals')
                        WHERE name = 'counted_id')",
        [],
        |row| row.get(0),
    )?;
    if there {
        return Ok(());
    }
    connection.execute_batch(
        "ALTER TABLE loan_renewals ADD COLUMN counted_id INTEGER REFERENCES branches (id);
         UPDATE loan_renewals SET counted_id = branch_id;",
    )
}

/// The migration of the table, after it is there: the renewals from before that something still
/// tells. The log has each one asked for at a desk or by the patron, with its Item and its moment,
/// which is within the loan of that Item then. The automatic run only left the latest renewal of
/// each loan, as did what came from another system; it is placed at the branch that lent, and who
/// made it is not known. Running it again changes nothing.
pub(crate) fn migrate(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute(
        "WITH asked (item, at, desk, by_patron) AS (
             SELECT e.entity_id, json_extract(a.command, '$.Circulation.Renew.at'),
                    json_extract(a.command, '$.Circulation.Renew.desk'),
                    json_extract(a.command, '$.Circulation.Renew.by_patron')
             FROM audit_log a JOIN audit_entities e ON e.audit_seq = a.seq AND e.entity_kind = 4
             WHERE a.kind = 'circ.renew'
         ), lent (loan, item, branch, issued_at, returned_at) AS (
             SELECT id, item_id, branch_id, issued_at, NULL FROM loans
             UNION ALL
             SELECT coalesce(loan_id, -id), item_id, branch_id, issued_at, returned_at
             FROM returned_loans
         )
         INSERT OR IGNORE INTO loan_renewals (loan_id, item_id, branch_id, renewed_at, channel)
         SELECT l.loan, l.item, coalesce(b.id, l.branch), a.at,
                CASE WHEN a.by_patron IS NOT NULL THEN ?1 WHEN a.desk IS NOT NULL THEN ?2 END
         FROM asked a
         JOIN lent l ON l.item = a.item
              AND substr(l.issued_at, 1, 19) <= substr(a.at, 1, 19)
              AND (l.returned_at IS NULL
                   OR substr(l.returned_at, 1, 19) >= substr(a.at, 1, 19))
         LEFT JOIN branches b ON b.id = a.desk
         WHERE a.at IS NOT NULL",
        [RenewalChannel::Patron.code(), RenewalChannel::Staff.code()],
    )?;
    connection.execute_batch(
        "INSERT OR IGNORE INTO loan_renewals (loan_id, item_id, branch_id, renewed_at)
         SELECT id, item_id, branch_id, renewed_at FROM loans WHERE renewed_at IS NOT NULL
         UNION ALL
         SELECT coalesce(loan_id, -id), item_id, branch_id, renewed_at FROM returned_loans
         WHERE renewed_at IS NOT NULL;",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_renewals_from_before_come_from_the_log_and_the_loans() {
        let dir = tempfile::tempdir().unwrap();
        let connection = crate::schema::open_writer(&dir.path().join("elzevir.db")).unwrap();
        connection
            .execute_batch(
                "INSERT INTO branches (id, name) VALUES (1, 'East'), (2, 'West');
                 INSERT INTO patron_categories (id, name, enrolment_months)
                    VALUES (1, 'Adult', 12);
                 INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled,
                                      expires)
                    VALUES (1, 'P1', 'Fictional', 1, 1, '2024-01-01', '2030-01-01');
                 INSERT INTO circulation_policies (id, name) VALUES (1, 'Regular');
                 INSERT INTO works (id, title) VALUES (1, 'Tides');
                 INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Tides');
                 INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id)
                    VALUES (5, 1, 1, 1, 1);
                 INSERT INTO loans (id, item_id, patron_id, branch_id, issued_at, due, on_site,
                                    renewals, renewed_at) VALUES
                    (20, 5, 1, 1, '2024-03-10T09:00:00-04:00', '2024-04-20T23:59:00-04:00', 0, 3,
                     '2024-04-05T03:00:00-04:00');
                 INSERT INTO returned_loans (id, item_id, branch_id, issued_at, due, on_site,
                                             returned_at, return_branch_id, renewals, loan_id,
                                             renewed_at) VALUES
                    (1, 5, 1, '2024-02-01T09:00:00-05:00', '2024-02-29T23:59:00-05:00', 0,
                     '2024-02-20T09:00:00-05:00', 1, 1, 12, '2024-02-10T09:00:00-05:00'),
                    (2, 90, 1, '2023-02-01T09:00:00-05:00', '2023-02-20T23:59:00-05:00', 0,
                     '2023-02-20T09:00:00-05:00', 1, 1, NULL, '2023-02-10T09:00:00-05:00');",
            )
            .unwrap();
        // The oldest command does not say the desk, and the branch of another is gone.
        for (at, by) in [
            ("2024-02-10T09:00:00-05:00", ""),
            ("2024-03-20T09:00:00-04:00", r#","desk":2"#),
            ("2024-03-21T09:00:00-04:00", r#","desk":9"#),
            ("2024-03-22T09:00:00-04:00", r#","by_patron":1"#),
        ] {
            let command = format!(r#"{{"Circulation":{{"Renew":{{"at":"{at}"{by}}}}}}}"#);
            connection
                .execute(
                    "INSERT INTO audit_log (kind, command) VALUES ('circ.renew', ?1)",
                    [command],
                )
                .unwrap();
            connection
                .execute(
                    "INSERT INTO audit_entities (entity_kind, entity_id, audit_seq)
                     VALUES (4, 5, last_insert_rowid())",
                    [],
                )
                .unwrap();
        }
        let kept = || -> Vec<String> {
            connection
                .prepare(
                    "SELECT loan_id || ' ' || substr(renewed_at, 1, 10) || ' ' || branch_id
                            || ' ' || coalesce(channel, '-')
                     FROM loan_renewals ORDER BY renewed_at",
                )
                .unwrap()
                .query_map([], |row| row.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        let known = [
            "-2 2023-02-10 1 -",
            "12 2024-02-10 1 -",
            "20 2024-03-20 2 1",
            "20 2024-03-21 1 1",
            "20 2024-03-22 1 2",
            "20 2024-04-05 1 -",
        ];
        for _ in 0..2 {
            migrate(&connection).unwrap();
            assert_eq!(kept(), known);
        }
    }
}
