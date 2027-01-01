// SPDX-License-Identifier: GPL-3.0-or-later
//! Which person of the institution's sign-in is which staff account, on SQLite
//! (docs/specs/operations/institutional-login.md, section 4).

use elzevir_app::circulation_settings::Impact;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::sign_in_providers::{
    AccountLinks, AccountProvider, InvitationDigest, LinkCommand, LinkError, LinkRefusal, LinkedBy,
    NamedProvider, ProviderError, ProviderId, StaffLinks,
};
use elzevir_app::staff::{Permission, StaffAccount, StaffDirectory, StaffId};
use elzevir_app::staff_profiles::ProfileRefusal;
use elzevir_domain::staff_policy::StaffPolicy;
use jiff::Timestamp;
use rusqlite::{Connection, ErrorCode, OptionalExtension, params, types::Type};

use crate::staff_delegation::guard_account;
use crate::staff_profiles::{Standing, guards_account, standing};
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

const fn refused(refusal: LinkRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::StaffLinks(refusal))
}

/// Applies a change of the links. The account that links or undoes its own is the one that
/// sends the command; any other takes the permission the command asks for.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &LinkCommand) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    match command {
        LinkCommand::Invite {
            staff,
            digest,
            until,
        } => {
            guard(tx, *staff)?;
            enabled(db, *staff)?;
            db.execute(
                "INSERT INTO staff_link_invitations (staff_id, digest, until) VALUES (?1, ?2, ?3)
                 ON CONFLICT (staff_id) DO UPDATE SET digest = excluded.digest,
                                                      until = excluded.until",
                params![staff.0, digest.as_str(), until.to_string()],
            )
            .map_err(storage)?;
        }
        LinkCommand::TakeBack(staff) => {
            guard(tx, *staff)?;
            take_invitation_back(db, *staff)?;
        }
        LinkCommand::Link {
            staff,
            provider,
            subject,
            by,
            at,
        } => {
            own(tx, *staff)?;
            enabled(db, *staff)?;
            if let LinkedBy::Invitation(digest) = by
                && invited(db, digest, *at)
                    .map_err(storage)?
                    .is_none_or(|(invited, _)| invited != *staff)
            {
                return Err(refused(LinkRefusal::InvitationEnded));
            }
            link(db, *staff, provider, subject, *at)?;
            // Whoever linked the account needs no invitation any more.
            take_invitation_back(db, *staff)?;
        }
        LinkCommand::Unlink { staff, provider } => {
            guard(tx, *staff)?;
            unlink(db, *staff, provider)?;
        }
        LinkCommand::UnlinkOwn { staff, provider } => {
            own(tx, *staff)?;
            let only = instead_of_password(db, *staff).map_err(storage)?;
            if only == [provider.id] {
                return Err(refused(LinkRefusal::OnlyWay));
            }
            unlink(db, *staff, provider)?;
        }
    }
    Ok(WriteOutput::StaffLinks)
}

/// Refuses who may not change an account that administers the system, or that is beyond the
/// branches and the permissions of who asks (item 18): whoever has an invitation of it enters
/// by it.
fn guard(tx: &WriteTx<'_>, staff: StaffId) -> Result<(), Failed> {
    if guards_account(tx, staff)? {
        return Err(refused(LinkRefusal::SystemProtected));
    }
    guard_account(tx, staff).map_err(|failed| match failed {
        CommandFailed::Rejected(WriteRefusal::Profile(ProfileRefusal::BeyondReach)) => {
            refused(LinkRefusal::BeyondReach)
        }
        CommandFailed::Rejected(WriteRefusal::Profile(ProfileRefusal::BeyondOwn(missing))) => {
            refused(LinkRefusal::BeyondOwn(missing))
        }
        other => other,
    })
}

/// Refuses a command about an account that is not the one that sends it.
fn own(tx: &WriteTx<'_>, staff: StaffId) -> Result<(), Failed> {
    if tx.actor() == Some(staff.0) {
        return Ok(());
    }
    Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
        Permission::StaffAccounts,
    )))
}

fn enabled(db: &Connection, staff: StaffId) -> Result<(), Failed> {
    match standing(db, staff.0)? {
        Standing::Active(_) => Ok(()),
        Standing::NoAccount | Standing::Disabled => Err(refused(LinkRefusal::NoAccount)),
    }
}

/// Ends the invitation of `staff`, when it has one.
pub(crate) fn take_invitation_back(db: &Connection, staff: StaffId) -> Result<(), Failed> {
    db.execute(
        "DELETE FROM staff_link_invitations WHERE staff_id = ?1",
        [staff.0],
    )
    .map_err(storage)?;
    Ok(())
}

/// The providers `staff` enters by instead of its password (item 33). An emergency account
/// keeps its password, and so does everybody while no account is a way in: what came from
/// Koha, or a restored copy, may have the choice without one.
fn instead_of_password(db: &Connection, staff: StaffId) -> rusqlite::Result<Vec<ProviderId>> {
    let only = StaffPolicy::resolve(&crate::policy::staff_row(db)?)
        .staff_by_institution_only()
        .value;
    if !only || !crate::staff_accounts::a_way_in(db, None)? {
        return Ok(Vec::new());
    }
    db.prepare_cached(
        "SELECT p.id FROM staff_sign_in_links l
         JOIN staff_sign_in_providers s ON s.provider_id = l.provider_id
         JOIN sign_in_providers p ON p.id = l.provider_id
         WHERE l.staff_id = ?1 AND p.tested_at IS NOT NULL AND p.secret_file IS NOT NULL
           AND l.staff_id NOT IN (SELECT staff_id FROM emergency_staff)
         ORDER BY p.id",
    )?
    .query_map([staff.0], |row| row.get(0).map(ProviderId))?
    .collect()
}

/// How many linked accounts have a password that stops opening when nothing but the
/// institution's sign-in is accepted (item 33).
pub(crate) fn passwords_that_end(db: &Connection) -> rusqlite::Result<Impact> {
    let passwords: i64 = db.query_row(
        "SELECT count(*) FROM staff_accounts a
         WHERE a.password_hash <> ''
           AND a.id NOT IN (SELECT staff_id FROM emergency_staff)
           AND a.id IN (SELECT l.staff_id FROM staff_sign_in_links l
                        JOIN staff_sign_in_providers s ON s.provider_id = l.provider_id
                        JOIN sign_in_providers p ON p.id = l.provider_id
                        WHERE p.tested_at IS NOT NULL AND p.secret_file IS NOT NULL)",
        [],
        |row| row.get(0),
    )?;
    Ok(Impact::PasswordsNoLongerOpen {
        passwords: passwords.unsigned_abs(),
    })
}

/// How many accounts are linked at `provider`.
pub(crate) fn count(db: &Connection, provider: ProviderId) -> Result<u32, Failed> {
    linked_accounts(db, provider).map_err(storage)
}

fn linked_accounts(db: &Connection, provider: ProviderId) -> rusqlite::Result<u32> {
    db.query_row(
        "SELECT count(*) FROM staff_sign_in_links WHERE provider_id = ?1",
        [provider.0],
        |row| row.get(0),
    )
}

fn invited(
    db: &Connection,
    digest: &InvitationDigest,
    now: Timestamp,
) -> rusqlite::Result<Option<(StaffId, String)>> {
    let found = db
        .query_row(
            "SELECT i.staff_id, a.login, i.until FROM staff_link_invitations i
             JOIN staff_accounts a ON a.id = i.staff_id
             WHERE i.digest = ?1
               AND i.staff_id NOT IN (SELECT staff_id FROM disabled_staff)",
            [digest.as_str()],
            |row| {
                Ok((
                    StaffId(row.get(0)?),
                    row.get(1)?,
                    moment(&row.get::<_, String>(2)?)?,
                ))
            },
        )
        .optional()?;
    Ok(found
        .filter(|(.., until)| now < *until)
        .map(|(staff, login, _)| (staff, login)))
}

/// A moment as it is stored.
pub(crate) fn moment(text: &str) -> rusqlite::Result<Timestamp> {
    text.parse().map_err(|error: jiff::Error| {
        rusqlite::Error::FromSqlConversionFailure(0, Type::Text, error.into())
    })
}

fn link(
    db: &Connection,
    staff: StaffId,
    provider: &NamedProvider,
    subject: &str,
    at: Timestamp,
) -> Result<(), Failed> {
    let offered: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sign_in_providers p
                           JOIN staff_sign_in_providers s ON s.provider_id = p.id
                           WHERE p.id = ?1 AND p.name = ?2 AND p.tested_at IS NOT NULL)",
            params![provider.id.0, provider.name],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !offered {
        return Err(refused(LinkRefusal::ProviderChanged));
    }
    let of: Option<i64> = db
        .query_row(
            "SELECT staff_id FROM staff_sign_in_links WHERE provider_id = ?1 AND subject = ?2",
            params![provider.id.0, subject],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    if of.is_some_and(|of| of != staff.0) {
        return Err(refused(LinkRefusal::PersonTaken));
    }
    if of.is_some() {
        return Ok(());
    }
    let kept = db.execute(
        "INSERT INTO staff_sign_in_links (provider_id, subject, staff_id, linked_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![provider.id.0, subject, staff.0, at.to_string()],
    );
    match kept {
        Ok(_) => Ok(()),
        Err(rusqlite::Error::SqliteFailure(error, _))
            if error.code == ErrorCode::ConstraintViolation =>
        {
            Err(refused(LinkRefusal::AccountTaken))
        }
        Err(error) => Err(storage(error)),
    }
}

/// Undoes a link. One that is gone already is as was asked.
fn unlink(db: &Connection, staff: StaffId, provider: &NamedProvider) -> Result<(), Failed> {
    let named: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sign_in_providers WHERE id = ?1 AND name = ?2)",
            params![provider.id.0, provider.name],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !named {
        return Err(refused(LinkRefusal::ProviderChanged));
    }
    db.execute(
        "DELETE FROM staff_sign_in_links WHERE provider_id = ?1 AND staff_id = ?2",
        params![provider.id.0, staff.0],
    )
    .map_err(storage)?;
    Ok(())
}

fn read_links(db: &Connection, staff: StaffId, now: Timestamp) -> rusqlite::Result<AccountLinks> {
    let providers = db
        .prepare_cached(
            "SELECT p.id, p.name, l.linked_at,
                    s.provider_id IS NOT NULL AND p.tested_at IS NOT NULL
                        AND p.secret_file IS NOT NULL
             FROM sign_in_providers p
             LEFT JOIN staff_sign_in_providers s ON s.provider_id = p.id
             LEFT JOIN staff_sign_in_links l ON l.provider_id = p.id AND l.staff_id = ?1
             ORDER BY p.name COLLATE NAMES, p.id",
        )?
        .query_map([staff.0], |row| {
            Ok(AccountProvider {
                provider: NamedProvider {
                    id: ProviderId(row.get(0)?),
                    name: row.get(1)?,
                },
                linked_at: row
                    .get::<_, Option<String>>(2)?
                    .as_deref()
                    .map(moment)
                    .transpose()?,
                offered: row.get(3)?,
            })
        })?
        .filter(|one| {
            one.as_ref()
                .map_or(true, |one| one.offered || one.linked_at.is_some())
        })
        .collect::<rusqlite::Result<_>>()?;
    let until = db
        .query_row(
            "SELECT until FROM staff_link_invitations WHERE staff_id = ?1",
            [staff.0],
            |row| moment(&row.get::<_, String>(0)?),
        )
        .optional()?;
    Ok(AccountLinks {
        providers,
        invited_until: until.filter(|until| now < *until),
    })
}

impl StaffLinks for ElzevirStore {
    fn linked(
        &self,
        provider: ProviderId,
        subject: &str,
    ) -> Result<Option<StaffAccount>, ProviderError> {
        let login: Option<String> = self
            .readers()
            .read(|db| {
                db.query_row(
                    "SELECT a.login FROM staff_sign_in_links l
                     JOIN staff_accounts a ON a.id = l.staff_id
                     WHERE l.provider_id = ?1 AND l.subject = ?2",
                    params![provider.0, subject],
                    |row| row.get(0),
                )
                .optional()
            })
            .map_err(|_: rusqlite::Error| ProviderError::Unavailable)?;
        login.map_or(Ok(None), |login| {
            self.by_login(&login)
                .map_err(|_| ProviderError::Unavailable)
        })
    }

    fn of_account(&self, staff: StaffId, now: Timestamp) -> Result<AccountLinks, ProviderError> {
        self.readers()
            .read(|db| read_links(db, staff, now))
            .map_err(|_: rusqlite::Error| ProviderError::Unavailable)
    }

    fn invited(
        &self,
        digest: &InvitationDigest,
        now: Timestamp,
    ) -> Result<Option<(StaffId, String)>, ProviderError> {
        self.readers()
            .read(|db| invited(db, digest, now))
            .map_err(|_: rusqlite::Error| ProviderError::Unavailable)
    }

    fn linked_at(&self, provider: ProviderId) -> Result<u32, ProviderError> {
        self.readers()
            .read(|db| linked_accounts(db, provider))
            .map_err(|_: rusqlite::Error| ProviderError::Unavailable)
    }

    fn instead_of_password(&self, staff: StaffId) -> Result<Vec<ProviderId>, ProviderError> {
        self.readers()
            .read(|db| instead_of_password(db, staff))
            .map_err(|_: rusqlite::Error| ProviderError::Unavailable)
    }

    fn change_link(&self, staff: StaffId, command: LinkCommand) -> Result<(), LinkError> {
        let command = WriteCommand::Staff(StaffCommand::Link(command));
        let pending = self
            .submit_as(staff.0, command)
            .map_err(|_| LinkError::Unavailable)?;
        match pending.wait() {
            Ok(_) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::StaffLinks(refusal))) => Err(refusal.into()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => Err(LinkError::Denied),
            Err(_) => Err(LinkError::Unavailable),
        }
    }
}
