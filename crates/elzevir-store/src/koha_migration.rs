// SPDX-License-Identifier: GPL-3.0-or-later
//! `patrons.migrate_koha`: one write of the migration of patrons from Koha
//! (docs/specs/migration/koha-patrons.md). Koha's codes go only to the edge tables
//! `koha_codes` (branches) and `koha_keys` (categories, patrons).

use std::collections::BTreeMap;

use elzevir_app::circulation_rules::DueNoticeOwner;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::koha_migration::{
    KohaBatch, KohaBranch, KohaCategory, KohaMigrated, KohaPatron, KohaRestrictionKind,
};
use elzevir_app::patrons::{CategoryChange, MAX_NAME, PatronOutput, checked_category};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::due_notice::DueNotices;
use elzevir_domain::language::Language;
use elzevir_domain::patron::PatronCategoryId;
use elzevir_domain::suspension::RestrictionOrigin;
use rusqlite::{Connection, OptionalExtension, params};

use crate::next_id::next_id;
use crate::places::{Coded, by_code, set_code};
use crate::{CommandFailed, StoreError};

/// What `koha_keys` names. The numbers are stored.
#[derive(Clone, Copy)]
pub(crate) enum Keyed {
    Category = 1,
    Patron = 2,
    /// A returned loan, by `issue_id` (circulacao-do-koha.md, item 16).
    ReturnedLoan = 3,
    /// A patron attribute type, by `code` (patron-attributes.md, item 16).
    AttributeType = 4,
    /// An option of an attribute type, by `code` and `authorised_value`.
    AttributeOption = 5,
    /// An ended hold, by `reserve_id` (koha-circulation.md, item 20).
    EndedHold = 6,
    /// An active hold, by `reserve_id` (koha-circulation.md, item 5).
    ActiveHold = 31,
}

pub(crate) fn key(
    connection: &Connection,
    keyed: Keyed,
    key: &str,
) -> Result<Option<i64>, StoreError> {
    Ok(connection
        .query_row(
            "SELECT local_id FROM koha_keys WHERE kind = ?1 AND koha_key = ?2",
            params![keyed as i64, key],
            |row| row.get(0),
        )
        .optional()?)
}

pub(crate) fn set_key(
    connection: &Connection,
    keyed: Keyed,
    key: &str,
    id: i64,
) -> Result<(), StoreError> {
    connection.execute(
        "INSERT OR REPLACE INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
        params![keyed as i64, key, id],
    )?;
    Ok(())
}

/// Applies one write: branches, categories, the types of restriction, the payment methods, then patrons and
/// their restrictions.
pub(crate) fn apply(
    connection: &Connection,
    batch: &KohaBatch,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let mut done = KohaMigrated::default();
    for branch in &batch.branches {
        save_branch(connection, branch, &mut done)?;
    }
    for category in &batch.categories {
        save_category(connection, category, &mut done)?;
    }
    for name in &batch.restriction_types {
        // Names are unique whatever the case: one the register has stays as it is.
        done.restriction_types += connection
            .execute(
                "INSERT OR IGNORE INTO restriction_types (name) VALUES (?1)",
                [name],
            )
            .map_err(StoreError::from)?;
    }
    for name in &batch.payment_methods {
        done.payment_methods += connection
            .execute(
                "INSERT OR IGNORE INTO patron_payment_methods (name, is_cash) VALUES (?1, ?2)",
                params![name, batch.cash_methods.contains(name)],
            )
            .map_err(StoreError::from)?;
    }
    for patron in &batch.patrons {
        add_patron(connection, patron, &mut done)?;
    }
    Ok(PatronOutput::KohaMigrated(done))
}

/// Item 5: the branch with the code takes Koha's data; a new code is a new branch.
fn save_branch(
    connection: &Connection,
    branch: &KohaBranch,
    done: &mut KohaMigrated,
) -> Result<(), StoreError> {
    let values = params![
        branch.name,
        branch.address,
        branch.phone,
        branch.email,
        branch.url
    ];
    if let Some(id) = by_code(connection, Coded::Branch, &branch.code)? {
        connection.execute(
            "UPDATE branches SET name = ?1, address = ?2, phone = ?3, email = ?4, url = ?5,
                 row_version = row_version + 1
             WHERE id = ?6",
            params![
                branch.name,
                branch.address,
                branch.phone,
                branch.email,
                branch.url,
                id
            ],
        )?;
        crate::registries::prefix_from_koha_code(connection, id, &branch.code)?;
        save_network(connection, id, branch)?;
        save_requests_mail(connection, id, branch)?;
        offer_registration(connection, id, branch)?;
        save_public(connection, id, branch)?;
        save_pickup(connection, id, branch)?;
        done.branches_updated += 1;
    } else {
        connection.execute(
            concat!(
                "INSERT INTO branches (id, name, address, phone, email, url) VALUES (",
                next_id!(branches),
                ", ?1, ?2, ?3, ?4, ?5)"
            ),
            values,
        )?;
        let id = connection.last_insert_rowid();
        set_code(connection, Coded::Branch, id, &branch.code)?;
        crate::registries::prefix_from_koha_code(connection, id, &branch.code)?;
        save_network(connection, id, branch)?;
        save_requests_mail(connection, id, branch)?;
        offer_registration(connection, id, branch)?;
        save_public(connection, id, branch)?;
        save_pickup(connection, id, branch)?;
        done.branches_created += 1;
    }
    Ok(())
}

/// The network Koha had for the branch (`branchip`); without one, what the library typed stays
/// (staff-profiles.md, item 60).
fn save_network(connection: &Connection, id: i64, branch: &KohaBranch) -> Result<(), StoreError> {
    match branch.network.as_deref() {
        Some(network) => crate::registries::set_work_network(connection, id, Some(network)),
        None => Ok(()),
    }
}

/// The address Koha had for the messages about requests (`branchillemail`); without one, what
/// the library typed stays (interlibrary-loan.md, item 99).
fn save_requests_mail(
    connection: &Connection,
    id: i64,
    branch: &KohaBranch,
) -> Result<(), StoreError> {
    match branch.requests_email.as_deref() {
        Some(email) => crate::registries::set_requests_mail(connection, id, Some(email)),
        None => Ok(()),
    }
}

/// Marks the branch for who enrols on the OPAC to choose, when Koha listed it; otherwise the
/// library's own mark stays (patron-account.md, item 35).
fn offer_registration(
    connection: &Connection,
    id: i64,
    branch: &KohaBranch,
) -> Result<(), StoreError> {
    if branch.registration_offered {
        crate::self_registration::offer_branch(connection, BranchId(id), true)?;
    }
    Ok(())
}

/// Keeps out of the OPAC a branch that Koha does not show there (docs/specs/opac/branches.md,
/// item 11); a Koha that does not say leaves it as it is.
fn save_public(connection: &Connection, id: i64, branch: &KohaBranch) -> Result<(), StoreError> {
    match branch.public {
        Some(shown) => Ok(crate::registries::show_in_the_opac(
            connection,
            BranchId(id),
            shown,
        )?),
        None => Ok(()),
    }
}

/// Keeps the holds away from a branch where Koha lets nobody pick one up
/// (docs/specs/circulation/holds.md, item 5b); a Koha that does not say leaves it as it is.
fn save_pickup(connection: &Connection, id: i64, branch: &KohaBranch) -> Result<(), StoreError> {
    match branch.pickup {
        Some(taken) => Ok(crate::registries::take_pickup(
            connection,
            BranchId(id),
            taken,
        )?),
        None => Ok(()),
    }
}

/// Keep the code visible even at the name limit. A local category may already have the suffix.
fn separate_name(connection: &Connection, name: &str, code: &str) -> Result<String, StoreError> {
    let code: String = code.chars().take(MAX_NAME / 2).collect();
    let mut taken = connection.prepare_cached("SELECT 1 FROM patron_categories WHERE name = ?1")?;
    let mut n = 1_usize;
    loop {
        let suffix = if n == 1 {
            format!(" ({code})")
        } else {
            format!(" ({code}) {n}")
        };
        let prefix: String = name
            .chars()
            .take(MAX_NAME.saturating_sub(suffix.chars().count()))
            .collect();
        let candidate = format!("{}{suffix}", prefix.trim_end());
        if !taken.exists([&candidate])? {
            return Ok(candidate);
        }
        n += 1;
    }
}

/// Item 7: reuse a category by name only if another code has not claimed it.
fn save_category(
    connection: &Connection,
    category: &KohaCategory,
    done: &mut KohaMigrated,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if key(connection, Keyed::Category, &category.code)?.is_some() {
        return Ok(());
    }
    let change = checked_category(CategoryChange::Create {
        name: category.name.clone(),
        enrolment: category.enrolment,
    })
    .map_err(|refusal| CommandFailed::Rejected(WriteRefusal::Patrons(refusal)))?;
    let CategoryChange::Create { name, enrolment } = change else {
        return Err(StoreError::Sqlite("a category check changed its kind".to_owned()).into());
    };
    let named: Option<(i64, bool)> = connection
        .query_row(
            "SELECT c.id, EXISTS (SELECT 1 FROM koha_keys WHERE kind = ?2 AND local_id = c.id)
             FROM patron_categories c WHERE c.name = ?1",
            params![name, Keyed::Category as i64],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    let id = if let Some((id, false)) = named {
        done.categories_linked += 1;
        id
    } else {
        let name = if named.is_some() {
            separate_name(connection, &name, &category.code)?
        } else {
            name
        };
        let (months, until) = crate::patrons::enrolment_columns(enrolment);
        connection
            .execute(
                concat!(
                    "INSERT INTO patron_categories (id, name, enrolment_months, enrolment_until)
                 VALUES (",
                    next_id!(patron_categories),
                    ", ?1, ?2, ?3)"
                ),
                params![name, months, until],
            )
            .map_err(StoreError::from)?;
        done.categories_created += 1;
        connection.last_insert_rowid()
    };
    set_key(connection, Keyed::Category, &category.code, id)?;
    // A category found by name keeps its own notices unless Koha's has some (due-notices.md,
    // item 16).
    if category.due_notices != DueNotices::default() {
        let owner = DueNoticeOwner::Category(PatronCategoryId(id));
        crate::due_notices::write(connection, owner, category.due_notices)
            .map_err(StoreError::from)?;
    }
    // Alike for its guarantee rules and limits (guarantors.md, item 15).
    let guarantee = category.guarantee;
    if !guarantee.is_default() {
        crate::guarantors::set_category(
            connection,
            PatronCategoryId(id),
            (guarantee.rule, guarantee.may_guarantee),
            guarantee.limits,
        )?;
    }
    if category.expiry_notice {
        crate::expiry_notices::set_category(connection, PatronCategoryId(id), true)?;
    }
    if let Some(range) = category.ages {
        crate::category_ages::set_range(connection, PatronCategoryId(id), range)?;
    }
    if let Some(rule) = &category.self_renewal {
        crate::self_renewal::set_category(connection, PatronCategoryId(id), rule)?;
    }
    if category.long_overdue_spared {
        crate::long_overdue::spare(connection, PatronCategoryId(id), true)?;
    }
    if category.shelf_pickup_allowed {
        crate::shelf_pickup::allow(connection, PatronCategoryId(id), true)?;
    }
    if let Some(limit) = category.checkout_debt_limit {
        crate::policy_exceptions::from_koha(connection, PatronCategoryId(id), limit)?;
    }
    if category.registration_waits {
        crate::self_registration::mark_category(connection, PatronCategoryId(id), true)?;
    }
    if category.suggestions_refused {
        crate::purchase_suggestions::mark_category(connection, PatronCategoryId(id), false)?;
    }
    Ok(())
}

/// Items 11 to 15: the patron, unless a former run added it or the card is taken.
fn add_patron(
    connection: &Connection,
    patron: &KohaPatron,
    done: &mut KohaMigrated,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let number = patron.borrowernumber.to_string();
    if let Some(id) = key(connection, Keyed::Patron, &number)? {
        done.already_migrated += 1;
        // A run before the passwords came (item 12) left them out; a set one stays.
        done.passwords += set_password(connection, id, patron, "password_hash IS NULL")?;
        return Ok(());
    }
    let taken = connection
        .query_row(
            "SELECT 1 FROM patrons WHERE cardnumber = ?1",
            [&patron.cardnumber],
            |_| Ok(()),
        )
        .optional()
        .map_err(StoreError::from)?
        .is_some();
    if taken {
        done.cardnumber_taken.push(patron.borrowernumber);
        return Ok(());
    }
    let missing = |what: &str| StoreError::Sqlite(format!("Koha {what} not in this migration"));
    let branch = by_code(connection, Coded::Branch, &patron.branch)?.ok_or(missing("branch"))?;
    let category =
        key(connection, Keyed::Category, &patron.category)?.ok_or(missing("category"))?;
    let fields = patron.fields(BranchId(branch), PatronCategoryId(category));
    let PatronOutput::Added(id) = crate::patrons::add(connection, &fields)? else {
        return Err(StoreError::Sqlite("adding a patron answered otherwise".to_owned()).into());
    };
    set_key(connection, Keyed::Patron, &number, id.0)?;
    // Koha's own preferences replace the copy of the category's that adding made.
    crate::due_notices::write(connection, DueNoticeOwner::Patron(id), patron.due_notices)
        .map_err(StoreError::from)?;
    connection
        .execute(
            "UPDATE patrons SET auto_renew = ?2, notice_language = ?3, last_active_on = ?4
             WHERE id = ?1",
            params![
                id.0,
                patron.auto_renew,
                patron.notice_language.map(Language::tag),
                patron.last_active.map(|day| day.to_string())
            ],
        )
        .map_err(StoreError::from)?;
    done.passwords += set_password(connection, id.0, patron, "1")?;
    add_guarantee(connection, id.0, patron)?;
    let mut closing = None;
    for restriction in &patron.restrictions {
        let (kind, type_name, comment) = match &restriction.kind {
            KohaRestrictionKind::Suspension => ("SUSPENSION", None, None),
            KohaRestrictionKind::Overdues => ("OVERDUES", None, None),
            KohaRestrictionKind::FailedNotice => ("NOTICE_FAILURE_SUSPENSION", None, None),
            KohaRestrictionKind::Manual { type_name, comment } => {
                ("MANUAL", type_name.as_deref(), comment.as_deref())
            }
            // The switch gives every mark its words before writing.
            KohaRestrictionKind::Marked(_) => ("MANUAL", None, None),
        };
        // One a rule made says that it came from Koha; one of the staff says who and why.
        let origin = (kind != "MANUAL")
            .then(|| crate::restrictions::stored_origin(&RestrictionOrigin::Koha))
            .transpose()
            .map_err(StoreError::from)?;
        connection
            .execute(
                "INSERT INTO patron_restrictions
                     (patron_id, kind, expires, created_at, type_name, reason, patron_text,
                      origin)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7)",
                params![
                    id.0,
                    kind,
                    restriction.expires.map(|day| day.to_string()),
                    restriction.created_at,
                    type_name,
                    comment,
                    origin,
                ],
            )
            .map_err(StoreError::from)?;
        if restriction.discharge {
            closing = Some(connection.last_insert_rowid());
        }
        done.restrictions += 1;
    }
    done.discharges += crate::discharges::migrate(connection, id, &patron.discharges, closing)
        .map_err(StoreError::from)?;
    done.messages += crate::patron_messages::migrate(connection, id, &patron.messages)?;
    done.policy_answers += crate::policy_answers::migrate(connection, id, patron.policy_answer)?;
    done.patrons_added += 1;
    Ok(())
}

/// The guarantee's choices and their guarantor outside the library (guarantors.md,
/// item 15).
fn add_guarantee(connection: &Connection, id: i64, patron: &KohaPatron) -> Result<(), StoreError> {
    let view = patron.guarantor_view;
    connection.execute(
        "UPDATE patrons SET guarantor_sees_checkouts = ?2, guarantor_sees_fines = ?3
         WHERE id = ?1",
        params![id, i64::from(view.checkouts), i64::from(view.fines)],
    )?;
    if let Some(outside) = &patron.outside_guarantor {
        connection.execute(
            "INSERT INTO patron_guarantors (guarantee_id, name, relationship)
             VALUES (?1, ?2, ?3)",
            params![id, outside.name, outside.relationship],
        )?;
    }
    Ok(())
}

/// Gives the patron Koha's hash when `condition`, a constant of this file, holds; 1 when
/// it did.
fn set_password(
    connection: &Connection,
    id: i64,
    patron: &KohaPatron,
    condition: &'static str,
) -> Result<usize, StoreError> {
    let Some(hash) = &patron.password_hash else {
        return Ok(0);
    };
    // `condition` is one of two constants above, never input.
    Ok(connection.execute(
        &format!(
            "UPDATE patrons SET password_hash = ?1, password_set_by_staff = ?3
              WHERE id = ?2 AND {condition}"
        ),
        params![hash, id, patron.password_set_by_staff],
    )?)
}

impl crate::ElzevirStore {
    /// Whether the catalog has an Instance or the store holds a patron migrated from Koha,
    /// which makes the folder unfit for `switch-from-koha` (troca-do-koha.md, item 3).
    ///
    /// # Errors
    /// The database could not be read.
    pub fn holds_catalog_or_koha_patrons(&self) -> Result<bool, StoreError> {
        self.readers()
            .read(|connection| {
                connection.query_row(
                    "SELECT EXISTS (SELECT 1 FROM instances)
                         OR EXISTS (SELECT 1 FROM koha_keys WHERE kind = ?1)",
                    params![Keyed::Patron as i64],
                    |row| row.get(0),
                )
            })
            .map_err(StoreError::from)
    }

    /// Each patron category of Koha the switch brought, by its code.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the database cannot be read.
    pub fn koha_patron_categories(&self) -> Result<BTreeMap<String, PatronCategoryId>, StoreError> {
        Ok(self.readers().read(|c| {
            c.prepare("SELECT koha_key, local_id FROM koha_keys WHERE kind = ?1")?
                .query_map([Keyed::Category as i64], |row| {
                    Ok((row.get(0)?, PatronCategoryId(row.get(1)?)))
                })?
                .collect::<Result<_, rusqlite::Error>>()
        })?)
    }

    /// The Instances whose statements hold an address of Koha's `opac-retrieve-file.pl`,
    /// as a locator of their own or of a supplementary content, in Instance order
    /// (deposit.md, item 28).
    ///
    /// # Errors
    /// The database could not be read.
    pub fn koha_upload_instances(&self) -> Result<Vec<InstanceId>, StoreError> {
        self.readers()
            .read(|connection| {
                connection
                    .prepare(
                        "SELECT DISTINCT coalesce(s.subject_id, p.subject_id)
                         FROM statements s LEFT JOIN statements p ON p.id = s.parent
                         WHERE s.iri LIKE '%opac-retrieve-file.pl%'
                           AND coalesce(s.subject_kind, p.subject_kind) = 3
                         ORDER BY 1",
                    )?
                    .query_map([], |row| row.get(0).map(InstanceId))?
                    .collect()
            })
            .map_err(StoreError::from)
    }
}
