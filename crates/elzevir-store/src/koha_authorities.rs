// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's standalone authorities written by the switch, as the authority import writes
//! independent records (docs/specs/catalog/authority-merge.md, items 36 to 43).
use crate::authority_import::{create_node, projection};
use crate::{CommandFailed, StoreError, WriteTx};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::import::authority::{
    ControlKey, digest,
    koha::{KohaAuthorityBatch, SeeAlso},
};
use rusqlite::{Connection, OptionalExtension, params};

type Failure = CommandFailed<WriteRefusal>;

/// The reader the evidence names, so a later review can tell how the original was read.
const MAPPING: &str = r#"{"reader":"koha_auth_header","version":1}"#;

/// Writes one batch: the records, or the see-also links between records written before.
/// A record already written, or a link to a record that is not, refuses the whole batch:
/// the switch starts from an empty directory.
pub(crate) fn apply(tx: &WriteTx<'_>, batch: &KohaAuthorityBatch) -> Result<WriteOutput, Failure> {
    let c = tx.connection();
    match batch {
        KohaAuthorityBatch::Records { origin, units } => {
            for unit in units {
                let key = unit.key.as_ref().ok_or_else(refused)?;
                if node(c, origin, key)?.is_some() {
                    return Err(refused());
                }
                let projection = projection(unit).map_err(|_| refused())?;
                let id = create_node(c, origin, unit, (key, &projection))?;
                let sha = digest(&unit.original);
                c.execute(
                    "INSERT INTO authority_documents(sha256,original) VALUES(?1,?2) ON CONFLICT(sha256) DO NOTHING",
                    params![sha, unit.original],
                )
                .map_err(StoreError::from)?;
                let length = i64::try_from(unit.original.len()).map_err(|_| refused())?;
                let unprojected =
                    serde_json::to_string(&unit.unprojected).map_err(StoreError::from)?;
                c.execute(
                    "INSERT INTO authority_evidence(node_id,document,mapping,offset,original_length,encoding,unprojected)
                     VALUES(?1,?2,?3,0,?4,?5,?6)",
                    params![id, sha, MAPPING, length, unit.decoded, unprojected],
                )
                .map_err(StoreError::from)?;
            }
        }
        KohaAuthorityBatch::SeeAlso { origin, links } => {
            for link in links {
                see_also(c, origin, link)?;
            }
        }
    }
    Ok(WriteOutput::KohaAuthoritiesMigrated(batch.len()))
}

fn refused() -> Failure {
    CommandFailed::Rejected(WriteRefusal::AuthorityImport)
}

fn node(c: &Connection, origin: &str, key: &ControlKey) -> Result<Option<i64>, Failure> {
    Ok(c.query_row(
        "SELECT node FROM authority_record_keys WHERE origin=?1 AND agency=?2 AND external_id=?3",
        params![origin, key.agency, key.number],
        |r| r.get(0),
    )
    .optional()
    .map_err(StoreError::from)?)
}

fn see_also(c: &Connection, origin: &str, link: &SeeAlso) -> Result<(), Failure> {
    let source = node(c, origin, &link.source)?.ok_or_else(refused)?;
    let target = node(c, origin, &link.target)?.ok_or_else(refused)?;
    let form = link
        .form
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(StoreError::from)?;
    let position = i64::try_from(link.field).map_err(|_| refused())?;
    c.execute(
        "INSERT INTO authority_relations(source,position,target,kind,form) VALUES(?1,?2,?3,?5,?4)",
        params![source, position, target, form, link.relation.name()],
    )
    .map_err(StoreError::from)?;
    Ok(())
}
