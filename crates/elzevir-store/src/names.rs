// SPDX-License-Identifier: GPL-3.0-or-later
//! The order and the repetition of names in the database
//! (docs/specs/interface/names.md), by the rule of
//! [`elzevir_domain::names`].

use elzevir_domain::names;
use rusqlite::{Connection, Params};

/// Teaches `connection` the order of names, which a query asks for with `COLLATE NAMES`. Only
/// queries name it, never a table or an index, so nothing stored depends on it and another
/// program still opens the database.
pub(crate) fn teach_order(connection: &Connection) -> rusqlite::Result<()> {
    connection.create_collation("NAMES", names::compare)
}

/// Whether another entry than `own` has `name`. `register` selects the id and the name of each
/// entry of the register, with `values` bound. A register has at most some hundreds, so they
/// are all read.
pub(crate) fn taken(
    connection: &Connection,
    register: &str,
    values: impl Params,
    name: &str,
    own: Option<i64>,
) -> rusqlite::Result<bool> {
    let mut stored = None;
    let mut others = Vec::new();
    let mut statement = connection.prepare_cached(register)?;
    let mut rows = statement.query(values)?;
    while let Some(row) = rows.next()? {
        let entry: String = row.get(1)?;
        if Some(row.get(0)?) == own {
            stored = Some(entry);
        } else {
            others.push(entry);
        }
    }
    Ok(names::taken(name, stored.as_deref(), others))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    /// The files of this crate's sources, besides the tests.
    fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && !path.to_string_lossy().ends_with("tests.rs")
            {
                found.push(path);
            }
        }
    }

    /// The columns with a name that `text` puts rows in order by without the order of names.
    fn forgotten(text: &str) -> Vec<&str> {
        let mut found = Vec::new();
        for order in text.split("ORDER BY ").skip(1) {
            let clause = order.split(['"', ';']).next().unwrap();
            let clause = clause.split(" LIMIT ").next().unwrap();
            let mut depth = 0_i32;
            // A comma inside a function separates no terms.
            let terms = clause.split(|c| {
                depth += i32::from(c == '(') - i32::from(c == ')');
                c == ',' && depth == 0
            });
            let terms = terms.map(|term| term.trim().trim_end_matches(" DESC"));
            found.extend(terms.filter(|term| {
                ["name", "surname"].contains(&term.rsplit('.').next().unwrap())
                    && !term.contains('(')
            }));
        }
        found
    }

    /// A list by name that forgets the order puts "Ávila" after "Zanetti".
    #[test]
    fn every_query_by_name_asks_for_the_order_of_names() {
        assert_eq!(
            forgotten("x ORDER BY b.surname, b.id\" y ORDER BY z, name DESC LIMIT 3"),
            ["b.surname", "name"]
        );
        assert!(forgotten("ORDER BY name COLLATE NAMES, coalesce(a.name, b.name) x").is_empty());
        // The tables of the database itself; the public export, whose order is part of it.
        let others = ["digest.rs", "export.rs", "names.rs"];
        let mut files = Vec::new();
        sources(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        assert!(files.len() > 100);
        for path in files {
            if others.iter().any(|other| path.ends_with(other)) {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            assert_eq!(forgotten(&text), Vec::<&str>::new(), "{}", path.display());
        }
    }
}
