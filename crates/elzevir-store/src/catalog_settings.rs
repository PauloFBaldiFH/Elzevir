// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalog settings on SQLite (docs/specs/catalog/automatic-barcodes.md, items 16 to
//! 20): one row of `catalog_settings`, written through the writer.

use elzevir_app::audit_entities::{AuditEntity, CATALOG_SETTINGS};
use elzevir_app::catalog_settings::{
    CatalogChoice, CatalogSettings, CatalogSettingsCommand, CatalogSettingsError,
    CatalogSettingsRefusal, CatalogSettingsStore, LoggedCatalogChoice, NextBarcode,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::missed_searches::KeptDays;
use elzevir_app::next_shelf::NextShelf;
use elzevir_app::record_reports::WhoReports;
use elzevir_app::staff::StaffId;
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::barcode_format::BarcodePrefix;
use elzevir_domain::bin_period::BinPeriod;
use rusqlite::params;
use rusqlite::types::Type;

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

/// Applies a catalog settings command.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &CatalogSettingsCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    match command {
        CatalogSettingsCommand::Save {
            auto_barcode,
            row_version,
        } => {
            let changed = connection
                .execute(
                    "UPDATE catalog_settings SET auto_barcode = ?1, row_version = row_version + 1
                     WHERE id = 1 AND row_version = ?2",
                    params![auto_barcode.as_str(), row_version],
                )
                .map_err(StoreError::from)?;
            if changed == 0 {
                return Err(CommandFailed::Rejected(WriteRefusal::CatalogSettings(
                    CatalogSettingsRefusal::Stale,
                )));
            }
        }
        CatalogSettingsCommand::Profile {
            name,
            profile,
            row_version,
        } => {
            let invalid = || {
                CommandFailed::Rejected(WriteRefusal::CatalogSettings(
                    CatalogSettingsRefusal::InvalidProfile,
                ))
            };
            if name.trim().is_empty()
                || name.trim() != name
                || name.chars().count() > 64
                || name.chars().any(char::is_control)
            {
                return Err(invalid());
            }
            let changed = connection
                .execute(
                    "UPDATE catalog_settings SET row_version = row_version + 1
                     WHERE id = 1 AND row_version = ?1",
                    [row_version],
                )
                .map_err(StoreError::from)?;
            if changed == 0 {
                return Err(CommandFailed::Rejected(WriteRefusal::CatalogSettings(
                    CatalogSettingsRefusal::Stale,
                )));
            }
            if let Some(profile) = profile {
                if !profile.valid()
                    || !available(tx, name, &profile.scope).map_err(StoreError::from)?
                {
                    return Err(invalid());
                }
                let encoded = serde_json::to_string(profile).map_err(StoreError::from)?;
                let saved = connection
                    .execute(
                        "INSERT INTO call_number_profiles (name, profile, row_version)
                         SELECT ?1, ?2, 1 WHERE (SELECT count(*) FROM call_number_profiles) < 32
                         OR EXISTS (SELECT 1 FROM call_number_profiles WHERE name = ?1)
                         ON CONFLICT(name) DO UPDATE SET profile = excluded.profile,
                             row_version = row_version + 1",
                        params![name, encoded],
                    )
                    .map_err(StoreError::from)?;
                if saved == 0 {
                    return Err(invalid());
                }
            } else if connection
                .execute("DELETE FROM call_number_profiles WHERE name=?1", [name])
                .map_err(StoreError::from)?
                == 0
            {
                return Err(invalid());
            }
        }
        CatalogSettingsCommand::Choose {
            choice,
            row_version,
        } => choose(connection, *choice, *row_version)?,
        CatalogSettingsCommand::MigrateKohaChoice(choice) => choose_from_koha(connection, *choice)?,
        CatalogSettingsCommand::MigrateKoha { auto_barcode } => {
            connection
                .execute(
                    "UPDATE catalog_settings SET auto_barcode = ?1, row_version = row_version + 1
                     WHERE id = 1",
                    params![auto_barcode.as_str()],
                )
                .map_err(StoreError::from)?;
        }
    }
    Ok(WriteOutput::CatalogSettings)
}

/// Saves a choice the switch read from Koha, whatever the version of the row.
fn choose_from_koha(
    connection: &rusqlite::Connection,
    choice: CatalogChoice,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let row_version = connection
        .query_row(
            "SELECT row_version FROM catalog_settings WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    choose(connection, choice, row_version)
}

/// Saves one policy choice over the version read, or empties it. The match is exhaustive, so
/// a choice added to the registry does not compile until it names its column.
fn choose(
    connection: &rusqlite::Connection,
    choice: CatalogChoice,
    row_version: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let changed = match choice {
        CatalogChoice::BinDays(period) => connection.execute(
            "UPDATE catalog_settings SET bin_days = ?1, row_version = row_version + 1
             WHERE id = 1 AND row_version = ?2",
            params![period.map(BinPeriod::days), row_version],
        ),
        CatalogChoice::BinAutoPurge(on) => connection.execute(
            "UPDATE catalog_settings SET bin_auto_purge = ?1, row_version = row_version + 1
             WHERE id = 1 AND row_version = ?2",
            params![on, row_version],
        ),
        CatalogChoice::OpacOnOrder(on) => connection.execute(
            "UPDATE catalog_settings SET opac_on_order = ?1, row_version = row_version + 1
             WHERE id = 1 AND row_version = ?2",
            params![on, row_version],
        ),
        CatalogChoice::MissedSearchDays(days) => connection.execute(
            "UPDATE catalog_settings SET missed_search_days = ?1, row_version = row_version + 1
             WHERE id = 1 AND row_version = ?2",
            params![days.map(KeptDays::get), row_version],
        ),
        CatalogChoice::HarvestItems(on) => {
            crate::harvest_items::choose(connection, on, row_version)
        }
        CatalogChoice::RecordReports(who) => connection.execute(
            "UPDATE catalog_settings SET record_reports = ?1, row_version = row_version + 1
             WHERE id = 1 AND row_version = ?2",
            params![who.as_str(), row_version],
        ),
        CatalogChoice::PageProblems(who) => connection.execute(
            "UPDATE catalog_settings SET page_problems = ?1, row_version = row_version + 1
             WHERE id = 1 AND row_version = ?2",
            params![who.as_str(), row_version],
        ),
        CatalogChoice::PopularTitles(on) => connection.execute(
            "UPDATE catalog_settings SET popular_titles = ?1, row_version = row_version + 1
             WHERE id = 1 AND row_version = ?2",
            params![on, row_version],
        ),
        CatalogChoice::NextShelf(shelf) => connection.execute(
            "UPDATE catalog_settings SET next_shelf = ?1, row_version = row_version + 1
             WHERE id = 1 AND row_version = ?2",
            params![shelf.as_text(), row_version],
        ),
        CatalogChoice::OwnSearches(on) => connection.execute(
            "UPDATE catalog_settings SET own_searches = ?1, row_version = row_version + 1
             WHERE id = 1 AND row_version = ?2",
            params![on, row_version],
        ),
    }
    .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(CommandFailed::Rejected(WriteRefusal::CatalogSettings(
            CatalogSettingsRefusal::Stale,
        )));
    }
    Ok(())
}

/// Adds the choice to list a visitor's searches, on as in a new Koha
/// (docs/specs/opac/own-searches.md, item 1).
pub(crate) fn add_own_searches(connection: &rusqlite::Connection) -> Result<(), StoreError> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('catalog_settings')
                        WHERE name = 'own_searches')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch(
            "ALTER TABLE catalog_settings ADD COLUMN own_searches INTEGER NOT NULL
                 DEFAULT 1 CHECK (own_searches IN (0, 1));",
        )?;
    }
    Ok(())
}

fn unavailable(error: &rusqlite::Error) -> CatalogSettingsError {
    CatalogSettingsError::Unavailable(error.to_string())
}

pub(crate) fn saved_profiles(
    c: &rusqlite::Connection,
) -> rusqlite::Result<std::collections::BTreeMap<String, elzevir_app::call_number::Profile>> {
    let mut query = c.prepare("SELECT name,profile FROM call_number_profiles")?;
    query
        .query_map([], |row| {
            let json: String = row.get(1)?;
            let profile = serde_json::from_str(&json).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(1, Type::Text, Box::new(e))
            })?;
            Ok((row.get(0)?, profile))
        })?
        .collect()
}

impl CatalogSettingsStore for ElzevirStore {
    fn profiles(
        &self,
    ) -> Result<
        std::collections::BTreeMap<String, elzevir_app::call_number::Profile>,
        CatalogSettingsError,
    > {
        self.readers()
            .read(saved_profiles)
            .map_err(|e| unavailable(&e))
    }

    fn author_tables(
        &self,
        file: Option<std::sync::Arc<elzevir_domain::call_number::AuthorTable>>,
    ) -> Result<elzevir_app::call_number::Tables, CatalogSettingsError> {
        self.readers()
            .read(|c| crate::author_tables::resolve(c, file))
            .map_err(|e| unavailable(&e))
    }

    fn author_table_versions(
        &self,
    ) -> Result<
        std::collections::BTreeMap<String, elzevir_app::call_number::versions::History>,
        CatalogSettingsError,
    > {
        self.readers()
            .read(crate::author_tables::versions)
            .map_err(|e| unavailable(&e))
    }

    fn author_table(
        &self,
        actor: StaffId,
        command: elzevir_app::call_number::versions::Command,
    ) -> Result<i64, CatalogSettingsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::AuthorTable(Box::new(command)))
            .map_err(|error| match error {
                SubmitError::Busy => CatalogSettingsError::Busy,
                SubmitError::Closed => CatalogSettingsError::Unavailable(error.to_string()),
            })?;
        match pending.wait() {
            Ok(WriteOutput::AuthorTable(revision)) => Ok(revision),
            Ok(_) => Err(CatalogSettingsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::AuthorTable(refusal))) => {
                Err(CatalogSettingsError::AuthorTable(refusal))
            }
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(CatalogSettingsError::Denied)
            }
            Err(failure) => Err(CatalogSettingsError::Unavailable(failure.to_string())),
        }
    }

    fn choice_changes(&self) -> Result<Vec<LoggedCatalogChoice>, CatalogSettingsError> {
        let rows: Vec<(Option<String>, Option<String>, String)> = self
            .readers()
            .read(|c| {
                c.prepare(
                    "SELECT a.at, s.login, a.command
                       FROM audit_entities e
                       JOIN audit_log a ON a.seq = e.audit_seq
                       LEFT JOIN staff_accounts s ON s.id = a.actor
                      WHERE e.entity_kind = ?1 AND e.entity_id = ?2
                        AND a.kind = 'catalog_settings.choose'
                      ORDER BY a.seq",
                )?
                .query_map(
                    params![AuditEntity::Settings.number(), CATALOG_SETTINGS],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?
                .collect()
            })
            .map_err(|error| unavailable(&error))?;
        Ok(rows
            .into_iter()
            .filter_map(|(at, actor, command)| {
                // A choice this version does not know has no line on its screen.
                match serde_json::from_str::<WriteCommand>(&command) {
                    Ok(WriteCommand::CatalogSettings(CatalogSettingsCommand::Choose {
                        choice,
                        ..
                    })) => Some(LoggedCatalogChoice { at, actor, choice }),
                    _ => None,
                }
            })
            .collect())
    }

    fn catalog_settings(&self) -> Result<CatalogSettings, CatalogSettingsError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT auto_barcode, row_version, bin_days, bin_auto_purge, opac_on_order,
                            missed_search_days, harvest_items, record_reports, popular_titles,
                            next_shelf, page_problems, own_searches
                     FROM catalog_settings WHERE id = 1",
                    [],
                    |row| {
                        let auto_barcode = match row.get::<_, Option<String>>(0)? {
                            Some(name) => Some(AutoBarcode::from_name(&name).ok_or_else(|| {
                                rusqlite::Error::InvalidColumnType(
                                    0,
                                    "auto_barcode".to_owned(),
                                    Type::Text,
                                )
                            })?),
                            None => None,
                        };
                        Ok(CatalogSettings {
                            auto_barcode,
                            row_version: row.get(1)?,
                            // The column's CHECK holds the same range.
                            bin_period: row
                                .get::<_, Option<u32>>(2)?
                                .and_then(BinPeriod::from_days),
                            bin_auto_purge: row.get(3)?,
                            opac_on_order: row.get(4)?,
                            missed_search_days: row
                                .get::<_, Option<u16>>(5)?
                                .and_then(KeptDays::new),
                            harvest_items: row.get(6)?,
                            record_reports: WhoReports::from_text(&row.get::<_, String>(7)?)
                                .unwrap_or_default(),
                            page_problems: WhoReports::from_text(&row.get::<_, String>(10)?)
                                .unwrap_or_default(),
                            popular_titles: row.get(8)?,
                            own_searches: row.get(11)?,
                            next_shelf: NextShelf::from_text(&row.get::<_, String>(9)?)
                                .unwrap_or_default(),
                        })
                    },
                )
            })
            .map_err(|error| unavailable(&error))
    }

    fn next_barcodes(
        &self,
        today: jiff::civil::Date,
        prefix: Option<&BarcodePrefix>,
    ) -> Result<Vec<NextBarcode>, CatalogSettingsError> {
        self.readers()
            .read(|c| {
                AutoBarcode::ALL
                    .into_iter()
                    .map(|format| {
                        crate::automatic_barcodes::next_free(c, format, today, prefix)
                            .map(|next| NextBarcode { format, next })
                    })
                    .collect()
            })
            .map_err(|error| unavailable(&error))
    }

    fn change(
        &self,
        actor: StaffId,
        command: CatalogSettingsCommand,
    ) -> Result<(), CatalogSettingsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::CatalogSettings(command))
            .map_err(|error| match error {
                SubmitError::Busy => CatalogSettingsError::Busy,
                SubmitError::Closed => CatalogSettingsError::Unavailable(error.to_string()),
            })?;
        match pending.wait() {
            Ok(WriteOutput::CatalogSettings) => Ok(()),
            Ok(_) => Err(CatalogSettingsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::CatalogSettings(refusal))) => {
                Err(CatalogSettingsError::Refused(refusal))
            }
            Err(failure) => Err(CatalogSettingsError::Unavailable(failure.to_string())),
        }
    }
}

/// Check registry membership and exclusivity inside the settings write transaction.
fn available(tx: &WriteTx<'_>, name: &str, key: &str) -> rusqlite::Result<bool> {
    use elzevir_app::call_number::Scope;
    let connection = tx.connection();
    let exists: bool = match Scope::parse(key) {
        None => return Ok(false),
        Some(Scope::Manual) => return Ok(true),
        Some(Scope::Library) => true,
        Some(Scope::Branch(home)) => connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM branches WHERE id = ?1)",
            [home],
            |r| r.get(0),
        )?,
        Some(Scope::Collection(home, collection)) => connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM collections WHERE branch_id = ?1 AND id = ?2)",
            params![home, collection],
            |r| r.get(0),
        )?,
    };
    if !exists {
        return Ok(false);
    }
    connection.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM call_number_profiles
         WHERE name <> ?1 AND json_extract(profile, '$.scope') = ?2)",
        params![name, key],
        |r| r.get(0),
    )
}
