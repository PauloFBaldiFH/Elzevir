// SPDX-License-Identifier: GPL-3.0-or-later
//! Which person of the institution's sign-in is which patron, on SQLite
//! (docs/specs/operations/institutional-login.md, section 5).

use elzevir_app::circulation_settings::Impact;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_account::PatronIdentity;
use elzevir_app::patrons::{PatronCommand, PatronOutput};
use elzevir_app::sign_in_providers::{
    Arrival, FindBy, NamedProvider, PatronLink, PatronLinkCommand, PatronLinkError,
    PatronLinkRefusal, PatronLinks, PatronOffer, ProviderError, ProviderId, ProviderProblem,
    ProviderRefusal,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::staff_links::moment;
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

const fn refused(refusal: PatronLinkRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::PatronLinks(refusal))
}

/// Applies a change of the links.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &PatronLinkCommand) -> Result<PatronOutput, Failed> {
    let db = tx.connection();
    let patron = match command {
        PatronLinkCommand::Link(arrival) => link(db, arrival)?,
        PatronLinkCommand::Unlink { patron, provider } => {
            // The name goes to the History, so it is the one the provider has.
            if name_of(db, provider.id)?.as_deref() != Some(&provider.name) {
                return Err(refused(PatronLinkRefusal::ProviderChanged));
            }
            // Without an account that asks for it, it is the patron who does.
            if tx.actor().is_none()
                && instead_of_password(db, *patron).map_err(storage)? == [provider.id]
            {
                return Err(refused(PatronLinkRefusal::OnlyWay));
            }
            db.execute(
                "DELETE FROM patron_sign_in_links WHERE provider_id = ?1 AND patron_id = ?2",
                params![provider.id.0, patron.0],
            )
            .map_err(storage)?;
            *patron
        }
    };
    Ok(PatronOutput::SignInLink(patron))
}

fn name_of(db: &Connection, provider: ProviderId) -> Result<Option<String>, Failed> {
    db.query_row(
        "SELECT name FROM sign_in_providers WHERE id = ?1",
        [provider.0],
        |row| row.get(0),
    )
    .optional()
    .map_err(storage)
}

/// Links the only patron of `arrival`, who is linked to nobody else there (item 27).
fn link(db: &Connection, arrival: &Arrival) -> Result<PatronId, Failed> {
    let provider = arrival.provider.id;
    let find_by = arrival.offer.find_by;
    // What came was read as this offer says, so it counts only while the offer is this one.
    let as_offered: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM patron_sign_in_providers o
                           JOIN sign_in_providers p ON p.id = o.provider_id
                           WHERE p.id = ?1 AND p.name = ?2 AND p.tested_at IS NOT NULL
                             AND o.find_by = ?3 AND o.field IS ?4)",
            params![
                provider.0,
                arrival.provider.name,
                find_by.as_str(),
                arrival.offer.field
            ],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !as_offered {
        return Err(refused(PatronLinkRefusal::ProviderChanged));
    }
    // Two pages of the same person may have arrived at once.
    if let Some(linked) = linked(db, provider, &arrival.subject).map_err(storage)? {
        return Ok(linked.id);
    }
    let patron = only_patron(db, find_by, arrival)
        .map_err(storage)?
        .ok_or_else(|| refused(PatronLinkRefusal::NotFound))?;
    let taken: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM patron_sign_in_links
                           WHERE provider_id = ?1 AND patron_id = ?2)",
            params![provider.0, patron.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if taken {
        return Err(refused(PatronLinkRefusal::NotFound));
    }
    db.execute(
        "INSERT INTO patron_sign_in_links (provider_id, subject, patron_id, linked_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![
            provider.0,
            arrival.subject,
            patron.0,
            arrival.at.to_string()
        ],
    )
    .map_err(storage)?;
    Ok(patron)
}

/// The only patron that has what the arrival brings in the field `find_by`.
fn only_patron(
    db: &Connection,
    find_by: FindBy,
    arrival: &Arrival,
) -> rusqlite::Result<Option<PatronId>> {
    let (query, brought) = match find_by {
        FindBy::ExternalId => (
            "SELECT id FROM patrons WHERE external_id = ?1 AND anonymized_at IS NULL LIMIT 2",
            &arrival.number,
        ),
        FindBy::CardNumber => (
            "SELECT id FROM patrons WHERE cardnumber = ?1 AND anonymized_at IS NULL LIMIT 2",
            &arrival.number,
        ),
        FindBy::Email => (
            "SELECT id FROM patrons
             WHERE anonymized_at IS NULL
               AND (lower(trim(email)) = lower(?1) OR lower(trim(second_email)) = lower(?1))
             LIMIT 2",
            &arrival.verified_email,
        ),
    };
    let Some(brought) = brought.as_deref().map(str::trim).filter(|b| !b.is_empty()) else {
        return Ok(None);
    };
    let found = db
        .prepare_cached(query)?
        .query_map([brought], |row| row.get(0).map(PatronId))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(<[PatronId; 1]>::try_from(found).ok().map(|[only]| only))
}

/// The patron linked to `subject` of `provider`.
fn linked(
    db: &Connection,
    provider: ProviderId,
    subject: &str,
) -> rusqlite::Result<Option<PatronIdentity>> {
    db.query_row(
        "SELECT p.id, coalesce(p.preferred_name, nullif(p.first_name, ''), p.surname)
         FROM patron_sign_in_links l JOIN patrons p ON p.id = l.patron_id
         WHERE l.provider_id = ?1 AND l.subject = ?2 AND p.anonymized_at IS NULL",
        params![provider.0, subject],
        |row| {
            Ok(PatronIdentity {
                id: PatronId(row.get(0)?),
                greeting: row.get(1)?,
            })
        },
    )
    .optional()
}

/// The providers `patron` enters by instead of the password (item 33).
fn instead_of_password(db: &Connection, patron: PatronId) -> rusqlite::Result<Vec<ProviderId>> {
    let row = crate::policy::opac_row(db)?;
    if !OpacPolicy::resolve(&OpacFile::default(), &row)
        .patrons_by_institution_only()
        .value
    {
        return Ok(Vec::new());
    }
    db.prepare_cached(
        "SELECT DISTINCT p.id FROM patron_sign_in_links l
         JOIN patron_sign_in_providers o ON o.provider_id = l.provider_id
         JOIN sign_in_providers p ON p.id = l.provider_id
         WHERE l.patron_id = ?1 AND p.tested_at IS NOT NULL AND p.secret_file IS NOT NULL
         ORDER BY p.id",
    )?
    .query_map([patron.0], |row| row.get(0).map(ProviderId))?
    .collect()
}

/// How many linked patrons have a password that stops opening when nothing but the
/// institution's sign-in is accepted (item 33).
pub(crate) fn passwords_that_end(db: &Connection) -> rusqlite::Result<Impact> {
    let passwords: i64 = db.query_row(
        "SELECT count(password_hash) FROM patrons
         WHERE anonymized_at IS NULL
           AND id IN (SELECT l.patron_id FROM patron_sign_in_links l
                      JOIN patron_sign_in_providers o ON o.provider_id = l.provider_id
                      JOIN sign_in_providers p ON p.id = l.provider_id
                      WHERE p.tested_at IS NOT NULL AND p.secret_file IS NOT NULL)",
        [],
        |row| row.get(0),
    )?;
    Ok(Impact::PasswordsNoLongerOpen {
        passwords: passwords.unsigned_abs(),
    })
}

/// How many patrons are linked at `provider`.
pub(crate) fn count(db: &Connection, provider: ProviderId) -> Result<u32, Failed> {
    linked_patrons(db, provider).map_err(storage)
}

fn linked_patrons(db: &Connection, provider: ProviderId) -> rusqlite::Result<u32> {
    db.query_row(
        "SELECT count(DISTINCT patron_id) FROM patron_sign_in_links WHERE provider_id = ?1",
        [provider.0],
        |row| row.get(0),
    )
}

/// Offers provider `id` to the patrons as `offer` says, or takes it back (item 26). The links
/// stay: whoever was found stays found when the field changes.
pub(crate) fn offer(
    db: &Connection,
    id: ProviderId,
    offer: Option<&PatronOffer>,
) -> Result<(), Failed> {
    match offer {
        Some(offer) => {
            let checked = offer.clone().checked().ok_or_else(|| {
                CommandFailed::Rejected(WriteRefusal::SignInProviders(ProviderRefusal::Invalid(
                    ProviderProblem::PatronField,
                )))
            })?;
            db.execute(
                "INSERT INTO patron_sign_in_providers (provider_id, find_by, field)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT (provider_id) DO UPDATE SET find_by = excluded.find_by,
                                                         field = excluded.field",
                params![id.0, checked.find_by.as_str(), checked.field],
            )
        }
        None => db.execute(
            "DELETE FROM patron_sign_in_providers WHERE provider_id = ?1",
            [id.0],
        ),
    }
    .map_err(storage)?;
    Ok(())
}

impl PatronLinks for ElzevirStore {
    fn sign_in(&self, arrival: Arrival) -> Result<PatronIdentity, PatronLinkError> {
        let unavailable = |_: rusqlite::Error| PatronLinkError::Unavailable;
        let (provider, subject) = (arrival.provider.id, arrival.subject.clone());
        let find = || {
            self.readers()
                .read(|db| linked(db, provider, &subject))
                .map_err(unavailable)
        };
        if let Some(known) = find()? {
            return Ok(known);
        }
        change(self, None, PatronLinkCommand::Link(Box::new(arrival)))?;
        // Undone since by somebody else.
        find()?.ok_or(PatronLinkError::Refused(PatronLinkRefusal::NotFound))
    }

    fn of_patron(&self, patron: PatronId) -> Result<Vec<PatronLink>, ProviderError> {
        self.readers()
            .read(|db| {
                db.prepare_cached(
                    "SELECT p.id, p.name, min(l.linked_at) FROM patron_sign_in_links l
                     JOIN sign_in_providers p ON p.id = l.provider_id
                     WHERE l.patron_id = ?1 GROUP BY p.id ORDER BY p.name, p.id",
                )?
                .query_map([patron.0], |row| {
                    Ok(PatronLink {
                        provider: NamedProvider {
                            id: ProviderId(row.get(0)?),
                            name: row.get(1)?,
                        },
                        linked_at: moment(&row.get::<_, String>(2)?)?,
                    })
                })?
                .collect()
            })
            .map_err(|_: rusqlite::Error| ProviderError::Unavailable)
    }

    fn known(
        &self,
        provider: ProviderId,
        subject: &str,
    ) -> Result<Option<PatronIdentity>, ProviderError> {
        self.readers()
            .read(|db| linked(db, provider, subject))
            .map_err(|_: rusqlite::Error| ProviderError::Unavailable)
    }

    fn instead_of_password(&self, patron: PatronId) -> Result<Vec<ProviderId>, ProviderError> {
        self.readers()
            .read(|db| instead_of_password(db, patron))
            .map_err(|_: rusqlite::Error| ProviderError::Unavailable)
    }

    fn patrons_at(&self, provider: ProviderId) -> Result<u32, ProviderError> {
        self.readers()
            .read(|db| linked_patrons(db, provider))
            .map_err(|_: rusqlite::Error| ProviderError::Unavailable)
    }

    fn found_by(&self, find_by: FindBy) -> Result<u32, ProviderError> {
        // The number of cards is every patron's, so each way is counted the same.
        let query = match find_by {
            FindBy::ExternalId => {
                "SELECT count(*) FROM patrons
                 WHERE external_id IS NOT NULL AND anonymized_at IS NULL"
            }
            FindBy::CardNumber => "SELECT count(*) FROM patrons WHERE anonymized_at IS NULL",
            FindBy::Email => {
                "SELECT count(*) FROM patrons
                 WHERE trim(coalesce(email, second_email, '')) <> '' AND anonymized_at IS NULL"
            }
        };
        self.readers()
            .read(|db| db.query_row(query, [], |row| row.get(0)))
            .map_err(|_: rusqlite::Error| ProviderError::Unavailable)
    }

    fn unlink(
        &self,
        staff: Option<StaffId>,
        patron: PatronId,
        provider: NamedProvider,
    ) -> Result<(), PatronLinkError> {
        change(self, staff, PatronLinkCommand::Unlink { patron, provider })
    }
}

/// Runs `command` for `staff`, or for the patron it is about.
fn change(
    store: &ElzevirStore,
    staff: Option<StaffId>,
    command: PatronLinkCommand,
) -> Result<(), PatronLinkError> {
    let command = WriteCommand::Patrons(PatronCommand::SignInLink(command));
    let pending = match staff {
        Some(staff) => store.submit_as(staff.0, command),
        None => store.submit(command),
    }
    .map_err(|_| PatronLinkError::Unavailable)?;
    match pending.wait() {
        Ok(WriteOutput::Patrons(PatronOutput::SignInLink(_))) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::PatronLinks(refusal))) => Err(refusal.into()),
        Err(CommandFailed::Rejected(
            WriteRefusal::NotPermitted(_) | WriteRefusal::OutOfReach { .. },
        )) => Err(PatronLinkError::Denied),
        _ => Err(PatronLinkError::Unavailable),
    }
}
