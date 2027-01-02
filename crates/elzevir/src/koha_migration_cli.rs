// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir migrate-koha`: branches, patron categories, patrons and their restrictions,
//! then current loans, holds, patron accounts and returned loans, from a whole Koha database dump
//! (docs/specs/migration/koha-patrons.md, circulacao-do-koha.md).

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;

use clap::Args;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{
    CirculationLeftover, KohaAccountsMigrated, KohaCirculationMigrated, KohaHistoryMigrated,
    KohaMigrated, KohaPlan, Leftover, TransferLeftover, plan_with,
};
use elzevir_app::patrons::{PatronCommand, PatronOutput};
use elzevir_app::restrictions::MAX_REASON_CHARS;
use elzevir_app::return_claims::MAX_NOTE_CHARS;

use elzevir_store::ElzevirStore;

use crate::open_store;

/// `elzevir migrate-koha`.
#[derive(Args)]
pub(crate) struct MigrateKohaArgs {
    /// Institution data directory.
    #[arg(long)]
    data_dir: PathBuf,
    /// The dump `koha-dump` wrote (`.sql` or `.sql.gz`).
    dump: PathBuf,
    /// Language of the Koha news and pages kept, `en` or `pt-BR`; the system's without it.
    #[arg(long)]
    lang: Option<String>,
    /// The ISO 4217 code of a Koha currency whose `isocode` and name are none, as
    /// `REAL=BRL`; repeat it for each (docs/specs/acquisitions/budgets.md, item 7).
    #[arg(long = "currency", value_name = "NAME=CODE")]
    currencies: Vec<String>,
    /// The code of the Koha patron attribute type whose values are the patrons' external
    /// identifiers, such as a school's enrolment number
    /// (docs/specs/circulation/patron-attributes.md, item 17a).
    #[arg(long, value_name = "CODE")]
    external_id_attribute: Option<String>,
}

/// The dump as the switch writes it, and how many patrons keep a language of their own.
fn read_plan(
    args: &MigrateKohaArgs,
    loaded: &crate::config::Loaded,
    (today, library): (jiff::civil::Date, elzevir_domain::language::Language),
) -> Result<(KohaPlan, usize), String> {
    let input = open(&args.dump)?;
    let mut plan = plan_with(input, today, &loaded.time_zone, &loaded.numbers)
        .map_err(|e| format!("{}: {e}", args.dump.display()))?;
    crate::koha_attributes_cli::choose_external_id(
        &mut plan,
        args.external_id_attribute.as_deref(),
    )?;
    let choices = plan.follow_the_library(library);
    let texts = crate::language_bundle(library.tag())?;
    plan.word_marks(|mark| elzevir_web::koha_switch::report::mark_reason(&texts, mark));
    Ok((plan, choices))
}

/// What came of the loans and the holds, of the recalls, which are holds too, of the bookings,
/// of the kits and of the volumes.
fn holds_and_loans_report(plan: &KohaPlan, done: &KohaCirculationMigrated) -> String {
    circulation_report(plan, done)
        + &crate::koha_recalls_cli::report(plan, done)
        + &crate::koha_bookings_cli::report(plan, done)
        + &crate::koha_kits_cli::report(plan, done)
        + &crate::koha_volumes_cli::report(plan, done)
}

/// Reads the dump, writes in batches and prints the report (items 1 to 18).
pub(crate) fn run(args: &MigrateKohaArgs) -> Result<(), String> {
    let language = crate::koha_contents_cli::language(args.lang.as_deref())?;
    let library = crate::koha_contents_cli::library(language);
    let currency_names = crate::koha_currencies_cli::names(&args.currencies)?;
    // Locked first: with a server running on the directory, nothing is read.
    let data = open_store(&args.data_dir)?;
    let loaded = crate::config::load(&args.data_dir)?;
    let zone = loaded.time_zone.clone();
    let today = jiff::Timestamp::now().to_zoned(zone).date();
    let (plan, choices) = read_plan(args, &loaded, (today, library))?;
    let done = migrate_patrons(&data.store, &plan)?;
    let staff = crate::koha_staff_cli::migrate(&data.store, &plan)?;
    let attributes = crate::koha_attributes_cli::migrate(&data.store, &plan)?;
    let guarantors = crate::koha_guarantors_cli::migrate(&data.store, &plan)?;
    let (contents, contents_read) =
        crate::koha_contents_cli::migrate(&data.store, &plan, language, today, None)?;
    let (circulation, accounts, history) = migrate_circulation(&data.store, &plan)?;
    let statuses = crate::koha_statuses_cli::migrate(&data.store, &plan)?;
    let (covers, covers_read) = crate::koha_covers_cli::migrate(&data.store, &plan)?;
    // The currencies first: the vendors find theirs by Koha name (vendors.md, item 25.2).
    let (currencies, currencies_read) =
        crate::koha_currencies_cli::migrate(&data.store, &plan, &currency_names)?;
    let (vendors, vendors_read) = crate::koha_vendors_cli::migrate(&data.store, &plan)?;
    let (lists, lists_read) = crate::koha_lists_cli::migrate(&data.store, &plan)?;
    let (print, print_read) = crate::koha_print_settings_cli::migrate(&data.store, &plan)?;
    let (batches, batches_read) = crate::koha_label_batches_cli::migrate(&data.store, &plan)?;
    let card_batches = crate::koha_card_batches_cli::run(&data.store, &plan)?;
    let (serials, serials_read) = crate::koha_serials_cli::migrate(&data.store, &plan)?;
    let (subscriptions, subscriptions_read) =
        crate::koha_serials_cli::migrate_subscriptions(&data.store, &plan)?;
    let (issues, issues_read) = crate::koha_issues_cli::migrate(&data.store, &plan)?;
    let (budgets, budgets_read) = crate::koha_budgets_cli::migrate(&data.store, &plan)?;
    let (baskets, baskets_read) = crate::koha_baskets_cli::migrate(&data.store, &plan)?;
    let (suggestions, suggestions_read) = crate::koha_suggestions_cli::migrate(&data.store, &plan)?;
    let concerns = crate::koha_tickets_cli::run(&data.store, &plan)?;
    let (lines, lines_read) = crate::koha_order_lines_cli::migrate(&data.store, &plan)?;
    let claims = crate::koha_order_claims_cli::migrate(&data.store, &plan)?;
    // After the vendors, funds and lines the invoices name (receiving.md, item 21).
    let invoices = crate::koha_invoices_cli::run(&data.store, &plan)?;
    let letters = crate::koha_letters_cli::migrate(&data.store, &plan, library)?;
    print!(
        "{}",
        report(&plan, &done) + &notice_languages_report(&plan, choices)
    );
    print!("{}", crate::koha_staff_cli::report(&plan, &staff));
    print!("{}", crate::koha_attributes_cli::report(&plan, &attributes));
    print!("{}", crate::koha_guarantors_cli::report(&plan, &guarantors));
    print!(
        "{}",
        crate::koha_contents_cli::report(&contents, &contents_read)
    );
    print!("{}", holds_and_loans_report(&plan, &circulation));
    print!("{}", accounts_report(&plan, &accounts));
    print!("{}", history_report(&plan, &history));
    print!("{}", crate::koha_statuses_cli::report(&plan, &statuses));
    print!("{}", crate::koha_covers_cli::report(&covers, &covers_read));
    print!(
        "{}",
        crate::koha_vendors_cli::report(&vendors, &vendors_read)
    );
    print!("{}", crate::koha_lists_cli::report(&lists, &lists_read));
    print!(
        "{}",
        crate::koha_print_settings_cli::report(&print, &print_read)
    );
    print!(
        "{}",
        crate::koha_label_batches_cli::report(&batches, &batches_read)
    );
    print!("{card_batches}");
    print!(
        "{}",
        crate::koha_serials_cli::report(&serials, &serials_read)
    );
    print!(
        "{}",
        crate::koha_serials_cli::subscriptions_report(&subscriptions, &subscriptions_read)
    );
    print!("{}", crate::koha_issues_cli::report(&issues, &issues_read));
    print!(
        "{}",
        crate::koha_currencies_cli::report(&currencies, &currencies_read)
    );
    print!(
        "{}",
        crate::koha_budgets_cli::report(&budgets, &budgets_read)
    );
    print!(
        "{}",
        crate::koha_baskets_cli::report(&baskets, &baskets_read)
    );
    print!(
        "{}",
        crate::koha_suggestions_cli::report(&suggestions, &suggestions_read)
    );
    print!("{concerns}");
    print!(
        "{}",
        crate::koha_order_lines_cli::report(&lines, &lines_read)
    );
    print!("{}", crate::koha_order_claims_cli::report(&plan, &claims));
    print!("{invoices}");
    print!("{}", crate::koha_letters_cli::report(&letters));
    Ok(())
}

/// How many patrons keep a language of their own, when Koha translated its notices
/// (docs/specs/opac/language.md, item 28).
pub(crate) fn notice_languages_report(plan: &KohaPlan, choices: usize) -> String {
    if plan.notices_by_language {
        format!("patrons: {choices} keep their own language for the messages\n")
    } else {
        String::new()
    }
}

/// The branches, patron categories, patrons and their restrictions, in batches
/// (leitores-do-koha.md, items 4 to 16).
pub(crate) fn migrate_patrons(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<KohaMigrated, String> {
    let mut done = KohaMigrated::default();
    for batch in plan.batches() {
        let answer = store
            .submit(WriteCommand::Patrons(PatronCommand::MigrateKoha(Box::new(
                batch,
            ))))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::Patrons(PatronOutput::KohaMigrated(write)) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        done.add(write);
    }
    Ok(done)
}

/// The loans, holds, accounts and returned loans, in batches, once the catalog is in
/// (circulacao-do-koha.md).
pub(crate) fn migrate_circulation(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<
    (
        KohaCirculationMigrated,
        KohaAccountsMigrated,
        KohaHistoryMigrated,
    ),
    String,
> {
    let mut circulation = KohaCirculationMigrated::default();
    for batch in plan.circulation_batches() {
        let answer = store
            .submit(WriteCommand::Patrons(
                PatronCommand::MigrateKohaCirculation(Box::new(batch)),
            ))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::Patrons(PatronOutput::KohaCirculationMigrated(write)) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        circulation.add(write);
    }
    let mut accounts = KohaAccountsMigrated::default();
    for batch in plan.account_batches() {
        let answer = store
            .submit(WriteCommand::Patrons(PatronCommand::MigrateKohaAccounts(
                Box::new(batch),
            )))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::Patrons(PatronOutput::KohaAccountsMigrated(write)) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        accounts.add(write);
    }
    let mut history = KohaHistoryMigrated::default();
    for batch in plan.history_batches() {
        let answer = store
            .submit(WriteCommand::Patrons(PatronCommand::MigrateKohaHistory(
                Box::new(batch),
            )))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::Patrons(PatronOutput::KohaHistoryMigrated(write)) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        history.add(write);
    }
    Ok((circulation, accounts, history))
}

/// The dump, decompressed when its first two bytes are gzip's (item 1).
pub(crate) fn open(path: &PathBuf) -> Result<Box<dyn BufRead>, String> {
    let file = File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let mut input = BufReader::new(file);
    let head = input
        .fill_buf()
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Ok(if head.starts_with(&[0x1f, 0x8b]) {
        Box::new(BufReader::new(flate2::bufread::MultiGzDecoder::new(input)))
    } else {
        Box::new(input)
    })
}

pub(crate) const fn leftover(why: Leftover) -> &'static str {
    match why {
        Leftover::NoNumber => "no borrowernumber",
        Leftover::Cardnumber => "no card number, or a longer one than 32 characters",
        Leftover::Name => "no name, or a longer one than 256 characters",
        Leftover::UnknownBranch => "branchcode not in branches",
        Leftover::UnknownCategory => "categorycode not in categories",
    }
}

/// The report, without personal data: counts and Koha's patron numbers (item 17).
pub(crate) fn report(plan: &KohaPlan, done: &KohaMigrated) -> String {
    let mut lines = vec![
        format!(
            "branches: {} created, {} updated",
            done.branches_created, done.branches_updated
        ),
        format!(
            "patron categories: {} created, {} found by name, {} with the default period of 12 months",
            done.categories_created, done.categories_linked, plan.default_periods
        ),
        format!(
            "patron categories with a debt limit of their own at the checkout: {}",
            plan.categories
                .iter()
                .filter(|category| category.checkout_debt_limit.is_some())
                .count()
        ),
        format!(
            "patrons: {} migrated, {} already migrated, {} left out, {} with staff permissions in Koha",
            done.patrons_added,
            done.already_migrated,
            plan.left.len() + done.cardnumber_taken.len(),
            plan.staff
        ),
    ];
    for (number, why) in &plan.left {
        lines.push(format!("  borrowernumber {number}: {}", leftover(*why)));
    }
    for number in &done.cardnumber_taken {
        lines.push(format!(
            "  borrowernumber {number}: card number taken by another patron"
        ));
    }
    lines.push(format!(
        "restrictions: {} migrated, {} already ended",
        done.restrictions, plan.ended_restrictions
    ));
    lines.push(format!(
        "messages about and to patrons: {} migrated, {} left out",
        done.messages, plan.messages_left
    ));
    lines.push(format!(
        "discharges and requests for one: {} migrated, {} left out",
        done.discharges, plan.discharges_left
    ));
    lines.push(format!(
        "restriction types: {} added to the register; {} comments cut to {MAX_REASON_CHARS} characters",
        done.restriction_types, plan.cut_comments
    ));
    lines.push(format!(
        "answers to the privacy policy: {} migrated",
        done.policy_answers
    ));
    lines.push(format!(
        "payment methods: {} added to the register",
        done.payment_methods
    ));
    lines.push(format!(
        "OPAC passwords: {} migrated, {} in a format older than bcrypt left out",
        done.passwords, plan.old_passwords
    ));
    let due = &plan.due_notices_read;
    lines.push(format!(
        "message preferences: {} patrons and {} categories by e-mail and SMS; {} preferences only by phone not migrated ({} patrons get none), {} Koha never sends",
        due.patrons, due.categories, due.phone_only, due.patrons_phone_only, due.never_sent
    ));
    let numbers = &plan.mobile_numbers;
    lines.push(format!(
        "mobile numbers: {} complete, {} corrected, {} landlines; {} not numbers not migrated",
        numbers.complete, numbers.corrected, numbers.landlines, numbers.invalid
    ));
    lines.push(format!(
        "automatic renewal: {} loan results the Elzevir does not have came without a result",
        plan.auto_renew_results_left
    ));
    if !plan.cleared.is_empty() {
        lines.push("fields emptied for breaking a rule:".to_owned());
        for (field, count) in &plan.cleared {
            lines.push(format!("  {}: {count}", field.0));
        }
    }
    if !plan.left_out.is_empty() {
        lines.push("borrowers columns not kept (patrons with a value):".to_owned());
        for (column, count) in &plan.left_out {
            lines.push(format!("  {column}: {count}"));
        }
    }
    lines.push("not migrated: CPF (Koha has no column)".to_owned());
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

pub(crate) const fn circulation_leftover(why: CirculationLeftover) -> &'static str {
    match why {
        CirculationLeftover::Incomplete => "a number, patron, Item or date missing",
        CirculationLeftover::Patron => "patron not migrated",
        CirculationLeftover::Item => "no Item, or two, with its itemnumber or barcode",
        CirculationLeftover::Record => "no record, or two, with its biblionumber",
        CirculationLeftover::Branch => "branchcode not in branches",
        CirculationLeftover::ItemOnLoan => "Item already lent to another patron",
        CirculationLeftover::UnnumberedHold => {
            "a previous import has a hold without a reserve_id for this patron and record; review the original dump"
        }
        CirculationLeftover::UnknownState => "a `found` other than W, P, T or empty",
        CirculationLeftover::LoanEnded => "its loan ended, or did not come",
    }
}

/// The report of loans and holds, by Koha's numbers only (circulacao-do-koha.md, item 8).
pub(crate) fn circulation_report(plan: &KohaPlan, done: &KohaCirculationMigrated) -> String {
    let mut loans_left = plan.loans_left.clone();
    loans_left.extend(done.loans_left.iter().copied());
    let mut holds_left = plan.holds_left.clone();
    holds_left.extend(done.holds_left.iter().copied());
    let mut lines = vec![format!(
        "loans: {} migrated, {} left out",
        done.loans,
        loans_left.len()
    )];
    for (number, why) in &loans_left {
        lines.push(format!(
            "  issue_id {number}: {}",
            circulation_leftover(*why)
        ));
    }
    lines.push(format!(
        "holds: {} migrated, {} left out, {} suspended, {} with a cancellation request ({} repeated requests dropped), {} queued with an end date",
        done.holds,
        holds_left.len(),
        plan.suspended_holds,
        plan.holds_with_cancellation_request,
        plan.repeated_cancellation_requests,
        plan.holds_with_end
    ));
    if !plan.hold_groups.is_empty() {
        lines.push(format!(
            "hold groups: {} complete, {} partial, {} unformed, {} new requests",
            plan.hold_groups
                .len()
                .saturating_sub(done.partial_groups.len() + done.unformed_groups.len()),
            done.partial_groups.len(),
            done.unformed_groups.len(),
            done.groups
        ));
        for id in &done.partial_groups {
            lines.push(format!("  hold_group_id {id}: partial request"));
        }
        for id in &done.unformed_groups {
            lines.push(format!("  hold_group_id {id}: no request"));
        }
    }
    for (number, why) in &holds_left {
        lines.push(format!(
            "  reserve_id {number}: {}",
            circulation_leftover(*why)
        ));
    }
    lines.push(format!(
        "loans and holds already migrated: {}",
        done.already_migrated
    ));
    lines.extend(transfer_lines(plan, done));
    lines.extend(claim_lines(plan, done));
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

const fn transfer_leftover(why: TransferLeftover) -> &'static str {
    match why {
        TransferLeftover::Incomplete => "an Item, branch or day sent missing",
        TransferLeftover::NotSent => "asked for but never sent",
        TransferLeftover::Behind => "another open transfer of the Item comes",
        TransferLeftover::Item => "no Item, or two, with its itemnumber or barcode",
        TransferLeftover::Branch => "branchcode not in branches",
    }
}

/// The open transfers, by Koha's numbers only (transfers.md, item 17).
fn transfer_lines(plan: &KohaPlan, done: &KohaCirculationMigrated) -> Vec<String> {
    let mut left = plan.transfers_left.clone();
    left.extend(done.transfers_left.iter().copied());
    left.sort_unstable();
    let mut lines = vec![format!(
        "open transfers: {} migrated, {} already migrated, {} left out",
        done.transfers,
        done.transfers_existing,
        left.len()
    )];
    for (number, why) in &left {
        lines.push(format!(
            "  branchtransfer_id {number}: {}",
            transfer_leftover(*why)
        ));
    }
    lines
}

/// The open return claims, by Koha's numbers only (return-claims.md, item 31).
fn claim_lines(plan: &KohaPlan, done: &KohaCirculationMigrated) -> Vec<String> {
    let mut left = plan.claims_left.clone();
    left.extend(done.claims_left.iter().copied());
    left.sort_unstable();
    let mut lines = vec![format!(
        "open return claims: {} migrated, {} already migrated, {} left out, {} notes cut to {MAX_NOTE_CHARS} characters",
        done.claims,
        done.claims_existing,
        left.len(),
        plan.claim_notes_cut
    )];
    for (number, why) in &left {
        lines.push(format!(
            "  return_claims.id {number}: {}",
            circulation_leftover(*why)
        ));
    }
    lines
}

/// The report of the accounts, by Koha's numbers only (circulacao-do-koha.md, item 13).
pub(crate) fn accounts_report(plan: &KohaPlan, done: &KohaAccountsMigrated) -> String {
    let read = &plan.accounts_read;
    let mut lines = vec![format!(
        "patron accounts: {} migrated with {} lines and {} offsets, {} already migrated, {} left out",
        done.accounts,
        done.lines,
        done.offsets,
        done.already_migrated,
        done.accounts_left.len()
    )];
    for number in &done.accounts_left {
        lines.push(format!("  borrowernumber {number}: patron not migrated"));
    }
    lines.push(format!(
        "account lines left out: {}; offsets left out: {}; amounts rounded to cents: {}",
        read.lines_left.len(),
        read.offsets_left,
        read.rounded
    ));
    for number in &read.lines_left {
        lines.push(format!(
            "  accountlines_id {number}: a number, patron, type, amount or date missing"
        ));
    }
    if !read.other_types.is_empty() {
        lines.push("types of this Koha brought as MANUAL or CREDIT:".to_owned());
        for (code, count) in &read.other_types {
            lines.push(format!("  {code}: {count}"));
        }
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// The report of the returned loans, ended holds, cancellation reasons and in-house uses,
/// by Koha's numbers only (koha-circulation.md, items 17, 21 and 23).
pub(crate) fn history_report(plan: &KohaPlan, done: &KohaHistoryMigrated) -> String {
    let mut left = plan.returned_left.clone();
    left.extend(done.left.iter().copied());
    let mut lines = vec![format!(
        "returned loans: {} migrated ({} in a reading history, the others without patron), {} already migrated, {} left out",
        done.returned,
        done.with_patron,
        done.already_migrated,
        left.len()
    )];
    for (number, why) in &left {
        lines.push(format!(
            "  issue_id {number}: {}",
            circulation_leftover(*why)
        ));
    }
    let mut ended_left = plan.ended_holds_left.clone();
    ended_left.extend(done.ended_left.iter().copied());
    lines.push(format!(
        "ended holds: {} migrated ({} in a reading history, the others without patron), {} already migrated, {} left out",
        done.ended_holds,
        done.ended_with_patron,
        done.ended_already_migrated,
        ended_left.len()
    ));
    for (number, why) in &ended_left {
        lines.push(format!(
            "  reserve_id {number}: {}",
            circulation_leftover(*why)
        ));
    }
    lines.push(format!(
        "hold cancellation reasons: {} added, {} already there, {} left out (a name repeated or over 100 characters)",
        done.reasons, done.reasons_existing, plan.cancellation_reasons_left
    ));
    lines.push(format!(
        "in-house uses: {} migrated, {} already migrated, {} left out (Item or branch not migrated), {} incomplete; {} more counted on the Items without a dated row, which do not come",
        done.local_uses,
        done.local_uses_existing,
        done.local_uses_left,
        plan.local_uses_left,
        plan.local_uses_undated
    ));
    let mut text = lines.join("\n");
    text.push('\n');
    text
}
