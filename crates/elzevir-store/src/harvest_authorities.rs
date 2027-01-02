// SPDX-License-Identifier: GPL-3.0-or-later
//! What is here of the authorities a harvest brings
//! (docs/specs/catalog/oai-harvesting.md, section 5).

use std::num::NonZeroUsize;
use std::path::Path;

use elzevir_app::import::authority::{ControlKey, Unit};
use elzevir_app::import::harvest::authorities::{KnownAuthorities, Standing};
use elzevir_domain::catalog::SubjectKind;
use rusqlite::{OptionalExtension, params};

use crate::authority_import::projection;
use crate::{ElzevirStore, ReadPool, StoreError};

impl KnownAuthorities for ReadPool {
    fn standing(&self, origin: &str, unit: &Unit) -> Result<(Standing, String), String> {
        let said = projection(unit)?;
        let Some(key) = &unit.key else {
            return Ok((Standing::New, said));
        };
        let before: Option<String> = self
            .read(|c| {
                c.prepare_cached(
                    "SELECT projection FROM authority_record_keys
                     WHERE origin = ?1 AND agency = ?2 AND external_id = ?3",
                )?
                .query_row(params![origin, key.agency, key.number], |row| row.get(0))
                .optional()
            })
            .map_err(|error| error.to_string())?;
        // An authority edited here is still the one that came: the edit is of the library.
        let standing = match before {
            None => Standing::New,
            Some(before) if before == said => Standing::Same,
            Some(_) => Standing::Changed,
        };
        Ok((standing, said))
    }

    fn kind(&self, origin: &str, key: &ControlKey) -> Result<Option<SubjectKind>, String> {
        let code: Option<i64> = self
            .read(|c| {
                c.prepare_cached(
                    "SELECT s.kind FROM authority_record_keys k
                     JOIN authority_nodes n ON n.id = k.node JOIN subjects s ON s.id = n.subject_id
                     WHERE k.origin = ?1 AND k.agency = ?2 AND k.external_id = ?3",
                )?
                .query_row(params![origin, key.agency, key.number], |row| row.get(0))
                .optional()
            })
            .map_err(|error| error.to_string())?;
        Ok(code
            .and_then(|code| u8::try_from(code).ok())
            .and_then(SubjectKind::from_code))
    }
}

impl KnownAuthorities for ElzevirStore {
    fn standing(&self, origin: &str, unit: &Unit) -> Result<(Standing, String), String> {
        self.readers().standing(origin, unit)
    }

    fn kind(&self, origin: &str, key: &ControlKey) -> Result<Option<SubjectKind>, String> {
        self.readers().kind(origin, key)
    }
}

/// What an institution keeps of the authorities, read while no server is needed. An
/// institution without a database yet keeps none.
pub struct AuthoritiesKept(Option<ReadPool>);

impl AuthoritiesKept {
    /// Opens the database at `path` to read, when there is one.
    ///
    /// # Errors
    ///
    /// When the database cannot be opened.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let there = path
            .try_exists()
            .map_err(|error| StoreError::Sqlite(format!("cannot open the database: {error}")))?;
        let pool = there
            .then(|| ReadPool::open(path, NonZeroUsize::MIN))
            .transpose()?;
        Ok(Self(pool))
    }
}

impl KnownAuthorities for AuthoritiesKept {
    fn standing(&self, origin: &str, unit: &Unit) -> Result<(Standing, String), String> {
        match &self.0 {
            Some(pool) => pool.standing(origin, unit),
            None => Ok((Standing::New, projection(unit)?)),
        }
    }

    fn kind(&self, origin: &str, key: &ControlKey) -> Result<Option<SubjectKind>, String> {
        self.0
            .as_ref()
            .map_or(Ok(None), |pool| pool.kind(origin, key))
    }
}
