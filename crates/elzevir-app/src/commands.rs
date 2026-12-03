// SPDX-License-Identifier: GPL-3.0-or-later
//! Typed write commands (docs/architecture/05-implementation-decisions.md, §1).
//!
//! Every change to an institution's data is one of these values, sent to the writer
//! thread. Commands that change credentials use a separate audit payload.

use std::collections::BTreeSet;

use elzevir_domain::patron::PatronId;
use serde::{Deserialize, Serialize};

use crate::board::{BoardCommand, BoardOutput, BoardRefusal};
use crate::catalog::{CatalogCommand, CatalogOutput, CatalogRefusal};
use crate::circulation_rules::{CirculationCommand, CirculationOutput, CirculationRefusal};
use crate::patrons::{CategoryChange, PatronCommand, PatronOutput, PatronRefusal};
use crate::staff::{Permission, StaffId};

/// Every write the application can make.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WriteCommand {
    /// Internal, owner-bound report revision. Excluded from generic command input.
    #[serde(skip)]
    SaveReport(StaffId, crate::reports::studio::Draft),
    /// In-process repository operation. Its operator must come from an authorized session.
    #[serde(skip)]
    Repository(Box<crate::repository::RepositoryCommand>),
    /// Atomic import of independently identified semantic authorities.
    #[serde(skip)]
    ImportAuthorities(Box<crate::import::authority::Command>),
    /// Reviewed circulation import submitted by a private batch owner.
    #[serde(skip)]
    ImportMovements(Box<crate::import::movements::Command>),
    /// Atomic import of private registration fields.
    #[serde(skip)]
    ImportPatrons(Box<crate::import::patron::Command>),
    /// Confirm both independent entity classes in one writer transaction.
    #[serde(skip)]
    ImportRegistrations(Box<crate::import::independent::RegistrationCommand>),
    /// Staff account management.
    Staff(StaffCommand),
    /// Catalog: records, items and their vocabularies.
    Catalog(CatalogCommand),
    /// Patrons and their categories.
    Patrons(PatronCommand),
    /// Circulation: rules, and later loans.
    Circulation(CirculationCommand),
    /// The notice board of the homes.
    Board(BoardCommand),
}

/// Staff account commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StaffCommand {
    /// Changes a local administrator's assignment for individual loan reports.
    SetReportBranch {
        /// Target staff login in this institution.
        login: String,
        /// Branch ID for checkouts issued and returns received here.
        branch: i64,
        /// Whether to grant or revoke this assignment.
        grant: bool,
    },
    /// Creates an account.
    Create {
        /// Unique login.
        login: String,
        /// Argon2id hash (PHC string).
        password_hash: String,
        /// Granted permissions.
        permissions: BTreeSet<Permission>,
    },
}

#[derive(Serialize)]
#[serde(untagged)]
enum AuditPayload<'a> {
    Report {
        report_id: i64,
        previous_revision: i64,
    },
    Repository(serde_json::Value),
    Staff {
        target: &'a str,
    },
    Patron {
        target: PatronId,
        access_enabled: bool,
    },
    Registration {
        rows: usize,
    },
    Command(&'a WriteCommand),
}

/// What a successful command returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteOutput {
    /// Identifier of the saved report.
    ReportSaved(i64),
    /// Optional receipt for a repository upload.
    Repository(Option<Box<crate::repository::UploadReceipt>>),
    /// Authority review counts after confirmation.
    AuthoritiesImported(crate::import::independent::Review),
    /// Only aggregate private registration counts leave the writer.
    PatronsImported(crate::import::patron::Review),
    /// Reviewed circulation events committed.
    MovementsImported,
    /// Both reviewed class imports committed.
    RegistrationsImported,
    /// A report branch assignment was applied.
    ReportBranchUpdated,
    /// A staff account was created.
    StaffCreated(StaffId),
    /// A catalog command succeeded.
    Catalog(CatalogOutput),
    /// A patron command succeeded.
    Patrons(PatronOutput),
    /// A circulation command succeeded.
    Circulation(CirculationOutput),
    /// A board command succeeded.
    Board(BoardOutput),
}

/// Why a command was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WriteRefusal {
    /// The report changed or this revision cannot be saved.
    #[error("report revision refused")]
    ReportRevision,
    /// Domain refusal from the repository.
    #[error(transparent)]
    Repository(crate::repository::RepositoryError),
    /// Idempotent replay rolls back its redundant audit entry.
    #[error("repository upload already committed")]
    RepositoryReplay(Box<crate::repository::UploadReceipt>),
    /// Authority confirmation lost its reviewed identity, version or authorization.
    #[error("authority import requires a new authorized review")]
    AuthorityImport,
    /// Private registration plan is stale, unauthorized or conflicts with a native patron.
    #[error("registration import requires a new authorized review")]
    PatronImport,
    /// Circulation evidence or authorization changed.
    #[error("movement import requires a new authorized review")]
    MovementImport,
    /// Assignment requires an existing operator and branch.
    #[error("unknown staff login or branch")]
    UnknownReportAssignment,
    /// The login is already taken.
    #[error("login `{0}` is already in use")]
    LoginTaken(String),
    /// A catalog command was refused.
    #[error(transparent)]
    Catalog(#[from] CatalogRefusal),
    /// A patron command was refused.
    #[error(transparent)]
    Patrons(#[from] PatronRefusal),
    /// A circulation command was refused.
    #[error(transparent)]
    Circulation(#[from] CirculationRefusal),
    /// A board command was refused.
    #[error(transparent)]
    Board(#[from] BoardRefusal),
}

impl WriteCommand {
    /// Payload stored alongside the actor and action. Credential changes record the target
    /// and, for patrons, whether OPAC access was enabled. Other commands keep their
    /// existing representation for readers such as the catalog history.
    #[must_use]
    pub fn audit_payload(&self) -> impl Serialize {
        match self {
            Self::SaveReport(_, draft) => AuditPayload::Report {
                report_id: draft.id,
                previous_revision: draft.revision,
            },
            Self::ImportMovements(cmd) => AuditPayload::Registration {
                rows: cmd.document.rows().len(),
            },
            Self::ImportRegistrations(cmd) => AuditPayload::Registration {
                rows: cmd.patrons.as_ref().map_or(0, |p| p.rows.len())
                    + cmd
                        .authorities
                        .as_ref()
                        .map_or(0, |a| a.document.prepared().units.len())
                    + cmd.catalog.as_ref().map_or(0, |c| c.records.len()),
            },
            Self::ImportAuthorities(cmd) => AuditPayload::Registration {
                rows: cmd.document.prepared().units.len(),
            },
            Self::ImportPatrons(cmd) => AuditPayload::Registration {
                rows: cmd.rows.len(),
            },
            Self::Repository(cmd) => AuditPayload::Repository(cmd.audit_payload()),
            Self::Staff(StaffCommand::Create { login, .. }) => {
                AuditPayload::Staff { target: login }
            }
            Self::Patrons(PatronCommand::SetPassword {
                patron,
                password_hash,
            }) => AuditPayload::Patron {
                target: *patron,
                access_enabled: password_hash.is_some(),
            },
            _ => AuditPayload::Command(self),
        }
    }

    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::SaveReport(_, _) => "reports.save",
            Self::ImportMovements(_) => "movements.import",
            Self::ImportRegistrations(_) => "registrations.import",
            Self::ImportAuthorities(_) => "authorities.import",
            Self::ImportPatrons(_) => "patrons.import",
            Self::Repository(cmd) => cmd.kind(),
            Self::Staff(StaffCommand::SetReportBranch { .. }) => "staff.report_branch",
            Self::Staff(StaffCommand::Create { .. }) => "staff.create",
            Self::Catalog(CatalogCommand::CreateBranch { .. }) => "catalog.create_branch",
            Self::Catalog(CatalogCommand::CreatePolicy { .. }) => "catalog.create_policy",
            Self::Catalog(CatalogCommand::CreateHub { .. }) => "catalog.create_hub",
            Self::Catalog(CatalogCommand::AddRecord(_)) => "catalog.add_record",
            Self::Catalog(CatalogCommand::AddItem(_)) => "catalog.add_item",
            Self::Catalog(CatalogCommand::ImportRecord(_)) => "catalog.import_record",
            Self::Catalog(CatalogCommand::ReplaceRecord { .. }) => "catalog.replace_record",
            Self::Catalog(CatalogCommand::UpdateWork(_)) => "catalog.update_work",
            Self::Catalog(CatalogCommand::UpdateInstance(_)) => "catalog.update_instance",
            Self::Catalog(CatalogCommand::AddInstance(_)) => "catalog.add_instance",
            Self::Catalog(CatalogCommand::SaveItems(_)) => "catalog.save_items",
            Self::Catalog(CatalogCommand::ChangeItems(_)) => "catalog.change_items",
            Self::Catalog(CatalogCommand::ChangeSavedList(_)) => "catalog.change_saved_list",
            Self::Catalog(CatalogCommand::NameCodes(_)) => "catalog.name_codes",
            Self::Catalog(CatalogCommand::ChangeRegistry(_)) => "catalog.change_registry",
            Self::Catalog(CatalogCommand::SetTypeTranslations(_)) => {
                "catalog.set_type_translations"
            }
            Self::Catalog(CatalogCommand::SetStatements(_)) => "catalog.set_statements",
            Self::Catalog(CatalogCommand::EditStatements(_)) => "catalog.edit_statements",
            Self::Catalog(CatalogCommand::UpdateAgent(_)) => "catalog.update_agent",
            Self::Catalog(CatalogCommand::LinkAuthority(_)) => "catalog.link_authority",
            Self::Catalog(CatalogCommand::UpdateSubject(_)) => "catalog.update_subject",
            Self::Catalog(CatalogCommand::Inventory(_)) => "catalog.inventory",
            Self::Patrons(PatronCommand::ChangeCategory(change)) => match change {
                CategoryChange::Create { .. } => "patrons.create_category",
                CategoryChange::Update { .. } => "patrons.update_category",
                CategoryChange::Delete(_) => "patrons.delete_category",
            },
            Self::Patrons(PatronCommand::ChangeField(change)) => match **change {
                crate::patron_fields::FieldChange::Create(_) => "patrons.create_field",
                crate::patron_fields::FieldChange::Update { .. } => "patrons.update_field",
                crate::patron_fields::FieldChange::Delete(_) => "patrons.delete_field",
            },
            Self::Patrons(PatronCommand::Add(_)) => "patrons.add",
            Self::Patrons(PatronCommand::Update(_)) => "patrons.update",
            Self::Patrons(PatronCommand::View(_)) => "patrons.view",
            Self::Patrons(PatronCommand::RevealCpf(_)) => "patrons.reveal_cpf",
            Self::Patrons(PatronCommand::SetPassword { .. }) => "patrons.set_password",
            Self::Patrons(PatronCommand::SetReadingHistory { .. }) => "patrons.set_reading_history",
            Self::Patrons(PatronCommand::Anonymize(_)) => "patrons.anonymize",
            Self::Patrons(PatronCommand::Export(_)) => "patrons.export",
            Self::Patrons(PatronCommand::ApplyRetention { .. }) => "patrons.apply_retention",
            Self::Patrons(PatronCommand::MigrateKoha(_)) => "patrons.migrate_koha",
            Self::Patrons(PatronCommand::MigrateKohaCirculation(_)) => {
                "patrons.migrate_koha_circulation"
            }
            Self::Patrons(PatronCommand::MigrateKohaAccounts(_)) => "patrons.migrate_koha_accounts",
            Self::Patrons(PatronCommand::MigrateKohaHistory(_)) => "patrons.migrate_koha_history",
            Self::Patrons(PatronCommand::MigrateKohaRules(_)) => "patrons.migrate_koha_rules",
            Self::Patrons(PatronCommand::MigrateKohaCalendar(_)) => "patrons.migrate_koha_calendar",
            Self::Patrons(PatronCommand::MigrateKohaAttributes(_)) => {
                "patrons.migrate_koha_attributes"
            }
            Self::Patrons(PatronCommand::MigrateKohaStatuses(_)) => "patrons.migrate_koha_statuses",
            Self::Circulation(CirculationCommand::SetRules(_)) => "circ.set_rules",
            Self::Circulation(CirculationCommand::ChangeCalendar(_)) => "circ.change_calendar",
            Self::Circulation(CirculationCommand::Checkout(_)) => "circ.checkout",
            Self::Circulation(CirculationCommand::Checkin(_)) => "circ.checkin",
            Self::Circulation(CirculationCommand::Renew(_)) => "circ.renew",
            Self::Circulation(CirculationCommand::Pay(_)) => "circ.pay",
            Self::Circulation(CirculationCommand::SetItemStatus(_)) => "circ.set_item_status",
            Self::Circulation(CirculationCommand::ChangeStatusName(_)) => "circ.change_status_name",
            Self::Circulation(CirculationCommand::PlaceHold(_)) => "circ.place_hold",
            Self::Circulation(CirculationCommand::CancelHold(_)) => "circ.cancel_hold",
            Self::Circulation(CirculationCommand::SetHoldAside(_)) => "circ.set_hold_aside",
            Self::Circulation(CirculationCommand::ChargeOverdues { .. }) => "circ.charge_overdues",
            Self::Circulation(CirculationCommand::MarkLongOverdue { .. }) => {
                "circ.mark_long_overdue"
            }
            Self::Circulation(CirculationCommand::ExpireHolds { .. }) => "circ.expire_holds",
            Self::Circulation(CirculationCommand::SuspendHold(_)) => "circ.suspend_hold",
            Self::Circulation(CirculationCommand::ResumeSuspendedHolds { .. }) => {
                "circ.resume_suspended_holds"
            }
            Self::Circulation(CirculationCommand::SetOverdueNoticeRule(_)) => {
                "circ.set_overdue_notice_rules"
            }
            Self::Circulation(CirculationCommand::MarkNotice { .. }) => "circ.mark_notice",
            Self::Circulation(CirculationCommand::SetHoldNotice { .. }) => "circ.set_hold_notice",
            Self::Circulation(CirculationCommand::SetNoticeText { .. }) => "circ.set_notice_text",
            Self::Circulation(CirculationCommand::LiftRestriction { .. }) => {
                "circ.lift_restriction"
            }
            Self::Circulation(CirculationCommand::QueueOverdueNotices { .. }) => {
                "circ.queue_overdue_notices"
            }
            Self::Board(BoardCommand::Add(_)) => "board.add",
            Self::Board(BoardCommand::Update { .. }) => "board.update",
            Self::Board(BoardCommand::Remove { .. }) => "board.remove",
        }
    }

    /// The permission a staff member needs to submit this command. Checked where a person's
    /// request becomes a command; the writer trusts what it receives.
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            // Koha: `parameters.manage_circ_rules` for the rules, `tools.edit_calendar` for
            // the calendar; both are the administrators' here. A checkout is the desk's
            // (Koha: `circulate_remaining_permissions`), and so is a payment (Koha:
            // `updatecharges`), and so are holds (Koha: `reserveforothers`) and lifting a
            // restriction (Koha: `borrowers.edit_borrowers`), and marking printed notices as sent.
            Self::Circulation(
                CirculationCommand::Checkout(_)
                | CirculationCommand::Checkin(_)
                | CirculationCommand::Renew(_)
                | CirculationCommand::Pay(_)
                | CirculationCommand::PlaceHold(_)
                | CirculationCommand::CancelHold(_)
                | CirculationCommand::SetHoldAside(_)
                | CirculationCommand::LiftRestriction { .. }
                | CirculationCommand::MarkNotice { .. },
            )
            | Self::Patrons(PatronCommand::View(_) | PatronCommand::RevealCpf(_)) => {
                Permission::Circulation
            }
            // Koha: `tools.edit_additional_contents` for all news; here the staff notes are
            // the whole team's, as in the draft, and only what the public sees needs
            // administration (docs/specs/interface/noticeboard.md, item 3).
            Self::Board(command) if !command.is_public() => Permission::StaffInterface,
            Self::ImportMovements(_) => Permission::Circulation,
            Self::SaveReport(_, _) => Permission::ReportStudio,
            Self::Staff(_) | Self::Circulation(_) | Self::Board(_) => Permission::Administration,
            Self::Catalog(_)
            | Self::Repository(_)
            | Self::ImportAuthorities(_)
            | Self::ImportRegistrations(_) => Permission::Cataloguing,
            Self::Patrons(_) | Self::ImportPatrons(_) => Permission::Patrons,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::WorkUpdate;
    use elzevir_domain::catalog::WorkId;

    #[test]
    fn catalog_edits_need_cataloguing_and_staff_accounts_need_administration() {
        let edit = WriteCommand::Catalog(CatalogCommand::UpdateWork(Box::new(WorkUpdate {
            work: WorkId(1),
            row_version: 1,
            changes: Vec::new(),
        })));
        assert_eq!(edit.permission(), Permission::Cataloguing);
        assert_eq!(edit.kind(), "catalog.update_work");
        let account = WriteCommand::Staff(StaffCommand::Create {
            login: "ana".to_owned(),
            password_hash: String::new(),
            permissions: BTreeSet::new(),
        });
        assert_eq!(account.permission(), Permission::Administration);
    }

    #[test]
    fn permission_names_round_trip() {
        for permission in [
            Permission::StaffInterface,
            Permission::Administration,
            Permission::Cataloguing,
            Permission::Circulation,
            Permission::Patrons,
        ] {
            assert_eq!(Permission::from_name(permission.as_str()), Some(permission));
        }
    }
}
