// SPDX-License-Identifier: GPL-3.0-or-later
//! Which modules the library switched on or off, on SQLite
//! (docs/specs/operations/modules.md, items 21 to 28).

use std::sync::PoisonError;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::modules::{
    CashUse, CourseUse, ModuleCommand, ModuleError, ModuleRefusal, ModuleSettings, ModuleState,
    ModuleSwitches, ModuleUse, OfflineUse, RepositoryUse,
};
use elzevir_app::staff::StaffId;
use elzevir_data::module::{MODULES, Module};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

/// Sets `switches` as the database says.
pub(crate) fn load(connection: &Connection, switches: &ModuleSwitches) -> rusqlite::Result<()> {
    for state in read(connection)? {
        switches.set(state.module, state.on);
    }
    Ok(())
}

fn read(connection: &Connection) -> rusqlite::Result<Vec<ModuleState>> {
    MODULES
        .iter()
        .map(|info| {
            let kept = connection
                .prepare_cached("SELECT is_on, row_version FROM module_settings WHERE module = ?1")?
                .query_row([info.key], |row| Ok((row.get(0)?, row.get(1)?)))
                .optional()?;
            let (on, row_version) = kept.unwrap_or((info.starts_on, 0));
            Ok(ModuleState {
                module: info.module,
                on,
                row_version,
            })
        })
        .collect()
}

/// What is open in `module` and keeps it from being turned off.
fn still_open(connection: &Connection, module: Module) -> rusqlite::Result<Option<ModuleRefusal>> {
    let (open, refusal): (_, fn(_) -> _) = match module {
        Module::InterlibraryLoan => (
            crate::interlibrary::in_use(connection)?.open,
            ModuleRefusal::OpenRequests,
        ),
        Module::Recalls => (
            crate::recalls::count(connection)?,
            ModuleRefusal::OpenRecalls,
        ),
        Module::Bookings => (
            crate::bookings::count(connection)?,
            ModuleRefusal::OpenBookings,
        ),
        Module::Edi => (
            crate::edi::waiting(connection)?,
            ModuleRefusal::WaitingMessages,
        ),
        Module::HomeDelivery => (
            crate::home_delivery::in_service(connection)?,
            ModuleRefusal::PatronsAtHome,
        ),
        Module::ArticleCopies => (
            crate::interlibrary::open_copies(connection)?,
            ModuleRefusal::OpenCopies,
        ),
        Module::Offline
        | Module::Cash
        | Module::CourseReserves
        | Module::SelfService
        | Module::Sales
        | Module::Rotation
        | Module::ElectronicResources
        | Module::StaffApi
        | Module::AcademicDeposits
        | Module::Repository => return Ok(None),
    };
    Ok((open > 0).then(|| refusal(open)))
}

/// Applies a change of a module.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &ModuleCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let ModuleCommand::Switch {
        module,
        on,
        row_version,
    } = *command;
    let connection = tx.connection();
    let refused = |refusal| Err(CommandFailed::Rejected(WriteRefusal::Modules(refusal)));
    let states = read(connection).map_err(StoreError::from)?;
    let kept = states.iter().find(|state| state.module == module);
    let is_on = |other| (states.iter()).any(|state| state.module == other && state.on);
    if kept.is_none_or(|kept| kept.row_version != row_version) {
        return refused(ModuleRefusal::Stale);
    }
    if kept.is_some_and(|kept| kept.on == on) {
        return refused(ModuleRefusal::Already { on });
    }
    if module == Module::Offline && !on {
        let kept = offline(connection).map_err(StoreError::from)?;
        if kept.waiting + kept.received > 0 {
            return refused(ModuleRefusal::OfflineLines {
                waiting: kept.waiting,
                received: kept.received,
            });
        }
    }
    if module == Module::Cash && !on {
        let kept = cash(connection).map_err(StoreError::from)?;
        if kept.open + kept.waiting > 0 {
            return refused(ModuleRefusal::CashSessions {
                open: kept.open,
                waiting: kept.waiting,
            });
        }
    }
    if module == Module::CourseReserves && !on {
        let in_force = crate::courses::in_force(connection, tx.at()?.date());
        let in_force = in_force.map_err(StoreError::from)?;
        if in_force > 0 {
            return refused(ModuleRefusal::CourseRules(in_force));
        }
    }
    if !on && let Some(refusal) = still_open(connection, module).map_err(StoreError::from)? {
        return refused(refusal);
    }
    if module == Module::Sales && on && !is_on(Module::Cash) {
        return refused(ModuleRefusal::SalesNeedCash);
    }
    if module == Module::Cash && !on && is_on(Module::Sales) {
        return refused(ModuleRefusal::CashHoldsSales);
    }
    let write = || {
        connection.execute(
            "INSERT INTO module_settings (module, is_on, row_version) VALUES (?1, ?2, 1)
             ON CONFLICT (module) DO UPDATE
             SET is_on = excluded.is_on, row_version = row_version + 1",
            params![module.info().key, on],
        )
    };
    match module {
        Module::Offline
        | Module::Cash
        | Module::CourseReserves
        | Module::InterlibraryLoan
        | Module::Recalls
        | Module::Bookings
        | Module::SelfService
        | Module::Sales
        | Module::Rotation
        | Module::Edi
        | Module::HomeDelivery
        | Module::ArticleCopies
        | Module::StaffApi
        | Module::AcademicDeposits => write(),
        // What the search says can be read online follows the module (item 41).
        Module::ElectronicResources => {
            write().and_then(|_| crate::online_collection::tell_all(connection))
        }
        Module::Repository => {
            crate::opac_rules::with_records_turned(connection, write)?;
            // The harvesters read again the records whose deposit comes or goes (item 28).
            connection.execute(
                "UPDATE instance_datestamps SET changed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
                 WHERE instance_id IN (
                     SELECT instance_id FROM repo_deposits WHERE state = 'published')",
                [],
            )
        }
    }
    .map_err(StoreError::from)?;
    Ok(WriteOutput::Modules)
}

/// A `count(*)`, never negative.
fn counted(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<u64> {
    row.get::<_, i64>(column)
        .map(|count| u64::try_from(count).unwrap_or(0))
}

/// What the library keeps in its repository. The records that the portal shows only for
/// their deposit are the ones the view hides with the repository off and shows with it on,
/// so the preview cannot say other than what switching does.
fn repository(connection: &Connection) -> rusqlite::Result<RepositoryUse> {
    let view = crate::opac_rules::view(connection, "opac_hidden_instances")?;
    let hidden = |on: bool| -> rusqlite::Result<u64> {
        connection.query_row(
            &format!(
                "WITH module_settings (module, is_on) AS (SELECT 'repository', ?1),
                 opac_hidden_items (id) AS MATERIALIZED (
                     SELECT id FROM main.opac_hidden_items)
                 SELECT count(*) FROM ({view})"
            ),
            [on],
            |row| counted(row, 0),
        )
    };
    let only_for_deposit = hidden(false)?.saturating_sub(hidden(true)?);
    connection.query_row(
        "SELECT (SELECT count(*) FROM repo_deposits WHERE state = 'published'),
                (SELECT count(*) FROM repo_deposits WHERE state = 'draft'),
                (SELECT count(*) FROM repo_files)",
        [],
        |row| {
            Ok(RepositoryUse {
                published: counted(row, 0)?,
                drafts: counted(row, 1)?,
                files: counted(row, 2)?,
                only_for_deposit,
            })
        },
    )
}

/// What the library keeps of its offline desks.
fn offline(connection: &Connection) -> rusqlite::Result<OfflineUse> {
    connection.query_row(
        "SELECT (SELECT count(*) FROM offline_files),
                (SELECT count(*) FROM offline_lines WHERE state = 'waiting'),
                (SELECT count(*) FROM offline_lines WHERE state = 'received')",
        [],
        |row| {
            Ok(OfflineUse {
                files: counted(row, 0)?,
                waiting: counted(row, 1)?,
                received: counted(row, 2)?,
            })
        },
    )
}

/// What the library keeps of its cash registers.
fn cash(connection: &Connection) -> rusqlite::Result<CashUse> {
    connection.query_row(
        "SELECT (SELECT count(*) FROM cash_registers WHERE is_archived = 0),
                (SELECT count(*) FROM cash_sessions WHERE state = 'open'),
                (SELECT count(*) FROM cash_sessions WHERE state = 'counted')",
        [],
        |row| {
            Ok(CashUse {
                registers: counted(row, 0)?,
                open: counted(row, 1)?,
                waiting: counted(row, 2)?,
            })
        },
    )
}

/// What the library keeps of its courses.
fn courses(connection: &Connection, today: Date) -> rusqlite::Result<CourseUse> {
    Ok(CourseUse {
        courses: connection.query_row("SELECT count(*) FROM courses", [], |row| counted(row, 0))?,
        in_force: crate::courses::in_force(connection, today)?,
    })
}

fn unavailable(error: &rusqlite::Error) -> ModuleError {
    ModuleError::Unavailable(error.to_string())
}

impl ModuleSettings for ElzevirStore {
    fn modules(&self) -> Result<Vec<ModuleState>, ModuleError> {
        self.readers().read(read).map_err(|e| unavailable(&e))
    }

    fn use_of(&self, module: Module, today: Date) -> Result<ModuleUse, ModuleError> {
        self.readers()
            .read(|connection| match module {
                Module::Repository => repository(connection).map(ModuleUse::Repository),
                Module::Offline => offline(connection).map(ModuleUse::Offline),
                Module::Cash => cash(connection).map(ModuleUse::Cash),
                Module::CourseReserves => courses(connection, today).map(ModuleUse::Courses),
                Module::Recalls => crate::recalls::count(connection).map(ModuleUse::Recalls),
                Module::Bookings => crate::bookings::count(connection).map(ModuleUse::Bookings),
                Module::Sales => crate::sales::in_use(connection).map(ModuleUse::Sales),
                Module::Rotation => crate::rotations::in_use(connection).map(ModuleUse::Rotation),
                Module::Edi => crate::edi::waiting(connection).map(ModuleUse::Edi),
                Module::HomeDelivery => {
                    crate::home_delivery::in_service(connection).map(ModuleUse::HomeDelivery)
                }
                Module::ArticleCopies => {
                    crate::interlibrary::open_copies(connection).map(ModuleUse::ArticleCopies)
                }
                Module::SelfService => {
                    crate::self_service::in_use(connection).map(ModuleUse::SelfService)
                }
                Module::InterlibraryLoan => {
                    crate::interlibrary::in_use(connection).map(ModuleUse::Interlibrary)
                }
                Module::ElectronicResources => {
                    crate::online_collection::in_use(connection).map(ModuleUse::ElectronicResources)
                }
                Module::StaffApi => {
                    crate::system_accounts::in_use(connection, today).map(ModuleUse::StaffApi)
                }
                Module::AcademicDeposits => {
                    let repository = self.module_switches().is_on(Module::Repository);
                    crate::submissions::in_use(connection, repository)
                        .map(ModuleUse::AcademicDeposits)
                }
            })
            .map_err(|e| unavailable(&e))
    }

    fn change_module(&self, actor: StaffId, command: ModuleCommand) -> Result<(), ModuleError> {
        // One at a time from the queue to the switches in memory, so that the last one
        // committed is the last one they are set to.
        let _turn = self
            .switching
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let ModuleCommand::Switch { module, on, .. } = command;
        let pending = self
            .submit_as(actor.0, WriteCommand::Modules(command))
            .map_err(|error| match error {
                SubmitError::Busy => ModuleError::Busy,
                SubmitError::Closed => ModuleError::Unavailable(error.to_string()),
            })?;
        match pending.wait() {
            // Only what is committed changes what pages and commands ask.
            Ok(_) => {
                self.module_switches().set(module, on);
                Ok(())
            }
            Err(CommandFailed::Rejected(WriteRefusal::Modules(refusal))) => Err(refusal.into()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => Err(ModuleError::Denied),
            Err(failure) => Err(ModuleError::Unavailable(failure.to_string())),
        }
    }
}
