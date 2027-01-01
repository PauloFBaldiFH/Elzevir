// SPDX-License-Identifier: GPL-3.0-or-later
//! The providers of the institution's sign-in, on SQLite
//! (docs/specs/operations/institutional-login.md, section 1).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::sign_in_providers::{
    ClientSecret, MAX_PROVIDERS, ProviderCommand, ProviderEntry, ProviderError, ProviderId,
    ProviderOutput, ProviderRefusal, SecretState, SignInProvider, SignInProviders,
};
use elzevir_app::staff::{Permission, StaffId};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row, named_params, params, types::Type};

use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

/// All that is kept of a provider.
const EVERYTHING: &str = "SELECT p.*, EXISTS(
        SELECT 1 FROM staff_sign_in_providers s WHERE s.provider_id = p.id) AS for_staff,
        o.find_by, o.field, o.newcomers, o.newcomer_branch, o.newcomer_category,
        o.brings_names, o.brings_email
    FROM sign_in_providers p LEFT JOIN patron_sign_in_providers o ON o.provider_id = p.id";

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

const fn refused(refusal: ProviderRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::SignInProviders(refusal))
}

/// Whoever registers a provider says who may be anybody else, so it takes both the staff
/// accounts, which the command asks for, and the system (item 2).
fn may_register(tx: &WriteTx<'_>) -> Result<(), Failed> {
    crate::ai_settings::staff_account(tx, Permission::StaffAccounts)?;
    let system: bool = tx
        .connection()
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM staff_permissions WHERE staff_id = ?1 AND permission = ?2)",
            params![tx.actor(), Permission::System.as_str()],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !system {
        return Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::System,
        )));
    }
    Ok(())
}

/// Applies a change of the providers.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &ProviderCommand) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    // Of the switch, which has no account: it goes only without one.
    if !matches!(command, ProviderCommand::BringFromKoha(_)) {
        may_register(tx)?;
    }
    let output = match command {
        ProviderCommand::BringFromKoha(entry) => return bring(tx, entry),
        ProviderCommand::Add(entry) => ProviderOutput::Saved {
            id: add(db, &checked(db, entry, None)?)?,
            row_version: 1,
        },
        ProviderCommand::Edit {
            id,
            row_version,
            entry,
        } => {
            let before = at_version(db, *id, *row_version)?;
            let entry = checked(db, entry, Some(*id))?;
            if before.entry.secret_address() != entry.secret_address() {
                // At another address, or for another client, the same number may be of
                // somebody else (item 20).
                match crate::staff_links::count(db, *id)? + crate::patron_links::count(db, *id)? {
                    0 => {}
                    linked => return Err(refused(ProviderRefusal::Linked(linked))),
                }
            }
            edit(db, &before, &entry)?
        }
        ProviderCommand::Remove { id, row_version } => {
            at_version(db, *id, *row_version)?;
            db.execute("DELETE FROM sign_in_providers WHERE id = ?1", [id.0])
                .map_err(storage)?;
            ProviderOutput::Removed
        }
        // The version stays: what is written did not change, and a page open meanwhile may
        // still save.
        ProviderCommand::Tested {
            id,
            row_version,
            at,
        } => {
            at_version(db, *id, *row_version)?;
            db.execute(
                "UPDATE sign_in_providers SET tested_at = ?2 WHERE id = ?1",
                params![id.0, at.to_string()],
            )
            .map_err(storage)?;
            ProviderOutput::Saved {
                id: *id,
                row_version: *row_version,
            }
        }
        ProviderCommand::OfferToStaff {
            id,
            row_version,
            offered,
        } => {
            let before = at_version(db, *id, *row_version)?;
            if *offered && before.tested_at.is_none() {
                return Err(refused(ProviderRefusal::NotTested));
            }
            offer_to_staff(db, *id, *offered)?
        }
        ProviderCommand::OfferToPatrons {
            id,
            row_version,
            offer,
        } => {
            let before = at_version(db, *id, *row_version)?;
            if offer.is_some() && before.tested_at.is_none() {
                return Err(refused(ProviderRefusal::NotTested));
            }
            crate::patron_links::offer(db, *id, offer.as_ref())?;
            next_version(db, *id)?
        }
    };
    Ok(WriteOutput::SignInProviders(output))
}

/// Registers a provider of a Koha, which only the switch does and nobody signed in. It comes
/// without a secret and untested, so it lets nobody in (item 46).
fn bring(tx: &WriteTx<'_>, entry: &ProviderEntry) -> Result<WriteOutput, Failed> {
    if tx.actor().is_some() {
        return Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::StaffAccounts,
        )));
    }
    let entry = ProviderEntry {
        secret: SecretState::Needed,
        ..checked(tx.connection(), entry, None)?
    };
    Ok(WriteOutput::SignInProviders(ProviderOutput::Saved {
        id: add(tx.connection(), &entry)?,
        row_version: 1,
    }))
}

fn at_version(db: &Connection, id: ProviderId, expected: i64) -> Result<SignInProvider, Failed> {
    let found = db
        .query_row(&format!("{EVERYTHING} WHERE p.id = ?1"), [id.0], provider)
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(ProviderRefusal::Gone))?;
    if found.row_version == expected {
        Ok(found)
    } else {
        Err(refused(ProviderRefusal::Stale {
            current: found.row_version,
        }))
    }
}

/// `entry` as it is kept, when its name and its client are free for `id`, or for a new one.
fn checked(
    db: &Connection,
    entry: &ProviderEntry,
    id: Option<ProviderId>,
) -> Result<ProviderEntry, Failed> {
    let entry = entry
        .clone()
        .checked()
        .map_err(|problem| refused(problem.into()))?;
    let id = id.map(|id| id.0);
    let taken = |sql: &str, values: &[&dyn rusqlite::ToSql]| -> Result<bool, Failed> {
        db.query_row(sql, values, |row| row.get(0)).map_err(storage)
    };
    let register = "SELECT id, name FROM sign_in_providers";
    if crate::names::taken(db, register, [], &entry.name, id).map_err(storage)? {
        return Err(refused(ProviderRefusal::NameTaken));
    }
    if taken(
        "SELECT EXISTS(SELECT 1 FROM sign_in_providers
                       WHERE issuer = ?1 AND client_id = ?2 AND id IS NOT ?3)",
        &[&entry.issuer, &entry.client_id, &id],
    )? {
        return Err(refused(ProviderRefusal::ClientTaken));
    }
    Ok(entry)
}

fn secret_file(entry: &ProviderEntry) -> Option<&str> {
    match &entry.secret {
        SecretState::Kept(name) => Some(name),
        SecretState::Needed => None,
    }
}

fn add(db: &Connection, entry: &ProviderEntry) -> Result<ProviderId, Failed> {
    let kept: i64 = db
        .query_row("SELECT count(*) FROM sign_in_providers", [], |row| {
            row.get(0)
        })
        .map_err(storage)?;
    if usize::try_from(kept).is_ok_and(|kept| kept >= MAX_PROVIDERS) {
        return Err(refused(ProviderRefusal::Full));
    }
    db.query_row(
        "INSERT INTO sign_in_providers
             (name, issuer, client_id, domains, own_network, secret_file)
         VALUES (:name, :issuer, :client, :domains, :own_network, :secret)
         RETURNING id",
        named_params! {
            ":name": entry.name,
            ":issuer": entry.issuer,
            ":client": entry.client_id,
            ":domains": entry.domains.join(" "),
            ":own_network": entry.own_network,
            ":secret": secret_file(entry),
        },
        |row| row.get(0).map(ProviderId),
    )
    .map_err(storage)
}

fn edit(
    db: &Connection,
    before: &SignInProvider,
    entry: &ProviderEntry,
) -> Result<ProviderOutput, Failed> {
    // A test says nothing about a provider that proves people in another way (item 12).
    let still_tested = before.entry.proves_as(entry);
    let row_version = db
        .query_row(
            "UPDATE sign_in_providers SET row_version = row_version + 1, name = :name,
                 issuer = :issuer, client_id = :client, domains = :domains,
                 own_network = :own_network, secret_file = :secret,
                 tested_at = CASE WHEN :still_tested THEN tested_at END
             WHERE id = :id RETURNING row_version",
            named_params! {
                ":id": before.id.0,
                ":name": entry.name,
                ":issuer": entry.issuer,
                ":client": entry.client_id,
                ":domains": entry.domains.join(" "),
                ":own_network": entry.own_network,
                ":secret": secret_file(entry),
                ":still_tested": still_tested,
            },
            |row| row.get(0),
        )
        .map_err(storage)?;
    Ok(ProviderOutput::Saved {
        id: before.id,
        row_version,
    })
}

fn offer_to_staff(
    db: &Connection,
    id: ProviderId,
    offered: bool,
) -> Result<ProviderOutput, Failed> {
    let sql = if offered {
        "INSERT OR IGNORE INTO staff_sign_in_providers (provider_id) VALUES (?1)"
    } else {
        "DELETE FROM staff_sign_in_providers WHERE provider_id = ?1"
    };
    db.execute(sql, [id.0]).map_err(storage)?;
    next_version(db, id)
}

/// Counts a change of whom the provider is offered to.
fn next_version(db: &Connection, id: ProviderId) -> Result<ProviderOutput, Failed> {
    let row_version = db
        .query_row(
            "UPDATE sign_in_providers SET row_version = row_version + 1
             WHERE id = ?1 RETURNING row_version",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    Ok(ProviderOutput::Saved { id, row_version })
}

fn provider(row: &Row<'_>) -> rusqlite::Result<SignInProvider> {
    let domains: String = row.get("domains")?;
    let tested_at: Option<String> = row.get("tested_at")?;
    let tested_at = tested_at
        .map(|at| at.parse::<Timestamp>())
        .transpose()
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, error.into()))?;
    Ok(SignInProvider {
        id: ProviderId(row.get("id")?),
        row_version: row.get("row_version")?,
        entry: ProviderEntry {
            name: row.get("name")?,
            issuer: row.get("issuer")?,
            client_id: row.get("client_id")?,
            domains: domains.split_whitespace().map(str::to_owned).collect(),
            own_network: row.get("own_network")?,
            secret: row
                .get::<_, Option<String>>("secret_file")?
                .map_or(SecretState::Needed, SecretState::Kept),
        },
        tested_at,
        for_staff: row.get("for_staff")?,
        for_patrons: crate::patron_links::offer_of(row)?,
    })
}

/// The register alone. The secrets are in files, which the program keeps over it.
impl SignInProviders for ElzevirStore {
    fn providers(&self) -> Result<Vec<SignInProvider>, ProviderError> {
        self.readers()
            .read(|db| {
                db.prepare_cached(&format!("{EVERYTHING} ORDER BY p.name COLLATE NAMES, p.id"))?
                    .query_map([], provider)?
                    .collect()
            })
            .map_err(|_: rusqlite::Error| ProviderError::Unavailable)
    }

    fn change_provider(
        &self,
        staff: Option<StaffId>,
        command: ProviderCommand,
        _secret: Option<&ClientSecret>,
    ) -> Result<ProviderOutput, ProviderError> {
        let command = WriteCommand::SignInProviders(command);
        let pending = match staff {
            Some(staff) => self.submit_as(staff.0, command),
            None => self.submit(command),
        }
        .map_err(|_| ProviderError::Unavailable)?;
        match pending.wait() {
            Ok(WriteOutput::SignInProviders(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::SignInProviders(refusal))) => {
                Err(refusal.into())
            }
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(ProviderError::Denied)
            }
            _ => Err(ProviderError::Unavailable),
        }
    }

    fn secret(&self, _provider: &SignInProvider) -> Option<ClientSecret> {
        None
    }
}
