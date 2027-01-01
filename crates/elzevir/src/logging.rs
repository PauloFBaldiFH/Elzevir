// SPDX-License-Identifier: GPL-3.0-or-later
//! Operational events contain no HTTP or dependency payloads.

use std::path::Path;

use elzevir_app::age_moves::AgeMovesDone;
use elzevir_app::failures::{Failure, FailureCause};
use tracing_subscriber::prelude::*;

const TARGET: &str = "elzevir::ops";

/// Known operational events accept only numeric metrics, never free-form payloads.
#[derive(Clone, Copy)]
pub(crate) enum Event {
    ServerStarted,
    ServerStopped,
    ServerFailed,
    /// The library started or stopped answering on the internet, or a certificate came or
    /// was refused; never the name (docs/specs/operations/publishing.md).
    PublicationStarted,
    PublicationStopped,
    CertificateObtained,
    CertificateFailed,
    /// The optional staff photo reader could not be initialized.
    CaptureUnavailable,
    IndexerCommitted {
        effects: u64,
    },
    /// `index` is an index by its code, and `cause` one of `disk_full`, `database` and
    /// `search`.
    IndexerFailed {
        index: &'static str,
        cause: &'static str,
    },
    IndexerPanicked,
    /// An index was made again at the start: it was `damaged`, or `ahead` of the database.
    IndexRemade {
        index: &'static str,
        cause: &'static str,
    },
    /// A record the search left behind, by its number: it cannot be read.
    RecordUnread {
        record: i64,
    },
    RuntimeCleanupFailed,
    AdminHandlerFailed,
    /// The date of the computer is in doubt, and what depends on it waits.
    ClockDoubted {
        why: &'static str,
    },
    /// The date is trusted again.
    ClockTrusted {
        by: &'static str,
    },
    OverdueFinesCharged {
        overdue: u64,
        charged: u64,
    },
    OverdueFinesFailed,
    LongOverdueMarked {
        lost: u64,
        charged: u64,
    },
    LongOverdueFailed,
    /// `passed_on`: the Items that went at once to the next hold (holds.md, item 18b).
    HoldsExpired {
        cancelled: u64,
        passed_on: u64,
    },
    HoldsExpiryFailed,
    /// Suspended holds came back to the queue (docs/specs/circulation/holds.md, item 19).
    SuspendedHoldsResumed {
        resumed: u64,
    },
    SuspendedHoldsFailed,
    /// The holds that joined and left the requests for any edition, or `None` when the run
    /// failed (docs/specs/circulation/any-edition.md, item 10).
    HoldRequestsFollowed(Option<(u64, u64)>),
    /// The bookings nobody collected and those whose copy changed, or `None` when the run failed
    /// (docs/specs/circulation/bookings.md, items 5 and 9).
    BookingsClosed(Option<(u64, u64)>),
    OverdueNoticesQueued {
        queued: u64,
    },
    OverdueNoticesFailed,
    /// Notices before and on the due date were queued (docs/specs/circulation/due-notices.md).
    DueNoticesQueued {
        queued: u64,
    },
    DueNoticesFailed,
    /// Notices of enrolments about to end were queued
    /// (docs/specs/circulation/expiry-notices.md).
    ExpiryNoticesQueued {
        queued: u64,
    },
    ExpiryNoticesFailed,
    /// Reminders of holds waiting for pickup were queued, and those no longer true taken
    /// away (docs/specs/circulation/hold-reminder.md).
    HoldReminders {
        /// How many it queued and how many it took away; `None` when it failed.
        done: Option<(u64, u64)>,
    },
    /// The automatic renewals ran (docs/specs/circulation/automatic-renewal.md).
    AutoRenewed {
        renewed: u64,
        refused: u64,
    },
    AutoRenewFailed,
    /// The retention periods ran (docs/specs/circulation/lgpd.md, item 15).
    RetentionApplied {
        history: u64,
        /// Lines of the audit log about ended loans and holds that lost their patron
        /// (item 39).
        log_lines: u64,
        anonymized: u64,
        kept: u64,
        /// Purchase suggestions deleted (docs/specs/acquisitions/suggestions.md, item 28).
        suggestions: u64,
        /// Donors whose data was erased (docs/specs/acquisitions/gifts.md, item 11).
        donors: u64,
        /// Results of reports deleted at the end of their validity
        /// (docs/specs/operations/reports.md, "Kept results", item 5).
        report_results: u64,
    },
    RetentionFailed,
    /// The late run of serial issues (docs/specs/serials/late-issues.md, item 7).
    LateIssues(LateEvent),
    /// A batch of subscriptions whose day came was not made, or, without a number, none could be
    /// read.
    SubscriptionBatchFailed(Option<i64>),
    /// Images of news and pages no text mentions, removed by the hourly run.
    ImagesForgotten(Option<u64>),
    /// The daily removal of staged import batches past their retention: batches removed,
    /// source sets being read and removals that failed, or `None` when it could not run
    /// (docs/specs/catalog/import-recipe.md, Keeping preserved cells and lineage, point 10).
    ImportBatchesExpired(Option<[u64; 3]>),
    /// The daily purge of what is past the period of the bin: deletions that went for good
    /// and that stayed because another needs them, or `None` when it failed
    /// (docs/specs/catalog/record-bin.md, item 56).
    BinPurged(Option<[u64; 3]>),
    /// The reports on a schedule that gave a result and that gave none in one round, and their
    /// results that were delivered and that were not, or `None` when the round failed
    /// (docs/specs/operations/reports.md, "Reports on a schedule").
    ReportsScheduled(Option<[u64; 4]>),
    /// The counts of searches without a result could not be written; they wait. That they
    /// were is never logged (docs/specs/opac/searches-without-result.md, item 10).
    MissedSearchesNotKept,
    /// The branches that pull for the holds could not be chosen again; the next look tries
    /// (docs/specs/circulation/holds-to-pull.md, item 18).
    DesignationsFailed,
    /// The claims of returned Items the run gave up at their term and the settled ones it
    /// erased, or `None` when it failed (docs/specs/circulation/return-claims.md, items 12
    /// and 16).
    ReturnClaims(Option<(u64, u64)>),
    /// The accounts the daily run closed after a refusal of the privacy policy or a request to
    /// erase, or `None` when it failed (docs/specs/opac/privacy-policy-consent.md, item 15).
    AccountsClosed(Option<u64>),
    /// The history of the tasks could not be written for a run of this task, or for the runs
    /// a stopped server left (docs/specs/operations/tasks.md).
    TaskNotRecorded(Option<elzevir_app::tasks::Task>),
    /// A loan or a hold that a task could not read and left behind
    /// (docs/specs/operations/tasks.md, item 6a).
    TaskRecordUnread {
        task: elzevir_app::tasks::Task,
        record: elzevir_app::tasks::Unread,
    },
    /// What the running version has could not be recorded (what-changed.md, item 4).
    VersionNotRecorded,
    /// Patrons moved to the next category by their age; `None` when the run failed.
    PatronsMovedByAge(Option<AgeMovesDone>),
    /// Notices sent and failed in one run, `by` e-mail or to the phone.
    NoticesSent {
        by: &'static str,
        sent: u64,
        failed: u64,
    },
    /// None of the notices that wait went by this channel; `cause` is a family, as
    /// `key_refused` or `no_connection` (docs/specs/operations/operational-logs.md, item 13).
    NoticesSendFailed {
        by: &'static str,
        cause: &'static str,
    },
    /// Hidden copies of notices that did not reach the library's mailbox; never the address
    /// nor the patron (docs/specs/circulation/notices.md, item 18d).
    NoticeCopiesFailed {
        copies: u64,
    },
    /// The mail of a password recovery did not go; never the address or the link
    /// (docs/specs/opac/patron-account.md, item 31).
    RecoveryMailFailed,
    /// A self-registration's link did not go; the request was taken back
    /// (docs/specs/opac/patron-account.md, item 42).
    RegistrationMailFailed,
    /// A claim of serial issues did not go to the vendor; nothing was recorded, and never
    /// the addresses (docs/specs/serials/late-issues.md, item 14).
    ClaimMailFailed,
    /// A basket's order did not go to the vendor; nothing was recorded, and never the
    /// addresses (docs/specs/acquisitions/orders.md, item 8).
    OrderMailFailed,
    /// What was asked of a partner library did not go; nothing was kept, and the partner is
    /// not named (docs/specs/circulation/interlibrary-loan.md, item 69).
    PartnerMailFailed,
    /// The result of a report did not go; its schedule says so, and never the address
    /// (docs/specs/operations/reports.md, "Delivery of a report").
    ReportMailFailed,
    /// One draft source answered the capture station (estacao-de-captura.md, item 15):
    /// its position among the draft sources in use, never its name or the query. Position 0
    /// is an address somebody pasted, or a service asked last (copy-cataloging.md, items 34
    /// and 35).
    DraftSourceAnswered {
        position: u64,
        outcome: &'static str,
        millis: u64,
    },
    /// One authority source answered the "+ Authority" form (fontes-de-autoridade.md,
    /// item 24): its position among the authority sources, never its name or the query.
    AuthoritySourceAnswered {
        position: u64,
        outcome: &'static str,
        millis: u64,
    },
}

/// Records a message a SIP2 terminal sent (docs/specs/circulation/sip2.md, item 30): no
/// password, card or barcode.
pub(crate) fn sip2_message(instance: &str, terminal: &str, message: &str, outcome: &str) {
    tracing::info!(target: TARGET, institution = "local", instance, event = "sip2.message", terminal, message, outcome, "SIP2 message");
}

/// Records a connection that did not become secure (docs/specs/circulation/sip2.md, item 43):
/// the machine does not speak TLS, or refused the certificate.
pub(crate) fn sip2_not_secure(instance: &str, problem: &std::io::Error) {
    tracing::warn!(target: TARGET, institution = "local", instance, event = "sip2.not_secure", %problem, "a SIP2 connection did not become secure and was closed");
}

/// Records an OAI-PMH request (docs/specs/opac/oai-pmh.md, item 19): no client address.
pub(crate) fn oai_request(instance: &str, event: &elzevir_web::OaiEvent) {
    let verb = event.verb.unwrap_or_default();
    let format = event.format.unwrap_or_default();
    tracing::info!(target: TARGET, institution = "local", instance, event = "oai.request", verb, format, outcome = event.outcome, records = event.records, "OAI-PMH request");
    for instance_id in &event.broken {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "oai.record_unwritable", instance_id, "OAI-PMH record left out of the response: its MARC cannot be written");
    }
    if let Some(problem) = &event.sets_unread {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "oai.sets_unread", problem, "OAI-PMH sets could not be read again: answered with them as last read");
    }
}

/// Records what failed inside the system (docs/specs/operations/operational-logs.md, items 7
/// to 11): the family of the cause and which command or screen, never what a person typed,
/// the address or the message of the database. `omitted`: the lines left out before it.
pub(crate) fn failed(instance: &str, failure: &Failure, omitted: u64) {
    match failure {
        Failure::Store(failure) => {
            let cause = failure.cause.as_str();
            tracing::error!(target: TARGET, institution = "local", instance, event = "store.failed", cause, operation = failure.operation, omitted, "the database did not finish a read or a change");
        }
        Failure::Answer(failure) => {
            let cause = failure.cause.map_or("not_storage", FailureCause::as_str);
            tracing::error!(target: TARGET, institution = "local", instance, event = "page.failed", code = failure.code, cause, method = failure.method, route = failure.route, status = failure.status, omitted, "an answer said that the system did not finish");
        }
    }
}

/// Records what backups cut short had left, removed when the server starts
/// (docs/specs/operations/backup.md, "A backup cut short"): never a name or a path.
pub(crate) fn leftovers_removed(removed: &crate::backup_leftovers::Removed) {
    let (items, bytes, kept) = (removed.items, removed.bytes, removed.kept);
    if items > 0 {
        tracing::info!(target: TARGET, institution = "local", event = "backup.leftovers_removed", items, bytes, "removed what a backup cut short had left");
    }
    if kept > 0 {
        tracing::warn!(target: TARGET, institution = "local", event = "backup.leftovers_kept", items = kept, "could not remove what a backup cut short had left");
    }
}

/// Records that no secure site can be reached (docs/specs/operations/system-health.md, item
/// 12c).
pub(crate) fn no_certificates() {
    tracing::warn!(target: TARGET, institution = "local", event = "connections.no_certificates", "the computer has no certificates to check secure sites with");
}

/// Records the rehearsal of a restore (docs/specs/operations/tasks.md, item 24): how many
/// records the last backup has, or why it could not be restored.
pub(crate) fn restore_rehearsed(instance: &str, rehearsed: &Result<u64, String>) {
    match rehearsed {
        Ok(records) => {
            tracing::info!(target: TARGET, institution = "local", instance, event = "backup.rehearsed", records, "the last backup opens");
        }
        Err(problem) => {
            tracing::error!(target: TARGET, institution = "local", instance, event = "backup.rehearsal_failed", problem, "the last backup could not be restored in the rehearsal");
        }
    }
}

/// Records a run of cover lookups (docs/specs/catalog/covers.md, item 23): how many
/// Instances were looked up and covers kept, how it ended, and the sources that failed with
/// their reasons; never an ISBN.
pub(crate) fn covers_looked(
    instance: &str,
    looked: u64,
    kept: u64,
    stop: &'static str,
    failures: &str,
) {
    if stop == "done" || stop == "spent" {
        tracing::info!(target: TARGET, institution = "local", instance, event = "covers.looked", looked, kept, stop, "cover lookups ran");
    } else {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "covers.looked", looked, kept, stop, failures, "some cover sources failed; retried next hour");
    }
}

/// Records a known event with the identity generated for this execution.
/// The server started, stopped or failed.
fn publication(instance: &str, event: &Event) {
    let (name, message) = match event {
        Event::PublicationStarted => ("publication.started", "answering on the internet"),
        Event::PublicationStopped => ("publication.stopped", "no longer on the internet"),
        Event::CertificateObtained => ("publication.certificate", "certificate obtained"),
        _ => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "publication.certificate_refused", "certificate not obtained");
            return;
        }
    };
    tracing::info!(target: TARGET, institution = "local", instance, event = name, "{message}");
}

fn server(instance: &str, event: Event) {
    match event {
        Event::ServerStarted => {
            tracing::info!(target: TARGET, institution = "local", instance, event = "server.started", pid = std::process::id(), "server started");
        }
        Event::ServerStopped => {
            tracing::info!(target: TARGET, institution = "local", instance, event = "server.stopped", "server stopped");
        }
        _ => {
            tracing::error!(target: TARGET, institution = "local", instance, event = "server.failed", "server failed");
        }
    }
}

/// A message sent at once that did not go: a recovery link, a registration link or a
/// claim to a vendor. `cause` is a family, never what the server said, which can repeat the
/// address (docs/specs/operations/operational-logs.md, item 13).
pub(crate) fn mail_failed(instance: &str, event: Event, cause: &'static str) {
    match event {
        Event::RegistrationMailFailed => {
            tracing::error!(target: TARGET, institution = "local", instance, event = "patrons.registration_mail_failed", cause, "self-registration mail not sent; the request was taken back");
        }
        Event::ClaimMailFailed => {
            tracing::error!(target: TARGET, institution = "local", instance, event = "serials.claim_mail_failed", cause, "serial claim mail not sent; nothing was recorded");
        }
        Event::OrderMailFailed => {
            tracing::error!(target: TARGET, institution = "local", instance, event = "acquisitions.order_mail_failed", cause, "basket order mail not sent; nothing was recorded");
        }
        Event::PartnerMailFailed => {
            tracing::error!(target: TARGET, institution = "local", instance, event = "circulation.partner_mail_failed", cause, "message to a partner library not sent; nothing was recorded");
        }
        Event::ReportMailFailed => {
            tracing::error!(target: TARGET, institution = "local", instance, event = "reports.mail_failed", cause, "report result not sent; tried again for a day");
        }
        _ => {
            tracing::error!(target: TARGET, institution = "local", instance, event = "patrons.recovery_mail_failed", cause, "password recovery mail not sent; the link was taken back");
        }
    }
}

/// The daily check of the database when it did not find it whole: `damaged`, or not checked
/// to its end.
pub(crate) fn database_check(instance: &str, damaged: bool) {
    if damaged {
        tracing::error!(target: TARGET, institution = "local", instance, event = "database.damaged", "the database has damaged parts: keep the backups and restore the last good one");
    } else {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "database.check_failed", "the check of the database did not get to its end; tried again in an hour");
    }
}

/// Records a copy that was not made or did not leave the computer: which kind of job, and
/// the family of the cause (docs/specs/operations/operational-logs.md, item 13).
pub(crate) fn copy_failed(job: &str, kind: &'static str, phase: Option<&str>, cause: &'static str) {
    let phase = phase.unwrap_or_default();
    if kind == "backup" {
        tracing::warn!(target: TARGET, institution = "local", event = "backup.failed", job_id = job, phase, cause, "the backup was not made");
    } else {
        tracing::warn!(target: TARGET, institution = "local", event = "copy.failed", job_id = job, kind, cause, "a job of the copies did not get to its end");
    }
}

fn runtime_cleanup_failed(instance: &str) {
    tracing::warn!(target: TARGET, institution = "local", instance, event = "runtime.cleanup_failed", "runtime metadata cleanup failed");
}

/// The hourly removal of unused images: how many went, or `None` when it failed.
fn images_forgotten(instance: &str, removed: Option<u64>) {
    match removed {
        Some(removed) => {
            tracing::info!(target: TARGET, institution = "local", instance, event = "contents.images_forgotten", removed, "unused images removed");
        }
        None => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "contents.images_forget_failed", "removing unused images failed; retried next hour");
        }
    }
}

/// The daily purge of the bin: deletions that went, deletions that stayed because
/// another needs them and batches of changes emptied, or `None` when it failed.
fn bin_purged(instance: &str, counts: Option<[u64; 3]>) {
    match counts {
        Some([deletions, kept, batches]) => {
            tracing::info!(target: TARGET, institution = "local", instance, event = "catalog.bin_purged", deletions, kept, batches, "deletions past the period of the bin deleted for good");
        }
        None => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "catalog.bin_purge_failed", "deleting for good what is past the period of the bin failed; retried next hour");
        }
    }
}

fn designations_failed(instance: &str) {
    tracing::warn!(target: TARGET, institution = "local", instance, event = "circ.designations_failed", "choosing the branches that pull for the holds failed; retried in seconds");
}

fn missed_searches_not_kept(instance: &str) {
    tracing::warn!(target: TARGET, institution = "local", instance, event = "opac.missed_searches_not_kept", "writing the searches without a result failed; retried in a quarter of an hour");
}

/// A run the history could not take.
fn version_not_recorded(instance: &str) {
    tracing::warn!(target: TARGET, institution = "local", instance, event = "operations.version_not_recorded", "what this version has could not be recorded; retried at the next start");
}

fn task_not_recorded(instance: &str, task: Option<elzevir_app::tasks::Task>) {
    let task = task.map_or("all", elzevir_app::tasks::Task::as_str);
    tracing::warn!(target: TARGET, institution = "local", instance, event = "tasks.not_recorded", task, "the history of the tasks could not be written; retried at the next run");
}

/// The reports the server ran on their schedule.
fn reports_scheduled(instance: &str, counts: Option<[u64; 4]>) {
    match counts {
        Some([kept, stopped, delivered, refused]) => {
            tracing::info!(target: TARGET, institution = "local", instance, event = "reports.scheduled", kept, stopped, delivered, refused, "reports run on their schedule");
        }
        None => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "reports.schedule_failed", "running the reports on a schedule failed; looked at again in a minute");
        }
    }
}

/// The date of the computer in doubt, and trusted again (docs/specs/operations/clock.md).
fn clock_doubted(instance: &str, why: &'static str) {
    tracing::warn!(target: TARGET, institution = "local", instance, event = "clock.doubted", why, "the date of this computer is in doubt; fines, notices and deletions wait until somebody confirms it");
}

fn clock_trusted(instance: &str, by: &'static str) {
    tracing::info!(target: TARGET, institution = "local", instance, event = "clock.trusted", by, "the date of this computer is trusted again");
}

/// The loans overdue and the fines brought up to date.
fn overdue_fines(instance: &str, done: Option<(u64, u64)>) {
    match done {
        Some((overdue, charged)) => {
            tracing::info!(target: TARGET, institution = "local", instance, event = "fines.charged", overdue, charged, "overdue fines brought up to date");
        }
        None => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "fines.failed", "overdue fines run failed; retried next hour");
        }
    }
}

/// The accounts closed once the days to change one's mind were over.
fn accounts_closed(instance: &str, closed: Option<u64>) {
    match closed {
        Some(closed) => {
            tracing::info!(target: TARGET, institution = "local", instance, event = "patrons.accounts_closed", closed, "accounts closed after a refused privacy policy or a request to erase");
        }
        None => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "patrons.account_closing_failed", "closing accounts failed; retried next hour");
        }
    }
}

/// What the daily removal of import batches did: batches removed, source sets left
/// because a review reads them, and removals that failed.
fn import_batches_expired(instance: &str, counts: Option<[u64; 3]>) {
    match counts {
        Some([removed, busy, failed]) => {
            tracing::info!(target: TARGET, institution = "local", instance, event = "import.batches_expired", removed, busy, failed, "import batches past their retention removed");
        }
        None => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "import.batch_expiry_failed", "removing import batches failed; retried next hour");
        }
    }
}

/// The retention run's counts: history entries, patrons anonymized and kept, purchase
/// suggestions and results of reports deleted.
fn retention_applied(
    instance: &str,
    [
        history,
        log_lines,
        anonymized,
        kept,
        suggestions,
        donors,
        report_results,
    ]: [u64; 7],
) {
    tracing::info!(target: TARGET, institution = "local", instance, event = "patrons.retention_applied", history, log_lines, anonymized, kept, suggestions, donors, report_results, "retention periods applied");
}

/// What the late run of serial issues did (docs/specs/serials/late-issues.md, item 7).
#[derive(Clone, Copy)]
pub(crate) enum LateEvent {
    /// The day's first run: issues marked and subscriptions that failed.
    Marked { marked: u64, failed: u64 },
    /// A subscription whose late issue could not be marked; tried again the next day.
    SubscriptionFailed { subscription: i64 },
    /// The writer could not run it; tried again the next hour.
    RunFailed,
}

/// The late run of serial issues (docs/specs/serials/late-issues.md, item 7).
fn late_issues(instance: &str, event: LateEvent) {
    match event {
        LateEvent::Marked { marked, failed } => {
            tracing::info!(target: TARGET, institution = "local", instance, event = "serials.marked_late", marked, failed, "late serial issues marked");
        }
        LateEvent::SubscriptionFailed { subscription } => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "serials.late_failed", subscription, "late issue of a subscription not marked; retried tomorrow");
        }
        LateEvent::RunFailed => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "serials.late_run_failed", "late serial issues run failed; retried next hour");
        }
    }
}

/// What the indexer did: a batch committed, failed or its worker panicked.
fn indexer(instance: &str, event: Event) {
    match event {
        Event::IndexerCommitted { effects } => {
            tracing::info!(target: TARGET, institution = "local", instance, event = "indexer.committed", effects, "index batch committed");
        }
        Event::IndexerFailed { index, cause } => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "indexer.failed", index, cause, "indexing failed; retry scheduled");
        }
        Event::IndexRemade { index, cause } => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "index.remade", index, cause, "a search index could not be trusted and is being made again from the database");
        }
        Event::RecordUnread { record } => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "indexer.record_unread", record, "a record cannot be read and the search does not have its last change");
        }
        _ => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "indexer.panicked", "indexer worker panicked");
        }
    }
}

/// What the run of the due dates queued; `None` when it failed.
fn due_notices(instance: &str, queued: Option<u64>) {
    if let Some(queued) = queued {
        tracing::info!(target: TARGET, institution = "local", instance, event = "notices.due_queued", queued, "notices before and on the due date queued");
    } else {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "notices.due_failed", "due notices run failed; retried next hour");
    }
}

/// What the run of the enrolments about to end queued; `None` when it failed.
fn expiry_notices(instance: &str, queued: Option<u64>) {
    if let Some(queued) = queued {
        tracing::info!(target: TARGET, institution = "local", instance, event = "notices.expiry_queued", queued, "notices of enrolments about to end queued");
    } else {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "notices.expiry_failed", "expiry notices run failed; retried next hour");
    }
}

/// Who changed category by their age, and who stays for the staff; `None` when it failed.
fn patrons_moved(instance: &str, done: Option<AgeMovesDone>) {
    if let Some(AgeMovesDone { moved, staying }) = done {
        tracing::info!(target: TARGET, institution = "local", instance, event = "patrons.moved_by_age", moved, staying, "patrons over the ages of their category moved to the next one");
    } else {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "patrons.move_by_age_failed", "change of category by age failed; retried next hour");
    }
}

/// Overdue notices queued by the daily run, or `None` when it failed.
fn overdue_notices(instance: &str, queued: Option<u64>) {
    if let Some(queued) = queued {
        tracing::info!(target: TARGET, institution = "local", instance, event = "notices.overdue_queued", queued, "overdue notices queued");
    } else {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "notices.overdue_failed", "overdue notices run failed; retried next hour");
    }
}

/// The notices one channel sent in a round, and those it could not send.
fn notices_sent(instance: &str, by: &'static str, (sent, failed): (u64, u64)) {
    tracing::info!(target: TARGET, institution = "local", instance, event = "notices.sent", by, sent, failed, "notices sent");
}

fn notices_send_failed(instance: &str, by: &'static str, cause: &'static str) {
    tracing::warn!(target: TARGET, institution = "local", instance, event = "notices.send_failed", by, cause, "notices not sent; tried again in 15 minutes");
}

/// How many loans the automatic renewals renewed and refused; `None` when the run failed.
fn auto_renewals(instance: &str, done: Option<(u64, u64)>) {
    if let Some((renewed, refused)) = done {
        tracing::info!(target: TARGET, institution = "local", instance, event = "loans.auto_renewed", renewed, refused, "automatic renewals ran");
    } else {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "loans.auto_renew_failed", "automatic renewals run failed; retried next hour");
    }
}

/// What the run of the hold reminders queued and took away; `None` when it failed.
fn hold_reminders(instance: &str, done: Option<(u64, u64)>) {
    if let Some((queued, dropped)) = done {
        tracing::info!(target: TARGET, institution = "local", instance, event = "notices.hold_reminders_queued", queued, dropped, "hold reminders queued");
    } else {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "notices.hold_reminders_failed", "hold reminders run failed; retried next hour");
    }
}

/// What the run of the claims of returned Items did; `None` when it failed.
fn return_claims(instance: &str, done: Option<(u64, u64)>) {
    if let Some((lost, erased)) = done {
        tracing::info!(target: TARGET, institution = "local", instance, event = "return_claims.settled", lost, erased, "claims past their term given up and old ones erased");
    } else {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "return_claims.failed", "return claims run failed; retried next hour");
    }
}

/// What the run of the long overdue loans did; `None` when it failed.
fn long_overdue(instance: &str, done: Option<(u64, u64)>) {
    if let Some((lost, charged)) = done {
        tracing::info!(target: TARGET, institution = "local", instance, event = "long_overdue.marked", lost, charged, "long overdue items declared lost");
    } else {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "long_overdue.failed", "long overdue run failed; retried next hour");
    }
}

/// The holds past their last day; `None` when the run failed.
fn expired_holds(instance: &str, done: Option<(u64, u64)>) {
    if let Some((cancelled, passed_on)) = done {
        tracing::info!(target: TARGET, institution = "local", instance, event = "holds.expired", cancelled, passed_on, "holds past their last day cancelled");
    } else {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "holds.expiry_failed", "expired holds run failed; retried next hour");
    }
}

/// The holds that joined and left the requests for any edition; `None` when the run failed.
fn hold_requests(instance: &str, followed: Option<(u64, u64)>) {
    match followed {
        Some((joined, left)) => {
            tracing::info!(target: TARGET, institution = "local", instance, event = "holds.requests_followed", joined, left, "requests for any edition followed their works");
        }
        None => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "holds.requests_failed", "requests for any edition not followed; retried next hour");
        }
    }
}

/// The bookings that ended without a loan and those whose copy changed; `None` when the run failed.
fn bookings(instance: &str, done: Option<(u64, u64)>) {
    match done {
        Some((ended, moved)) => {
            tracing::info!(target: TARGET, institution = "local", instance, event = "bookings.closed", ended, moved, "bookings nobody collected ended, and copies changed");
        }
        None => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "bookings.close_failed", "bookings not looked at; retried next hour");
        }
    }
}

/// The suspended holds whose day came and were resumed; `None` when the run failed.
fn suspended_holds(instance: &str, resumed: Option<u64>) {
    if let Some(resumed) = resumed {
        tracing::info!(target: TARGET, institution = "local", instance, event = "holds.resumed", resumed, "suspended holds whose day came resumed");
    } else {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "holds.resume_failed", "suspended holds run failed; retried next hour");
    }
}

/// One source of drafts or of authorities answered.
fn source_answered(instance: &str, event: Event) {
    match event {
        Event::DraftSourceAnswered {
            position,
            outcome,
            millis,
        } => {
            tracing::info!(target: TARGET, institution = "local", instance, event = "drafts.answered", position, outcome, millis, "draft source answered");
        }
        Event::AuthoritySourceAnswered {
            position,
            outcome,
            millis,
        } => {
            tracing::info!(target: TARGET, institution = "local", instance, event = "authorities.answered", position, outcome, millis, "authority source answered");
        }
        _ => {}
    }
}

fn retention_failed(instance: &str) {
    tracing::warn!(target: TARGET, institution = "local", instance, event = "patrons.retention_failed", "retention run failed; retried next hour");
}

fn subscription_batch_failed(instance: &str, batch: Option<i64>) {
    tracing::warn!(target: TARGET, institution = "local", instance, event = "serials.batch_failed", batch, "batch of subscriptions not made on its day; retried next hour");
}

fn capture_unavailable(instance: &str) {
    tracing::warn!(target: TARGET, institution = "local", instance, event = "catalog.capture_unavailable", "staff photo capture unavailable at startup");
}

fn admin_handler_failed(instance: &str) {
    tracing::warn!(target: TARGET, institution = "local", instance, event = "admin.handler_failed", "administrative handler failed");
}

fn task_record_unread(
    instance: &str,
    task: elzevir_app::tasks::Task,
    record: elzevir_app::tasks::Unread,
) {
    let (task, kind, number) = (task.as_str(), record.kind(), record.number());
    tracing::warn!(target: TARGET, institution = "local", instance, event = "task.record_unread", task, kind, number, "a record cannot be read, and the task went on without it");
}

pub(crate) fn emit(instance: &str, event: Event) {
    match event {
        Event::ReturnClaims(done) => return_claims(instance, done),
        Event::ServerStarted | Event::ServerStopped | Event::ServerFailed => {
            server(instance, event);
        }
        Event::PublicationStarted
        | Event::PublicationStopped
        | Event::CertificateObtained
        | Event::CertificateFailed => publication(instance, &event),
        Event::CaptureUnavailable => capture_unavailable(instance),
        Event::IndexerCommitted { .. }
        | Event::IndexerFailed { .. }
        | Event::IndexRemade { .. }
        | Event::RecordUnread { .. }
        | Event::IndexerPanicked => {
            indexer(instance, event);
        }
        Event::AdminHandlerFailed => admin_handler_failed(instance),
        Event::OverdueFinesCharged { overdue, charged } => {
            overdue_fines(instance, Some((overdue, charged)));
        }
        Event::OverdueFinesFailed => overdue_fines(instance, None),
        Event::ClockDoubted { why } => clock_doubted(instance, why),
        Event::ClockTrusted { by } => clock_trusted(instance, by),
        Event::LongOverdueMarked { lost, charged } => {
            long_overdue(instance, Some((lost, charged)));
        }
        Event::LongOverdueFailed => long_overdue(instance, None),
        Event::HoldsExpired {
            cancelled,
            passed_on,
        } => expired_holds(instance, Some((cancelled, passed_on))),
        Event::HoldsExpiryFailed => expired_holds(instance, None),
        Event::SuspendedHoldsResumed { resumed } => suspended_holds(instance, Some(resumed)),
        Event::SuspendedHoldsFailed => suspended_holds(instance, None),
        Event::HoldRequestsFollowed(done) => hold_requests(instance, done),
        Event::BookingsClosed(done) => bookings(instance, done),
        Event::OverdueNoticesQueued { queued } => overdue_notices(instance, Some(queued)),
        Event::OverdueNoticesFailed => overdue_notices(instance, None),
        Event::DueNoticesQueued { queued } => due_notices(instance, Some(queued)),
        Event::DueNoticesFailed => due_notices(instance, None),
        Event::ExpiryNoticesQueued { queued } => expiry_notices(instance, Some(queued)),
        Event::ExpiryNoticesFailed => expiry_notices(instance, None),
        Event::HoldReminders { done } => hold_reminders(instance, done),
        Event::AutoRenewed { renewed, refused } => {
            auto_renewals(instance, Some((renewed, refused)));
        }
        Event::AutoRenewFailed => auto_renewals(instance, None),
        Event::RetentionApplied {
            history,
            log_lines,
            anonymized,
            kept,
            suggestions,
            donors,
            report_results,
        } => retention_applied(
            instance,
            [
                history,
                log_lines,
                anonymized,
                kept,
                suggestions,
                donors,
                report_results,
            ],
        ),
        Event::RetentionFailed => retention_failed(instance),
        Event::LateIssues(late) => late_issues(instance, late),
        Event::SubscriptionBatchFailed(batch) => subscription_batch_failed(instance, batch),
        Event::ImagesForgotten(removed) => images_forgotten(instance, removed),
        Event::ImportBatchesExpired(counts) => import_batches_expired(instance, counts),
        Event::BinPurged(counts) => bin_purged(instance, counts),
        Event::ReportsScheduled(counts) => reports_scheduled(instance, counts),
        Event::DesignationsFailed => designations_failed(instance),
        Event::MissedSearchesNotKept => missed_searches_not_kept(instance),
        Event::AccountsClosed(closed) => accounts_closed(instance, closed),
        Event::TaskNotRecorded(task) => task_not_recorded(instance, task),
        Event::TaskRecordUnread { task, record } => task_record_unread(instance, task, record),
        Event::VersionNotRecorded => version_not_recorded(instance),
        Event::PatronsMovedByAge(done) => patrons_moved(instance, done),
        Event::NoticesSent { by, sent, failed } => notices_sent(instance, by, (sent, failed)),
        Event::DraftSourceAnswered { .. } | Event::AuthoritySourceAnswered { .. } => {
            source_answered(instance, event);
        }
        Event::NoticesSendFailed { by, cause } => notices_send_failed(instance, by, cause),
        Event::NoticeCopiesFailed { copies } => {
            tracing::warn!(target: TARGET, institution = "local", instance, event = "notices.copies_failed", copies, "notices were sent, their copies to the library were not");
        }
        Event::RecoveryMailFailed
        | Event::RegistrationMailFailed
        | Event::ClaimMailFailed
        | Event::OrderMailFailed
        | Event::PartnerMailFailed
        | Event::ReportMailFailed => {
            mail_failed(instance, event, "unknown");
        }
        Event::RuntimeCleanupFailed => runtime_cleanup_failed(instance),
    }
}

/// Starts a bounded, lossless queue; its guard flushes after the producers stop.
pub(crate) fn start(
    data_dir: &Path,
) -> Result<tracing_appender::non_blocking::WorkerGuard, String> {
    let directory = data_dir.join("logs");
    match std::fs::symlink_metadata(&directory) {
        Ok(metadata) if !metadata.is_dir() || metadata.is_symlink() => {
            return Err("logs must be a regular directory".to_owned());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir(&directory).map_err(|_| "cannot create log directory")?;
        }
        Err(_) => return Err("cannot inspect log directory".to_owned()),
    }
    for entry in std::fs::read_dir(&directory).map_err(|_| "cannot inspect log directory")? {
        let entry = entry.map_err(|_| "cannot inspect log directory")?;
        let owned = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with("elzevir") && name.ends_with("jsonl"));
        if owned
            && !entry
                .file_type()
                .map_err(|_| "cannot inspect operational log")?
                .is_file()
        {
            return Err("operational log must be a regular file".to_owned());
        }
    }
    let rolling = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("elzevir")
        .filename_suffix("jsonl")
        .max_log_files(7)
        .build(&directory)
        .map_err(|_| "cannot open operational log")?;
    let (writer, guard) = tracing_appender::non_blocking::NonBlockingBuilder::default()
        .buffered_lines_limit(1024)
        .lossy(false)
        .finish(crate::log_ceiling::Ceiling::new(rolling, &directory));
    tracing::subscriber::set_global_default(subscriber(writer))
        .map_err(|_| "cannot initialize operational logging")?;
    Ok(guard)
}

fn subscriber(
    writer: tracing_appender::non_blocking::NonBlocking,
) -> impl tracing::Subscriber + Send + Sync {
    let events = tracing_subscriber::fmt::layer()
        .json()
        .with_ansi(false)
        .with_current_span(false)
        .with_span_list(false)
        .with_writer(writer)
        .with_filter(tracing_subscriber::filter::filter_fn(|metadata| {
            metadata.target() == TARGET && *metadata.level() <= tracing::Level::INFO
        }));
    tracing_subscriber::registry().with(events)
}

/// Records an SRU request (docs/specs/opac/sru.md, item 19): no query and no client
/// address.
pub(crate) fn sru_request(instance: &str, event: &elzevir_web::SruEvent) {
    let outcome = event
        .diagnostic
        .map_or_else(|| "answered".to_owned(), |code| code.to_string());
    tracing::info!(target: TARGET, institution = "local", instance, event = "sru.request", operation = event.operation, version = event.version, outcome, total = event.total, records = event.records, "SRU request");
    if let Some(failure) = &event.failure {
        tracing::error!(target: TARGET, institution = "local", instance, event = "sru.unavailable", failure, "SRU request failed: catalog or index unavailable");
    }
    for instance_id in &event.unavailable {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "sru.record_unavailable", instance_id, "SRU record sent as a diagnostic: hidden, gone or not writable");
    }
}

/// Records a Z39.50 Search or Present (docs/specs/opac/z3950.md, item 19): no query and
/// no client address.
pub(crate) fn z3950_request(instance: &str, event: &elzevir_sources::z3950_server::Z3950Event) {
    let outcome = event
        .diagnostic
        .map_or_else(|| "answered".to_owned(), |code| code.to_string());
    tracing::info!(target: TARGET, institution = "local", instance, event = "z3950.request", operation = event.operation, outcome, total = event.total, records = event.records, "Z39.50 request");
    if let Some(failure) = &event.failure {
        tracing::error!(target: TARGET, institution = "local", instance, event = "z3950.unavailable", failure, "Z39.50 request failed: catalog or index unavailable");
    }
    for instance_id in &event.unavailable {
        tracing::warn!(target: TARGET, institution = "local", instance, event = "z3950.record_unavailable", instance_id, "Z39.50 record sent as a diagnostic: hidden, gone or not writable");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines `write` writes in the log.
    fn written(write: impl FnOnce()) -> Vec<serde_json::Value> {
        let output = tempfile::NamedTempFile::new().unwrap();
        let (writer, guard) = tracing_appender::non_blocking(output.reopen().unwrap());
        tracing::subscriber::with_default(subscriber(writer), write);
        drop(guard);
        std::fs::read_to_string(output.path())
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[test]
    fn a_failure_is_written_with_its_cause_and_where_it_was() {
        use elzevir_app::failures::{AnswerFailure, StoreFailure};
        let rows = written(|| {
            let store = StoreFailure {
                cause: FailureCause::DiskFull,
                operation: "circ.checkout",
            };
            failed("i", &Failure::Store(store), 0);
            let answer = AnswerFailure {
                code: "K3F9QZ".to_owned(),
                route: "/equipe/leitores/{id}".to_owned(),
                method: "GET",
                status: 503,
                cause: None,
            };
            failed("i", &Failure::Answer(answer), 7);
        });
        assert_eq!(rows[0]["level"], "ERROR");
        assert_eq!(rows[0]["fields"]["event"], "store.failed");
        assert_eq!(rows[0]["fields"]["cause"], "disk_full");
        assert_eq!(rows[0]["fields"]["operation"], "circ.checkout");
        let page = &rows[1]["fields"];
        assert_eq!(page["event"], "page.failed");
        assert_eq!(page["code"], "K3F9QZ");
        assert_eq!(page["cause"], "not_storage");
        assert_eq!(page["route"], "/equipe/leitores/{id}");
        assert_eq!(
            (&page["status"], &page["omitted"]),
            (&503.into(), &7.into())
        );
    }

    #[test]
    fn only_known_events_are_written_without_span_or_dependency_payloads() {
        let output = tempfile::NamedTempFile::new().unwrap();
        let (writer, guard) = tracing_appender::non_blocking(output.reopen().unwrap());
        let instance = "0".repeat(32);
        let marker = "fictional-secret-never-logged";
        tracing::subscriber::with_default(subscriber(writer), || {
            let span = tracing::info_span!(target: TARGET, "request", secret = marker);
            let _entered = span.enter();
            emit(&instance, Event::ServerStarted);
            emit(&instance, Event::IndexerCommitted { effects: 3 });
            emit(&instance, Event::ServerStopped);
            tracing::error!(target: "dependency", secret = marker);
            tracing::warn!(target: "elzevir::ops::http", secret = marker);
            tracing::debug!(target: TARGET, secret = marker);
        });
        drop(guard);
        let text = std::fs::read_to_string(output.path()).unwrap();
        assert!(!text.contains(marker));
        let rows: Vec<serde_json::Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(rows.len(), 3);
        for row in &rows {
            assert_eq!(row["target"], TARGET);
            assert!(row["timestamp"].as_str().unwrap().ends_with('Z'));
            assert_eq!(row["fields"]["institution"], "local");
            assert_eq!(row["fields"]["instance"], instance);
            assert!(row.get("span").is_none());
            assert!(row.get("spans").is_none());
        }
        assert_eq!(rows[1]["fields"]["effects"], 3);
        assert_eq!(rows[2]["fields"]["event"], "server.stopped");
    }
}
