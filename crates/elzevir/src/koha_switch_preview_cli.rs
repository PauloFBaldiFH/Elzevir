// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir report-koha-switch`: what will not come from Koha and what will come
//! differently, said before the switch, and the acceptance `switch-from-koha` asks for
//! (docs/specs/migration/before-the-switch.md).

use std::path::PathBuf;

use clap::Args;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::import::koha_sql::read_database_catalog;
use elzevir_app::koha_left_behind::{
    LeftBehind, SavedReport, read_left_behind, read_saved_reports,
};
use elzevir_app::koha_switch_report::preview::{
    DumpId, SwitchPreview, SwitchPreviews, SwitchStart,
};
use elzevir_app::koha_switch_report::{SwitchReport, notices};
use elzevir_store::ElzevirStore;

use crate::koha_dump_id::Identified;
use crate::koha_migration_cli::open;

/// `elzevir report-koha-switch`.
#[derive(Args)]
pub(crate) struct ReportKohaSwitchArgs {
    /// Institution data directory, made by `elzevir init` and still without a catalog.
    #[arg(long)]
    data_dir: PathBuf,
    /// The dump `koha-dump` wrote (`.sql` or `.sql.gz`), the same one the switch will read.
    dump: PathBuf,
    /// Language of the report, `en` or `pt-BR`; the system's without it.
    #[arg(long)]
    lang: Option<String>,
    /// Also prints every line of every group.
    #[arg(long)]
    annex: bool,
    /// Also prints the SQL text of each saved report, which is recorded nowhere.
    #[arg(long)]
    saved_sql: bool,
}

/// Reads the dump, prints the report and records it (items 1 to 3).
pub(crate) fn run(args: &ReportKohaSwitchArgs) -> Result<(), String> {
    let language = crate::koha_contents_cli::language(args.lang.as_deref())?;
    let t = crate::language_bundle(language)?;
    let crate::DataDir { store, _lock } = crate::open_store(&args.data_dir)?;
    crate::switch_cli::refuse_used_directory(&store, &args.data_dir)?;
    let settings = crate::switch_cli::read_settings(&args.data_dir, &args.dump)?;
    let plan = settings.plan(&args.dump)?;
    let (left_behind, dump) = read_left(&args.dump)?;
    let mut lists = SwitchReport {
        preferences: settings.config.report.lines.clone(),
        ..SwitchReport::default()
    };
    lists.read_by_the_switch(&settings.config.report.hiding, &plan);
    // What the writer would leave out is only known at the switch (item 9).
    lists.add_rules(&plan, &[]);
    // The records themselves are not kept: only what their Items got or lacked.
    let items = read_database_catalog(open(&args.dump)?)
        .map_err(|e| format!("{}: {e}", args.dump.display()))?
        .completed;
    lists.notices = notices::of_the_dump(
        &plan,
        settings.config.report.turned_off,
        &items,
        settings.zone(),
        None,
    );
    let preview = SwitchPreview {
        dump,
        lists,
        overdue_left: plan.overdue_read.left.clone(),
        left_behind,
    };
    let saved = if args.saved_sql {
        Some(read_texts(&args.dump)?)
    } else {
        None
    };
    let text = elzevir_web::koha_switch::report::report(&t, &preview, args.annex);
    let answer = store
        .submit(WriteCommand::KohaSwitchPreviewed(Box::new(preview)))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::KohaSwitchPreviewRecorded = answer else {
        return Err("unexpected answer from the store".to_owned());
    };
    println!("{text}\n{}", t.get("koha-before-recorded"));
    if let Some(reports) = saved {
        println!(
            "\n{}",
            elzevir_web::koha_switch::report::saved_texts(&t, &reports)
        );
    }
    Ok(())
}

/// What stays in Koha, and which copy the dump is, in one reading (item 4).
pub(crate) fn read_left(dump: &PathBuf) -> Result<(LeftBehind, DumpId), String> {
    let named = |e: &dyn std::fmt::Display| format!("{}: {e}", dump.display());
    let mut input = Identified::new(open(dump)?);
    let left = read_left_behind(&mut input).map_err(|e| named(&e))?;
    let id = input.finish().map_err(|e| named(&e))?;
    Ok((left, id))
}

/// The saved reports with their texts, in a reading of their own: only who asks for them
/// waits for it (koha-left-behind.md, item 22).
fn read_texts(dump: &PathBuf) -> Result<Vec<SavedReport>, String> {
    read_saved_reports(open(dump)?).map_err(|e| format!("{}: {e}", dump.display()))
}

/// How the switch may start: as a rehearsal, or with the latest report accepted
/// (items 16 to 18). Whether it is about the same copy is checked once the dump is read.
pub(crate) fn start(
    store: &ElzevirStore,
    rehearsal: bool,
    data_dir: &std::path::Path,
) -> Result<SwitchStart, String> {
    if rehearsal {
        return Ok(SwitchStart::Rehearsal);
    }
    let data_dir = data_dir.display();
    let latest = store.latest_switch_preview().map_err(|e| e.to_string())?;
    let Some(latest) = latest else {
        return Err(format!(
            "no report of what does not come from Koha was made in {data_dir}: run \
             `elzevir report-koha-switch --data-dir {data_dir} DUMP` with this dump, read it with \
             whoever answers for the library, start the server and accept it in Administration > \
             Switch from Koha. For a rehearsal, in a directory that is thrown away afterward, use \
             --rehearsal"
        ));
    };
    let Some(acceptance) = latest.acceptance else {
        return Err(format!(
            "the report about the copy {} was not accepted: start the server, read it in \
             Administration > Switch from Koha and accept it there. For a rehearsal, in a \
             directory that is thrown away afterward, use --rehearsal",
            latest.preview.dump
        ));
    };
    Ok(SwitchStart::Accepted {
        dump: latest.preview.dump,
        acceptance,
    })
}

/// Refuses a dump that is not the copy whose report was accepted (item 16).
pub(crate) fn same_copy(start: &SwitchStart, read: &DumpId) -> Result<(), String> {
    match start {
        SwitchStart::Accepted { dump, .. } if dump != read => Err(format!(
            "the report accepted is about the copy {dump} of the Koha database, and this dump is \
             the copy {read}: run `elzevir report-koha-switch` with this dump, read what it says \
             and accept it in Administration > Switch from Koha. Nothing was written"
        )),
        _ => Ok(()),
    }
}

/// How the switch started, for its printed report (items 17 and 18).
pub(crate) fn started(start: &SwitchStart) -> String {
    match start {
        SwitchStart::Unrecorded => String::new(),
        SwitchStart::Rehearsal => "rehearsal: the switch ran without the acceptance of the report \
             before the switch; do not use this directory for real work\n"
            .to_owned(),
        SwitchStart::Accepted { dump, acceptance } => format!(
            "report about the copy {dump} accepted on {} by {}\n",
            acceptance.at.as_deref().unwrap_or("a day not recorded"),
            acceptance
                .by
                .as_deref()
                .unwrap_or("an account that is no longer there")
        ),
    }
}
