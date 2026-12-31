// SPDX-License-Identifier: GPL-3.0-or-later
//! The number of a new row of a table that has a History. SQLite alone would give the number of
//! a deleted last row again, and the History, which is kept by number, would show the old
//! record's past in the new one (docs/specs/catalog/history.md, section 4, item 8).

/// The SQL of the number of a new row of a table, above every row it has and every one the
/// audit log names. The number beside each table is its
/// [`AuditEntity`](elzevir_app::audit_entities::AuditEntity).
///
/// Works, Instances, Items and Hubs count the deleted ones the bin keeps too, each where it is
/// created (docs/specs/catalog/record-bin.md, item 9). A table that numbers its rows with
/// `AUTOINCREMENT` needs nothing from here.
macro_rules! next_id {
    (patrons) => {
        next_id!("patrons", 5)
    };
    (holds) => {
        next_id!("holds", 6)
    };
    (agents) => {
        next_id!("agents", 8)
    };
    (subjects) => {
        next_id!("subjects", 9)
    };
    (subscriptions) => {
        next_id!("subscriptions", 10)
    };
    (vendors) => {
        next_id!("vendors", 11)
    };
    (baskets) => {
        next_id!("baskets", 12)
    };
    (order_lines) => {
        next_id!("order_lines", 13)
    };
    (invoices) => {
        next_id!("invoices", 14)
    };
    (funds) => {
        next_id!("funds", 15)
    };
    (budgets) => {
        next_id!("budgets", 16)
    };
    (staff_profiles) => {
        next_id!("staff_profiles", 18)
    };
    (branches) => {
        next_id!("branches", 19)
    };
    (patron_categories) => {
        next_id!("patron_categories", 20)
    };
    (circulation_policies) => {
        next_id!("circulation_policies", 21)
    };
    (courses) => {
        next_id!("courses", 32)
    };
    ($table:literal, $kind:literal) => {
        concat!(
            "(SELECT 1 + max(coalesce((SELECT max(id) FROM ",
            $table,
            "), 0),
                             coalesce((SELECT max(entity_id) FROM audit_entities
                                       WHERE entity_kind = ",
            $kind,
            "), 0)))"
        )
    };
}
pub(crate) use next_id;

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use elzevir_app::audit_entities::AuditEntity;

    const TABLES: &[(&str, &str, AuditEntity)] = &[
        ("patrons", next_id!(patrons), AuditEntity::Patron),
        ("holds", next_id!(holds), AuditEntity::Hold),
        ("agents", next_id!(agents), AuditEntity::Agent),
        ("subjects", next_id!(subjects), AuditEntity::Subject),
        (
            "subscriptions",
            next_id!(subscriptions),
            AuditEntity::Subscription,
        ),
        ("vendors", next_id!(vendors), AuditEntity::Vendor),
        ("baskets", next_id!(baskets), AuditEntity::Basket),
        ("order_lines", next_id!(order_lines), AuditEntity::OrderLine),
        ("invoices", next_id!(invoices), AuditEntity::Invoice),
        ("funds", next_id!(funds), AuditEntity::Fund),
        ("budgets", next_id!(budgets), AuditEntity::Budget),
        (
            "staff_profiles",
            next_id!(staff_profiles),
            AuditEntity::StaffProfile,
        ),
        ("branches", next_id!(branches), AuditEntity::Branch),
        (
            "patron_categories",
            next_id!(patron_categories),
            AuditEntity::PatronCategory,
        ),
        (
            "circulation_policies",
            next_id!(circulation_policies),
            AuditEntity::CirculationPolicy,
        ),
        ("courses", next_id!(courses), AuditEntity::Course),
    ];

    #[test]
    fn a_number_the_log_names_is_never_given_again() {
        let dir = tempfile::tempdir().unwrap();
        let connection = crate::schema::open_writer(&dir.path().join("elzevir.db")).unwrap();
        connection
            .execute_batch("INSERT INTO audit_log (seq, kind, command) VALUES (900, 'x', '{}')")
            .unwrap();
        for (table, sql, entity) in TABLES {
            let next = || -> i64 {
                connection
                    .query_row(&format!("SELECT {sql}"), [], |row| row.get(0))
                    .unwrap()
            };
            let highest: i64 = connection
                .query_row(
                    &format!("SELECT coalesce(max(id), 0) FROM {table}"),
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(next(), highest + 1, "{table}");
            connection
                .execute(
                    "INSERT INTO audit_entities VALUES (?1, ?2, 900)",
                    [entity.number(), highest + 7],
                )
                .unwrap();
            assert_eq!(next(), highest + 8, "{table}");
        }
    }

    /// Every new row of these tables takes its number from here: an insert that leaves the
    /// number to SQLite brings the past of a deleted row back.
    #[test]
    fn no_insert_leaves_the_number_to_sqlite() {
        /// Backfills of migrations older than `audit_entities`.
        const BEFORE_THE_HISTORY: &str =
            "INSERT INTO subjects (kind, heading, thesaurus, subdivisions) VALUES (?1, ?2, ?3, ?4)";
        let mut seen = 0;
        for path in sources(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))) {
            let text = fs::read_to_string(&path).unwrap();
            // Tests build rows by hand, and migrations keep the SQL of their time.
            let text = text.split("#[cfg(test)]").next().unwrap_or_default();
            let text = text.replace(BEFORE_THE_HISTORY, "");
            for (table, ..) in TABLES {
                for insert in text.split(&format!("INTO {table}")).skip(1) {
                    let Some(columns) = insert.trim_start().strip_prefix('(') else {
                        continue;
                    };
                    seen += 1;
                    assert!(
                        columns.trim_start().starts_with("id,"),
                        "{}: a row of {table} without its number",
                        path.display()
                    );
                }
            }
        }
        assert!(seen >= 40, "only {seen} inserts found");
    }

    fn sources(folder: &Path) -> Vec<std::path::PathBuf> {
        let mut found = Vec::new();
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                found.extend(sources(&path));
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && !name.starts_with("schema")
                && !name.ends_with("tests.rs")
            {
                found.push(path);
            }
        }
        found
    }
}
