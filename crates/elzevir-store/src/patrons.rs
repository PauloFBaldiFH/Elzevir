// SPDX-License-Identifier: GPL-3.0-or-later
//! `patrons.*`: patrons and patron categories (docs/specs/circulation/patrons.md).

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::patrons::{
    CategoryChange, NewDependent, PatronCategory, PatronCommand, PatronField, PatronFields,
    PatronOutput, PatronRefusal, PatronUpdate, ReadingHistory, checked_category, checked_patron,
};
use elzevir_app::read_mark::ReadMark;
use elzevir_domain::enrolment_fee::EnrolmentCharge;
use elzevir_domain::guarantor::Guarantor;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_domain::patron_activity::Activity;
use elzevir_domain::patron_form::FormField;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::long_overdue::spare;
use crate::next_id::next_id;
use crate::shelf_pickup::allow;
use crate::submissions::let_send;
use crate::{CommandFailed, StoreError, WriteTx};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

pub(crate) const fn refused(refusal: PatronRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Patrons(refusal))
}

/// Whether the patron is on file: known, and not anonymized. An old page may still name one who was
/// anonymized since (docs/specs/circulation/lgpd.md, item 7).
pub(crate) fn on_file(connection: &Connection, patron: PatronId) -> rusqlite::Result<bool> {
    connection
        .prepare_cached("SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL")?
        .exists([patron.0])
}

/// An opening of the record, its ID number shown or its data copied: only logged, for a
/// patron who exists (docs/specs/circulation/lgpd.md, items 8 and 10).
fn opening(
    connection: &Connection,
    command: &PatronCommand,
    patron: PatronId,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    if !on_file(connection, patron).map_err(StoreError::from)? {
        return Err(refused(PatronRefusal::UnknownPatron));
    }
    Ok(if matches!(command, PatronCommand::Export(_)) {
        PatronOutput::Exported(patron)
    } else {
        PatronOutput::Viewed(patron)
    })
}

/// Adds one to the sign-ins of the day at the home branch and in the category of the patron. A
/// patron who is gone since counts for nothing.
fn count_sign_in(
    connection: &Connection,
    patron: PatronId,
    day: Date,
) -> rusqlite::Result<PatronOutput> {
    connection.execute(
        "INSERT INTO opac_sign_ins (day, branch_id, category_id, sign_ins)
         SELECT ?2, branch_id, category_id, 1 FROM patrons WHERE id = ?1
         ON CONFLICT (day, branch_id, category_id) DO UPDATE SET sign_ins = sign_ins + 1",
        params![patron.0, day.to_string()],
    )?;
    Ok(PatronOutput::SignInCounted)
}

/// Applies one patron command inside the writer's transaction.
#[expect(clippy::too_many_lines, reason = "one arm for each command")]
pub(crate) fn apply(tx: &WriteTx<'_>, command: &PatronCommand) -> Applied {
    let connection = tx.connection();
    let output = match command {
        PatronCommand::ChangeCategory(change) => change_category(connection, change)?,
        PatronCommand::ChangeField(change) => crate::patron_fields::change(connection, change)?,
        PatronCommand::ChangeTemplate(change) => {
            crate::patron_template::change(connection, change)?
        }
        PatronCommand::Add(fields) => PatronOutput::Added(enrol(tx, fields)?),
        PatronCommand::AddDependent(new) => add_dependent(tx, new)?,
        PatronCommand::AddAlike(new) => PatronOutput::Added(enrol(tx, &new.fields)?),
        PatronCommand::Update(update) => edit(tx, update)?,
        PatronCommand::SetGuarantors { .. } | PatronCommand::SetRelationships { .. } => {
            crate::guarantors::apply(connection, command)?
        }
        PatronCommand::View(patron)
        | PatronCommand::Consult(patron)
        | PatronCommand::EndService(patron)
        | PatronCommand::RevealCpf(patron)
        | PatronCommand::RevealContacts(patron)
        | PatronCommand::RevealSensitive { patron, .. }
        | PatronCommand::ViewReadingHistory(patron)
        | PatronCommand::Export(patron) => opening(connection, command, *patron)?,
        PatronCommand::CountSignIn { patron, day } => {
            let policy = tx.circulation_policy()?;
            crate::patron_activity::note(connection, &policy, (*patron, Activity::Login, *day))
                .map_err(StoreError::from)?;
            count_sign_in(connection, *patron, *day).map_err(StoreError::from)?
        }
        PatronCommand::NoteActivity {
            patron,
            activity,
            day,
        } => {
            let policy = tx.circulation_policy()?;
            crate::patron_activity::note(connection, &policy, (*patron, *activity, *day))
                .map_err(StoreError::from)?;
            PatronOutput::ActivityNoted
        }
        // The list was read before the page left; the entry only records who saw it.
        PatronCommand::ViewWaitingHolds { .. } => PatronOutput::WaitingHoldsViewed,
        PatronCommand::ViewHoldQueue { .. } => PatronOutput::HoldQueueViewed,
        PatronCommand::ViewNotices { .. } => PatronOutput::NoticesViewed,
        PatronCommand::ViewListed { .. } => PatronOutput::ListedViewed,
        PatronCommand::SetPassword {
            patron,
            password_hash,
        } => set_password(connection, *patron, password_hash.as_deref(), tx.actor())?,
        PatronCommand::ChangeOwnPassword {
            patron,
            password_hash,
            replaces,
        } => change_own_password(connection, *patron, password_hash, replaces)?,
        PatronCommand::ApplyRetention { today, retention } => {
            let policy = tx.circulation_policy()?;
            crate::patron_retention::apply(connection, &policy, *today, *retention)?
        }
        PatronCommand::Anonymize(patron) => crate::patron_privacy::anonymize(connection, *patron)?,
        PatronCommand::Delete(patron) => crate::patron_deletion::delete(connection, *patron)?,
        PatronCommand::SetReadingHistory {
            patron,
            reading_history,
        } => set_reading_history(connection, *patron, *reading_history)?,
        PatronCommand::ForgetOwnHistory { patron, part } => {
            crate::patron_reading_history::forget(connection, *patron, *part)?
        }
        PatronCommand::SetDueNotices {
            patron,
            notices,
            read,
        } => crate::due_notices::set_patron(connection, *patron, *notices, read.as_ref())?,
        PatronCommand::SetGuarantorView { patron, view, read } => {
            crate::guarantors::set_view(connection, *patron, *view, read.as_ref())?
        }
        PatronCommand::SetAutoRenew { patron, on } => {
            crate::renewals::set_auto_renew(connection, *patron, *on)?
        }
        PatronCommand::SetNoticeLanguage { patron, language } => {
            crate::notice_languages::set_patron(connection, *patron, *language)?
        }
        PatronCommand::MigrateKoha(batch) => crate::koha_migration::apply(connection, batch)?,
        PatronCommand::MigrateKohaCirculation(batch) => {
            crate::koha_circulation::apply(connection, batch)?
        }
        PatronCommand::MigrateKohaAccounts(batch) => {
            crate::koha_accounts::apply(connection, batch)?
        }
        PatronCommand::MigrateKohaHistory(batch) => crate::koha_history::apply(connection, batch)?,
        PatronCommand::MigrateKohaRules(batch) => crate::koha_rules::apply(connection, batch)?,
        PatronCommand::MigrateKohaAttributes(batch) => {
            crate::koha_attributes::apply(connection, batch)?
        }
        PatronCommand::MigrateKohaStatuses(batch) => {
            crate::koha_statuses::apply(connection, batch)?
        }
        PatronCommand::MigrateKohaCalendar(batch) => {
            crate::koha_calendar::apply(connection, batch)?
        }
        PatronCommand::MigrateKohaGuarantors(batch) => {
            crate::koha_guarantors::apply(connection, batch)?
        }
        PatronCommand::ImportSheet(import) => crate::patron_sheet::apply(tx, import)?,
        PatronCommand::Recovery(command) => crate::password_recovery::apply(connection, command)?,
        PatronCommand::SignInLink(command) => crate::patron_links::apply(tx, command)?,
        PatronCommand::SelfRegister(registration) => {
            crate::self_registration::check_form(connection, registration)?;
            crate::self_registration::apply(tx, registration)?
        }
        PatronCommand::RegistrationRequest(request) => {
            crate::self_registration::apply_request(tx, request)?
        }
        PatronCommand::RegistrationsTold { branch, people } => {
            crate::registration_mails::told(connection, *branch, *people)
                .map_err(StoreError::from)?;
            PatronOutput::RegistrationsTold
        }
        PatronCommand::Enrolment(command) => crate::patron_enrolment::apply(tx, command)?,
        PatronCommand::Details(command) => crate::patron_details::apply(tx, command)?,
        PatronCommand::Message(command) => {
            crate::patron_messages::apply(connection, tx.actor(), command)?
        }
        PatronCommand::Erasure(command) => crate::patron_erasure::apply(connection, command)?,
        PatronCommand::AnswerPolicy(answer) => crate::policy_answers::apply(connection, answer)?,
        PatronCommand::KeptSearches(command) => crate::kept_searches::apply(connection, command)?,
        PatronCommand::CloseAccount(close) => crate::account_closing::apply(tx, close)?,
        PatronCommand::Batch(command) => crate::patron_batches::apply(tx, command)?,
    };
    Ok(WriteOutput::Patrons(output))
}

/// Replaces a patron's details after the checks of the form, the card number and the fields
/// the library requires.
fn edit(
    tx: &WriteTx<'_>,
    update: &PatronUpdate,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    check_form(connection, &update.fields, &FormField::ALL)?;
    check_card(connection, &update.fields.cardnumber, Some(update.patron))?;
    check_age(connection, &update.fields, Some(update.patron))?;
    if let Some(day) = update.checked_on {
        crate::category_ages::check_change(connection, update.patron, &update.fields, day)?;
    }
    crate::patron_fields::check_required(connection, &update.fields, Some(update))?;
    let output = update_patron(tx, update)?;
    if update.category_notices {
        // Item 59: the new category's in place of the patron's.
        crate::due_notices::start_from_category(connection, update.patron, update.fields.category)
            .map_err(StoreError::from)?;
    }
    Ok(output)
}

/// Refuses a record without a field the library requires, among those `asked`
/// (docs/specs/circulation/patron-form.md).
pub(crate) fn check_form(
    connection: &Connection,
    fields: &PatronFields,
    asked: &[FormField],
) -> Result<(), CommandFailed<WriteRefusal>> {
    let form = crate::patron_template::form_of(connection, fields.category)?;
    elzevir_app::patrons::check_form(fields, form, asked).map_err(refused)
}

/// Refuses a card number typed for `patron`, or for a new one, that has not the length of
/// the library's; the number the patron already has stays (patrons.md, items 54 and 55).
///
/// Koha: `Koha::Policy::Patrons::Cardnumber::is_valid`.
pub(crate) fn check_card(
    connection: &Connection,
    cardnumber: &str,
    patron: Option<PatronId>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let cardnumber = cardnumber.trim();
    if crate::policy::card_length(connection)?.takes(cardnumber) {
        return Ok(());
    }
    let kept = match patron {
        Some(patron) => connection
            .query_row(
                "SELECT cardnumber = ?2 FROM patrons WHERE id = ?1",
                params![patron.0, cardnumber],
                |row| row.get(0),
            )
            .optional()
            .map_err(StoreError::from)?
            // Whoever is not on file is refused as such, by the write itself.
            .unwrap_or(true),
        None => false,
    };
    if kept {
        Ok(())
    } else {
        Err(refused(PatronRefusal::CardnumberLength))
    }
}

/// Refuses who is past the library's age limit on the day of their enrolment; a patron on
/// file keeps the date of birth they have (patrons.md, items 64 and 66).
///
/// Koha: `members/memberentry.pl`, `ERROR_age_out_of_range`.
fn check_age(
    connection: &Connection,
    fields: &PatronFields,
    patron: Option<PatronId>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let Some(born) = fields.date_of_birth else {
        return Ok(());
    };
    let (limit, _) = crate::policy::age_limits(connection)?;
    if !limit.refuses(born, fields.enrolled) {
        return Ok(());
    }
    let kept = match patron {
        Some(patron) => born_on_file(connection, patron)? == Some(born.to_string()),
        None => false,
    };
    if kept {
        Ok(())
    } else {
        Err(refused(PatronRefusal::AboveAgeLimit))
    }
}

/// The date of birth a patron has on file.
fn born_on_file(connection: &Connection, patron: PatronId) -> Result<Option<String>, StoreError> {
    let born: Option<Option<String>> = connection
        .query_row(
            "SELECT date_of_birth FROM patrons WHERE id = ?1",
            [patron.0],
            |row| row.get(0),
        )
        .optional()?;
    Ok(born.flatten())
}

fn set_reading_history(
    connection: &Connection,
    patron: PatronId,
    reading_history: ReadingHistory,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    // The version moves, so a staff edit begun before does not undo the choice.
    let changed = connection
        .execute(
            "UPDATE patrons SET reading_history = ?1, row_version = row_version + 1
             WHERE id = ?2",
            params![i64::from(reading_history == ReadingHistory::Kept), patron.0],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(PatronRefusal::UnknownPatron));
    }
    Ok(PatronOutput::ReadingHistorySet(patron))
}

/// The staff setting the password or taking it away. Without a staff member it is the same
/// password in the current format, after a sign-in with Koha's hash (patron-account.md, item
/// 4a), and who set it does not change.
fn set_password(
    connection: &Connection,
    patron: PatronId,
    password_hash: Option<&str>,
    actor: Option<i64>,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let changed = connection
        .execute(
            "UPDATE patrons SET password_hash = ?1 WHERE id = ?2",
            params![password_hash, patron.0],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(PatronRefusal::UnknownPatron));
    }
    if actor.is_some() {
        crate::staff_set_passwords::mark(connection, patron, password_hash.is_some())
            .map_err(StoreError::from)?;
    }
    Ok(PatronOutput::PasswordSet(patron))
}

/// Replaces the patron's own password only while the stored hash is still the one their
/// current password matched (docs/specs/opac/patron-account.md, item 62); a password the
/// staff changed or removed meanwhile makes the command stale.
fn change_own_password(
    connection: &Connection,
    patron: PatronId,
    password_hash: &str,
    replaces: &str,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let changed = connection
        .execute(
            "UPDATE patrons SET password_hash = ?1, password_set_by_staff = 0
             WHERE id = ?2 AND password_hash = ?3 AND anonymized_at IS NULL",
            params![password_hash, patron.0, replaces],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        let exists: bool = connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL)",
                [patron.0],
                |row| row.get(0),
            )
            .map_err(StoreError::from)?;
        return Err(refused(if exists {
            PatronRefusal::Stale
        } else {
            PatronRefusal::UnknownPatron
        }));
    }
    Ok(PatronOutput::PasswordSet(patron))
}

/// Gives a new category the suggestion, serial, request and recall messages by e-mail: Koha sends the
/// suggestion letters and the new-issue alerts by e-mail to every reader
/// (docs/specs/acquisitions/suggestions.md, item 24; history-and-alerts.md, item 28).
fn suggestion_message(connection: &Connection, category: i64) -> rusqlite::Result<()> {
    connection
        .execute(
            "INSERT INTO due_notice_preferences (category_id, kind, digest)
             VALUES (?1, 'SUGGESTION', 0), (?1, 'SERIAL', 0), (?1, 'REQUEST', 0),
                    (?1, 'RECALL', 0)",
            [category],
        )
        .map(drop)
}

fn change_category(
    connection: &Connection,
    change: &CategoryChange,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let taken = |name: &str, id: Option<i64>| -> Result<bool, StoreError> {
        let register = "SELECT id, name FROM patron_categories";
        Ok(crate::names::taken(connection, register, [], name, id)?)
    };
    match checked_category(change.clone()).map_err(refused)? {
        CategoryChange::Create { name, enrolment } => {
            if taken(&name, None)? {
                return Err(refused(PatronRefusal::CategoryNameTaken));
            }
            let (months, until) = enrolment_columns(enrolment);
            connection
                .execute(
                    concat!(
                        "INSERT INTO patron_categories (id, name, enrolment_months,
                                                        enrolment_until)
                     VALUES (",
                        next_id!(patron_categories),
                        ", ?1, ?2, ?3)"
                    ),
                    params![name, months, until],
                )
                .map_err(StoreError::from)?;
            let category = connection.last_insert_rowid();
            suggestion_message(connection, category).map_err(StoreError::from)?;
            Ok(PatronOutput::CategoryChanged(Some(PatronCategoryId(
                category,
            ))))
        }
        CategoryChange::Update {
            category,
            name,
            enrolment,
            read,
        } => {
            category_unchanged(connection, category, read.as_ref(), PatronCategory::mark)?;
            if taken(&name, Some(category.0))? {
                return Err(refused(PatronRefusal::CategoryNameTaken));
            }
            let (months, until) = enrolment_columns(enrolment);
            let changed = connection
                .execute(
                    "UPDATE patron_categories
                     SET name = ?2, enrolment_months = ?3, enrolment_until = ?4,
                         row_version = row_version + 1
                     WHERE id = ?1",
                    params![category.0, name, months, until],
                )
                .map_err(StoreError::from)?;
            if changed == 0 {
                return Err(refused(PatronRefusal::UnknownCategory));
            }
            Ok(PatronOutput::CategoryChanged(Some(category)))
        }
        CategoryChange::SetGuarantee {
            category,
            rule,
            may_guarantee,
            limits,
        } => crate::guarantors::set_category(connection, category, (rule, may_guarantee), limits),
        CategoryChange::SetExpiryNotice { category, always } => {
            crate::expiry_notices::set_category(connection, category, always)
        }
        CategoryChange::SetAges {
            category,
            ages,
            read,
        } => {
            let mark = |stored: &PatronCategory| ReadMark::of(&stored.ages);
            category_unchanged(connection, category, read.as_ref(), mark)?;
            crate::category_ages::set_category(connection, category, ages)
        }
        CategoryChange::SetLongOverdue { category, spared } => spare(connection, category, spared),
        CategoryChange::SetShelfPickup { category, allowed } => {
            allow(connection, category, allowed)
        }
        CategoryChange::SetWaiting { category, waits } => {
            crate::self_registration::mark_category(connection, category, waits)
        }
        CategoryChange::SetSuggests { category, allowed } => {
            crate::purchase_suggestions::mark_category(connection, category, allowed)
        }
        CategoryChange::SetSends { category, allowed } => let_send(connection, category, allowed),
        CategoryChange::SetSelfRenewal {
            category,
            rule,
            read,
        } => {
            let mark = |stored: &PatronCategory| ReadMark::of(&stored.self_renewal);
            category_unchanged(connection, category, read.as_ref(), mark)?;
            crate::self_renewal::set_category(connection, category, &rule)
        }
        CategoryChange::Delete(category) => delete_category(connection, category),
    }
}

/// Refuses a change of `category` when what its form had `read`, by its `mark`, is another
/// now.
fn category_unchanged(
    connection: &Connection,
    category: PatronCategoryId,
    read: Option<&ReadMark>,
    mark: impl Fn(&PatronCategory) -> ReadMark,
) -> Result<(), CommandFailed<WriteRefusal>> {
    crate::read_marks::unchanged(
        read,
        || {
            let stored = crate::patron_desk::categories(connection)?;
            let found = stored.iter().find(|stored| stored.id == category);
            Ok::<_, StoreError>(found.map(mark))
        },
        PatronRefusal::FormStale,
    )
}

/// Deletes a category nothing uses.
fn delete_category(
    connection: &Connection,
    category: PatronCategoryId,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let users: i64 = connection
        .query_row(
            "SELECT (SELECT count(*) FROM patrons WHERE category_id = ?1)
                  + (SELECT count(*) FROM circulation_rules WHERE category_id = ?1)
                  + (SELECT count(*) FROM circulation_exceptions WHERE category_id = ?1)
                  + (SELECT count(*) FROM overdue_notice_rules WHERE category_id = ?1)
                  + (SELECT count(*) FROM due_notice_preferences
                     WHERE category_id = ?1 AND kind NOT IN ('SUGGESTION', 'SERIAL', 'REQUEST', 'RECALL'))
                  + (SELECT count(*) FROM patron_field_categories WHERE category_id = ?1)
                  + (SELECT count(*) FROM patron_sign_in_providers WHERE newcomer_category = ?1)
                  + (SELECT count(*) FROM patron_categories
                     WHERE next_category_id = ?1)",
            [category.0],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if users > 0 {
        return Err(refused(PatronRefusal::CategoryInUse));
    }
    // Ended loans count under no category from now on (relatorios.md, item 2).
    connection
        .execute(
            "UPDATE returned_loans SET category_id = NULL WHERE category_id = ?1",
            [category.0],
        )
        .map_err(StoreError::from)?;
    // Every category starts with the suggestion and serial messages (suggestions.md,
    // item 24, and history-and-alerts.md, item 28), so those alone do not keep it;
    // they go with the category.
    connection
        .execute(
            "DELETE FROM due_notice_preferences WHERE category_id = ?1",
            [category.0],
        )
        .map_err(StoreError::from)?;
    let deleted = connection
        .execute("DELETE FROM patron_categories WHERE id = ?1", [category.0])
        .map_err(StoreError::from)?;
    if deleted == 0 {
        return Err(refused(PatronRefusal::UnknownCategory));
    }
    Ok(PatronOutput::CategoryChanged(None))
}

pub(crate) fn enrolment_columns(enrolment: Enrolment) -> (Option<u16>, Option<String>) {
    match enrolment {
        Enrolment::Months(months) => (Some(months), None),
        Enrolment::Until(day) => (None, Some(day.to_string())),
    }
}

/// The category's period, read from its columns.
pub(crate) fn enrolment_of(
    connection: &Connection,
    category: PatronCategoryId,
) -> Result<Option<Enrolment>, StoreError> {
    let row: Option<(Option<u16>, Option<String>)> = connection
        .query_row(
            "SELECT enrolment_months, enrolment_until FROM patron_categories WHERE id = ?1",
            [category.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    Ok(match row {
        Some((Some(months), _)) => Some(Enrolment::Months(months)),
        Some((None, Some(day))) => Some(Enrolment::Until(day.parse().map_err(|_| {
            StoreError::Sqlite(format!("patron category {} has date `{day}`", category.0))
        })?)),
        _ => None,
    })
}

/// The checked fields with the expiry filled in, after every reference and unique value
/// is confirmed; `patron` is the one being edited (0 for a new one).
pub(crate) fn ready(
    connection: &Connection,
    fields: &PatronFields,
    patron: i64,
) -> Result<(PatronFields, Date), CommandFailed<WriteRefusal>> {
    let fields = checked_patron(fields.clone()).map_err(refused)?;
    let found = |sql: &str, value: &dyn rusqlite::ToSql| -> Result<bool, StoreError> {
        Ok(connection
            .query_row(sql, params![value, patron], |_| Ok(()))
            .optional()?
            .is_some())
    };
    if !crate::catalog::exists(
        connection,
        "SELECT 1 FROM branches WHERE id = ?1",
        fields.branch.0,
    )? {
        return Err(refused(PatronRefusal::UnknownBranch));
    }
    let Some(enrolment) = enrolment_of(connection, fields.category)? else {
        return Err(refused(PatronRefusal::UnknownCategory));
    };
    let expires = match fields.expires {
        Some(day) => day,
        None => enrolment
            .expiry(fields.enrolled)
            .ok_or(refused(PatronRefusal::BadField(PatronField::Expires)))?,
    };
    if crate::patron_enrolment::held(connection, &fields.cardnumber, PatronId(patron))? {
        return Err(refused(PatronRefusal::CardnumberTaken));
    }
    if let Some(cpf) = &fields.cpf
        && found(
            "SELECT 1 FROM patrons WHERE cpf = ?1 AND id <> ?2",
            &cpf.digits(),
        )?
    {
        return Err(refused(PatronRefusal::CpfTaken));
    }
    if let Some(external_id) = &fields.external_id
        && found(
            "SELECT 1 FROM patrons WHERE external_id = ?1 AND id <> ?2",
            external_id,
        )?
    {
        return Err(refused(PatronRefusal::ExternalIdTaken));
    }
    Ok((fields, expires))
}

/// Migration of patrons.md, item 47: the column when missing, and its unique index.
pub(crate) fn add_external_id(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('patrons') WHERE name = 'external_id')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch("ALTER TABLE patrons ADD COLUMN external_id TEXT;")?;
    }
    connection.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS patrons_by_external_id ON patrons (external_id)
             WHERE external_id IS NOT NULL;",
    )
}

/// Migration of the preferred name (patrons.md, item 68): the column when missing, and the
/// index of names that reads it.
pub(crate) fn add_preferred_name(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('patrons') WHERE name = 'preferred_name')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch("ALTER TABLE patrons ADD COLUMN preferred_name TEXT;")?;
    }
    connection.execute_batch(include_str!("preferred_name.sql"))
}

/// Migration of patrons.md, item 75: the column when missing.
pub(crate) fn add_second_email(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('patrons') WHERE name = 'second_email')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch("ALTER TABLE patrons ADD COLUMN second_email TEXT;")
}

/// The columns of `patrons` after `id`, in the order [`values`] gives them.
const COLUMNS: &str = "cardnumber, surname, first_name, cpf, date_of_birth, email, phone, \
                       address, branch_id, category_id, enrolled, expires, staff_note, \
                       reading_history, mobile_number, external_id, preferred_name, \
                       second_email";

fn values(fields: &PatronFields, expires: Date) -> [Box<dyn rusqlite::ToSql + '_>; 18] {
    [
        Box::new(&fields.cardnumber),
        Box::new(&fields.surname),
        Box::new(&fields.first_name),
        Box::new(fields.cpf.as_ref().map(|cpf| cpf.digits().to_owned())),
        Box::new(fields.date_of_birth.map(|day| day.to_string())),
        Box::new(&fields.email),
        Box::new(&fields.phone),
        Box::new(&fields.address),
        Box::new(fields.branch.0),
        Box::new(fields.category.0),
        Box::new(fields.enrolled.to_string()),
        Box::new(expires.to_string()),
        Box::new(&fields.staff_note),
        Box::new(match fields.reading_history {
            ReadingHistory::NotKept => 0,
            ReadingHistory::Kept => 1,
        }),
        Box::new(
            fields
                .mobile_number
                .as_ref()
                .map(|number| number.as_str().to_owned()),
        ),
        Box::new(&fields.external_id),
        Box::new(&fields.preferred_name),
        Box::new(&fields.second_email),
    ]
}

/// The number after every patron on file and every one the audit log names, so that the
/// number of a deleted or merged record is never given again: the log about it would show in
/// another person's History (docs/specs/circulation/lgpd.md, item 45).
fn next_id(connection: &Connection) -> rusqlite::Result<i64> {
    connection
        .prepare_cached(concat!("SELECT ", next_id!(patrons)))?
        .query_row([], |row| row.get(0))
}

/// Adds a patron whose fields pass every check, without a fee: an import from another system
/// brings who is already enrolled there. A person who enrols goes through [`enrolled`].
pub(crate) fn add(
    connection: &Connection,
    fields: &PatronFields,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let (fields, expires) = ready(connection, fields, 0)?;
    let patron = next_id(connection).map_err(StoreError::from)?;
    let values = values(&fields, expires);
    connection
        .execute(
            &format!(
                "INSERT INTO patrons (id, {COLUMNS})
                 VALUES ({patron}, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)"
            ),
            rusqlite::params_from_iter(values.iter()),
        )
        .map_err(StoreError::from)?;
    crate::patron_fields::write_values(connection, patron, &fields, (&[], &[]))?;
    crate::due_notices::start_from_category(connection, PatronId(patron), fields.category)
        .map_err(StoreError::from)?;
    Ok(PatronOutput::Added(PatronId(patron)))
}

/// Adds a patron who enrols now, with the fee of the category (enrolment-fee.md, item 4).
///
/// Koha: `Koha::Patron::store`.
pub(crate) fn enrolled(
    tx: &WriteTx<'_>,
    fields: &PatronFields,
) -> Result<PatronId, CommandFailed<WriteRefusal>> {
    let PatronOutput::Added(patron) = add(tx.connection(), fields)? else {
        return Err(StoreError::Sqlite("adding a patron answered otherwise".to_owned()).into());
    };
    let of = (fields.category, fields.branch);
    crate::enrolment_fees::charge(tx, patron, of, EnrolmentCharge::Enrolment)?;
    let active = (patron, Activity::Creation, tx.at()?.date());
    crate::patron_activity::note(tx.connection(), &tx.circulation_policy()?, active)
        .map_err(StoreError::from)?;
    Ok(patron)
}

/// Enrols a new patron typed at the desk: the library's form and card length, then
/// [`enrolled`].
fn enrol(tx: &WriteTx<'_>, fields: &PatronFields) -> Result<PatronId, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    check_form(connection, fields, &FormField::ALL)?;
    check_card(connection, &fields.cardnumber, None)?;
    check_age(connection, fields, None)?;
    crate::category_ages::check(connection, fields, fields.enrolled)?;
    crate::patron_fields::check_required(connection, fields, None)?;
    enrolled(tx, fields)
}

/// Enrols a new patron and links their guarantor (guarantors.md, item 19). A refusal of
/// the link undoes the enrolment with the command's savepoint.
///
/// Koha: `members/memberentry.pl`, `add_form` with a `guarantor_id`.
fn add_dependent(
    tx: &WriteTx<'_>,
    new: &NewDependent,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let patron = enrol(tx, &new.fields)?;
    let guarantor = Guarantor::Patron {
        patron: new.guarantor,
        relationship: new.relationship.clone(),
    };
    crate::guarantors::set(tx.connection(), patron, &[guarantor])?;
    Ok(PatronOutput::Added(patron))
}

/// Replaces a patron's details; a new category charges its fee when the library chose so
/// (enrolment-fee.md, item 6).
pub(crate) fn update_patron(
    tx: &WriteTx<'_>,
    update: &PatronUpdate,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let found: Option<(i64, i64)> = connection
        .query_row(
            "SELECT row_version, category_id FROM patrons WHERE id = ?1",
            [update.patron.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    let former = match found {
        None => return Err(refused(PatronRefusal::UnknownPatron)),
        Some((version, _)) if version != update.row_version => {
            return Err(refused(PatronRefusal::Stale));
        }
        Some((_, category)) => PatronCategoryId(category),
    };
    let (fields, expires) = ready(connection, &update.fields, update.patron.0)?;
    let mut values: Vec<Box<dyn rusqlite::ToSql + '_>> =
        values(&fields, expires).into_iter().collect();
    values.push(Box::new(update.patron.0));
    let assignments = COLUMNS
        .split(", ")
        .zip(1..)
        .map(|(column, n)| format!("{column} = ?{n}"))
        .collect::<Vec<_>>()
        .join(", ");
    // `assignments` is built from the constant column list, never from input.
    connection
        .execute(
            &format!(
                "UPDATE patrons SET {assignments}, row_version = row_version + 1
                 WHERE id = ?19"
            ),
            rusqlite::params_from_iter(values.iter()),
        )
        .map_err(StoreError::from)?;
    let asked = (&update.erase[..], &update.sensitive.shown[..]);
    crate::patron_fields::write_values(connection, update.patron.0, &fields, asked)?;
    // A move to a category that says never takes the guarantors (guarantors.md, item 5).
    crate::guarantors::drop_unallowed(connection).map_err(StoreError::from)?;
    if former != fields.category {
        let of = (fields.category, fields.branch);
        crate::enrolment_fees::charge(tx, update.patron, of, EnrolmentCharge::CategoryChange)?;
    }
    Ok(PatronOutput::Updated(update.patron))
}
