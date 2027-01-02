// SPDX-License-Identifier: GPL-3.0-or-later
//! The application's command handler and port implementations on SQLite.

use std::collections::BTreeSet;

use elzevir_app::circulation_settings::CirculationSettingsStore as _;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::{Permission, StaffAccount, StaffDirectory, StaffDirectoryError, StaffId};
use rusqlite::{ErrorCode, OptionalExtension, params};

use crate::purchase_suggestions;
use crate::reports::library as reports;
use crate::{CommandFailed, CommandHandler, Store, StoreError, WriteTx};

/// Applies [`WriteCommand`]s with SQL. Holds no state: the database is the state.
#[derive(Debug, Default)]
pub struct ElzevirHandler;

/// A store running the application's commands.
pub type ElzevirStore = Store<ElzevirHandler>;

/// Observe admin membership on a checkpointed, stationary institution database.
/// The caller must hold the institution lock until the read completes.
///
/// # Errors
/// Refuses uncheckpointed journals, unsafe paths, unreadable and unsupported schemas.
pub fn inspect_offline_administrator(path: &std::path::Path) -> Result<bool, StoreError> {
    use rusqlite::{Connection, OpenFlags};
    let unavailable = || StoreError::Backup("offline institution unavailable".to_owned());
    if !std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file()) {
        return Err(unavailable());
    }
    for suffix in ["-wal", "-journal"] {
        let mut sidecar = path.as_os_str().to_owned();
        sidecar.push(suffix);
        match std::fs::symlink_metadata(sidecar) {
            Ok(meta) if meta.is_file() && meta.len() == 0 => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err(unavailable()),
        }
    }
    let absolute = std::path::absolute(path).map_err(|_| unavailable())?;
    let mut uri = url::Url::from_file_path(absolute).map_err(|()| unavailable())?;
    // immutable prevents SQLite from creating -wal or -shm on first contact.
    uri.set_query(Some("immutable=1&mode=ro"));
    let conn = Connection::open_with_flags(
        uri.as_str(),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )?;
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if !(1..=crate::supported_schema_version()).contains(&version) {
        return Err(unavailable());
    }
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM staff_permissions p JOIN staff_accounts a ON a.id = p.staff_id WHERE p.permission IN (?1, 'administration'))",
        [Permission::System.as_str()], |r| r.get(0))?)
}

impl CommandHandler for ElzevirHandler {
    type Command = WriteCommand;
    type Output = WriteOutput;
    type Rejection = WriteRefusal;

    fn kind(command: &WriteCommand) -> &'static str {
        command.inner().kind()
    }

    fn audit_payload(command: &WriteCommand) -> impl serde::Serialize {
        command.inner().audit_payload()
    }

    fn listed(command: &WriteCommand) -> bool {
        !matches!(command, WriteCommand::Staff(StaffCommand::SystemCall(_)))
    }

    fn alone(command: &WriteCommand) -> bool {
        command.inner().writes_a_page()
    }

    fn apply(
        &mut self,
        tx: &WriteTx<'_>,
        command: &WriteCommand,
    ) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        // Before anything is read: a command of a module that is off is refused to anyone
        // (docs/specs/operations/modules.md, item 15).
        if let Some(module) = command.module()
            && !tx.modules().is_on(module)
        {
            return Err(CommandFailed::Rejected(WriteRefusal::ModuleOff(module)));
        }
        // What asks once is the write inside, from here on.
        let once = match command {
            WriteCommand::Once(once) => Some(once.as_ref()),
            _ => None,
        };
        let command = command.inner();
        crate::staff_profiles::check_actor(tx, command)?;
        if let Some(once) = once {
            crate::system_requests::check(tx.connection(), once)?;
        }
        let output = dispatch(tx, command)?;
        if let Some(once) = once {
            crate::system_requests::keep(tx.connection(), once, &output)?;
        }
        // Every command goes into the history of what it touched
        // (docs/specs/catalog/history.md, section 4).
        crate::audit_entities::mark(
            tx,
            command.kind(),
            &elzevir_app::audit_entities::touched(command, &output),
        )?;
        // Whatever the command, an Item whose availability moved has its Instance
        // reindexed with it (docs/specs/catalog/advanced-search.md, item 33).
        crate::availability::announce(tx)?;
        // And the title of a hold or of an Item that changed has the branches that pull
        // chosen again (docs/specs/circulation/holds-to-pull.md, item 18).
        crate::hold_designations::announce(tx)?;
        // And a purchase suggestion that changed is reindexed in the acquisitions' index
        // (docs/specs/acquisitions/suggestions.md, item 25).
        crate::suggestion_index::announce(tx)?;
        // And a vendor whose names or activity changed (docs/specs/acquisitions/vendors.md,
        // item 24).
        crate::vendor_index::announce(tx)?;
        // And an order line whose basket, record, fund or status changed
        // (docs/specs/acquisitions/orders.md, item 23).
        crate::order_line_index::announce(tx)?;
        crate::invoice_index::announce(tx)?;
        // And an agent or subject whose heading, variant forms or usage changed is
        // reindexed in the authorities' index (docs/specs/catalog/editing.md, item 63).
        crate::authority_index::announce(tx)?;
        // And a Work left, or stored, with no Instance (docs/specs/catalog/moving.md, item
        // 28).
        crate::lone_works::announce(tx)?;
        // Last, the records announced above are read again for what the library expects of
        // a record (docs/specs/catalog/quality-rules.md, item 7).
        crate::quality_rules::refresh(tx)?;
        // And the first copy an order or a gift brought puts its record before who catalogs it
        // (item 27 there).
        crate::titles_to_catalog::react(tx)?;
        Ok(output)
    }
}

// Kept apart so that `dispatch` stays within the function length limit.
fn import_registrations(
    tx: &WriteTx<'_>,
    command: &elzevir_app::import::independent::RegistrationCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let elzevir_app::import::independent::RegistrationCommand {
        origin,
        patrons,
        authorities,
        catalog,
    } = command;
    let actor = tx.actor();
    let refused = || CommandFailed::Rejected(WriteRefusal::AuthorityImport);
    if !mixed_permissions(tx.connection(), actor.ok_or_else(refused)?)?
        || (patrons.is_none() && authorities.is_none() && catalog.is_none())
        || (catalog.as_ref().is_some_and(|c| c.checkpoint.is_some())
            && (patrons.is_some() || authorities.is_some()))
        || patrons
            .as_ref()
            .is_some_and(|p| !p.mixed || &p.origin != origin)
        || authorities.as_ref().is_some_and(|a| &a.origin != origin)
    {
        return Err(refused());
    }
    let selection = catalog
        .as_ref()
        .map(|c| {
            crate::joint_catalog::revalidate(
                tx,
                origin,
                c,
                authorities.as_ref().map(|a| &a.document),
            )
        })
        .transpose()?;
    if let Some(p) = patrons {
        crate::patron_import::apply(tx, p)?;
    }
    if let Some(a) = authorities {
        crate::authority_import::apply(tx, a)?;
    }
    if let (Some(command), Some(create)) = (catalog, selection) {
        crate::joint_catalog::apply(tx, origin, command, create)?;
    }
    Ok(WriteOutput::RegistrationsImported)
}

/// Applies one command of the application.
#[expect(clippy::too_many_lines, reason = "one arm for each kind of command")]
fn dispatch(
    tx: &WriteTx<'_>,
    command: &WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    match command {
        WriteCommand::Once(once) => dispatch(tx, &once.command),
        WriteCommand::ChangeReportLibrary {
            owner,
            report_id,
            change,
        } => reports::apply_change(tx, *owner, *report_id, change),
        WriteCommand::ChangeReportGroup { by, group, change } => {
            reports::institution::change_group(tx, *by, *group, change)
        }
        WriteCommand::RecordReportRun(operator, run) => reports::record_run(tx, *operator, run),
        WriteCommand::KeepReportResult(operator, keep) => reports::kept::keep(tx, *operator, keep),
        WriteCommand::DeleteReportResult(by, report_id, result) => {
            reports::kept::delete(tx, *by, *report_id, *result)
        }
        WriteCommand::ChangeReportAddress(by, change) => reports::address::change(tx, *by, change),
        WriteCommand::ChangeReportSchedule(by, cmd) => reports::schedules::change(tx, *by, cmd),
        WriteCommand::NoteReportSchedule(note) => reports::schedules::note(tx, note),
        WriteCommand::ReportDelivery(command) => reports::deliveries::apply(tx, command),
        WriteCommand::SaveReport(owner, draft) => reports::save(tx, *owner, draft),
        WriteCommand::ImportMovements(cmd) => crate::movement_import::apply(tx, cmd),
        WriteCommand::ImportRecipe(page) => crate::recipe_catalog::write(tx, page),
        WriteCommand::ConfirmRecipe(command) => crate::recipe_confirm::apply(tx, command),
        WriteCommand::ImportRecipePatrons(page) => crate::recipe_patrons::write(tx, page),
        // The audit row written before every command is the whole record: the batch's
        // files are removed by the import service once this commits.
        WriteCommand::CancelImportBatch(_) => Ok(WriteOutput::ImportBatchCancelled),
        WriteCommand::ImportRegistrations(command) => import_registrations(tx, command),
        WriteCommand::ImportAuthorities(cmd) => crate::authority_import::apply(tx, cmd),
        WriteCommand::MigrateKohaAuthorities(batch) => crate::koha_authorities::apply(tx, batch),
        WriteCommand::MigrateKohaList(list) => crate::koha_lists::apply(tx, list),
        WriteCommand::BringReportGroups(shelves) => reports::institution::bring_groups(tx, shelves),
        WriteCommand::BringKohaCash(register) => crate::koha_cash::apply(tx, register),
        WriteCommand::BringKohaRotations(batch) => crate::koha_rotations::apply(tx, batch),
        WriteCommand::BringKohaHomeDelivery(batch) => crate::koha_home_delivery::apply(tx, batch),
        WriteCommand::BringKohaEdi(batch) => crate::edi::koha::apply(tx, batch),
        WriteCommand::BringKohaEdiFiles(files) => crate::edi::koha::add_files(tx, files),
        WriteCommand::BringKohaSales(batch) => crate::koha_sales::apply(tx, batch),
        WriteCommand::BringKohaInterlibrary(batch) => crate::interlibrary::koha::bring(tx, batch),
        WriteCommand::BringKohaOnline(batch) => crate::online_collection::bring(tx, batch),
        WriteCommand::BringKohaCourse(course) => crate::courses::koha::bring(tx, course),
        WriteCommand::MigrateKohaLabelBatches(cmd) => crate::koha_label_batches::apply(tx, cmd),
        WriteCommand::MigrateKohaCardBatches(cmd) => crate::koha_card_batches::apply(tx, cmd),
        // The audit row the writer has just written is the whole effect (koha-cutover.md,
        // item 11a).
        WriteCommand::KohaSwitchReported(_) => Ok(WriteOutput::KohaSwitchReportRecorded),
        WriteCommand::KohaSwitchPreviewed(_) => Ok(WriteOutput::KohaSwitchPreviewRecorded),
        WriteCommand::KohaSwitchAccepted(accepted) => {
            crate::koha_switch_report::check_acceptance(tx, accepted)
        }
        // Likewise, the files are already gone; the row records who removed what, and why
        // (backup.md, "The previous copy").
        WriteCommand::PreviousCopyRemoved(_) => Ok(WriteOutput::PreviousCopyRemovalRecorded),
        WriteCommand::PreviousCopyPutBack(_) => Ok(WriteOutput::PreviousCopyPutBackRecorded),
        WriteCommand::RestoreLeftoversRemoved(_) => {
            Ok(WriteOutput::RestoreLeftoversRemovalRecorded)
        }
        WriteCommand::ImportPatrons(cmd) => crate::patron_import::apply(tx, cmd),
        WriteCommand::SelectCapture(choice) => crate::ai_settings::apply(tx, choice),
        WriteCommand::AiCenter(command) => crate::ai_center::apply(tx, command),
        WriteCommand::OwnAi(command) => crate::own_ai_key::apply(tx, command),
        WriteCommand::CaptureUsage(scope, event) => crate::capture_usage::apply(tx, *scope, event),
        WriteCommand::AssistantTurn(s, event) => crate::capture_usage::apply_turn(tx, *s, event),
        WriteCommand::ConfirmCapture(c) => crate::capture_confirmation::apply(tx, c),
        WriteCommand::Repository(cmd) => crate::repository::dispatch(tx, cmd),
        WriteCommand::Staff(command) => staff(tx, command),
        WriteCommand::Catalog(command) => crate::catalog::apply(tx, command),
        WriteCommand::Patrons(command) => crate::patrons::apply(tx, command),
        WriteCommand::Circulation(command) => crate::circulation_rules::apply(tx, command),
        WriteCommand::Board(command) => crate::board::apply(tx, command),
        WriteCommand::Content(command) => crate::contents::apply(tx, command),
        WriteCommand::MissedSearches(command) => crate::missed_searches::apply(tx, command),
        WriteCommand::RecordReports(command) => crate::record_reports::apply(tx, command),
        WriteCommand::PageProblems(command) => crate::page_problems::apply(tx, command),
        WriteCommand::Appearance(command) => crate::appearance::apply(tx, command),
        WriteCommand::AuthorTable(command) => crate::author_tables::apply(tx, command),
        WriteCommand::CatalogSettings(command) => crate::catalog_settings::apply(tx, command),
        WriteCommand::OpacRules(command) => crate::opac_rules::apply(tx, command),
        WriteCommand::Modules(command) => crate::module_settings::apply(tx, command),
        WriteCommand::Offline(command) => crate::offline::apply(tx, command),
        WriteCommand::Cash(command) => crate::cash::apply(tx, command),
        WriteCommand::Rotation(command) => crate::rotations::apply(tx, command),
        WriteCommand::Edi(command) => crate::edi::apply(tx, command),
        WriteCommand::HomeDelivery(command) => crate::home_delivery::apply(tx, command),
        WriteCommand::Sales(command) => crate::sales::apply(tx, command),
        WriteCommand::Courses(command) => crate::courses::apply(tx, command),
        WriteCommand::Interlibrary(command) => crate::interlibrary::apply(tx, command),
        WriteCommand::Online(command) => crate::online_collection::apply(tx, command),
        WriteCommand::OaiSets(command) => crate::oai_sets::apply(tx, command),
        WriteCommand::HarvestSources(command) => crate::harvest_sources::apply(tx, command),
        WriteCommand::SipTerminals(command) => crate::sip_terminals::apply(tx, command),
        WriteCommand::SelfService(command) => crate::self_service::apply(tx, command),
        WriteCommand::AtStation(act) => crate::self_service::act(tx, act),
        WriteCommand::SignInProviders(command) => crate::sign_in_providers::apply(tx, command),
        WriteCommand::QualityRules(command) => crate::quality_rules::apply(tx, command),
        WriteCommand::RecordDefaults(command) => crate::record_defaults::apply(tx, command),
        WriteCommand::FormTemplates(command) => crate::form_templates::apply(tx, command),
        WriteCommand::CirculationSettings(cmd) => crate::circulation_settings::apply(tx, cmd),
        WriteCommand::Cover(command) => crate::covers::apply(tx, command),
        WriteCommand::Serials(command) => crate::serial_settings::apply(tx, command),
        WriteCommand::Currencies(command) => crate::currencies::apply(tx, command),
        WriteCommand::Vendors(command) => crate::vendors::apply(tx, command),
        WriteCommand::SourceServers(command) => crate::source_servers::apply(tx, command),
        WriteCommand::Donors(command) => crate::donors::apply(tx, command),
        WriteCommand::Gifts(command) => crate::gifts::apply(tx, command),
        WriteCommand::Baskets(command) => crate::baskets::apply(tx, command),
        WriteCommand::BasketGroups(command) => crate::basket_groups::apply(tx, command),
        WriteCommand::OrderLines(command) => crate::order_lines::apply(tx, command),
        WriteCommand::Invoices(command) => crate::invoices::apply(tx, command),
        WriteCommand::PurchaseFiles(command) => crate::purchase_files::apply(tx, command),
        WriteCommand::Submissions(command) => crate::submissions::apply(tx, command),
        WriteCommand::ReviewSubmission(command) => crate::submissions::review::apply(tx, command),
        WriteCommand::PurchaseFields(command) => crate::purchase_fields::apply(tx, command),
        WriteCommand::LateOrders(command) => crate::late_orders::apply(tx, command),
        WriteCommand::LibraryLists(command) => crate::record_lists::apply(tx, command),
        WriteCommand::PatronLists(command) => crate::patron_lists::apply(tx, command),
        WriteCommand::SerialAlerts(command) => crate::serial_alerts::apply(tx, command),
        WriteCommand::RoutingLists(command) => crate::routing_lists::apply(tx, command),
        WriteCommand::PrintSettings(command) => crate::print_settings::apply(tx, command),
        WriteCommand::LabelBatches(command) => crate::label_batches::apply(tx, command),
        WriteCommand::ShelfInventory(command) => crate::shelf_inventory::apply(tx, command),
        WriteCommand::CardBatches(command) => crate::card_batches::apply(tx, command),
        WriteCommand::Budgets(command) => crate::budgets::apply(tx, command),
        WriteCommand::Tasks(command) => crate::task_runs::apply(tx, command),
        WriteCommand::Photograph(ask) => crate::what_changed::apply(tx, ask),
        WriteCommand::Subscriptions(command) => crate::subscriptions::apply(tx, command),
        WriteCommand::Issues(command) => crate::serial_issues::apply(tx, command),
        WriteCommand::PurchaseSuggestions(command) => purchase_suggestions::apply(tx, command),
    }
}

/// The commands about the staff's accounts, sessions and profiles.
fn staff(
    tx: &WriteTx<'_>,
    command: &StaffCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    match command {
        StaffCommand::SetReportBranch {
            login,
            branch,
            grant,
        } => set_report_branch(tx, login, *branch, *grant),
        StaffCommand::Create {
            login,
            password_hash,
            permissions,
        } => create_staff(tx, login, password_hash, permissions),
        StaffCommand::Profile(command) => crate::staff_profiles::apply(tx, command),
        StaffCommand::MigrateKoha(batch) => crate::koha_staff::apply(tx.connection(), batch),
        // The audit row the writer has just written is the whole effect.
        StaffCommand::SignInRefused(_) | StaffCommand::SignedIn(_) => {
            Ok(WriteOutput::SignInRecorded)
        }
        StaffCommand::Link(command) => crate::staff_links::apply(tx, command),
        StaffCommand::SecondFactor(command) => crate::second_factor::apply(tx, command),
        StaffCommand::SystemAccount(command) => crate::system_accounts::apply(tx, command),
        StaffCommand::SystemCall(call) => crate::system_accounts::keep(tx.connection(), call),
        StaffCommand::ActiveBranch(change) => active_branch(tx, change.to),
        StaffCommand::Navigation(saved) => crate::staff_navigation::save(tx, saved),
        StaffCommand::Preferences(saved) => crate::staff_preferences::save(tx, saved),
        StaffCommand::ChangesSeen(seen) => {
            crate::what_changed::see(tx, seen).map_err(StoreError::from)?;
            Ok(WriteOutput::ChangesSeen)
        }
        StaffCommand::ListView(saved) => crate::staff_preferences::save_list(tx, saved),
        StaffCommand::SearchCombination(used) => {
            crate::staff_preferences::keep_combination(tx, used)
        }
    }
}

/// Grants or revokes a staff member's report branch.
fn set_report_branch(
    tx: &WriteTx<'_>,
    login: &str,
    branch: i64,
    grant: bool,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let db = tx.connection();
    let staff: Option<i64> = db
        .query_row(
            "SELECT s.id FROM staff_accounts s, branches b WHERE s.login=?1 AND b.id=?2",
            params![login, branch],
            |r| r.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    let Some(staff) = staff else {
        return Err(CommandFailed::Rejected(
            WriteRefusal::UnknownReportAssignment,
        ));
    };
    // Item 34 of staff-profiles.md: a second person widens an account's access to
    // individual circulation records; revoking one's own narrows it and passes.
    if grant && tx.actor() == Some(staff) {
        return Err(CommandFailed::Rejected(WriteRefusal::Profile(
            elzevir_app::staff_profiles::ProfileRefusal::OwnReportBranch,
        )));
    }
    crate::staff_delegation::guard_report_branch(
        tx,
        StaffId(staff),
        elzevir_domain::catalog::BranchId(branch),
    )?;
    let sql = if grant {
        "INSERT INTO report_branch_grants(staff_id,branch_id) VALUES(?1,?2) ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM report_branch_grants WHERE staff_id=?1 AND branch_id=?2"
    };
    db.execute(sql, params![staff, branch])
        .map_err(StoreError::from)?;
    Ok(WriteOutput::ReportBranchUpdated)
}

/// A change of a session's active branch: the audit row is the whole effect, once the
/// branch is known to exist (docs/specs/operations/staff-profiles.md, item 53).
fn active_branch(
    tx: &WriteTx<'_>,
    branch: i64,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let known: bool = tx
        .connection()
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM branches WHERE id = ?1)",
            [branch],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if known {
        Ok(WriteOutput::ActiveBranchRecorded)
    } else {
        Err(CommandFailed::Rejected(WriteRefusal::UnknownActiveBranch(
            branch,
        )))
    }
}

fn create_staff(
    tx: &WriteTx<'_>,
    login: &str,
    password_hash: &str,
    permissions: &BTreeSet<Permission>,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let inserted = connection.execute(
        "INSERT INTO staff_accounts (login, password_hash) VALUES (?1, ?2)",
        params![login, password_hash],
    );
    match inserted {
        Ok(_) => {}
        Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == ErrorCode::ConstraintViolation => {
            return Err(CommandFailed::Rejected(WriteRefusal::LoginTaken(
                login.to_owned(),
            )));
        }
        Err(e) => return Err(StoreError::from(e).into()),
    }
    let id = connection.last_insert_rowid();
    for permission in permissions {
        connection
            .execute(
                "INSERT INTO staff_permissions (staff_id, permission) VALUES (?1, ?2)",
                params![id, permission.as_str()],
            )
            .map_err(StoreError::from)?;
    }
    Ok(WriteOutput::StaffCreated(StaffId(id)))
}

impl ElzevirStore {
    /// Every staff account's login by id, to name the owners of staged import batches.
    ///
    /// # Errors
    ///
    /// Storage failures.
    pub fn staff_logins(&self) -> Result<std::collections::BTreeMap<i64, String>, StoreError> {
        self.readers()
            .read(|c| {
                c.prepare("SELECT id, login FROM staff_accounts")?
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<Result<_, rusqlite::Error>>()
            })
            .map_err(StoreError::from)
    }
}

impl StaffDirectory for ElzevirStore {
    fn by_login(&self, login: &str) -> Result<Option<StaffAccount>, StaffDirectoryError> {
        self.readers()
            .read(|c| {
                let Some((id, password_hash, active)) = c
                    .query_row(
                        "SELECT id, password_hash,
                                NOT EXISTS(SELECT 1 FROM disabled_staff d WHERE d.staff_id = a.id)
                         FROM staff_accounts a
                         WHERE login = ?1 AND id NOT IN (SELECT staff_id FROM system_accounts)",
                        params![login],
                        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get(2)?)),
                    )
                    .optional()?
                else {
                    return Ok(None);
                };
                let mut statement =
                    c.prepare("SELECT permission FROM staff_permissions WHERE staff_id = ?1")?;
                let names = statement
                    .query_map(params![id], |row| row.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Some((id, password_hash, active, names)))
            })
            .map_err(|e: rusqlite::Error| StaffDirectoryError(e.to_string()))?
            .map(|(id, password_hash, active, names)| {
                let permissions = names
                    .iter()
                    .map(|name| {
                        Permission::from_name(name).ok_or_else(|| {
                            StaffDirectoryError(format!("unknown permission `{name}` in database"))
                        })
                    })
                    .collect::<Result<_, _>>()?;
                Ok(StaffAccount {
                    id: StaffId(id),
                    login: login.to_owned(),
                    password_hash,
                    permissions,
                    active,
                })
            })
            .transpose()
    }
}

impl elzevir_app::staff::ActiveBranches for ElzevirStore {
    fn changed(
        &self,
        change: elzevir_app::staff::ActiveBranchChanged,
    ) -> Result<(), elzevir_app::staff::ActiveBranchError> {
        use elzevir_app::staff::ActiveBranchError;
        // The account sends its own change, so the audit log names it as the actor.
        let pending = self
            .submit_as(
                change.staff.0,
                WriteCommand::Staff(StaffCommand::ActiveBranch(change)),
            )
            .map_err(|error| StaffDirectoryError(error.to_string()))?;
        match pending.wait() {
            Ok(_recorded) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::UnknownActiveBranch(branch))) => {
                Err(ActiveBranchError::UnknownBranch(branch))
            }
            Err(failure) => Err(StaffDirectoryError(failure.to_string()).into()),
        }
    }

    fn last(&self, staff: StaffId) -> Result<Option<i64>, StaffDirectoryError> {
        self.readers()
            .read(|connection| {
                // `audit_by_actor` keeps this to the account's own rows, newest first.
                connection
                    .query_row(
                        "SELECT json_extract(command, '$.Staff.ActiveBranch.to')
                         FROM audit_log
                         WHERE actor = ?1 AND kind = 'staff.active_branch'
                         ORDER BY seq DESC LIMIT 1",
                        [staff.0],
                        |row| row.get::<_, Option<i64>>(0),
                    )
                    .optional()
                    .map(Option::flatten)
            })
            .map_err(|error| StaffDirectoryError(error.to_string()))
    }
}

impl elzevir_app::staff::SignInJournal for ElzevirStore {
    fn refused(
        &self,
        refusal: elzevir_app::staff::SignInRefused,
    ) -> Result<(), StaffDirectoryError> {
        // No actor: nobody is signed in. The row is the audit log's own.
        let pending = self
            .submit(WriteCommand::Staff(StaffCommand::SignInRefused(refusal)))
            .map_err(|error| StaffDirectoryError(error.to_string()))?;
        pending
            .wait()
            .map(|_recorded| ())
            .map_err(|failure| StaffDirectoryError(failure.to_string()))
    }

    fn accepted(&self, signed_in: elzevir_app::staff::SignedIn) -> Result<(), StaffDirectoryError> {
        let recorded = self
            .policies_in_force()
            .map_err(|error| StaffDirectoryError(error.to_string()))?
            .staff
            .record_sign_ins()
            .value;
        // An emergency account is recorded always (item 66).
        let recorded = recorded
            || self
                .readers()
                .read(|connection| {
                    connection.query_row(
                        "SELECT EXISTS(SELECT 1 FROM emergency_staff WHERE staff_id = ?1)",
                        params![signed_in.staff.0],
                        |row| row.get::<_, bool>(0),
                    )
                })
                .map_err(|error: rusqlite::Error| StaffDirectoryError(error.to_string()))?;
        if !recorded {
            return Ok(());
        }
        // The account is the actor of its own sign-in.
        let pending = self
            .submit_as(
                signed_in.staff.0,
                WriteCommand::Staff(StaffCommand::SignedIn(signed_in)),
            )
            .map_err(|error| StaffDirectoryError(error.to_string()))?;
        pending
            .wait()
            .map(|_recorded| ())
            .map_err(|failure| StaffDirectoryError(failure.to_string()))
    }
}

/// Check current staff permissions before opening a mixed import source.
/// # Errors
/// Returns a storage error if the institution cannot be read.
pub fn can_review_mixed_import(path: &std::path::Path, operator: u64) -> Result<bool, StoreError> {
    let Ok(actor) = i64::try_from(operator) else {
        return Ok(false);
    };
    let c = crate::schema::open_reader(path)?;
    mixed_permissions(&c, actor)
}

/// Check whether a CLI operator may stage and inspect mixed import sources.
///
/// An ID with no staff account is a local operator and keeps access, as for
/// CLI registrations and catalog confirmations (`check_actor` in
/// `staff_profiles`); so does a data directory with no database yet, which
/// has no accounts. An existing account needs the same current permissions
/// as Staff and must not be disabled.
/// # Errors
/// Returns a storage error if the institution cannot be read.
pub fn cli_mixed_import_access(path: &std::path::Path, operator: u64) -> Result<bool, StoreError> {
    let Ok(actor) = i64::try_from(operator) else {
        return Ok(false);
    };
    if !path
        .try_exists()
        .map_err(|error| StoreError::Sqlite(format!("cannot open the database: {error}")))?
    {
        return Ok(true);
    }
    let c = crate::schema::open_reader(path)?;
    let account: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM staff_accounts WHERE id = ?1)",
        [actor],
        |row| row.get(0),
    )?;
    if !account {
        return Ok(true);
    }
    mixed_permissions(&c, actor)
}

/// How CLI operator `operator` stands before an import batch is confirmed, read as the
/// writer reads every actor (`check_actor`), so a refusal comes before the batch
/// starts rather than record by record (audit finding B-01). A data directory with no
/// database yet has no accounts.
/// # Errors
/// Returns a storage error if the institution cannot be read.
pub fn cli_operator_standing(
    path: &std::path::Path,
    operator: StaffId,
) -> Result<crate::staff_profiles::Standing, StoreError> {
    if !path
        .try_exists()
        .map_err(|error| StoreError::Sqlite(format!("cannot open the database: {error}")))?
    {
        return Ok(crate::staff_profiles::Standing::NoAccount);
    }
    let c = crate::schema::open_reader(path)?;
    crate::staff_profiles::standing(&c, operator.0)
}

pub(crate) fn mixed_permissions(c: &rusqlite::Connection, actor: i64) -> Result<bool, StoreError> {
    let disabled: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM disabled_staff WHERE staff_id = ?1)",
        [actor],
        |row| row.get(0),
    )?;
    if disabled {
        return Ok(false);
    }
    let mut statement = c.prepare("SELECT permission FROM staff_permissions WHERE staff_id=?1")?;
    let names = statement.query_map([actor], |row| row.get::<_, String>(0))?;
    let mut permissions = BTreeSet::new();
    for name in names {
        let Some(permission) = Permission::from_name(&name?) else {
            return Ok(false);
        };
        permissions.insert(permission);
    }
    Ok(permissions.contains(&Permission::StaffInterface)
        && elzevir_app::staff::can_inventory_sources(&permissions))
}
