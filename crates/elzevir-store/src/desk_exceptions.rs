// SPDX-License-Identifier: GPL-3.0-or-later
//! The register of desk exception reasons on SQLite (migration 225;
//! docs/specs/circulation/desk-exceptions.md, items 4 to 7).

use elzevir_app::desk_exceptions::{
    DeskException, ExceptionReason, ExceptionReasonChange, ExceptionReasonId,
    ExceptionReasonRefusal,
};
use elzevir_app::loans::MovementKind;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::StoreError;

/// Whether a reason the desk offers, other than `id`, has `name`, ignoring case.
fn taken(connection: &Connection, name: &str, id: Option<i64>) -> rusqlite::Result<bool> {
    connection
        .query_row(
            "SELECT 1 FROM desk_exception_reasons
              WHERE name = ?1 COLLATE NOCASE AND retired = 0 AND id IS NOT ?2",
            params![name, id],
            |_| Ok(()),
        )
        .optional()
        .map(|found| found.is_some())
}

/// Applies a change to the register (items 4 and 5): `Ok(Err(_))` is a refusal.
pub(crate) fn change(
    connection: &Connection,
    change: &ExceptionReasonChange,
) -> Result<Result<(), ExceptionReasonRefusal>, StoreError> {
    let change = match change.clone().checked() {
        Ok(change) => change,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let changed = match &change {
        ExceptionReasonChange::Add { name } => {
            if taken(connection, name, None)? {
                return Ok(Err(ExceptionReasonRefusal::Taken));
            }
            connection.execute(
                "INSERT INTO desk_exception_reasons (name) VALUES (?1)",
                [name],
            )?
        }
        ExceptionReasonChange::Rename { id, name } => {
            if taken(connection, name, Some(id.0))? {
                return Ok(Err(ExceptionReasonRefusal::Taken));
            }
            connection.execute(
                "UPDATE desk_exception_reasons SET name = ?2 WHERE id = ?1 AND retired = 0",
                params![id.0, name],
            )?
        }
        ExceptionReasonChange::Retire { id, name } => connection.execute(
            "UPDATE desk_exception_reasons SET retired = 1
              WHERE id = ?1 AND name = ?2 AND retired = 0",
            params![id.0, name],
        )?,
    };
    Ok(if changed == 0 {
        Err(ExceptionReasonRefusal::Unknown)
    } else {
        Ok(())
    })
}

/// Keeps an exception that was used on this Item at this branch as a row of its own, for the
/// reports (reports.md, "Desk exceptions and OPAC sign-ins in a report"). An operation without
/// one keeps nothing.
pub(crate) fn note(
    connection: &Connection,
    exception: Option<&DeskException>,
    (kind, item, branch): (MovementKind, i64, i64),
    at: &str,
    actor: Option<i64>,
) -> rusqlite::Result<()> {
    let Some(exception) = exception else {
        return Ok(());
    };
    let reason = exception.reason.as_ref().map(|reason| reason.id.0);
    connection.execute(
        "INSERT OR IGNORE INTO desk_exceptions
                (kind, item_id, branch_id, staff_id, reason_id, opened_at)
         VALUES (?1, ?2, ?3, (SELECT id FROM staff_accounts WHERE id = ?4), ?5, ?6)",
        params![kind.code(), item, branch, actor, reason, at],
    )?;
    Ok(())
}

/// Takes the exception of a checkout about to be undone out of the reports, as the checkout
/// itself (checkout.md, item 38). The audit log keeps both.
pub(crate) fn take_back(connection: &Connection, loan: i64) -> rusqlite::Result<()> {
    connection.execute(
        "DELETE FROM desk_exceptions WHERE kind = ?1 AND (item_id, opened_at) =
                (SELECT item_id, issued_at FROM loans WHERE id = ?2)",
        params![MovementKind::Checkout.code(), loan],
    )?;
    Ok(())
}

/// The migration of the table, after it is there: the exceptions from before, which the audit log
/// has whole. A renewal that does not say its desk was made where the row of the renewal says,
/// and a checkout undone afterwards has no row. Running it again changes nothing.
pub(crate) fn migrate(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute(
        "WITH used (seq, kind, item, at, desk, reason, actor) AS (
             SELECT o.seq, o.kind, e.entity_id, json_extract(o.request, '$.at'),
                    json_extract(o.request, '$.desk'),
                    json_extract(o.request, '$.exception.reason.id'), o.actor
             FROM (SELECT seq, actor, CASE kind WHEN 'circ.checkout' THEN ?1 ELSE ?2 END AS kind,
                          json_extract(command, CASE kind WHEN 'circ.checkout'
                              THEN '$.Circulation.Checkout' ELSE '$.Circulation.Renew' END)
                              AS request
                   FROM audit_log WHERE kind IN ('circ.checkout', 'circ.renew')) o
             JOIN audit_entities e ON e.audit_seq = o.seq AND e.entity_kind = 4
             WHERE json_type(o.request, '$.exception') = 'object'
         )
         INSERT OR IGNORE INTO desk_exceptions
                (kind, item_id, branch_id, staff_id, reason_id, opened_at)
         SELECT u.kind, u.item, b.id, s.id, r.id, u.at
         FROM used u
         JOIN branches b ON b.id = coalesce(u.desk,
              (SELECT n.branch_id FROM loan_renewals n
                WHERE n.item_id = u.item AND n.renewed_at = u.at))
         LEFT JOIN staff_accounts s ON s.id = u.actor
         LEFT JOIN desk_exception_reasons r ON r.id = u.reason
         WHERE u.at IS NOT NULL AND (u.kind <> ?1 OR 'circ.undo_checkout' IS NOT
             (SELECT l.kind FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
               WHERE e.entity_kind = 4 AND e.entity_id = u.item AND l.seq > u.seq
                 AND l.kind IN ('circ.checkout', 'circ.undo_checkout')
               ORDER BY l.seq LIMIT 1))",
        [MovementKind::Checkout.code(), MovementKind::Renewal.code()],
    )?;
    Ok(())
}

/// Whether the exception, if there is one, comes from an account that may open it: the one
/// that operates, or the one that authorized it on the spot (desk-exceptions.md, items 11
/// and 39). The permission of the second, and that it holds at `desk`, are read now,
/// whatever the page checked before; a hold belongs to no desk.
pub(crate) fn allowed(
    connection: &Connection,
    (actor, desk): (Option<i64>, Option<BranchId>),
    exception: Option<&DeskException>,
) -> Result<bool, StoreError> {
    let Some(authorizer) = exception.and_then(|exception| exception.authorized_by.as_ref()) else {
        return may_open(connection, actor);
    };
    let holds = matches!(
        crate::staff_profiles::standing(connection, authorizer.id.0)?,
        crate::staff_profiles::Standing::Active(granted)
            if granted.contains(&Permission::DeskException)
    );
    Ok(match desk {
        Some(desk) if holds => {
            crate::staff_profiles::read_reach(connection, authorizer.id.0)?.covers(desk)
        }
        _ => holds,
    })
}

/// Whether the account may open a desk exception (desk-exceptions.md, item 11). No account
/// is the code itself (tests, the command line), as for every command.
fn may_open(connection: &Connection, actor: Option<i64>) -> Result<bool, StoreError> {
    let Some(actor) = actor else {
        return Ok(true);
    };
    Ok(match crate::staff_profiles::standing(connection, actor)? {
        crate::staff_profiles::Standing::Active(granted) => {
            granted.contains(&Permission::DeskException)
        }
        _ => true,
    })
}

/// Every reason of the register, retired ones too, by name.
pub(crate) fn all(connection: &Connection) -> rusqlite::Result<Vec<ExceptionReason>> {
    let mut statement = connection.prepare_cached(
        "SELECT id, name, retired FROM desk_exception_reasons
          ORDER BY name COLLATE NOCASE, id",
    )?;
    statement
        .query_map([], |row| {
            Ok(ExceptionReason {
                id: ExceptionReasonId(row.get(0)?),
                name: row.get(1)?,
                retired: row.get(2)?,
            })
        })?
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every exception the log has, with its Item, branch, account and reason, as many times as
    /// the migration runs.
    #[test]
    fn the_exceptions_from_before_come_from_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let connection = crate::schema::open_writer(&dir.path().join("elzevir.db")).unwrap();
        connection
            .execute_batch(
                "INSERT INTO branches (id, name) VALUES (1, 'East'), (2, 'West');
                 INSERT INTO staff_accounts (id, login, password_hash) VALUES (7, 'head', 'x');
                 INSERT INTO desk_exception_reasons (id, name) VALUES (1, 'Course reading');
                 INSERT INTO loan_renewals (loan_id, item_id, branch_id, renewed_at) VALUES
                    (20, 5, 2, '2024-03-12T09:00:00-04:00');",
            )
            .unwrap();
        let chosen = r#"{"reason":{"id":1,"name":"Course reading"}}"#;
        let written = r#"{"note":"the shelf fell"}"#;
        for (seq, kind, actor, request) in [
            (
                1,
                "circ.checkout",
                Some(7),
                format!(r#""desk":1,"at":"2024-03-10T09:00:00-04:00","exception":{chosen}"#),
            ),
            // Without an exception, and with none said.
            (
                2,
                "circ.checkout",
                Some(7),
                r#""desk":1,"at":"2024-03-11T09:00:00-04:00""#.to_owned(),
            ),
            (
                3,
                "circ.checkout",
                Some(7),
                r#""desk":1,"at":"2024-03-11T10:00:00-04:00","exception":null"#.to_owned(),
            ),
            // By an account that is gone, at the desk its renewal says.
            (
                4,
                "circ.renew",
                Some(9),
                format!(r#""at":"2024-03-12T09:00:00-04:00","exception":{written}"#),
            ),
            // At a branch that is gone.
            (
                5,
                "circ.renew",
                None,
                format!(r#""desk":3,"at":"2024-03-13T09:00:00-04:00","exception":{written}"#),
            ),
            // Undone.
            (
                6,
                "circ.checkout",
                Some(7),
                format!(r#""desk":1,"at":"2024-03-14T09:00:00-04:00","exception":{written}"#),
            ),
            (
                7,
                "circ.undo_checkout",
                Some(7),
                r#""desk":1,"at":"2024-03-14T09:05:00-04:00""#.to_owned(),
            ),
        ] {
            let command = match kind {
                "circ.renew" => "Renew",
                "circ.checkout" => "Checkout",
                _ => "UndoCheckout",
            };
            let command = format!(r#"{{"Circulation":{{"{command}":{{{request}}}}}}}"#);
            connection
                .execute(
                    "INSERT INTO audit_log (seq, kind, actor, command) VALUES (?1, ?2, ?3, ?4)",
                    params![seq, kind, actor, command],
                )
                .unwrap();
            connection
                .execute(
                    "INSERT INTO audit_entities (entity_kind, entity_id, audit_seq)
                     VALUES (4, 5, ?1)",
                    [seq],
                )
                .unwrap();
        }
        for _ in 0..2 {
            migrate(&connection).unwrap();
            let kept: Vec<String> = connection
                .prepare(
                    "SELECT kind || ' ' || item_id || ' ' || branch_id || ' '
                            || coalesce(staff_id, '-') || ' ' || coalesce(reason_id, '-')
                            || ' ' || substr(opened_at, 1, 10)
                     FROM desk_exceptions ORDER BY opened_at",
                )
                .unwrap()
                .query_map([], |row| row.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            assert_eq!(kept, ["1 5 1 7 1 2024-03-10", "3 5 2 - - 2024-03-12"]);
        }
    }
}
