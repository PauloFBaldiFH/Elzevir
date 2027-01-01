// SPDX-License-Identifier: GPL-3.0-or-later
//! Which person of the institution's sign-in is which patron, on SQLite
//! (docs/specs/operations/institutional-login.md, section 5).

use elzevir_app::circulation_settings::Impact;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_account::PatronIdentity;
use elzevir_app::patron_details::applied;
use elzevir_app::patrons::{
    PatronCommand, PatronFields, PatronOutput, PatronUpdate, ReadingHistory,
};
use elzevir_app::self_registration::Known;
use elzevir_app::sign_in_providers::{
    Arrival, Brings, FindBy, NamedProvider, Newcomers, PatronLink, PatronLinkCommand,
    PatronLinkError, PatronLinkRefusal, PatronLinks, PatronOffer, ProviderError, ProviderId,
    ProviderProblem, ProviderRefusal,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::circulation_columns::add_missing_to;
use crate::patron_desk::{PATRON, patron_of};
use crate::self_registration::check_person;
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
        PatronLinkCommand::Register(arrival) => register(tx, arrival)?,
        PatronLinkCommand::Bring {
            patron,
            provider,
            changes,
        } => {
            check_name(db, provider)?;
            let (row_version, fields) = crate::patron_details::record(db, *patron)?;
            let update = PatronUpdate {
                sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
                patron: *patron,
                row_version,
                category_notices: false,
                checked_on: None,
                erase: Vec::new(),
                fields: applied(fields, changes).map_err(crate::patrons::refused)?,
            };
            crate::patrons::update_patron(tx, &update)?;
            *patron
        }
        PatronLinkCommand::Unlink { patron, provider } => {
            check_name(db, provider)?;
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

/// The name of `provider` goes to the History, so it is the one it has.
fn check_name(db: &Connection, provider: &NamedProvider) -> Result<(), Failed> {
    let name: Option<String> = db
        .query_row(
            "SELECT name FROM sign_in_providers WHERE id = ?1",
            [provider.id.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    if name.as_ref() == Some(&provider.name) {
        Ok(())
    } else {
        Err(refused(PatronLinkRefusal::ProviderChanged))
    }
}

/// The offer in a row of `patron_sign_in_providers`; `None` where there is none.
pub(crate) fn offer_of(row: &Row<'_>) -> rusqlite::Result<Option<PatronOffer>> {
    let find_by: Option<String> = row.get("find_by")?;
    let Some(find_by) = find_by.as_deref().and_then(FindBy::parse) else {
        return Ok(None);
    };
    let newcomers = Newcomers::of(
        &row.get::<_, String>("newcomers")?,
        row.get::<_, Option<i64>>("newcomer_branch")?.map(BranchId),
        row.get::<_, Option<i64>>("newcomer_category")?
            .map(PatronCategoryId),
    );
    Ok(Some(PatronOffer {
        find_by,
        field: row.get("field")?,
        newcomers: newcomers.unwrap_or_default(),
        brings: Brings {
            names: row.get("brings_names")?,
            email: row.get("brings_email")?,
        },
    }))
}

/// What came was read as the offer of `arrival` says, so it counts only while the offer is
/// this one.
fn check_offer(db: &Connection, arrival: &Arrival) -> Result<(), Failed> {
    let offer = db
        .query_row(
            "SELECT o.* FROM patron_sign_in_providers o
             JOIN sign_in_providers p ON p.id = o.provider_id
             WHERE p.id = ?1 AND p.name = ?2 AND p.tested_at IS NOT NULL",
            params![arrival.provider.id.0, arrival.provider.name],
            offer_of,
        )
        .optional()
        .map_err(storage)?;
    if offer.flatten().as_ref() == Some(&arrival.offer) {
        Ok(())
    } else {
        Err(refused(PatronLinkRefusal::ProviderChanged))
    }
}

/// Links the only patron of `arrival`, who is linked to nobody else there (item 27).
fn link(db: &Connection, arrival: &Arrival) -> Result<PatronId, Failed> {
    let provider = arrival.provider.id;
    check_offer(db, arrival)?;
    // Two pages of the same person may have arrived at once.
    if let Some(linked) = linked(db, provider, &arrival.subject).map_err(storage)? {
        return Ok(linked.id);
    }
    let found = patrons_of(db, arrival).map_err(storage)?;
    let [patron] = found[..] else {
        return Err(refused(PatronLinkRefusal::NotFound));
    };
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
    keep(db, arrival, patron)?;
    Ok(patron)
}

fn keep(db: &Connection, arrival: &Arrival, patron: PatronId) -> Result<(), Failed> {
    db.execute(
        "INSERT INTO patron_sign_in_links (provider_id, subject, patron_id, linked_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![
            arrival.provider.id.0,
            arrival.subject,
            patron.0,
            arrival.at.to_string()
        ],
    )
    .map_err(storage)?;
    Ok(())
}

/// Makes the record of who has none and links it, where the library lets it and nobody on file
/// can be this person (items 39 to 41).
///
/// Koha: `auth.register` of `Koha::REST::Plugin::Auth::IdP`.
fn register(tx: &WriteTx<'_>, arrival: &Arrival) -> Result<PatronId, Failed> {
    let db = tx.connection();
    let nobody = || refused(PatronLinkRefusal::NotFound);
    check_offer(db, arrival)?;
    if let Some(linked) = linked(db, arrival.provider.id, &arrival.subject).map_err(storage)? {
        return Ok(linked.id);
    }
    let (Some((branch, category)), Some(names)) = (arrival.place(), &arrival.names) else {
        return Err(nobody());
    };
    // Whoever is found, one or more, is on file, and is not this person for sure.
    if !patrons_of(db, arrival).map_err(storage)?.is_empty() {
        return Err(nobody());
    }
    let number = arrival.number.as_deref().map(str::trim);
    let (external_id, card) = match arrival.offer.find_by {
        FindBy::ExternalId => (Some(number.ok_or_else(nobody)?), None),
        FindBy::CardNumber => (None, Some(number.ok_or_else(nobody)?)),
        FindBy::Email => (None, None),
    };
    let (surname, first_name) = names.parts();
    let typed = Known {
        surname,
        first_name,
        date_of_birth: None,
    };
    let email = arrival.verified_email.as_deref();
    let made = check_person(db, typed, external_id, email).and_then(|()| {
        let cardnumber = match card {
            Some(card) => {
                crate::patrons::check_card(db, card, None)?;
                card.to_owned()
            }
            None => crate::patron_enrolment::next_cardnumber(db)?,
        };
        let fields = PatronFields {
            cardnumber,
            surname: surname.to_owned(),
            first_name: first_name.map(str::to_owned),
            preferred_name: None,
            external_id: external_id.map(str::to_owned),
            cpf: None,
            date_of_birth: None,
            email: email.map(str::to_owned),
            second_email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category,
            enrolled: arrival.today,
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        };
        crate::patrons::enrolled(tx, &fields)
    });
    // The page never says which rule it was: it would tell a stranger who is a patron.
    let patron = made.map_err(|failed| match failed {
        CommandFailed::Rejected(_) => nobody(),
        other => other,
    })?;
    keep(db, arrival, patron)?;
    if matches!(arrival.offer.newcomers, Newcomers::Ask { .. }) {
        crate::registration_mails::queue(db, branch).map_err(StoreError::from)?;
    }
    Ok(patron)
}

/// The patrons that have what the arrival brings in the field of its offer, two at most: one
/// more already says that none is the person for sure.
fn patrons_of(db: &Connection, arrival: &Arrival) -> rusqlite::Result<Vec<PatronId>> {
    let (query, brought) = match arrival.offer.find_by {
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
        return Ok(Vec::new());
    };
    db.prepare_cached(query)?
        .query_map([brought], |row| row.get(0).map(PatronId))?
        .collect()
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
            check_place(db, checked.newcomers)?;
            db.execute(
                "INSERT INTO patron_sign_in_providers
                     (provider_id, find_by, field, newcomers, newcomer_branch,
                      newcomer_category, brings_names, brings_email)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT (provider_id) DO UPDATE SET
                     find_by = excluded.find_by, field = excluded.field,
                     newcomers = excluded.newcomers,
                     newcomer_branch = excluded.newcomer_branch,
                     newcomer_category = excluded.newcomer_category,
                     brings_names = excluded.brings_names,
                     brings_email = excluded.brings_email",
                params![
                    id.0,
                    checked.find_by.as_str(),
                    checked.field,
                    checked.newcomers.as_str(),
                    checked.newcomers.branch().map(|branch| branch.0),
                    checked.newcomers.category().map(|category| category.0),
                    checked.brings.names,
                    checked.brings.email,
                ],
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

/// Refuses a branch or a category that is not there any more (item 39).
fn check_place(db: &Connection, newcomers: Newcomers) -> Result<(), Failed> {
    let there: bool = db
        .query_row(
            "SELECT (?1 IS NULL OR EXISTS(SELECT 1 FROM branches WHERE id = ?1))
                AND (?2 IS NULL OR EXISTS(SELECT 1 FROM patron_categories WHERE id = ?2))",
            params![
                newcomers.branch().map(|branch| branch.0),
                newcomers.category().map(|category| category.0)
            ],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if there {
        Ok(())
    } else {
        Err(CommandFailed::Rejected(WriteRefusal::SignInProviders(
            ProviderRefusal::Invalid(ProviderProblem::NewcomerPlace),
        )))
    }
}

/// Migration 517: what a provider does with who has no record, refused at first, and what each
/// sign-in brings, nothing at first (section 7).
pub(crate) fn add_newcomer_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "patron_sign_in_providers",
        &[
            (
                "newcomers",
                "ALTER TABLE patron_sign_in_providers ADD COLUMN newcomers TEXT NOT NULL
                 DEFAULT 'refuse' CHECK (newcomers IN ('refuse', 'ask', 'register'))",
            ),
            (
                "newcomer_branch",
                "ALTER TABLE patron_sign_in_providers ADD COLUMN newcomer_branch INTEGER
                 REFERENCES branches (id)",
            ),
            (
                "newcomer_category",
                "ALTER TABLE patron_sign_in_providers ADD COLUMN newcomer_category INTEGER
                 REFERENCES patron_categories (id)",
            ),
            (
                "brings_names",
                "ALTER TABLE patron_sign_in_providers ADD COLUMN brings_names INTEGER NOT NULL
                 DEFAULT 0 CHECK (brings_names IN (0, 1))",
            ),
            (
                "brings_email",
                "ALTER TABLE patron_sign_in_providers ADD COLUMN brings_email INTEGER NOT NULL
                 DEFAULT 0 CHECK (brings_email IN (0, 1))",
            ),
        ],
    )
}

/// Brings to the record of `patron` what came different with `arrival` (item 43): whether it
/// changed. Whoever is linked enters even when nothing could be changed, because what the rules
/// of the patron form refuse is not for the person who enters to mend.
fn bring(store: &ElzevirStore, patron: PatronId, arrival: &Arrival) -> bool {
    if arrival.offer.brings == Brings::default() {
        return false;
    }
    let current = store.readers().read(|db| {
        db.query_row(PATRON, [patron.0], patron_of)
            .optional()
            .map_err(StoreError::from)
    });
    let Ok(Some(current)) = current else {
        return false;
    };
    let changes = arrival.brought(&current.fields);
    if changes.is_empty() {
        return false;
    }
    let provider = arrival.provider.clone();
    let command = PatronLinkCommand::Bring {
        patron,
        provider,
        changes,
    };
    change(store, None, command).is_ok()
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
        let nobody = PatronLinkError::Refused(PatronLinkRefusal::NotFound);
        let known = if let Some(known) = find()? {
            known
        } else {
            let coming = Box::new(arrival.clone());
            match change(self, None, PatronLinkCommand::Link(coming.clone())) {
                Err(PatronLinkError::Refused(PatronLinkRefusal::NotFound))
                    if arrival.place().is_some() =>
                {
                    change(self, None, PatronLinkCommand::Register(coming))?;
                }
                linked => linked?,
            }
            // Undone since by somebody else.
            find()?.ok_or(nobody)?
        };
        if bring(self, known.id, &arrival) {
            // The name on the page is the one there is now.
            return find()?.ok_or(nobody);
        }
        Ok(known)
    }

    fn of_patron(&self, patron: PatronId) -> Result<Vec<PatronLink>, ProviderError> {
        self.readers()
            .read(|db| {
                db.prepare_cached(
                    "SELECT p.id, p.name, min(l.linked_at) FROM patron_sign_in_links l
                     JOIN sign_in_providers p ON p.id = l.provider_id
                     WHERE l.patron_id = ?1 GROUP BY p.id ORDER BY p.name COLLATE NAMES, p.id",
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
