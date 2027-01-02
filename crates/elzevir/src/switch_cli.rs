// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir switch-from-koha`: preferences, patrons, catalog, circulation and the search
//! index from one whole Koha database dump, in one order
//! (docs/specs/migration/koha-cutover.md).

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::Args;
use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::import::authority::koha_headings::KohaHeadings;
use elzevir_app::import::koha_sql::{
    Completed, DatabaseCatalog, ItemLeftover, UnreadableRecord, read_database_catalog,
};
use elzevir_app::import::{ImportOptions, ImportReport, Parallelism, import_koha_database};
use elzevir_app::koha_left_behind::LeftBehind;
use elzevir_app::koha_migration::{
    CirculationLeftover, HolidayLeftover, HolidayTable, HoursLeftover, KohaCalendarMigrated,
    KohaCirculationMigrated, KohaMigrated, KohaPlan, KohaRulesMigrated, KohaStaffMigrated,
    RuleLeftover, TransferLimitsLeft, plan_with,
};
use elzevir_app::koha_opac_rules::KohaHiding;
use elzevir_app::koha_prefs::{PrefsConfig, prefs_config, read_preferences};
use elzevir_app::koha_switch_report::notices::{self, ZoneUsed};
use elzevir_app::koha_switch_report::preview::SwitchStart;
use elzevir_app::koha_switch_report::{SwitchReport, losses};
use elzevir_app::koha_types::TypeTranslationSource;
use elzevir_app::patrons::{PatronCommand, PatronOutput};
use elzevir_store::ElzevirStore;
use elzevir_web::import_left::left_text;

use crate::koha_migration_cli::{
    accounts_report, circulation_report, history_report, migrate_circulation, migrate_patrons,
    open, report as patrons_report,
};
use crate::open_store;

/// The origin of the records brought by this command (item 8).
const ORIGIN: &str = "koha-dump";
/// The library's configuration file.
const CONFIG: &str = "elzevir.toml";
/// Where the preferences go when the library already has a configuration (item 5).
const REVIEW_CONFIG: &str = "elzevir.koha.toml";

/// `elzevir switch-from-koha`.
#[derive(Args)]
pub(crate) struct SwitchFromKohaArgs {
    /// Institution data directory, made by `elzevir init` and still without a catalog.
    #[arg(long)]
    data_dir: PathBuf,
    /// The dump `koha-dump` wrote (`.sql` or `.sql.gz`).
    dump: PathBuf,
    /// Language of the Koha news and pages kept, `en` or `pt-BR`; the system's without it.
    #[arg(long)]
    lang: Option<String>,
    /// Koha's `upload_path` (`koha-dump --uploaded_files` archives it): the public files
    /// that records link to become published deposits.
    #[arg(long)]
    koha_uploads: Option<PathBuf>,
    /// Koha's temporary directory (`koha-dump --uploaded_temp_files` archives its
    /// `koha_<instance>_upload`), for the public temporary uploads records link to.
    #[arg(long)]
    koha_temporary_uploads: Option<PathBuf>,
    /// The ISO 4217 code of a Koha currency whose `isocode` and name are none, as
    /// `REAL=BRL`; repeat it for each (docs/specs/acquisitions/budgets.md, item 7).
    #[arg(long = "currency", value_name = "NAME=CODE")]
    currencies: Vec<String>,
    /// The code of the Koha patron attribute type whose values are the patrons' external
    /// identifiers, such as a school's enrolment number
    /// (docs/specs/circulation/patron-attributes.md, item 17a).
    #[arg(long, value_name = "CODE")]
    external_id_attribute: Option<String>,
    /// Switches without the acceptance of the report before the switch, for a directory
    /// that is thrown away afterward (docs/specs/migration/before-the-switch.md, item 17).
    #[arg(long)]
    rehearsal: bool,
}

/// Everything read from the dump before the first write (item 4).
struct Read {
    config: PrefsConfig,
    config_path: PathBuf,
    catalog: DatabaseCatalog,
    plan: KohaPlan,
    /// The library's day the dump was read on.
    today: jiff::civil::Date,
    /// `MARCOrgCode`, the agency of authority records without `003` (authority-merge.md,
    /// item 37).
    org_code: Option<String>,
    /// What none of the steps brings (item 11b).
    left_behind: LeftBehind,
    /// The time zone the days and hours were read in (item 4b).
    zone: ZoneUsed,
}

/// Reads the dump four times, then writes each step in order and prints the report
/// (items 2 to 12).
pub(crate) fn run(args: &SwitchFromKohaArgs) -> Result<(), String> {
    // Locked first: with a server running on the directory, nothing is read (item 2).
    let language = crate::koha_contents_cli::language(args.lang.as_deref())?;
    crate::koha_currencies_cli::names(&args.currencies)?;
    let crate::DataDir { store, _lock: lock } = open_store(&args.data_dir)?;
    let (store, lock) = (Arc::new(store), Arc::new(lock));
    let store = &store;
    refuse_used_directory(store, &args.data_dir)?;
    let start = crate::koha_switch_preview_cli::start(store, args.rehearsal, &args.data_dir)?;
    let mut report = vec![crate::koha_switch_preview_cli::started(&start)];
    let started = Instant::now();
    let mut read = read_all(args, &start)?;
    report.push(step("reading the dump", started.elapsed()));

    let mut lists = write_preferences(&read, &mut report)?;
    lists.start = start;

    let started = Instant::now();
    let library = crate::koha_contents_cli::library(language);
    let choices = read.plan.follow_the_library(library);
    let texts = crate::language_bundle(language)?;
    read.plan
        .word_marks(|mark| elzevir_web::koha_switch::report::mark_reason(&texts, mark));
    let patrons = migrate_patrons(store, &read.plan).map_err(|e| format!("patrons: {e}"))?;
    report.push(step("branches, categories and patrons", started.elapsed()));
    report.push(patrons_report(&read.plan, &patrons));
    report.push(crate::koha_migration_cli::notice_languages_report(
        &read.plan, choices,
    ));
    let staff = crate::koha_staff_cli::migrate(store, &read.plan)
        .map_err(|e| format!("staff accounts: {e}"))?;
    report.push(crate::koha_staff_cli::report(&read.plan, &staff));
    bring_desk_money(store, &read.plan, &mut report)?;
    migrate_patron_details(store, &read.plan, &mut report)?;
    migrate_pages(store, &read, language, &mut report)?;

    bring_item_types(store, &read, &mut report)?;

    let started = Instant::now();
    let rules = migrate_rules(store, &read.plan).map_err(|e| format!("circulation rules: {e}"))?;
    migrate_rental_calendar(store, &read.plan).map_err(|e| format!("loan fees: {e}"))?;
    report.push(step("circulation rules", started.elapsed()));
    lists.add_rules(&read.plan, &rules.left);
    report.push(rules_report(&read.plan, &rules, &lists));
    report.push(crate::koha_overdue_rules_cli::report(&read.plan, &rules));
    // Right after the rules, so that a later failure leaves it (item 11a).
    crate::koha_switch_report_cli::record(store, lists.clone())
        .map_err(|e| format!("switch report: {e}"))?;

    bring_calendar(store, &read.plan, &mut report)?;

    // Before the catalog, so its headings find the records (authority-merge.md, item 36).
    let started = Instant::now();
    let rows = std::mem::take(&mut read.catalog.authorities);
    let (authorities, headings) =
        crate::koha_authorities_cli::migrate(store, ORIGIN, &rows, read.org_code.as_deref())
            .map_err(|e| format!("authority records: {e}"))?;
    drop(rows);
    report.push(step("authority records", started.elapsed()));
    report.push(crate::koha_authorities_cli::report(&authorities));

    let started = Instant::now();
    let biblionumbers: Vec<u64> = read.catalog.biblionumbers().collect();
    let unreadable = std::mem::take(&mut read.catalog.unreadable);
    let completed = std::mem::take(&mut read.catalog.completed);
    let followed = read.catalog.follow_headings(&headings);
    let imported =
        import_catalog(store, read.catalog, headings).map_err(|e| format!("catalog: {e}"))?;
    report.push(step("catalog", started.elapsed()));
    report.push(catalog_report(
        &imported,
        &biblionumbers,
        &unreadable,
        &completed,
    ));
    report.push(crate::koha_authorities_cli::headings_report(&followed));

    let started = Instant::now();
    let (circulation, accounts, history) =
        migrate_circulation(store, &read.plan).map_err(|e| format!("circulation: {e}"))?;
    report.push(step("circulation", started.elapsed()));
    let rotations = crate::koha_rotations_cli::migrate(store, &read.plan, read.today)?;
    let recalls = crate::koha_recalls_cli::run(store, &read.plan, &circulation)?;
    let bookings = crate::koha_bookings_cli::run(store, &read.plan, &circulation)?;
    let kits = crate::koha_kits_cli::report(&read.plan, &circulation)
        + &crate::koha_volumes_cli::report(&read.plan, &circulation);
    report.push(circulation_report(&read.plan, &circulation) + &recalls + &bookings + &kits);
    report.push(crate::koha_self_service_cli::run(store)?);
    report.push(rotations + &crate::koha_home_delivery_cli::migrate(store, &read.plan)?);
    report.push(accounts_report(&read.plan, &accounts));
    report.push(history_report(&read.plan, &history));
    // Again, now with what the writer left out (item 11c).
    let outcome = outcome(&read.plan, (&patrons, &staff), &imported, &circulation);
    lists.notices = notices::of_the_dump(
        &read.plan,
        read.config.report.turned_off,
        &completed,
        read.zone.clone(),
        Some(&outcome),
    );
    let notices = lists.notices.clone();
    crate::koha_switch_report_cli::record(store, lists)
        .map_err(|e| format!("switch report: {e}"))?;
    let statuses = crate::koha_statuses_cli::migrate(store, &read.plan)
        .map_err(|e| format!("item statuses: {e}"))?;
    report.push(crate::koha_statuses_cli::report(&read.plan, &statuses));

    migrate_files(store, (args, lock), &read.plan, &mut report)?;
    name_and_hide(store, &read.plan, &read.config.report.hiding, &mut report)?;

    index(store, args, &mut report)?;
    report.push(elzevir_web::koha_switch::report::notices(&texts, &notices));
    report.push(left_behind_report(&read.left_behind)?);
    print!("{}", report.concat());
    Ok(())
}

/// The cash registers and then what was sold at them, before the accounts, whose lines go to
/// the sessions.
fn bring_desk_money(
    store: &ElzevirStore,
    plan: &KohaPlan,
    report: &mut Vec<String>,
) -> Result<(), String> {
    report.push(
        crate::koha_cash_cli::migrate(store, plan).map_err(|e| format!("cash registers: {e}"))?,
    );
    report.push(
        crate::koha_sales_cli::migrate(store, plan).map_err(|e| format!("point of sale: {e}"))?,
    );
    Ok(())
}

/// The news, the pages and the name of the library.
fn migrate_pages(
    store: &ElzevirStore,
    read: &Read,
    language: &str,
    report: &mut Vec<String>,
) -> Result<(), String> {
    let preferences = &read.config.report;
    let (contents, contents_read) = crate::koha_contents_cli::migrate(
        store,
        &read.plan,
        language,
        read.today,
        Some(preferences),
    )
    .map_err(|e| format!("news and pages: {e}"))?;
    report.push(crate::koha_contents_cli::report(&contents, &contents_read));
    crate::koha_appearance_cli::migrate(store, preferences)
        .map_err(|e| format!("appearance: {e}"))?;
    report.push(crate::koha_appearance_cli::report(preferences));
    Ok(())
}

/// The item types of the Items that come, with Koha's names.
fn bring_item_types(
    store: &ElzevirStore,
    read: &Read,
    report: &mut Vec<String>,
) -> Result<(), String> {
    let started = Instant::now();
    let item_types = create_item_types(store, &read.catalog, &read.plan)
        .map_err(|e| format!("item types: {e}"))?;
    report.push(step("item types", started.elapsed()));
    report.push(format!(
        "item types: {item_types} created with Koha's names\n"
    ));
    Ok(())
}

/// The closed days and the opening hours of the branches.
fn bring_calendar(
    store: &ElzevirStore,
    plan: &KohaPlan,
    report: &mut Vec<String>,
) -> Result<(), String> {
    let started = Instant::now();
    let calendar = migrate_calendar(store, plan).map_err(|e| format!("calendar: {e}"))?;
    report.push(step("calendar", started.elapsed()));
    report.push(calendar_report(plan, &calendar));
    Ok(())
}

/// The search index of what came.
fn index(
    store: &ElzevirStore,
    args: &SwitchFromKohaArgs,
    report: &mut Vec<String>,
) -> Result<(), String> {
    let started = Instant::now();
    let indexed = build_index(store, &args.data_dir).map_err(|e| format!("index: {e}"))?;
    report.push(step("search index", started.elapsed()));
    report.push(format!("search index: {indexed} documents\n"));
    Ok(())
}

/// What none of the steps brings, for whoever runs the switch.
fn left_behind_report(left_behind: &LeftBehind) -> Result<String, String> {
    let texts = crate::language_bundle("en")?;
    Ok(crate::koha_left_behind_cli::report(&texts, left_behind))
}

/// What the writer left out, besides what the reading of the dump did (item 11c).
fn outcome(
    plan: &KohaPlan,
    (patrons, staff): (&KohaMigrated, &KohaStaffMigrated),
    imported: &ImportReport,
    circulation: &KohaCirculationMigrated,
) -> losses::Outcome {
    let whys = |read: &[(u64, CirculationLeftover)], written: &[(u64, CirculationLeftover)]| {
        read.iter().chain(written).map(|(_, why)| *why).collect()
    };
    losses::Outcome {
        cards_taken: patrons.cardnumber_taken.len(),
        loans: whys(&plan.loans_left, &circulation.loans_left),
        holds: whys(&plan.holds_left, &circulation.holds_left)
            .into_iter()
            .chain(whys(&plan.recalls.left, &circulation.recalls_left))
            .chain(whys(&plan.bookings.left, &circulation.bookings_left))
            .collect(),
        partial_groups: circulation.partial_groups.len(),
        unformed_groups: circulation.unformed_groups.len(),
        records: imported.failures.len(),
        items: imported.item_failures.len(),
        profiles_to_confirm: (staff.to_confirm.iter())
            .map(|(profile, _)| profile.clone())
            .collect(),
    }
}

/// The courses, and the names of the places after them, the Items and the subscriptions,
/// which create them
/// (item 8a); then what the public does not see, before the index, which has a document
/// for what it sees (item 9e).
fn name_and_hide(
    store: &ElzevirStore,
    plan: &KohaPlan,
    hiding: &KohaHiding,
    report: &mut Vec<String>,
) -> Result<(), String> {
    report.push(
        crate::koha_interlibrary_cli::run(store, plan)
            .map_err(|e| format!("requests to other libraries: {e}"))?,
    );
    report.push(crate::koha_courses_cli::run(store, plan).map_err(|e| format!("courses: {e}"))?);
    report.push(
        crate::koha_places_cli::run(store, plan)
            .map_err(|e| format!("locations and collections: {e}"))?,
    );
    report.push(
        crate::koha_opac_rules_cli::run(store, hiding)
            .map_err(|e| format!("what the public does not see: {e}"))?,
    );
    Ok(())
}

/// Refuses a directory that already has a catalog or patrons from Koha (item 3).
pub(crate) fn refuse_used_directory(store: &ElzevirStore, data_dir: &Path) -> Result<(), String> {
    let used = store
        .holds_catalog_or_koha_patrons()
        .map_err(|e| e.to_string())?;
    if used {
        return Err(format!(
            "{} already has a catalog or patrons from Koha: the switch starts from a new data \
             directory, so that nothing from Koha mixes with an existing catalog",
            data_dir.display()
        ));
    }
    Ok(())
}

/// What the order lines are needed for: their claims, which find them by Koha number, and
/// the invoices with what is kept with them; then the electronic resources.
fn migrate_after_lines(
    store: &Arc<ElzevirStore>,
    (args, lock): (&SwitchFromKohaArgs, &Arc<crate::InstitutionLock>),
    plan: &KohaPlan,
    report: &mut Vec<String>,
) -> Result<(), String> {
    let claims = crate::koha_order_claims_cli::migrate(store, plan)
        .map_err(|e| format!("order line claims: {e}"))?;
    report.push(crate::koha_order_claims_cli::report(plan, &claims));
    report.push(crate::koha_invoices_cli::run(store, plan).map_err(|e| format!("invoices: {e}"))?);
    let files = (args.data_dir.as_path(), Arc::clone(lock));
    report.push(
        crate::koha_invoice_files_cli::run(store, files.clone(), plan)
            .map_err(|e| format!("files of invoices: {e}"))?,
    );
    report.push(
        crate::koha_purchase_fields_cli::run(store, plan)
            .map_err(|e| format!("fields of baskets and invoices: {e}"))?,
    );
    report.push(
        crate::koha_online_cli::run(store, files, plan)
            .map_err(|e| format!("electronic resources: {e}"))?,
    );
    Ok(())
}

/// What the library asks of each patron besides the record, and who answers for whom.
fn migrate_patron_details(
    store: &Arc<ElzevirStore>,
    plan: &KohaPlan,
    report: &mut Vec<String>,
) -> Result<(), String> {
    let attributes = crate::koha_attributes_cli::migrate(store, plan)
        .map_err(|e| format!("patron attributes: {e}"))?;
    report.push(crate::koha_attributes_cli::report(plan, &attributes));
    let guarantors =
        crate::koha_guarantors_cli::migrate(store, plan).map_err(|e| format!("guarantors: {e}"))?;
    report.push(crate::koha_guarantors_cli::report(plan, &guarantors));
    Ok(())
}

/// What OAI-PMH takes from here and brings: the sets offered and the repositories harvested.
fn migrate_harvest(
    store: &Arc<ElzevirStore>,
    plan: &KohaPlan,
    report: &mut Vec<String>,
) -> Result<(), String> {
    let sets = crate::koha_oai_sets_cli::migrate(store, plan)
        .map_err(|e| format!("sets for harvest: {e}"))?;
    report.push(crate::koha_oai_sets_cli::report(&sets));
    let harvests = crate::koha_harvest_servers_cli::migrate(store, plan)
        .map_err(|e| format!("repositories to harvest: {e}"))?;
    report.push(crate::koha_harvest_servers_cli::report(
        &plan.harvest_servers,
        &harvests,
    ));
    Ok(())
}

/// The covers, the vendors, the serial patterns, the purchase suggestions, the saved searches and the
/// digital files, after the catalog (items 9 and 9a).
fn migrate_files(
    store: &Arc<ElzevirStore>,
    (args, lock): (&SwitchFromKohaArgs, Arc<crate::InstitutionLock>),
    plan: &KohaPlan,
    report: &mut Vec<String>,
) -> Result<(), String> {
    let started = Instant::now();
    let (covers, covers_read) =
        crate::koha_covers_cli::migrate(store, plan).map_err(|e| format!("covers: {e}"))?;
    report.push(step("covers", started.elapsed()));
    report.push(crate::koha_covers_cli::report(&covers, &covers_read));

    // Before the vendors, which find their currencies by Koha name (vendors.md,
    // item 25.2). Checked before the first write by `run`.
    let names = crate::koha_currencies_cli::names(&args.currencies)?;
    let (currencies, currencies_read) = crate::koha_currencies_cli::migrate(store, plan, &names)
        .map_err(|e| format!("currencies: {e}"))?;
    report.push(crate::koha_currencies_cli::report(
        &currencies,
        &currencies_read,
    ));
    let (vendors, vendors_read) =
        crate::koha_vendors_cli::migrate(store, plan).map_err(|e| format!("vendors: {e}"))?;
    report.push(crate::koha_vendors_cli::report(&vendors, &vendors_read));

    let (lists, lists_read) =
        crate::koha_lists_cli::migrate(store, plan).map_err(|e| format!("lists: {e}"))?;
    report.push(crate::koha_lists_cli::report(&lists, &lists_read));

    let (print, print_read) = crate::koha_print_settings_cli::migrate(store, plan)
        .map_err(|e| format!("label and card templates: {e}"))?;
    report.push(crate::koha_print_settings_cli::report(&print, &print_read));
    let (batches, batches_read) = crate::koha_label_batches_cli::migrate(store, plan)
        .map_err(|e| format!("label batches: {e}"))?;
    report.push(crate::koha_label_batches_cli::report(
        &batches,
        &batches_read,
    ));
    let card_batches = crate::koha_card_batches_cli::run(store, plan)
        .map_err(|e| format!("patron card batches: {e}"))?;
    report.push(card_batches);

    let (serials, serials_read) = crate::koha_serials_cli::migrate(store, plan)
        .map_err(|e| format!("serial frequencies and patterns: {e}"))?;
    report.push(crate::koha_serials_cli::report(&serials, &serials_read));
    let (subscriptions, subscriptions_read) =
        crate::koha_serials_cli::migrate_subscriptions(store, plan)
            .map_err(|e| format!("serial subscriptions: {e}"))?;
    report.push(crate::koha_serials_cli::subscriptions_report(
        &subscriptions,
        &subscriptions_read,
    ));
    let (issues, issues_read) =
        crate::koha_issues_cli::migrate(store, plan).map_err(|e| format!("serial issues: {e}"))?;
    report.push(crate::koha_issues_cli::report(&issues, &issues_read));

    let (budgets, budgets_read) = crate::koha_budgets_cli::migrate(store, plan)
        .map_err(|e| format!("budgets and funds: {e}"))?;
    report.push(crate::koha_budgets_cli::report(&budgets, &budgets_read));
    let (baskets, baskets_read) = crate::koha_baskets_cli::migrate(store, plan)
        .map_err(|e| format!("baskets and basket groups: {e}"))?;
    report.push(crate::koha_baskets_cli::report(&baskets, &baskets_read));

    let (suggestions, suggestions_read) = crate::koha_suggestions_cli::migrate(store, plan)
        .map_err(|e| format!("purchase suggestions: {e}"))?;
    report.push(crate::koha_suggestions_cli::report(
        &suggestions,
        &suggestions_read,
    ));
    // After the suggestions, which the lines link to.
    let (lines, lines_read) = crate::koha_order_lines_cli::migrate(store, plan)
        .map_err(|e| format!("order lines: {e}"))?;
    report.push(crate::koha_order_lines_cli::report(&lines, &lines_read));
    report.push(crate::koha_edi_cli::migrate(store, plan).map_err(|e| format!("EDIFACT: {e}"))?);
    migrate_after_lines(store, (args, &lock), plan, report)?;
    // Last of acquisitions: the texts name what the steps above brought.
    let library = crate::koha_contents_cli::library(crate::koha_contents_cli::language(
        args.lang.as_deref(),
    )?);
    let letters = crate::koha_letters_cli::migrate(store, plan, library)
        .map_err(|e| format!("notice texts: {e}"))?;
    report.push(crate::koha_letters_cli::report(&letters));

    let searches = crate::koha_search_filters_cli::migrate(store, plan)
        .map_err(|e| format!("search filters: {e}"))?;
    report.push(crate::koha_search_filters_cli::report(&searches));
    let groups = crate::koha_report_groups_cli::migrate(store, plan)
        .map_err(|e| format!("groups of reports: {e}"))?;
    report.push(groups);
    migrate_harvest(store, plan, report)?;

    let servers = crate::koha_source_servers_cli::migrate(store, plan)
        .map_err(|e| format!("servers to copy records from: {e}"))?;
    report.push(crate::koha_source_servers_cli::report(
        &plan.source_servers,
        &servers,
    ));
    let logins = crate::koha_sign_in_providers_cli::run(store, plan)
        .map_err(|e| format!("institution's logins: {e}"))?;
    report.push(logins);

    let started = Instant::now();
    let uploads = crate::koha_uploads_cli::migrate(
        &crate::koha_uploads_cli::Uploads {
            store,
            data: (&args.data_dir, lock),
            koha: crate::koha_uploads_cli::KohaFolders {
                permanent: args.koha_uploads.as_deref(),
                temporary: args.koha_temporary_uploads.as_deref(),
            },
        },
        plan,
    )
    .map_err(|e| format!("digital files: {e}"))?;
    report.push(step("digital files", started.elapsed()));
    report.push(crate::koha_uploads_cli::report(&uploads));
    Ok(())
}

/// Writes the preferences and reports them; the lists start with them, and the
/// preferences a later step reads count as applied (items 5 and 11a; koha-preferences.md,
/// item 10).
fn write_preferences(read: &Read, report: &mut Vec<String>) -> Result<SwitchReport, String> {
    let started = Instant::now();
    let mut config = read.config.toml.clone();
    config.push_str(&crate::koha_attributes_cli::sip2_block(&read.plan).unwrap_or_default());
    write_config(&read.config_path, &config)?;
    report.push(step("preferences", started.elapsed()));
    let file = read
        .config_path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    report.push(format!("written to {file}\n"));
    let mut lists = SwitchReport {
        preferences: read.config.report.lines.clone(),
        ..SwitchReport::default()
    };
    lists.read_by_the_switch(&read.config.report.hiding, &read.plan);
    lists.notices = notices::of_the_dump(
        &read.plan,
        read.config.report.turned_off,
        &read.catalog.completed,
        read.zone.clone(),
        None,
    );
    report.push(crate::koha_prefs_cli::report(
        &read.config.report,
        &lists.preferences,
    ));
    report.push(crate::koha_attributes_cli::sip2_report(&read.plan, &file));
    Ok(lists)
}

fn step(name: &str, took: Duration) -> String {
    format!("== {name} ({:.1} s)\n", took.as_secs_f64())
}

/// What the preferences of the dump say, with the configuration they become (item 5).
pub(crate) struct Settings {
    pub(crate) config: PrefsConfig,
    config_path: PathBuf,
    loaded: crate::config::Loaded,
    org_code: Option<String>,
}

impl Settings {
    /// The library's day.
    fn today(&self) -> jiff::civil::Date {
        jiff::Timestamp::now()
            .to_zoned(self.loaded.time_zone.clone())
            .date()
    }

    /// The time zone the dump is read in, and who chose it (item 4b).
    pub(crate) fn zone(&self) -> ZoneUsed {
        ZoneUsed {
            name: self.loaded.time_zone.iana_name().map(str::to_owned),
            chosen: self.loaded.zone_chosen,
        }
    }

    /// Reads patrons, rules, circulation and the rest of what the steps bring.
    pub(crate) fn plan(&self, dump: &PathBuf) -> Result<KohaPlan, String> {
        plan_with(
            open(dump)?,
            self.today(),
            &self.loaded.time_zone,
            &self.loaded.numbers,
        )
        .map_err(|e| format!("{}: {e}", dump.display()))
    }
}

/// Reads the preferences of the dump and where they would go, without writing (item 5).
pub(crate) fn read_settings(data_dir: &Path, dump: &PathBuf) -> Result<Settings, String> {
    let read = read_preferences(open(dump)?).map_err(|e| format!("{}: {e}", dump.display()))?;
    let org_code = read
        .preferences
        .iter()
        .find(|preference| preference.name.eq_ignore_ascii_case("MARCOrgCode"))
        .map(|preference| preference.value.clone());
    let config = prefs_config(&read);
    // The importer only writes what the server reads; a failure here is a bug.
    crate::config::check(&config.toml)
        .map_err(|e| format!("the configuration written would not be read: {e}"))?;
    let library = data_dir.join(CONFIG);
    let review = data_dir.join(REVIEW_CONFIG);
    let (config_path, loaded) = if exists(&library)? {
        if exists(&review)? {
            return Err(format!(
                "{} already exists: move it away before switching",
                review.display()
            ));
        }
        (review, crate::config::load(data_dir)?)
    } else {
        let loaded = crate::config::from_text(data_dir, &library, Some(&config.toml))?;
        (library, loaded)
    };
    Ok(Settings {
        config,
        config_path,
        loaded,
        org_code,
    })
}

/// The four readings of the dump, each keeping only its tables (item 4). What stays in
/// Koha comes first, because it also says which copy this is (item 3a).
fn read_all(args: &SwitchFromKohaArgs, start: &SwitchStart) -> Result<Read, String> {
    let (left_behind, copy) = crate::koha_switch_preview_cli::read_left(&args.dump)?;
    crate::koha_switch_preview_cli::same_copy(start, &copy)?;
    let settings = read_settings(&args.data_dir, &args.dump)?;
    let catalog = read_database_catalog(open(&args.dump)?)
        .map_err(|e| format!("{}: {e}", args.dump.display()))?;
    let mut plan = settings.plan(&args.dump)?;
    let today = settings.today();
    let zone = settings.zone();
    crate::koha_attributes_cli::choose_external_id(
        &mut plan,
        args.external_id_attribute.as_deref(),
    )?;
    let mut config = settings.config;
    config
        .report
        .number_credits(plan.numbered_credits.as_deref());
    config.report.spare_debts(&plan.debts_not_counted);
    config.report.keep_fields(plan.overlay_rules);
    Ok(Read {
        today,
        config,
        config_path: settings.config_path,
        catalog,
        plan,
        org_code: settings.org_code,
        left_behind,
        zone,
    })
}

fn exists(path: &Path) -> Result<bool, String> {
    path.try_exists()
        .map_err(|e| format!("cannot look for {}: {e}", path.display()))
}

/// Writes the preferences without ever replacing a file (item 5).
fn write_config(path: &Path, text: &str) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("preferences: cannot write {}: {e}", path.display());
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(failed)?;
    file.write_all(text.as_bytes()).map_err(failed)?;
    file.sync_all().map_err(failed)
}

/// Creates the item types of Koha and those the Items use without a row in `itemtypes`,
/// each named as Koha names it, or by its code, when the MARC edge does not know it (item
/// 7).
fn create_item_types(
    store: &ElzevirStore,
    catalog: &DatabaseCatalog,
    plan: &KohaPlan,
) -> Result<usize, String> {
    let known = store.codes().map_err(|e| e.to_string())?.edge;
    let names: &BTreeMap<String, String> = &catalog.item_types;
    let new: Vec<NamedCode> = names
        .keys()
        .cloned()
        .chain(catalog.item_type_codes())
        // A rule's item type is a policy too, even when no Item has it (item 7a).
        .chain(plan.rule_item_types())
        // The one a course gives may be of no Item but for it (course-reserves.md, item 29).
        .chain(plan.course_item_types())
        .collect::<std::collections::BTreeSet<String>>()
        .into_iter()
        .filter(|code| {
            !known
                .iter()
                .any(|entry| entry.table == CodeTable::ItemType && entry.code == *code)
        })
        .map(|code| NamedCode {
            table: CodeTable::ItemType,
            name: names.get(&code).cloned().unwrap_or_else(|| code.clone()),
            code,
        })
        .collect();
    let created = new.len();
    if created > 0 {
        store
            .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(new)))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
    }
    Ok(created)
}

/// The circulation rules, in one write (item 7a).
fn migrate_rules(store: &ElzevirStore, plan: &KohaPlan) -> Result<KohaRulesMigrated, String> {
    let answer = store
        .submit(WriteCommand::Patrons(PatronCommand::MigrateKohaRules(
            Box::new(plan.rules_batch()),
        )))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::Patrons(PatronOutput::KohaRulesMigrated(done)) = answer else {
        return Err("unexpected answer from the store".to_owned());
    };
    Ok(done)
}

pub(crate) const fn rule_leftover(why: RuleLeftover) -> &'static str {
    match why {
        RuleLeftover::Incomplete => "no id or rule_name",
        RuleLeftover::UnknownKind => "a rule_name Koha 26.05 does not have",
        RuleLeftover::OutOfScope => "a scope the rule is not set by",
        RuleLeftover::BadValue => "a value too long or not a decimal",
        RuleLeftover::AmountOutOfRange => "the amount is too large to store in cents",
        RuleLeftover::Empty => "empty, which Koha deletes for this rule",
        RuleLeftover::UnknownBranch => "branchcode not in the Elzevir",
        RuleLeftover::UnknownCategory => "categorycode not in the Elzevir",
        RuleLeftover::UnknownItemType => "itemtype not in the Elzevir",
        RuleLeftover::FinesOff => "finesMode is not production, so Koha charges no fines",
    }
}

/// The rules set and left out, in the three lists, by Koha's `id` (items 11 and 11a).
fn rules_report(plan: &KohaPlan, done: &KohaRulesMigrated, lists: &SwitchReport) -> String {
    let left =
        plan.rules_left.len() + plan.oversized_fees.len() + plan.fines_off.len() + done.left.len();
    let mut lines = vec![format!(
        "circulation rules: {} set, {left} left out",
        done.rules.saturating_sub(
            plan.rules_of_preferences.len()
                + plan.rules_of_categories.len()
                + plan.rules_of_item_types.len()
        )
    )];
    if done.starting_rules_removed > 0 {
        lines.push(format!(
            "starting rules of the new library taken out: {}",
            done.starting_rules_removed
        ));
    }
    lines.extend(plan.rules_of_preferences.iter().map(|rule| {
        format!(
            "circulation rule made of a preference: {} = {:?} for any branch, category and item type",
            rule.name, rule.value
        )
    }));
    lines.extend(plan.rules_of_categories.iter().map(|rule| {
        format!(
            "circulation rule made of a patron category: {} = {:?} for categorycode {}, any branch",
            rule.name,
            rule.value,
            rule.category.as_deref().unwrap_or_default()
        )
    }));
    lines.extend(rental_fee_lines(plan));
    lines.extend(crate::koha_switch_report_cli::rule_lists(lists));
    lines.push(transfer_limits_line(plan, done));
    lines.extend(branch_groups_line(plan, done));
    lines.extend(desks_line(plan, done));
    lines.extend(pull_order_line(plan, done));
    lines.push(format!(
        "charges of lost items by item type: {} set, {} default replacement costs left out \
         because useDefaultReplacementCost is off",
        done.loss_charges, plan.replacement_costs_off
    ));
    lines.push(format!(
        "status an item gets at the desk: {} rules set, {} of an item type with no policy, \
         {} statuses that fill no hold, {} statuses read at the library, {} lines that could \
         not be read",
        done.desk_statuses,
        done.desk_statuses_unknown,
        plan.statuses_without_holds.len(),
        plan.statuses_read_here.len(),
        plan.desk_statuses_left
    ));
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// The rules made of the fees of the item types, and what became of their calendars (item
/// 7e); nothing for a library that charges for no loan.
fn rental_fee_lines(plan: &KohaPlan) -> Vec<String> {
    let mut lines: Vec<String> = plan
        .rules_of_item_types
        .iter()
        .map(|rule| {
            format!(
                "circulation rule made of an item type: {} = {:?} for itemtype {}, any branch and category",
                rule.name,
                rule.value,
                rule.item_type.as_deref().unwrap_or_default()
            )
        })
        .collect();
    let calendar = &plan.rental_calendar;
    if calendar.all_charge() {
        lines.push(
            "loan fees by day or hour: the closed days are charged, as every item type with \
             such a fee did"
                .to_owned(),
        );
    } else if !calendar.changed().is_empty() {
        lines.push(format!(
            "loan fees by day or hour: the closed days cost nothing; in Koha these item types \
             charged them: {}",
            calendar.changed().join(", ")
        ));
    }
    lines
}

/// Whether the closed days of a loan cost something: one choice here, and a setting of each
/// item type in Koha (item 7e).
fn migrate_rental_calendar(store: &ElzevirStore, plan: &KohaPlan) -> Result<(), String> {
    if !plan.rental_calendar.all_charge() {
        return Ok(());
    }
    let choice = Choice(ChoiceKey::RentalSkipsClosedDays);
    store
        .submit(WriteCommand::CirculationSettings(
            CirculationSettingsCommand::MigrateKoha {
                values: vec![(choice, ChoiceValue::Boolean(false))],
            },
        ))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// The groups of branches, when Koha has some (branch-groups.md, item 19).
fn branch_groups_line(plan: &KohaPlan, done: &KohaRulesMigrated) -> Option<String> {
    let left = plan.branch_groups_empty + plan.branch_groups_levels;
    if plan.branch_groups.is_empty() && left == 0 {
        return None;
    }
    let kept = match done.branch_groups_kept.as_slice() {
        [] => "none".to_owned(),
        names => names.join(", "),
    };
    Some(format!(
        "groups of branches: {} made, {} with no branch and {} that were only a level left out, \
         and not made because the Elzevir has the name or none of the branches: {kept}",
        done.branch_groups, plan.branch_groups_empty, plan.branch_groups_levels
    ))
}

/// The desks inside the branches, when Koha has some (branch-desks.md, item 18).
fn desks_line(plan: &KohaPlan, done: &KohaRulesMigrated) -> Option<String> {
    if plan.desks_off > 0 {
        return Some(format!(
            "desks inside the branches: {} left out, because UseCirculationDesks is off",
            plan.desks_off
        ));
    }
    if plan.desks.is_empty() && plan.desks_left == 0 {
        return None;
    }
    let kept = match done.desks_kept.as_slice() {
        [] => "none".to_owned(),
        names => names.join(", "),
    };
    Some(format!(
        "desks inside the branches: {} made, {} without a name left out, and not made because \
         the branch has the name or did not come: {kept}; holds that wait at a desk: {}",
        done.desks,
        plan.desks_left,
        plan.holds.iter().filter(|hold| hold.desk.is_some()).count()
    ))
}

/// The order of the branches that pull, when Koha has one (holds-to-pull.md, item 29).
fn pull_order_line(plan: &KohaPlan, done: &KohaRulesMigrated) -> Option<String> {
    if plan.pull_order.is_empty() {
        return None;
    }
    let names = |list: &[String]| match list {
        [] => "none".to_owned(),
        list => list.join(", "),
    };
    if done.pull_order == 0 && done.pull_order_unknown.is_empty() {
        return Some(
            "order of the branches that pull for holds: the one the Elzevir has was kept"
                .to_owned(),
        );
    }
    Some(format!(
        "order of the branches that pull for holds: {} set, not in the Elzevir: {}, and asked \
         last, because Koha's list never asks them: {}",
        done.pull_order,
        names(&done.pull_order_unknown),
        names(&done.pull_order_last)
    ))
}

/// The branch transfer limits set and left out (transfers.md, item 14).
fn transfer_limits_line(plan: &KohaPlan, done: &KohaRulesMigrated) -> String {
    let left = |why| plan.transfer_limits_left.get(&why).copied().unwrap_or(0);
    format!(
        "branch transfer limits: {} set, {} left out because UseBranchTransferLimits is off, \
         {} because they limit by collection, {} incomplete, {} naming a branch or itemtype \
         not in the Elzevir",
        done.transfer_limits,
        left(TransferLimitsLeft::SwitchedOff),
        left(TransferLimitsLeft::ByCollection),
        left(TransferLimitsLeft::Incomplete),
        done.transfer_limits_unknown
    )
}

/// Each branch's calendar, in writes of at most `HOLIDAYS_PER_COMMAND` entries (item 7b).
fn migrate_calendar(store: &ElzevirStore, plan: &KohaPlan) -> Result<KohaCalendarMigrated, String> {
    let mut all = KohaCalendarMigrated::default();
    for batch in plan.calendar_batches() {
        let answer = store
            .submit(WriteCommand::Patrons(PatronCommand::MigrateKohaCalendar(
                Box::new(batch),
            )))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::Patrons(PatronOutput::KohaCalendarMigrated(done)) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        all.holidays += done.holidays;
        all.left.extend(done.left);
        all.hours += done.hours;
        all.hours_left.extend(done.hours_left);
    }
    Ok(all)
}

pub(crate) const fn holiday_table(table: HolidayTable) -> &'static str {
    match table {
        HolidayTable::Repeatable => "repeatable_holidays",
        HolidayTable::Special => "special_holidays",
    }
}

pub(crate) const fn holiday_leftover(why: HolidayLeftover) -> &'static str {
    match why {
        HolidayLeftover::Incomplete => "no id, branchcode, weekday or date",
        HolidayLeftover::BadWeekday => "a weekday past 6",
        HolidayLeftover::BadDate => "a day that does not exist",
        HolidayLeftover::SameDay => "an earlier row of the branch names the same day",
        HolidayLeftover::UnknownBranch => "branchcode not in the Elzevir",
    }
}

pub(crate) const fn hours_leftover(why: HoursLeftover) -> &'static str {
    match why {
        HoursLeftover::Incomplete => "no library_id or weekday",
        HoursLeftover::BadTime => "a time that does not exist",
        HoursLeftover::ClosesFirst => "it does not close after it opens",
        HoursLeftover::UnknownBranch => "library_id not in the Elzevir",
    }
}

/// The weekdays whose opening hours were set and the ones left out (item 7b.1).
fn hours_lines(plan: &KohaPlan, done: &KohaCalendarMigrated) -> Vec<String> {
    let mut left: Vec<_> = plan.hours_left.iter().chain(&done.hours_left).collect();
    left.sort();
    let mut lines = vec![format!(
        "opening hours: {} set, {} left out",
        done.hours,
        left.len()
    )];
    lines.extend(
        left.iter()
            .map(|(name, why)| format!("  library_hours {name}: {}", hours_leftover(*why))),
    );
    lines
}

/// The entries set and the rows left out, by Koha's table and `id` (item 11).
fn calendar_report(plan: &KohaPlan, done: &KohaCalendarMigrated) -> String {
    let mut left = plan.holidays_left.clone();
    left.extend(done.left.iter().copied());
    left.sort();
    let untitled = plan
        .holidays
        .iter()
        .filter(|holiday| holiday.untitled)
        .count();
    let cut = plan.holidays.iter().filter(|holiday| holiday.cut).count();
    let mut lines = vec![format!(
        "calendar: {} entries set, {} rows left out, {untitled} without a title in Koha, \
         {cut} with the description cut",
        done.holidays,
        left.len()
    )];
    for (table, id, why) in left {
        lines.push(format!(
            "  {} id {id}: {}",
            holiday_table(table),
            holiday_leftover(why)
        ));
    }
    lines.extend(hours_lines(plan, done));
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// The catalog through the path of the Koha SQL import (item 8).
fn import_catalog(
    store: &ElzevirStore,
    catalog: DatabaseCatalog,
    headings: KohaHeadings,
) -> Result<ImportReport, String> {
    let cores = std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN);
    let switch = std::env::var("ELZEVIR_SERIAL").ok();
    let options = ImportOptions {
        parallelism: Parallelism::from_serial_switch(switch.as_deref(), "import", cores),
        origin: Some(ORIGIN.to_owned()),
        translations: store.type_translations().map_err(|e| e.to_string())?,
        // Saved with the other preferences, before the catalog.
        warning_field: store.warning_field().map_err(|e| e.to_string())?,
        call_number_from: store.call_number_from().map_err(|e| e.to_string())?,
        // Only when records moved, so a dump without authorities maps as before.
        koha_headings: (!headings.is_empty()).then(|| Arc::new(headings)),
        ..ImportOptions::default()
    };
    import_koha_database(catalog, store, &options).map_err(|e| e.to_string())
}

/// What verification says of `auth_header` (koha-cutover.md, item 8).
pub(crate) fn authority_notice(rows: usize) -> Option<String> {
    (rows > 0).then(|| {
        format!("standalone authorities: {rows} auth_header rows, brought as authority records\n")
    })
}

/// Why an Item stayed behind while its record came (item 8b).
pub(crate) const fn item_leftover(why: ItemLeftover) -> &'static str {
    match why {
        ItemLeftover::NoBranch => "no homebranch or holdingbranch",
        ItemLeftover::NoType => "no itype, and no item type in its record (942$c)",
    }
}

/// The catalog counts, naming refused records and Items by Koha's `biblionumber` (item 11),
/// and the records set aside because their MARCXML cannot be read (item 8).
fn catalog_report(
    report: &ImportReport,
    biblionumbers: &[u64],
    unreadable: &[UnreadableRecord],
    completed: &Completed,
) -> String {
    let biblionumber = |index: u64| {
        usize::try_from(index)
            .ok()
            .and_then(|index| biblionumbers.get(index))
    };
    let number = |index: u64| {
        biblionumber(index).map_or_else(
            || format!("record {}", index.saturating_add(1)),
            |number| format!("biblionumber {number}"),
        )
    };
    let set_aside = u64::try_from(unreadable.len()).unwrap_or(u64::MAX);
    let mut lines = vec![format!(
        "records: {} read, {} stored, {} refused",
        report.read.saturating_add(set_aside),
        report.imported,
        report.failures.len().saturating_add(unreadable.len())
    )];
    for set_aside in unreadable {
        let items = match set_aside.itemnumbers.as_slice() {
            [] => String::new(),
            numbers => format!(
                "; its Items left out: {}",
                numbers
                    .iter()
                    .map(u64::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        lines.push(format!(
            "  biblionumber {}: MARCXML the Elzevir cannot read ({}){items}",
            set_aside.biblionumber, set_aside.problem
        ));
    }
    for failed in &report.failures {
        lines.push(format!("  {}: {}", number(failed.index), failed.failure));
    }
    lines.push(format!(
        "Items: {} stored, {} refused",
        report.items,
        report
            .item_failures
            .len()
            .saturating_add(completed.left.len())
    ));
    for (biblionumber, item) in &completed.left {
        lines.push(format!(
            "  biblionumber {biblionumber}, itemnumber {}: {}",
            item.itemnumber.as_deref().unwrap_or("?"),
            item.left.map_or("left out", item_leftover)
        ));
    }
    for failed in &report.item_failures {
        lines.push(format!(
            "  {}, Item {}: {}",
            number(failed.index),
            failed.position.saturating_add(1),
            failed.refusal
        ));
    }
    // Compiled in, so that it is always there (docs/specs/catalog/marc-coverage.md, item 14).
    if let Ok(texts) = crate::language_bundle("en") {
        lines.extend(left_text(&texts, &report.left, |index| {
            biblionumber(index).map_or_else(
                || index.saturating_add(1).to_string(),
                |number| format!("with biblionumber {number}"),
            )
        }));
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// Indexes the whole catalog, so that the first `serve` does not start by reindexing
/// (item 10).
fn build_index(store: &ElzevirStore, data_dir: &Path) -> Result<u64, String> {
    let opener = crate::indexes::Opener::of(data_dir, store)?;
    let (index, parallelism) = opener.catalog()?;
    let options = elzevir_app::search::IndexOptions {
        parallelism,
        batch: crate::INDEX_BATCH,
    };
    let indexed = elzevir_app::search::index_pending(store, store, &index, &options)
        .map(|report| report.indexed)
        .map_err(|e| e.to_string())?;
    let subscriptions = opener.subscriptions()?;
    elzevir_app::subscription_search::index_subscriptions_until(
        store,
        store,
        &subscriptions,
        crate::INDEX_BATCH,
        || false,
    )
    .map_err(|e| e.to_string())?;
    let lone = opener.lone_works()?;
    let batch = crate::INDEX_BATCH;
    elzevir_app::lone_works::index_lone_works_until(store, store, &lone, batch, || false)
        .map_err(|e| e.to_string())?;
    Ok(indexed)
}
