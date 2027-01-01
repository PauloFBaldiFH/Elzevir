// SPDX-License-Identifier: GPL-3.0-or-later
//! Puts each command in the history of the entities it touched
//! (docs/specs/catalog/history.md, section 4): one `audit_entities` row per entity, in
//! the command's transaction.

use elzevir_app::audit_entities::{
    APPEARANCE, AuditEntity as E, CATALOG_SETTINGS, CIRCULATION_SETTINGS, EntityKey, RULES, Touch,
    Touched,
};
use rusqlite::{OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::{StoreError, WriteTx};
use Found::{Barcode, Each, Fixed, Id, Login};

/// Links the command of `kind` being written to every entity of `touched`.
pub(crate) fn mark(tx: &WriteTx<'_>, kind: &str, touched: &Touched) -> Result<(), StoreError> {
    // Such a line would be a reading history nobody agreed to: whoever adds a command says
    // what becomes of the patron in it (docs/specs/circulation/lgpd.md, item 35a). Checked in
    // debug builds, so that any test that runs the command finds it.
    debug_assert!(
        !names_a_reader(touched) || crate::patron_loan_log::is_declared(kind),
        "{kind} names a patron beside an Item or a hold and is not in patron_loan_log.rs"
    );
    for touch in touched.entities() {
        // An Item or an account named by barcode or login that no longer resolves has
        // nothing to link to: the command's own entry keeps what it named.
        if let Some(id) = resolve(tx, touch)? {
            tx.connection().execute_cached(
                "INSERT OR IGNORE INTO audit_entities (entity_kind, entity_id, audit_seq)
                 VALUES (?1, ?2, ?3)",
                params![touch.entity.number(), id, tx.audit_seq()],
            )?;
        }
    }
    Ok(())
}

/// Whether the line names a patron beside an Item or a hold.
fn names_a_reader(touched: &Touched) -> bool {
    let has =
        |wanted: &[E]| (touched.entities().iter()).any(|touch| wanted.contains(&touch.entity));
    has(&[E::Patron]) && has(&[E::Item, E::Hold])
}

/// The id of the touched entity.
fn resolve(tx: &WriteTx<'_>, touch: &Touch) -> Result<Option<i64>, StoreError> {
    let connection = tx.connection();
    Ok(match &touch.key {
        EntityKey::Id(id) => Some(*id),
        EntityKey::Barcode(barcode) => connection
            .prepare_cached("SELECT id FROM items WHERE barcode = ?1")?
            .query_row(
                [crate::policy::scanned_barcode(connection, barcode)?],
                |row| row.get(0),
            )
            .optional()?,
        EntityKey::Login(login) => connection
            .prepare_cached("SELECT id FROM staff_accounts WHERE login = ?1")?
            .query_row([login], |row| row.get(0))
            .optional()?,
    })
}

/// Where the backfill of migration 216 finds an entity in a logged command's JSON.
#[derive(Clone, Copy)]
enum Found {
    /// An integer id at this path.
    Id(&'static str),
    /// Each integer id of the array at this path.
    Each(&'static str),
    /// An Item by the barcode at this path.
    Barcode(&'static str),
    /// A staff account by the login at this path.
    Login(&'static str),
    /// Always this id.
    Fixed(i64),
}

/// The logged commands whose JSON names what they touched, and where. A command that
/// created its entity names it only in its result, which the log does not keep, so a
/// creation from before migration 216 stays out of its entity's history, as the creations
/// before migration 37 did (docs/specs/catalog/history.md, section 4, item 7).
const PAST: &[(&str, E, Found)] = &[
    ("circ.set_rules", E::CirculationRules, Fixed(RULES)),
    (
        "circ.set_rules",
        E::Branch,
        Id("$.Circulation.SetRules.scope.branch"),
    ),
    (
        "circ.set_rules",
        E::PatronCategory,
        Id("$.Circulation.SetRules.scope.category"),
    ),
    (
        "circ.set_rules",
        E::CirculationPolicy,
        Id("$.Circulation.SetRules.scope.policy"),
    ),
    (
        "circ.change_calendar",
        E::Branch,
        Id("$.Circulation.ChangeCalendar.branch"),
    ),
    (
        "circ.checkout",
        E::Patron,
        Id("$.Circulation.Checkout.patron"),
    ),
    (
        "circ.checkout",
        E::Item,
        Barcode("$.Circulation.Checkout.barcode"),
    ),
    (
        "circ.checkin",
        E::Item,
        Barcode("$.Circulation.Checkin.barcode"),
    ),
    (
        "circ.renew",
        E::Item,
        Barcode("$.Circulation.Renew.barcode"),
    ),
    ("circ.renew", E::Patron, Id("$.Circulation.Renew.by_patron")),
    ("circ.pay", E::Patron, Id("$.Circulation.Pay.patron")),
    ("circ.pay", E::AccountLine, Each("$.Circulation.Pay.lines")),
    (
        "circ.void",
        E::Patron,
        Id("$.Circulation.VoidCredit.patron"),
    ),
    (
        "circ.void",
        E::AccountLine,
        Id("$.Circulation.VoidCredit.line"),
    ),
    (
        "circ.set_item_status",
        E::Item,
        Id("$.Circulation.SetItemStatus.item"),
    ),
    (
        "circ.transfer",
        E::Item,
        Barcode("$.Circulation.Transfer.barcode"),
    ),
    (
        "circ.set_transfer_limits",
        E::CirculationPolicy,
        Id("$.Circulation.SetTransferLimits.policy"),
    ),
    (
        "circ.set_loss_charge",
        E::CirculationPolicy,
        Id("$.Circulation.SetLossCharge.policy"),
    ),
    (
        "circ.change_no_renewal",
        E::CirculationPolicy,
        Id("$.Circulation.ChangeNoRenewal.items.policy"),
    ),
    (
        "circ.change_shelf_rule",
        E::Branch,
        Id("$.Circulation.ChangeShelfRule.Set.branch"),
    ),
    (
        "circ.change_desk_status",
        E::CirculationPolicy,
        Id("$.Circulation.ChangeDeskStatus.Set.policy"),
    ),
    (
        "circ.place_hold",
        E::Patron,
        Id("$.Circulation.PlaceHold.patron"),
    ),
    (
        "circ.place_hold",
        E::Item,
        Barcode("$.Circulation.PlaceHold.barcode"),
    ),
    (
        "circ.cancel_hold",
        E::Patron,
        Id("$.Circulation.CancelHold.patron"),
    ),
    (
        "circ.cancel_hold",
        E::Hold,
        Id("$.Circulation.CancelHold.hold"),
    ),
    (
        "circ.set_hold_aside",
        E::Hold,
        Id("$.Circulation.SetHoldAside.hold"),
    ),
    (
        "circ.set_hold_aside",
        E::Item,
        Barcode("$.Circulation.SetHoldAside.barcode"),
    ),
    (
        "circ.suspend_hold",
        E::Patron,
        Id("$.Circulation.SuspendHold.patron"),
    ),
    (
        "circ.suspend_hold",
        E::Hold,
        Id("$.Circulation.SuspendHold.hold"),
    ),
    (
        "circ.change_hold_pickup",
        E::Patron,
        Id("$.Circulation.ChangeHoldPickup.patron"),
    ),
    (
        "circ.change_hold_pickup",
        E::Hold,
        Id("$.Circulation.ChangeHoldPickup.hold"),
    ),
    (
        "circ.lift_restriction",
        E::Patron,
        Id("$.Circulation.LiftRestriction.patron"),
    ),
    (
        "circ.set_overdue_notice_rules",
        E::PatronCategory,
        Id("$.Circulation.SetOverdueNoticeRule.category"),
    ),
    (
        "circ.set_overdue_notice_rules",
        E::Branch,
        Id("$.Circulation.SetOverdueNoticeRule.branch"),
    ),
    (
        "circ.set_due_notices",
        E::PatronCategory,
        Id("$.Circulation.SetDueNotices.category"),
    ),
    ("patrons.update", E::Patron, Id("$.Patrons.Update.patron")),
    ("patrons.view", E::Patron, Id("$.Patrons.View")),
    ("patrons.reveal_cpf", E::Patron, Id("$.Patrons.RevealCpf")),
    (
        "patrons.reveal_sensitive",
        E::Patron,
        Id("$.Patrons.RevealSensitive.patron"),
    ),
    ("patrons.anonymize", E::Patron, Id("$.Patrons.Anonymize")),
    ("patrons.export", E::Patron, Id("$.Patrons.Export")),
    ("patrons.set_password", E::Patron, Id("$.target")),
    ("patrons.change_own_password", E::Patron, Id("$.target")),
    (
        "patrons.set_reading_history",
        E::Patron,
        Id("$.Patrons.SetReadingHistory.patron"),
    ),
    (
        "patrons.forget_own_history",
        E::Patron,
        Id("$.Patrons.ForgetOwnHistory.patron"),
    ),
    (
        "patrons.set_due_notices",
        E::Patron,
        Id("$.Patrons.SetDueNotices.patron"),
    ),
    (
        "patrons.set_auto_renew",
        E::Patron,
        Id("$.Patrons.SetAutoRenew.patron"),
    ),
    (
        "patrons.set_notice_language",
        E::Patron,
        Id("$.Patrons.SetNoticeLanguage.patron"),
    ),
    (
        "patrons.set_guarantor_view",
        E::Patron,
        Id("$.Patrons.SetGuarantorView.patron"),
    ),
    ("patrons.set_guarantors", E::Patron, Id("$.guarantee")),
    (
        "patrons.update_category",
        E::PatronCategory,
        Id("$.Patrons.ChangeCategory.Update.category"),
    ),
    (
        "patrons.delete_category",
        E::PatronCategory,
        Id("$.Patrons.ChangeCategory.Delete"),
    ),
    (
        "patrons.set_category_guarantee",
        E::PatronCategory,
        Id("$.Patrons.ChangeCategory.SetGuarantee.category"),
    ),
    (
        "patrons.set_category_expiry_notice",
        E::PatronCategory,
        Id("$.Patrons.ChangeCategory.SetExpiryNotice.category"),
    ),
    (
        "patrons.set_category_self_renewal",
        E::PatronCategory,
        Id("$.Patrons.ChangeCategory.SetSelfRenewal.category"),
    ),
    (
        "patrons.set_category_ages",
        E::PatronCategory,
        Id("$.Patrons.ChangeCategory.SetAges.category"),
    ),
    (
        "patrons.set_category_long_overdue",
        E::PatronCategory,
        Id("$.Patrons.ChangeCategory.SetLongOverdue.category"),
    ),
    (
        "patrons.set_category_shelf_pickup",
        E::PatronCategory,
        Id("$.Patrons.ChangeCategory.SetShelfPickup.category"),
    ),
    (
        "patrons.set_category_waiting",
        E::PatronCategory,
        Id("$.Patrons.ChangeCategory.SetWaiting.category"),
    ),
    (
        "patrons.set_category_suggests",
        E::PatronCategory,
        Id("$.Patrons.ChangeCategory.SetSuggests.category"),
    ),
    (
        "patrons.set_category_sends",
        E::PatronCategory,
        Id("$.Patrons.ChangeCategory.SetSends.category"),
    ),
    ("patrons.start_password_recovery", E::Patron, Id("$.patron")),
    ("patrons.ask_details", E::Patron, Id("$.patron")),
    ("patrons.approve_details", E::Patron, Id("$.patron")),
    ("patrons.deny_details", E::Patron, Id("$.patron")),
    ("patrons.write_message", E::Patron, Id("$.patron")),
    ("patrons.close_message", E::Patron, Id("$.patron")),
    ("patrons.read_message", E::Patron, Id("$.patron")),
    ("patrons.answer_policy", E::Patron, Id("$.patron")),
    ("patrons.ask_erasure", E::Patron, Id("$.patron")),
    ("patrons.withdraw_erasure", E::Patron, Id("$.patron")),
    ("patrons.approve_erasure", E::Patron, Id("$.patron")),
    ("patrons.decline_erasure", E::Patron, Id("$.patron")),
    (
        "patrons.renew_enrolment",
        E::Patron,
        Id("$.Patrons.Enrolment.Renew.patron"),
    ),
    (
        "patrons.renew_own_enrolment",
        E::Patron,
        Id("$.Patrons.Enrolment.RenewOwn.patron"),
    ),
    (
        "patrons.replace_card",
        E::Patron,
        Id("$.Patrons.Enrolment.ReplaceCard.patron"),
    ),
    (
        "patrons.merge",
        E::Patron,
        Id("$.Patrons.Enrolment.Merge.keeper"),
    ),
    (
        "patrons.accept_registration",
        E::Patron,
        Id("$.Patrons.Enrolment.AcceptRegistration.patron"),
    ),
    (
        "staff.report_branch",
        E::StaffAccount,
        Login("$.Staff.SetReportBranch.login"),
    ),
    (
        "staff.report_branch",
        E::Branch,
        Id("$.Staff.SetReportBranch.branch"),
    ),
    (
        "staff.give_profile",
        E::StaffAccount,
        Id("$.Staff.Profile.Give.staff"),
    ),
    (
        "staff.give_profile",
        E::StaffProfile,
        Id("$.Staff.Profile.Give.profile"),
    ),
    (
        "staff.set_active",
        E::StaffAccount,
        Id("$.Staff.Profile.SetActive.staff"),
    ),
    ("staff.set_password", E::StaffAccount, Id("$.staff")),
    (
        "staff.save_profile",
        E::StaffProfile,
        Id("$.Staff.Profile.Save.profile"),
    ),
    (
        "staff.remove_profile",
        E::StaffProfile,
        Id("$.Staff.Profile.Remove"),
    ),
    ("staff.open_account", E::StaffAccount, Login("$.target")),
    (
        "staff.sign_in_refused",
        E::StaffAccount,
        Id("$.Staff.SignInRefused.staff"),
    ),
    (
        "staff.active_branch",
        E::StaffAccount,
        Id("$.Staff.ActiveBranch.staff"),
    ),
    (
        "staff.active_branch",
        E::Branch,
        Id("$.Staff.ActiveBranch.to"),
    ),
    (
        "staff.navigation",
        E::StaffAccount,
        Id("$.Staff.Navigation.staff"),
    ),
    ("appearance.save", E::Settings, Fixed(APPEARANCE)),
    ("appearance.logo", E::Settings, Fixed(APPEARANCE)),
    ("appearance.remove_logo", E::Settings, Fixed(APPEARANCE)),
    ("appearance.background", E::Settings, Fixed(APPEARANCE)),
    (
        "appearance.background_image",
        E::Settings,
        Fixed(APPEARANCE),
    ),
    (
        "appearance.remove_background_image",
        E::Settings,
        Fixed(APPEARANCE),
    ),
    ("appearance.icon", E::Settings, Fixed(APPEARANCE)),
    ("appearance.remove_icon", E::Settings, Fixed(APPEARANCE)),
    ("appearance.carousel", E::Settings, Fixed(APPEARANCE)),
    ("appearance.languages", E::Settings, Fixed(APPEARANCE)),
    ("appearance.forms", E::Settings, Fixed(APPEARANCE)),
    ("appearance.discovery", E::Settings, Fixed(APPEARANCE)),
    ("appearance.full_text", E::Settings, Fixed(APPEARANCE)),
    ("appearance.elsewhere", E::Settings, Fixed(APPEARANCE)),
    ("appearance.migrate_koha", E::Settings, Fixed(APPEARANCE)),
    (
        "catalog_settings.save",
        E::Settings,
        Fixed(CATALOG_SETTINGS),
    ),
    (
        "catalog_settings.migrate_koha",
        E::Settings,
        Fixed(CATALOG_SETTINGS),
    ),
    (
        "circulation_settings.save",
        E::Settings,
        Fixed(CIRCULATION_SETTINGS),
    ),
    (
        "circulation_settings.save_exception",
        E::Settings,
        Fixed(CIRCULATION_SETTINGS),
    ),
    (
        "circulation_settings.remove_exception",
        E::Settings,
        Fixed(CIRCULATION_SETTINGS),
    ),
    (
        "circulation_settings.reset",
        E::Settings,
        Fixed(CIRCULATION_SETTINGS),
    ),
    (
        "circulation_settings.migrate_koha",
        E::Settings,
        Fixed(CIRCULATION_SETTINGS),
    ),
    ("catalog.move_item", E::Item, Id("$.Catalog.MoveItem.item")),
    (
        "catalog.update_agent",
        E::Agent,
        Id("$.Catalog.UpdateAgent.agent"),
    ),
    (
        "catalog.update_subject",
        E::Subject,
        Id("$.Catalog.UpdateSubject.subject"),
    ),
    ("covers.add", E::Instance, Id("$.instance")),
    ("covers.remove", E::Instance, Id("$.Cover.Remove.instance")),
    (
        "covers.make_main",
        E::Instance,
        Id("$.Cover.MakeMain.instance"),
    ),
    (
        "covers.remove_link",
        E::Instance,
        Id("$.Cover.RemoveLink.instance"),
    ),
    (
        "subscriptions.edit",
        E::Subscription,
        Id("$.Subscriptions.Edit.id"),
    ),
    (
        "subscriptions.delete",
        E::Subscription,
        Id("$.Subscriptions.Delete.id"),
    ),
    (
        "subscriptions.edit_history",
        E::Subscription,
        Id("$.Subscriptions.EditHistory.id"),
    ),
    (
        "subscriptions.renew",
        E::Subscription,
        Id("$.Subscriptions.Renew.id"),
    ),
    (
        "subscriptions.close",
        E::Subscription,
        Id("$.Subscriptions.Close.id"),
    ),
    (
        "subscriptions.reopen",
        E::Subscription,
        Id("$.Subscriptions.Reopen.id"),
    ),
    (
        "serial_issues.change",
        E::Subscription,
        Id("$.Issues.Change.subscription"),
    ),
    (
        "serial_issues.add",
        E::Subscription,
        Id("$.Issues.Add.subscription"),
    ),
    (
        "serial_issues.delete",
        E::Subscription,
        Id("$.Issues.Delete.subscription"),
    ),
    (
        "serial_issues.generate",
        E::Subscription,
        Id("$.Issues.Generate.subscription"),
    ),
    ("serial_issues.claim", E::Vendor, Id("$.vendor")),
    (
        "acquisitions.edit_vendor",
        E::Vendor,
        Id("$.Vendors.Edit.id"),
    ),
    (
        "acquisitions.delete_vendor",
        E::Vendor,
        Id("$.Vendors.Delete.id"),
    ),
    (
        "acquisitions.add_basket",
        E::Vendor,
        Id("$.Baskets.Add.vendor"),
    ),
    (
        "acquisitions.edit_basket",
        E::Basket,
        Id("$.Baskets.Edit.id"),
    ),
    (
        "acquisitions.set_basket_users",
        E::Basket,
        Id("$.Baskets.SetUsers.id"),
    ),
    (
        "acquisitions.close_basket",
        E::Basket,
        Id("$.Baskets.Close.id"),
    ),
    (
        "acquisitions.reopen_basket",
        E::Basket,
        Id("$.Baskets.Reopen.id"),
    ),
    (
        "acquisitions.mail_basket_order",
        E::Basket,
        Id("$.Baskets.RecordOrderMail.id"),
    ),
    (
        "acquisitions.delete_basket",
        E::Basket,
        Id("$.Baskets.Delete.id"),
    ),
    (
        "acquisitions.add_order_line",
        E::Basket,
        Id("$.OrderLines.Add.basket"),
    ),
    (
        "acquisitions.add_order_line",
        E::Instance,
        Id("$.OrderLines.Add.instance"),
    ),
    (
        "acquisitions.edit_order_line",
        E::OrderLine,
        Id("$.OrderLines.Edit.id"),
    ),
    (
        "acquisitions.remove_order_line",
        E::OrderLine,
        Id("$.OrderLines.Remove.id"),
    ),
    (
        "acquisitions.cancel_order_line",
        E::OrderLine,
        Id("$.OrderLines.Cancel.id"),
    ),
    (
        "acquisitions.transfer_order_line",
        E::OrderLine,
        Id("$.OrderLines.Transfer.id"),
    ),
    (
        "acquisitions.transfer_order_line",
        E::Basket,
        Id("$.OrderLines.Transfer.basket"),
    ),
    (
        "acquisitions.add_invoice",
        E::Vendor,
        Id("$.Invoices.Add.vendor"),
    ),
    (
        "acquisitions.edit_invoice",
        E::Invoice,
        Id("$.Invoices.Edit.id"),
    ),
    (
        "acquisitions.close_invoice",
        E::Invoice,
        Id("$.Invoices.Close.id"),
    ),
    (
        "acquisitions.reopen_invoice",
        E::Invoice,
        Id("$.Invoices.Reopen.id"),
    ),
    (
        "acquisitions.delete_invoice",
        E::Invoice,
        Id("$.Invoices.Delete.id"),
    ),
    (
        "acquisitions.merge_invoices",
        E::Invoice,
        Id("$.Invoices.Merge.id"),
    ),
    (
        "acquisitions.receive_order_line",
        E::OrderLine,
        Id("$.Invoices.Receive.line"),
    ),
    (
        "acquisitions.receive_order_line",
        E::Invoice,
        Id("$.Invoices.Receive.invoice"),
    ),
    (
        "acquisitions.receive_order_line",
        E::Fund,
        Id("$.Invoices.Receive.fund"),
    ),
    (
        "acquisitions.receive_order_line",
        E::Item,
        Each("$.Invoices.Receive.items"),
    ),
    (
        "acquisitions.edit_budget",
        E::Budget,
        Id("$.Budgets.EditBudget.id"),
    ),
    (
        "acquisitions.delete_budget",
        E::Budget,
        Id("$.Budgets.DeleteBudget"),
    ),
    (
        "acquisitions.copy_budget",
        E::Budget,
        Id("$.Budgets.CopyBudget.from"),
    ),
    (
        "acquisitions.move_order_lines",
        E::Budget,
        Id("$.Budgets.MoveLines.from"),
    ),
    (
        "acquisitions.move_order_lines",
        E::Budget,
        Id("$.Budgets.MoveLines.to"),
    ),
    (
        "acquisitions.add_fund",
        E::Budget,
        Id("$.Budgets.AddFund.budget"),
    ),
    (
        "acquisitions.edit_fund",
        E::Fund,
        Id("$.Budgets.EditFund.id"),
    ),
    (
        "acquisitions.delete_fund",
        E::Fund,
        Id("$.Budgets.DeleteFund.id"),
    ),
    (
        "acquisitions.claim_order_lines",
        E::Vendor,
        Id("$.LateOrders.Claim.vendor"),
    ),
    (
        "acquisitions.claim_order_lines",
        E::OrderLine,
        Each("$.LateOrders.Claim.lines"),
    ),
];

/// Migration 216: puts the logged commands of [`PAST`] into the history of what they
/// touched. It only adds rows, so running it again changes nothing.
pub(crate) fn backfill(connection: &rusqlite::Connection) -> Result<(), StoreError> {
    for (kind, entity, found) in PAST {
        let number = entity.number();
        // Constant SQL per way of finding; the kind, path and id are parameters.
        match found {
            Id(path) => connection.execute(
                "INSERT OR IGNORE INTO audit_entities (entity_kind, entity_id, audit_seq)
                 SELECT ?1, json_extract(command, ?2), seq FROM audit_log
                 WHERE kind = ?3 AND json_type(command, ?2) = 'integer'",
                params![number, path, kind],
            )?,
            Each(path) => connection.execute(
                "INSERT OR IGNORE INTO audit_entities (entity_kind, entity_id, audit_seq)
                 SELECT ?1, e.value, a.seq FROM audit_log a, json_each(a.command, ?2) e
                 WHERE a.kind = ?3 AND e.type = 'integer'",
                params![number, path, kind],
            )?,
            Barcode(path) => connection.execute(
                "INSERT OR IGNORE INTO audit_entities (entity_kind, entity_id, audit_seq)
                 SELECT ?1, i.id, a.seq FROM audit_log a
                 JOIN items i ON i.barcode = json_extract(a.command, ?2)
                 WHERE a.kind = ?3",
                params![number, path, kind],
            )?,
            Login(path) => connection.execute(
                "INSERT OR IGNORE INTO audit_entities (entity_kind, entity_id, audit_seq)
                 SELECT ?1, s.id, a.seq FROM audit_log a
                 JOIN staff_accounts s ON s.login = json_extract(a.command, ?2)
                 WHERE a.kind = ?3",
                params![number, path, kind],
            )?,
            Fixed(id) => connection.execute(
                "INSERT OR IGNORE INTO audit_entities (entity_kind, entity_id, audit_seq)
                 SELECT ?1, ?2, seq FROM audit_log WHERE kind = ?3",
                params![number, id, kind],
            )?,
        };
    }
    Ok(())
}
