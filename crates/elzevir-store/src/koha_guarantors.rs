// SPDX-License-Identifier: GPL-3.0-or-later
//! `patrons.migrate_koha_guarantors`: Koha's relationships join the library's list and
//! the links of `borrower_relationships` come between migrated patrons
//! (docs/specs/circulation/guarantors.md, item 15).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::koha_migration::{KohaGuarantorsBatch, KohaGuarantorsMigrated};
use elzevir_app::patrons::PatronOutput;
use elzevir_domain::guarantor::MAX_RELATIONSHIPS;
use rusqlite::{Connection, params};

use crate::koha_migration::{Keyed, key};
use crate::{CommandFailed, StoreError};

/// Applies one write: the relationships, then the links.
pub(crate) fn apply(
    connection: &Connection,
    batch: &KohaGuarantorsBatch,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let mut done = KohaGuarantorsMigrated::default();
    add_relationships(connection, &batch.relationships, &mut done)?;
    for link in &batch.links {
        let guarantee = key(connection, Keyed::Patron, &link.guarantee.to_string())?;
        let guarantor = key(connection, Keyed::Patron, &link.guarantor.to_string())?;
        let (Some(guarantee), Some(guarantor)) = (guarantee, guarantor) else {
            done.missing += 1;
            continue;
        };
        // A former run's link stays as it is (`UNIQUE (guarantee_id, guarantor_id)`).
        let added = connection
            .execute(
                "INSERT OR IGNORE INTO patron_guarantors (guarantee_id, guarantor_id, relationship)
                 VALUES (?1, ?2, ?3)",
                params![guarantee, guarantor, link.relationship],
            )
            .map_err(StoreError::from)?;
        if added == 0 {
            done.already += 1;
        } else {
            done.links += 1;
        }
    }
    Ok(PatronOutput::KohaGuarantorsMigrated(done))
}

/// Adds the names the library's list lacks, after its own, while it has room.
fn add_relationships(
    connection: &Connection,
    names: &[String],
    done: &mut KohaGuarantorsMigrated,
) -> Result<(), StoreError> {
    let mut listed = crate::guarantors::relationships(connection)?;
    for name in names {
        if listed.contains(name) {
            continue;
        }
        if listed.len() >= MAX_RELATIONSHIPS {
            done.relationships_full += 1;
            continue;
        }
        connection.execute(
            "INSERT INTO patron_relationships (name) VALUES (?1)",
            [name],
        )?;
        listed.push(name.clone());
        done.relationships += 1;
    }
    Ok(())
}
