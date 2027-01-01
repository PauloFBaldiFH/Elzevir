// SPDX-License-Identifier: GPL-3.0-or-later
//! A person enrolling themselves from the OPAC, on SQLite: the writer chooses the card
//! number (docs/specs/opac/patron-account.md, items 35 to 40).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_account::PatronAccountError;
use elzevir_app::patrons::checked_patron;
use elzevir_app::patrons::{
    MAX_DUPLICATES, PatronCommand, PatronOutput, PatronRefusal, PossibleDuplicate,
    PossibleDuplicates, TypedPerson,
};
use elzevir_app::self_registration::{
    Known, REQUEST_LIFE, Registered, RegistrationOffer, RegistrationRequest, SelfRegistration,
    SelfRegistrations, WAITING_PAGE, WaitingPage, WaitingPatron, same_person,
};
use elzevir_app::staff::StaffId;
use elzevir_app::staff_profiles::Reach;
use elzevir_app::system_health::{FiledName, FiledNameOf};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::patrons::refused;
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

/// Enrols the person inside the writer's transaction (items 37 and 38).
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    registration: &SelfRegistration,
) -> Result<PatronOutput, Failed> {
    let connection = tx.connection();
    check_new(connection, registration)?;
    let cardnumber = crate::patron_enrolment::next_cardnumber(connection)?;
    let patron = crate::patrons::enrolled(tx, &registration.fields(cardnumber.clone()))?;
    connection
        .execute(
            "UPDATE patrons SET password_hash = ?1 WHERE id = ?2",
            params![registration.password_hash, patron.0],
        )
        .map_err(StoreError::from)?;
    if let Some((at, policy_url)) = &registration.accepted_policy {
        crate::policy_answers::apply(
            connection,
            &elzevir_app::policy_answers::PolicyAnswer {
                patron,
                accepted: true,
                at: *at,
                policy_url: policy_url.clone(),
            },
        )?;
    }
    crate::registration_mails::queue(connection, registration.branch).map_err(StoreError::from)?;
    Ok(PatronOutput::SelfRegistered(Registered {
        patron,
        cardnumber,
    }))
}

/// Refuses a registration without a field the library requires, among those the portal
/// asks, and of who is past its age limit (patrons.md, item 65). A registration kept until its e-mail is confirmed was checked when it was typed:
/// the person cannot mend it from the link.
pub(crate) fn check_form(
    connection: &Connection,
    registration: &SelfRegistration,
) -> Result<(), Failed> {
    crate::patrons::check_form(
        connection,
        &registration.fields(String::new()),
        &elzevir_app::patrons::PORTAL_FIELDS,
    )?;
    let (_, limit) = crate::policy::age_limits(connection)?;
    let past = |born| limit.refuses(born, registration.enrolled);
    if registration.date_of_birth.is_some_and(past) {
        return Err(refused(PatronRefusal::AbovePortalAgeLimit));
    }
    crate::category_ages::check(
        connection,
        &registration.fields(String::new()),
        registration.enrolled,
    )
    .map_err(crate::category_ages::on_portal)
}

/// Keeps, confirms or takes back a registration that waits for its e-mail (items 42
/// to 44).
pub(crate) fn apply_request(
    tx: &WriteTx<'_>,
    request: &RegistrationRequest,
) -> Result<PatronOutput, Failed> {
    let connection = tx.connection();
    match request {
        RegistrationRequest::Keep {
            key_hash,
            registration,
            at,
        } => {
            delete_ended(connection, *at)?;
            // The checks of item 37 now, so that the person learns of a refusal at once.
            checked_patron(registration.fields("1".to_owned())).map_err(refused)?;
            check_form(connection, registration)?;
            check_new(connection, registration)?;
            let until = at
                .saturating_add(REQUEST_LIFE)
                .map_err(|_| refused(PatronRefusal::RegistrationGone))?;
            let typed = serde_json::to_string(registration).map_err(StoreError::from)?;
            connection
                .execute(
                    "INSERT INTO patron_registration_requests
                         (key_hash, registration, asked_at, valid_until)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![key_hash, typed, at.as_second(), until.as_second()],
                )
                .map_err(StoreError::from)?;
            Ok(PatronOutput::RegistrationRequestDone)
        }
        RegistrationRequest::Confirm {
            key_hash,
            at,
            today,
        } => {
            delete_ended(connection, *at)?;
            let typed: Option<String> = connection
                .query_row(
                    "DELETE FROM patron_registration_requests WHERE key_hash = ?1
                     RETURNING registration",
                    [key_hash],
                    |row| row.get(0),
                )
                .optional()
                .map_err(StoreError::from)?;
            let Some(typed) = typed else {
                return Err(refused(PatronRefusal::RegistrationGone));
            };
            let mut registration: SelfRegistration =
                serde_json::from_str(&typed).map_err(StoreError::from)?;
            registration.enrolled = *today;
            apply(tx, &registration)
        }
        RegistrationRequest::Withdraw { key_hash } => {
            connection
                .execute(
                    "DELETE FROM patron_registration_requests WHERE key_hash = ?1",
                    [key_hash],
                )
                .map_err(StoreError::from)?;
            Ok(PatronOutput::RegistrationRequestDone)
        }
    }
}

/// Deletes the requests past their time at `at` (item 44).
pub(crate) fn delete_ended(connection: &Connection, at: Timestamp) -> Result<usize, Failed> {
    Ok(connection
        .execute(
            "DELETE FROM patron_registration_requests WHERE valid_until <= ?1",
            [at.as_second()],
        )
        .map_err(StoreError::from)?)
}

/// Refuses who may be a patron on file (item 37) and, when the library asks for it, an e-mail
/// address that a patron has (item 37a).
fn check_new(connection: &Connection, registration: &SelfRegistration) -> Result<(), Failed> {
    let typed = Known {
        surname: &registration.surname,
        first_name: Some(&registration.first_name),
        date_of_birth: registration.date_of_birth,
    };
    check_person(connection, typed, None, registration.email.as_deref())
}

/// The same for the person `typed`, with the number `external_id` of the institution when it
/// is known: a patron who has another number there is somebody else (institutional-login.md,
/// item 40).
pub(crate) fn check_person(
    connection: &Connection,
    typed: Known<'_>,
    external_id: Option<&str>,
    email: Option<&str>,
) -> Result<(), Failed> {
    if possible_duplicate(connection, typed, external_id).map_err(StoreError::from)? {
        return Err(refused(PatronRefusal::PossibleDuplicate));
    }
    if email_taken(connection, email).map_err(StoreError::from)? {
        return Err(refused(PatronRefusal::EmailTaken));
    }
    Ok(())
}

/// Whether the library takes each e-mail address once and a patron has this one (item 37a).
///
/// Koha: `CheckForInvalidFields` in `opac-memberentry.pl`, which looks at the first address
/// only and whose collation ignores case.
fn email_taken(connection: &Connection, email: Option<&str>) -> rusqlite::Result<bool> {
    let Some(email) = email else {
        return Ok(false);
    };
    let policy = crate::registration_mails::policy(connection)?;
    if !policy.self_registration_unique_email().value {
        return Ok(false);
    }
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM patrons WHERE lower(email) = lower(trim(?1)))",
        [email],
        |row| row.get(0),
    )
}

/// Whether a patron on file may be the person (item 37). Names are compared in Rust, since
/// SQLite folds the case of ASCII letters only.
fn possible_duplicate(
    connection: &Connection,
    typed: Known<'_>,
    external_id: Option<&str>,
) -> rusqlite::Result<bool> {
    let mut statement = connection.prepare(
        "SELECT surname, first_name, date_of_birth, preferred_name, external_id FROM patrons
         WHERE anonymized_at IS NULL",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let on_file: Option<String> = row.get(4)?;
        if let (Some(on_file), Some(external_id)) = (&on_file, external_id)
            && on_file != external_id
        {
            continue;
        }
        let surname: String = row.get(0)?;
        let first_name: Option<String> = row.get(1)?;
        let born: Option<String> = row.get(2)?;
        let known = Known {
            surname: &surname,
            first_name: first_name.as_deref(),
            date_of_birth: born.and_then(|text| text.parse::<Date>().ok()),
        };
        // The person may have typed either name (patrons.md, item 72).
        let preferred: Option<String> = row.get(3)?;
        let called = preferred.as_deref().map(|name| Known {
            first_name: Some(name),
            ..known
        });
        if same_person(known, typed) || called.is_some_and(|called| same_person(called, typed)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The patrons on file who may be the person typed at the desk
/// (docs/specs/circulation/patrons.md, item 18c), by the rule of the self-registration.
pub(crate) fn desk_duplicates(
    connection: &Connection,
    typed: &TypedPerson,
    sight: &Reach,
) -> rusqlite::Result<PossibleDuplicates> {
    let mut statement = connection.prepare_cached(
        "SELECT id, cardnumber, surname, first_name, date_of_birth, preferred_name, branch_id
         FROM patrons
         WHERE anonymized_at IS NULL
         ORDER BY surname COLLATE NAMES, coalesce(preferred_name, first_name) COLLATE NAMES, cardnumber",
    )?;
    let mut rows = statement.query([])?;
    let mut found = PossibleDuplicates::default();
    let typed = Known {
        surname: &typed.surname,
        first_name: typed.first_name.as_deref(),
        date_of_birth: typed.date_of_birth,
    };
    while let Some(row) = rows.next()? {
        let surname: String = row.get(2)?;
        let first_name: Option<String> = row.get(3)?;
        let born = row
            .get::<_, Option<String>>(4)?
            .and_then(|text| text.parse::<Date>().ok());
        let on_file = Known {
            surname: &surname,
            first_name: first_name.as_deref(),
            date_of_birth: born,
        };
        let preferred: Option<String> = row.get(5)?;
        let called = preferred.as_deref().map(|name| Known {
            first_name: Some(name),
            ..on_file
        });
        if !same_person(on_file, typed) && !called.is_some_and(|called| same_person(called, typed))
        {
            continue;
        }
        if !sight.covers(BranchId(row.get(6)?)) {
            continue;
        }
        found.total += 1;
        if found.patrons.len() < MAX_DUPLICATES {
            found.patrons.push(PossibleDuplicate {
                id: PatronId(row.get(0)?),
                cardnumber: row.get(1)?,
                surname,
                first_name: preferred.or(first_name),
                date_of_birth: born,
            });
        }
    }
    Ok(found)
}

/// Migration 431: the mark of the category new patrons wait in, on one at most, and of the
/// branches they may choose; none at first.
pub(crate) fn add_mark_columns(connection: &Connection) -> rusqlite::Result<()> {
    for (table, column) in [
        ("patron_categories", "registration_waits"),
        ("branches", "registration_offered"),
    ] {
        let present: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
            [table, column],
            |row| row.get(0),
        )?;
        if !present {
            connection.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN {column} INTEGER NOT NULL DEFAULT 0
                     CHECK ({column} IN (0, 1));"
            ))?;
        }
    }
    connection.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS patron_categories_registration
             ON patron_categories (registration_waits) WHERE registration_waits = 1;",
    )
}

/// Applies [`elzevir_app::patrons::CategoryChange::SetWaiting`]: the mark is on one category
/// at most, so marking one takes it from the other.
pub(crate) fn mark_category(
    connection: &Connection,
    category: PatronCategoryId,
    waits: bool,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    if waits {
        connection
            .execute(
                "UPDATE patron_categories SET registration_waits = 0,
                        row_version = row_version + 1
                 WHERE registration_waits = 1 AND id <> ?1",
                [category.0],
            )
            .map_err(StoreError::from)?;
    }
    let changed = connection
        .execute(
            "UPDATE patron_categories SET registration_waits = ?2, row_version = row_version + 1
             WHERE id = ?1",
            params![category.0, waits],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(PatronRefusal::UnknownCategory));
    }
    Ok(PatronOutput::CategoryChanged(Some(category)))
}

/// Marks or unmarks a branch who enrols on the OPAC may choose.
pub(crate) fn offer_branch(
    connection: &Connection,
    branch: BranchId,
    offered: bool,
) -> Result<(), StoreError> {
    connection.execute(
        "UPDATE branches SET registration_offered = ?2 WHERE id = ?1",
        params![branch.0, offered],
    )?;
    Ok(())
}

/// The branches marked; none marked, any may be chosen.
pub(crate) fn branches_marked(
    connection: &Connection,
) -> rusqlite::Result<std::collections::BTreeSet<BranchId>> {
    connection
        .prepare_cached("SELECT id FROM branches WHERE registration_offered = 1")?
        .query_map([], |row| Ok(BranchId(row.get(0)?)))?
        .collect()
}

/// The category marked, if any.
fn category_marked(connection: &Connection) -> rusqlite::Result<Option<PatronCategoryId>> {
    connection
        .query_row_cached(
            "SELECT id FROM patron_categories WHERE registration_waits = 1",
            [],
            |row| Ok(PatronCategoryId(row.get(0)?)),
        )
        .optional()
}

impl ElzevirStore {
    /// The waiting category and the branches offered, by name (item 35). A name that is not
    /// in the register counts as not written, so it closes the offer of self-registration
    /// and nothing else: `None` without the category, and without any of the branches.
    ///
    /// # Errors
    /// When storage fails.
    pub fn registration_offer(
        &self,
        category: &str,
        branches: &[String],
    ) -> rusqlite::Result<Option<RegistrationOffer>> {
        self.readers().read(|c| {
            let found: Option<i64> = c
                .query_row(
                    "SELECT id FROM patron_categories WHERE name = ?1",
                    [category],
                    |row| row.get(0),
                )
                .optional()?;
            let mut statement =
                c.prepare("SELECT id, name FROM branches ORDER BY name COLLATE NAMES, id")?;
            let offered = statement
                .query_map([], |row| Ok((BranchId(row.get(0)?), row.get(1)?)))?
                .filter(|row: &rusqlite::Result<(BranchId, String)>| {
                    row.as_ref().map_or(true, |(_, name)| {
                        branches.is_empty() || branches.contains(name)
                    })
                })
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(found
                .filter(|_| !offered.is_empty())
                .map(|category| RegistrationOffer {
                    category: PatronCategoryId(category),
                    branches: offered,
                }))
        })
    }

    /// Which of the names written in `elzevir.toml` the registers do not have. Those of
    /// self-registration count only while the library marks no category, because its mark
    /// stands over them (docs/specs/operations/system-health.md, item 12a).
    ///
    /// # Errors
    /// When storage fails.
    pub fn names_gone(&self, filed: &[FiledName]) -> rusqlite::Result<Vec<FiledName>> {
        self.readers().read(|c| {
            let marked = category_marked(c)?.is_some();
            let mut gone = Vec::new();
            for name in filed {
                let sql = match name.of {
                    FiledNameOf::RegistrationCategory | FiledNameOf::RegistrationBranch
                        if marked =>
                    {
                        continue;
                    }
                    FiledNameOf::RegistrationCategory | FiledNameOf::SuggestionsCategory => {
                        "SELECT EXISTS (SELECT 1 FROM patron_categories WHERE name = ?1)"
                    }
                    FiledNameOf::RegistrationBranch => {
                        "SELECT EXISTS (SELECT 1 FROM branches WHERE name = ?1)"
                    }
                    FiledNameOf::OpacAddress => {
                        gone.push(name.clone());
                        continue;
                    }
                };
                if !c.query_row(sql, [&name.name], |row| row.get::<_, bool>(0))? {
                    gone.push(name.clone());
                }
            }
            Ok(gone)
        })
    }
}

impl SelfRegistrations for ElzevirStore {
    fn waiting_category(&self) -> Result<Option<PatronCategoryId>, PatronAccountError> {
        self.readers()
            .read(category_marked)
            .map_err(|error: rusqlite::Error| PatronAccountError(error.to_string()))
    }

    fn marked(&self) -> Result<Option<RegistrationOffer>, PatronAccountError> {
        self.readers()
            .read(|c| {
                let Some(category) = category_marked(c)? else {
                    return Ok(None);
                };
                let branches = c
                    .prepare_cached(
                        "SELECT id, name FROM branches
                         WHERE registration_offered = 1
                            OR NOT EXISTS (SELECT 1 FROM branches WHERE registration_offered = 1)
                         ORDER BY name COLLATE NAMES, id",
                    )?
                    .query_map([], |row| Ok((BranchId(row.get(0)?), row.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(Some(RegistrationOffer { category, branches }))
            })
            .map_err(|error: rusqlite::Error| PatronAccountError(error.to_string()))
    }

    fn register(
        &self,
        registration: SelfRegistration,
    ) -> Result<Result<Registered, PatronRefusal>, PatronAccountError> {
        let unavailable = |error: &dyn std::fmt::Display| PatronAccountError(error.to_string());
        // The person acts, not a staff member (item 38).
        let pending = self
            .submit(WriteCommand::Patrons(PatronCommand::SelfRegister(
                Box::new(registration),
            )))
            .map_err(|error| unavailable(&error))?;
        match pending.wait() {
            Ok(WriteOutput::Patrons(PatronOutput::SelfRegistered(registered))) => {
                Ok(Ok(registered))
            }
            Ok(_) => Err(unavailable(&"unexpected answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Ok(Err(refusal)),
            Err(failure) => Err(unavailable(&failure)),
        }
    }

    fn request(
        &self,
        key_hash: String,
        registration: SelfRegistration,
        at: Timestamp,
    ) -> Result<Result<(), PatronRefusal>, PatronAccountError> {
        let request = RegistrationRequest::Keep {
            key_hash,
            registration: Box::new(registration),
            at,
        };
        Ok(self.write_request(request)?.map(|_| ()))
    }

    fn waiting(&self, key_hash: &str, now: Timestamp) -> Result<bool, PatronAccountError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT 1 FROM patron_registration_requests
                     WHERE key_hash = ?1 AND valid_until > ?2",
                    params![key_hash, now.as_second()],
                    |_| Ok(()),
                )
                .optional()
            })
            .map(|found| found.is_some())
            .map_err(|error| PatronAccountError(error.to_string()))
    }

    fn confirm(
        &self,
        key_hash: String,
        at: Timestamp,
        today: Date,
    ) -> Result<Result<Registered, PatronRefusal>, PatronAccountError> {
        let done = self.write_request(RegistrationRequest::Confirm {
            key_hash,
            at,
            today,
        })?;
        Ok(done.and_then(|output| match output {
            PatronOutput::SelfRegistered(registered) => Ok(registered),
            _ => Err(PatronRefusal::RegistrationGone),
        }))
    }

    fn withdraw(&self, key_hash: String) -> Result<(), PatronAccountError> {
        self.write_request(RegistrationRequest::Withdraw { key_hash })?
            .map(|_| ())
            .map_err(|refusal| PatronAccountError(refusal.to_string()))
    }

    fn waiting_patrons(
        &self,
        actor: StaffId,
        category: PatronCategoryId,
        offset: usize,
    ) -> Result<WaitingPage, PatronAccountError> {
        self.readers()
            .read(|c| {
                let sight = crate::patron_sight::seen_by(c, actor)?;
                let sight = sight.as_deref();
                Ok(WaitingPage {
                    rows: waiting_rows(c, sight, category, offset)?,
                    total: waiting_total(c, sight, category)?,
                })
            })
            .map_err(|error: StoreError| PatronAccountError(error.to_string()))
    }

    fn waiting_count(
        &self,
        actor: StaffId,
        category: PatronCategoryId,
    ) -> Result<u64, PatronAccountError> {
        self.readers()
            .read(|c| {
                let sight = crate::patron_sight::seen_by(c, actor)?;
                Ok(waiting_total(c, sight.as_deref(), category)?)
            })
            .map_err(|error: StoreError| PatronAccountError(error.to_string()))
    }
}

/// One page of the patrons in the waiting category (item 40a).
fn waiting_rows(
    connection: &Connection,
    sight: Option<&str>,
    category: PatronCategoryId,
    offset: usize,
) -> rusqlite::Result<Vec<WaitingPatron>> {
    connection
        .prepare_cached(
            "SELECT p.id, p.surname, coalesce(p.preferred_name, p.first_name), p.cardnumber, b.name,
                    p.enrolled
             FROM patrons p JOIN branches b ON b.id = p.branch_id
             WHERE p.category_id = ?1 AND p.anonymized_at IS NULL
               AND (?4 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?4)))
             ORDER BY p.enrolled, p.id LIMIT ?2 OFFSET ?3",
        )?
        .query_map(
            params![
                category.0,
                i64::try_from(WAITING_PAGE).unwrap_or(i64::MAX),
                i64::try_from(offset).unwrap_or(i64::MAX),
                sight
            ],
            |row| {
                let enrolled: String = row.get(5)?;
                Ok(WaitingPatron {
                    patron: PatronId(row.get(0)?),
                    surname: row.get(1)?,
                    first_name: row.get(2)?,
                    cardnumber: row.get(3)?,
                    branch: row.get(4)?,
                    enrolled: enrolled.parse().map_err(|_| {
                        rusqlite::Error::InvalidColumnType(
                            5,
                            "enrolled".to_owned(),
                            rusqlite::types::Type::Text,
                        )
                    })?,
                })
            },
        )?
        .collect()
}

/// How many patrons [`waiting_rows`] lists over all its pages.
fn waiting_total(
    connection: &Connection,
    sight: Option<&str>,
    category: PatronCategoryId,
) -> rusqlite::Result<u64> {
    connection
        .prepare_cached(
            "SELECT count(*) FROM patrons p WHERE p.category_id = ?1 AND p.anonymized_at IS NULL
               AND (?2 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?2)))",
        )?
        .query_row(params![category.0, sight], |row| row.get::<_, i64>(0))
        .map(|count| u64::try_from(count).unwrap_or(0))
}

impl ElzevirStore {
    /// Submits one request write and waits, with the person, not a staff member, acting.
    fn write_request(
        &self,
        request: RegistrationRequest,
    ) -> Result<Result<PatronOutput, PatronRefusal>, PatronAccountError> {
        let unavailable = |error: &dyn std::fmt::Display| PatronAccountError(error.to_string());
        let pending = self
            .submit(WriteCommand::Patrons(PatronCommand::RegistrationRequest(
                request,
            )))
            .map_err(|error| unavailable(&error))?;
        match pending.wait() {
            Ok(WriteOutput::Patrons(output)) => Ok(Ok(output)),
            Ok(_) => Err(unavailable(&"unexpected answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Ok(Err(refusal)),
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
