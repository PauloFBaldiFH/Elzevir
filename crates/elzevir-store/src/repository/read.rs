// SPDX-License-Identifier: GPL-3.0-or-later
use super::{MetadataStore, db, integer};
use elzevir_app::{repository as r, staff::StaffId};
use rusqlite::{Connection, OptionalExtension, Row, params};
fn unsigned(v: i64) -> rusqlite::Result<u64> {
    u64::try_from(v).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(0, v))
}

const VERSION: &str = "SELECT f.deposit_id,v.file_id,v.seq,v.operation_id,v.expected_seq,
 v.display_name,v.media_type,v.actor,v.created_at,v.object_hash,o.bytes
 FROM repo_versions v JOIN repo_files f ON f.id=v.file_id JOIN repo_objects o ON o.sha256=v.object_hash";

fn deposit_state(code: &str) -> Option<r::DepositState> {
    match code {
        "draft" => Some(r::DepositState::Draft),
        "published" => Some(r::DepositState::Published),
        "withdrawn" => Some(r::DepositState::Withdrawn),
        _ => None,
    }
}

fn id(row: &Row<'_>, column: usize) -> rusqlite::Result<u128> {
    Ok(u128::from_be_bytes(row.get(column)?))
}

fn decode(row: &Row<'_>) -> rusqlite::Result<r::UploadReceipt> {
    let version = r::VersionRef {
        deposit: r::DepositId(id(row, 0)?),
        file: r::FileId(id(row, 1)?),
        seq: unsigned(row.get(2)?)?,
    };
    Ok(r::UploadReceipt {
        version,
        upload: r::Upload {
            deposit: version.deposit,
            file: version.file,
            operation: r::OperationId(id(row, 3)?),
            expected_current_seq: row.get::<_, Option<i64>>(4)?.map(unsigned).transpose()?,
            display_name: row.get(5)?,
            media_type: row.get(6)?,
        },
        actor: StaffId(row.get(7)?),
        at: row.get(8)?,
        object: r::ObjectInfo {
            hash: r::ObjectHash(row.get(9)?),
            bytes: unsigned(row.get(10)?)?,
        },
    })
}
pub(super) fn by_operation(
    c: &Connection,
    key: r::OperationId,
) -> r::Result<Option<r::UploadReceipt>> {
    c.query_row(
        &format!("{VERSION} WHERE v.operation_id=?1"),
        [key.0.to_be_bytes()],
        decode,
    )
    .optional()
    .map_err(db)
}
pub(super) fn receipt(c: &Connection, v: r::VersionRef) -> r::Result<r::UploadReceipt> {
    c.query_row(
        &format!("{VERSION} WHERE f.deposit_id=?1 AND v.file_id=?2 AND v.seq=?3"),
        params![
            v.deposit.0.to_be_bytes(),
            v.file.0.to_be_bytes(),
            integer(v.seq)?
        ],
        decode,
    )
    .optional()
    .map_err(db)?
    .ok_or(r::RepositoryError::NotVisible)
}
/// The recording a file is the text of, from the last two columns of [`snapshot`]'s files.
fn text_of(row: &Row<'_>) -> rusqlite::Result<Option<r::TextOf>> {
    let (Some(recording), Some(kind)) = (
        row.get::<_, Option<[u8; 16]>>(7)?,
        row.get::<_, Option<String>>(8)?,
    ) else {
        return Ok(None);
    };
    Ok(r::TextKind::from_code(&kind).map(|kind| r::TextOf {
        recording: r::FileId(u128::from_be_bytes(recording)),
        kind,
    }))
}
pub(super) fn snapshot(c: &Connection, deposit: r::DepositId) -> r::Result<(r::Deposit, bool)> {
    let key = deposit.0.to_be_bytes();
    let (instance, state, hidden, licence): (i64, String, bool, Option<String>) = c
        .query_row(
            "SELECT d.instance_id,d.state,i.opac_hidden,d.licence
        FROM repo_deposits d JOIN instances i ON i.id=d.instance_id WHERE d.id=?1",
            [key],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(db)?
        .ok_or(r::RepositoryError::NotVisible)?;
    let mut view = r::Deposit::draft(deposit, r::InstanceId(instance));
    view.state = deposit_state(&state).ok_or(r::RepositoryError::Unavailable)?;
    view.embargo = super::embargo::of(c, deposit)?;
    view.licence = licence.as_deref().and_then(r::Licence::read);
    let mut collections = c
        .prepare("SELECT collection_id FROM repo_collection_members WHERE deposit_id=?1")
        .map_err(db)?;
    for row in collections.query_map([key], |row| id(row, 0)).map_err(db)? {
        view.collections
            .insert(r::DigitalCollectionId(row.map_err(db)?));
    }
    let mut files = c
        .prepare(
            "SELECT id,label,role,access,current_seq,
        coalesce((SELECT max(seq) FROM repo_versions WHERE file_id=f.id),0),position,
        t.recording_id,t.kind
        FROM repo_files f LEFT JOIN repo_file_texts t ON t.file_id=f.id WHERE deposit_id=?1",
        )
        .map_err(db)?;
    let mut rows = files.query([key]).map_err(db)?;
    while let Some(row) = rows.next().map_err(db)? {
        let file = r::FileId(id(row, 0).map_err(db)?);
        let role = match row.get::<_, String>(2).map_err(db)?.as_str() {
            "primary" => r::FileRole::Primary,
            "supplement" => r::FileRole::Supplement,
            "administrative" => r::FileRole::Administrative,
            "label" => r::FileRole::Label,
            _ => return Err(r::RepositoryError::Unavailable),
        };
        let access = match row.get::<_, String>(3).map_err(db)?.as_str() {
            "public" => r::FileAccess::Public,
            "staff" => r::FileAccess::Staff,
            _ => return Err(r::RepositoryError::Unavailable),
        };
        let seq: Option<u64> = row
            .get::<_, Option<i64>>(4)
            .map_err(db)?
            .map(unsigned)
            .transpose()
            .map_err(db)?;
        view.files.insert(
            file,
            r::FileHead {
                description: r::FileDescription {
                    id: file,
                    role,
                    access,
                    label: row.get(1).map_err(db)?,
                },
                last_seq: unsigned(row.get(5).map_err(db)?).map_err(db)?,
                current: seq
                    .map(|seq| receipt(c, r::VersionRef { deposit, file, seq }))
                    .transpose()?,
                position: u32::try_from(row.get::<_, i64>(6).map_err(db)?)
                    .map_err(|_| r::RepositoryError::Unavailable)?,
                text_of: text_of(row).map_err(db)?,
            },
        );
    }
    Ok((view, !hidden))
}

impl crate::ReadPool {
    /// Published deposit link for a visible OPAC instance.
    ///
    /// # Errors
    /// The snapshot cannot be read.
    pub fn published_deposit(&self, instance: r::InstanceId) -> r::Result<Option<r::DepositId>> {
        self.read(|c| {
            c.query_row(
                "SELECT d.id FROM repo_deposits d JOIN instances i ON i.id=d.instance_id
             WHERE d.instance_id=?1 AND d.state='published' AND i.opac_hidden=0",
                [instance.0],
                |row| Ok(r::DepositId(id(row, 0)?)),
            )
            .optional()
            .map_err(db)
        })
    }

    /// Read one deposit and its OPAC visibility in the same SQLite snapshot.
    ///
    /// # Errors
    /// Unknown deposit or database read failure.
    pub fn repository_snapshot(&self, id: r::DepositId) -> r::Result<(r::Deposit, bool)> {
        self.read(|c| {
            let tx = c.unchecked_transaction().map_err(db)?;
            snapshot(&tx, id)
        })
    }
}

impl r::RepositoryRead for MetadataStore {
    fn snapshot(&self, id: r::DepositId) -> r::Result<(r::Deposit, bool)> {
        self.0.readers().repository_snapshot(id)
    }
    fn receipt(&self, v: r::VersionRef) -> r::Result<r::UploadReceipt> {
        self.0.readers().read(|c| receipt(c, v))
    }
    fn references(&self, hash: r::ObjectHash) -> r::Result<Vec<r::VersionRef>> {
        self.0.readers().read(|connection| {
            let mut query = connection
                .prepare(
                    "SELECT f.deposit_id, v.file_id, v.seq FROM repo_versions v
                 JOIN repo_files f ON f.id=v.file_id WHERE v.object_hash=?1
                 ORDER BY f.deposit_id,v.file_id,v.seq",
                )
                .map_err(db)?;
            let rows = query
                .query_map([hash.0], |row| {
                    Ok(r::VersionRef {
                        deposit: r::DepositId(id(row, 0)?),
                        file: r::FileId(id(row, 1)?),
                        seq: unsigned(row.get(2)?)?,
                    })
                })
                .map_err(db)?;
            rows.collect::<rusqlite::Result<_>>().map_err(db)
        })
    }
    fn ensure_deletable(&self, instance: r::InstanceId) -> r::Result<()> {
        self.0.readers().read(|connection| {
            let linked: bool = connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM repo_deposits WHERE instance_id=i.id)
                 FROM instances i WHERE i.id=?1",
                    [instance.0],
                    |row| row.get(0),
                )
                .optional()
                .map_err(db)?
                .ok_or(r::RepositoryError::InstanceNotFound)?;
            if linked {
                Err(r::RepositoryError::InstanceHasDeposit)
            } else {
                Ok(())
            }
        })
    }
}

impl MetadataStore {
    /// Whether any version, including withdrawn or superseded versions, or a document of a
    /// purchase retains this hash.
    ///
    /// # Errors
    /// The metadata database cannot be queried.
    pub fn retains(&self, hash: r::ObjectHash) -> r::Result<bool> {
        self.0.readers().read(|c| {
            c.query_row(
                "SELECT EXISTS(SELECT 1 FROM repo_versions WHERE object_hash=?1)
                     OR EXISTS(SELECT 1 FROM purchase_files WHERE object_hash=?1)
                     OR EXISTS(SELECT 1 FROM submission_files WHERE object_hash=?1)",
                [hash.0],
                |row| row.get(0),
            )
            .map_err(db)
        })
    }
}

impl r::DiscoveryReader for crate::ElzevirStore {
    fn published_deposits(
        &self,
        instances: &[r::InstanceId],
    ) -> r::Result<std::collections::BTreeMap<r::InstanceId, r::PublishedDeposit>> {
        let mut deposits = std::collections::BTreeMap::new();
        if instances.is_empty() {
            return Ok(deposits);
        }
        // One bound JSON array avoids SQLite's host parameter limit on large replays.
        let ids: Vec<i64> = instances.iter().map(|i| i.0).collect();
        let ids = serde_json::to_string(&ids).map_err(|_| r::RepositoryError::Unavailable)?;
        self.readers().read(|c| {
            let mut statement = c
                .prepare(
                    "SELECT d.instance_id,d.id,k.id,k.name
                FROM repo_deposits d JOIN instances i ON i.id=d.instance_id
                LEFT JOIN repo_collection_members m ON m.deposit_id=d.id
                LEFT JOIN repo_collections k ON k.id=m.collection_id
                WHERE d.instance_id IN (SELECT value FROM json_each(?1))
                AND d.state='published' AND i.opac_hidden=0 ORDER BY d.instance_id,k.name COLLATE NAMES,k.id",
                )
                .map_err(db)?;
            let mut rows = statement.query([&ids]).map_err(db)?;
            while let Some(row) = rows.next().map_err(db)? {
                let deposit = r::DepositId(id(row, 1).map_err(db)?);
                let data = deposits
                    .entry(r::InstanceId(row.get(0).map_err(db)?))
                    .or_insert_with(|| r::PublishedDeposit {
                        id: deposit,
                        collections: Vec::new(),
                        media_types: Vec::new(),
                        primary_media_type: None,
                    });
                if let Some(key) = row.get::<_, Option<[u8; 16]>>(2).map_err(db)? {
                    data.collections.push((
                        r::DigitalCollectionId(u128::from_be_bytes(key)),
                        row.get(3).map_err(db)?,
                    ));
                }
            }
            let mut formats = c
                .prepare(
                    "SELECT DISTINCT d.instance_id,v.media_type,f.role='primary' FROM repo_deposits d
                    JOIN repo_files f ON f.deposit_id=d.id AND f.access='public'
                    JOIN repo_versions v ON v.file_id=f.id AND v.seq=f.current_seq
                    WHERE d.instance_id IN (SELECT value FROM json_each(?1))
                    AND d.state='published' ORDER BY d.instance_id,v.media_type",
                )
                .map_err(db)?;
            let mut rows = formats.query([&ids]).map_err(db)?;
            while let Some(row) = rows.next().map_err(db)? {
                // Only the deposits read above are visible; the others are left out.
                if let Some(data) = deposits.get_mut(&r::InstanceId(row.get(0).map_err(db)?)) {
                    let media_type: String = row.get(1).map_err(db)?;
                    if row.get::<_, bool>(2).map_err(db)? {
                        data.primary_media_type = Some(media_type.clone());
                    }
                    // A type shared by the primary file and a supplement comes twice, side
                    // by side in this order.
                    if data.media_types.last() != Some(&media_type) {
                        data.media_types.push(media_type);
                    }
                }
            }
            Ok(deposits)
        })
    }

    fn read_online(
        &self,
        instances: &[r::InstanceId],
    ) -> r::Result<std::collections::BTreeSet<r::InstanceId>> {
        self.readers()
            .read(|connection| crate::online_collection::open_among(connection, instances))
            .map_err(db)
    }

    fn deposit_states(
        &self,
        instances: &[r::InstanceId],
    ) -> r::Result<std::collections::BTreeMap<r::InstanceId, r::DepositState>> {
        let mut states = std::collections::BTreeMap::new();
        if instances.is_empty() {
            return Ok(states);
        }
        let ids: Vec<i64> = instances.iter().map(|i| i.0).collect();
        let ids = serde_json::to_string(&ids).map_err(|_| r::RepositoryError::Unavailable)?;
        self.readers().read(|c| {
            let mut statement = c
                .prepare(
                    "SELECT instance_id,state FROM repo_deposits
                    WHERE instance_id IN (SELECT value FROM json_each(?1))",
                )
                .map_err(db)?;
            let mut rows = statement.query([ids]).map_err(db)?;
            while let Some(row) = rows.next().map_err(db)? {
                let state: String = row.get(1).map_err(db)?;
                states.insert(
                    r::InstanceId(row.get(0).map_err(db)?),
                    deposit_state(&state).ok_or(r::RepositoryError::Unavailable)?,
                );
            }
            Ok(states)
        })
    }

    fn collection_names(
        &self,
        collections: &[r::DigitalCollectionId],
    ) -> r::Result<std::collections::BTreeMap<r::DigitalCollectionId, String>> {
        let mut names = std::collections::BTreeMap::new();
        if collections.is_empty() {
            return Ok(names);
        }
        self.readers().read(|c| {
            // A facet shows a few values, so one cached lookup each is enough.
            let mut statement = c
                .prepare_cached("SELECT name FROM repo_collections WHERE id=?1")
                .map_err(db)?;
            for id in collections {
                if let Some(name) = statement
                    .query_row([id.0.to_be_bytes()], |row| row.get::<_, String>(0))
                    .optional()
                    .map_err(db)?
                {
                    names.insert(*id, name);
                }
            }
            Ok(names)
        })
    }

    fn collections(&self) -> r::Result<Vec<(r::DigitalCollectionId, String)>> {
        self.readers().read(|c| {
            let mut statement = c
                .prepare_cached(
                    "SELECT id, name FROM repo_collections ORDER BY name COLLATE NAMES, id",
                )
                .map_err(db)?;
            let rows = statement
                .query_map([], |row| {
                    Ok((
                        r::DigitalCollectionId(id(row, 0)?),
                        row.get::<_, String>(1)?,
                    ))
                })
                .map_err(db)?;
            rows.map(|row| row.map_err(db)).collect()
        })
    }
}

fn desk_instance(conn: &Connection, instance: r::InstanceId) -> r::Result<r::DeskInstance> {
    conn.query_row(
        "SELECT coalesce(nullif(i.title,''),w.title), d.id FROM instances i
         JOIN works w ON w.id=i.work_id LEFT JOIN repo_deposits d ON d.instance_id=i.id
         WHERE i.id=?1",
        [instance.0],
        |row| {
            let key: Option<[u8; 16]> = row.get(1)?;
            Ok(r::DeskInstance {
                title: row.get(0)?,
                deposit: key.map(|k| r::DepositId(u128::from_be_bytes(k))),
            })
        },
    )
    .optional()
    .map_err(db)?
    .ok_or(r::RepositoryError::InstanceNotFound)
}

/// Whether the Instance carries the class `Print` (bibframe-completo.md, item 10h; an
/// Instance is subject kind 3).
fn described_as_print(conn: &Connection, instance: r::InstanceId) -> r::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM entity_classes c JOIN ontology_names n ON n.id=c.class
         WHERE c.subject_kind=3 AND c.subject_id=?1 AND n.name='Print')",
        [instance.0],
        |row| row.get(0),
    )
    .map_err(db)
}

/// Every version of a deposit's files, newest first within each file, with who uploaded
/// it (stage 5, item 19).
fn desk_versions(conn: &Connection, deposit: r::DepositId) -> r::Result<Vec<r::DeskVersion>> {
    let mut stmt = conn
        .prepare(
            "SELECT v.file_id,v.seq,v.display_name,v.media_type,o.bytes,v.created_at,
             v.actor,s.login,v.withdrawn_at IS NOT NULL
             FROM repo_versions v JOIN repo_files f ON f.id=v.file_id
             JOIN repo_objects o ON o.sha256=v.object_hash
             LEFT JOIN staff_accounts s ON s.id=v.actor
             WHERE f.deposit_id=?1 ORDER BY v.file_id,v.seq DESC",
        )
        .map_err(db)?;
    let rows = stmt
        .query_map([deposit.0.to_be_bytes()], |row| {
            Ok(r::DeskVersion {
                file: r::FileId(id(row, 0)?),
                seq: unsigned(row.get(1)?)?,
                display_name: row.get(2)?,
                media_type: row.get(3)?,
                bytes: unsigned(row.get(4)?)?,
                at: row.get(5)?,
                actor: StaffId(row.get(6)?),
                login: row.get(7)?,
                withdrawn: row.get(8)?,
            })
        })
        .map_err(db)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db)
}

impl MetadataStore {
    /// Staff lookup includes drafts and withdrawn deposits.
    ///
    /// # Errors
    /// Unknown instance or failed read.
    pub fn staff_deposit(&self, instance: r::InstanceId) -> r::Result<r::DeskInstance> {
        self.0.readers().read(|c| desk_instance(c, instance))
    }

    /// Snapshot with all memberships and up to 100 matching collection choices.
    ///
    /// # Errors
    /// Unknown deposit or failed read.
    pub fn desk_view(&self, deposit_id: r::DepositId, filter: &str) -> r::Result<r::DeskView> {
        self.0.readers().read(|conn| {
            let tx = conn.unchecked_transaction().map_err(db)?;
            let (deposit, opac_visible) = snapshot(&tx, deposit_id)?;
            let title = desk_instance(&tx, deposit.instance)?.title;
            let mut stmt = tx
                .prepare(
                    "SELECT id,name FROM repo_collections WHERE id IN
                    (SELECT collection_id FROM repo_collection_members WHERE deposit_id=?1)
                 OR id IN
                    (SELECT id FROM repo_collections WHERE instr(lower(name),lower(?2))>0
                     ORDER BY name COLLATE NAMES,id LIMIT 100)
                 ORDER BY name COLLATE NAMES,id",
                )
                .map_err(db)?;
            let rows = stmt
                .query_map(params![deposit_id.0.to_be_bytes(), filter], |row| {
                    Ok((r::DigitalCollectionId(id(row, 0)?), row.get(1)?))
                })
                .map_err(db)?;
            let collections = rows.collect::<rusqlite::Result<_>>().map_err(db)?;
            Ok(r::DeskView {
                versions: desk_versions(&tx, deposit_id)?,
                print: described_as_print(&tx, deposit.instance)?,
                deposit,
                title,
                opac_visible,
                collections,
            })
        })
    }
}
