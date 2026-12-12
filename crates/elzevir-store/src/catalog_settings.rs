// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalog settings on SQLite (docs/specs/catalog/automatic-barcodes.md, items 16 to
//! 20): one row of `catalog_settings`, written through the writer.

use elzevir_app::catalog_settings::{
    CatalogSettings, CatalogSettingsCommand, CatalogSettingsError, CatalogSettingsRefusal,
    CatalogSettingsStore, NextBarcode,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::StaffId;
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::barcode_format::BarcodePrefix;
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

fn unavailable(error: &rusqlite::Error) -> CatalogSettingsError {
    CatalogSettingsError::Unavailable(error.to_string())
}

impl CatalogSettingsStore for ElzevirStore {
    fn catalog_settings(&self) -> Result<CatalogSettings, CatalogSettingsError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT auto_barcode, row_version FROM catalog_settings WHERE id = 1",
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
