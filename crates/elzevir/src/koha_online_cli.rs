// SPDX-License-Identifier: GPL-3.0-or-later
//! The electronic resources in `switch-from-koha`
//! (docs/specs/acquisitions/electronic-resources.md, section 11): after the vendors, the
//! staff, and the catalog they name. The titles and the usage enter as a file sent on their
//! own pages would, in the same slices.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{
    KohaCounterFile, KohaOnline, KohaOnlineBatch, KohaOnlineMigrated, KohaPackageTitles, KohaPlan,
    ONLINE_ROWS_PER_COMMAND,
};
use elzevir_app::modules::Module;
use elzevir_app::online_collection::agreements::AgreementId;
use elzevir_app::online_collection::packages::PackageId;
use elzevir_app::online_collection::platforms::PlatformId;
use elzevir_app::online_collection::titles::{FileEnd, SLICE, TitleCommand};
use elzevir_app::online_collection::usage::{
    USAGE_SLICE, UsageCommand, UsageEnd, UsageHead, keyed_usage, read_usage_file,
};
use elzevir_app::online_collection::{OnlineCommand, OnlineOutput};
use elzevir_app::purchase_files::{
    FileOwner, KeptPurchaseFiles, MAX_DOCUMENT_BYTES, PurchaseFileRefusal, PurchaseFilesError,
    SentDocument,
};
use elzevir_store::ElzevirStore;
use jiff::civil::Date;

use crate::repository_fs::{FsObjectStore, MIN_FREE};

/// The name of the list of titles that comes from the tables of Koha and not from a file.
const FROM_KOHA: &str = "Koha";

/// What came, besides what the writes of Koha's rows count.
#[derive(Default)]
struct Done {
    written: KohaOnlineMigrated,
    titles: usize,
    documents: usize,
    documents_left: usize,
    reports: usize,
    /// Reports that are not read, with why.
    refused: BTreeSet<String>,
    refused_count: usize,
}

/// Brings them and tells what came.
pub(crate) fn run(
    store: &Arc<ElzevirStore>,
    files: (&Path, Arc<crate::InstitutionLock>),
    plan: &KohaPlan,
) -> Result<String, String> {
    let read = &plan.online;
    let today = jiff::Zoned::now().date();
    let mut done = Done::default();
    // The documents, the lists, and the reports go in as if they were sent, which only a
    // module on takes. Where Koha has it off, it is off again at the end.
    let sent = !(read.files.is_empty() && read.titles.is_empty() && read.usage.is_empty());
    let module = Module::ElectronicResources;
    let turned = (read.used || sent) && crate::koha_cash_cli::turn(store, module, true)?;
    for batch in read.batches() {
        bring(store, batch, &mut done)?;
    }
    documents(store, files, read, &mut done)?;
    for package in &read.titles {
        titles(store, package, today, &mut done)?;
    }
    for file in &read.usage {
        usage(store, file, today, &mut done)?;
    }
    if turned && !read.used {
        crate::koha_cash_cli::turn(store, module, false)?;
    }
    Ok(report(&done, read))
}

fn bring(store: &ElzevirStore, batch: KohaOnlineBatch, done: &mut Done) -> Result<(), String> {
    let answer = store
        .submit(WriteCommand::BringKohaOnline(Box::new(batch)))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::KohaOnlineBrought(write) = answer else {
        return Err("unexpected answer from the store".to_owned());
    };
    done.written.add(write);
    Ok(())
}

fn send(store: &ElzevirStore, command: OnlineCommand) -> Result<OnlineOutput, String> {
    let answer = store
        .submit(WriteCommand::Online(command))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    match answer {
        WriteOutput::Online(output) => Ok(output),
        _ => Err("unexpected answer from the store".to_owned()),
    }
}

/// The titles of a package: read, put to use, tied to the record Koha says, and the others
/// to the one with their number.
fn titles(
    store: &ElzevirStore,
    koha: &KohaPackageTitles,
    on: Date,
    done: &mut Done,
) -> Result<(), String> {
    let package = PackageId(koha.package);
    let send = |command| match send(store, OnlineCommand::Titles(command))? {
        OnlineOutput::Titles(titles) => Ok(titles),
        _ => Err("unexpected answer from the store".to_owned()),
    };
    let list = send(TitleCommand::Begin {
        package,
        file: FROM_KOHA.to_owned(),
        total: u64::try_from(koha.titles.len()).unwrap_or(u64::MAX),
        on,
    })?
    .list
    .ok_or("a list without a number")?;
    let mut slices = koha.titles.chunks(SLICE).peekable();
    while let Some(slice) = slices.next() {
        let is_last = slices.peek().is_none();
        send(TitleCommand::Read {
            list,
            rows: slice.to_vec(),
            end: is_last.then(|| FileEnd::of(Vec::new())),
        })?;
    }
    let apply = TitleCommand::Apply {
        list,
        on,
        many_leave: false,
    };
    while !send(apply.clone())?.is_finished {}
    done.titles += koha.titles.len();
    for ties in koha.ties.chunks(ONLINE_ROWS_PER_COMMAND) {
        bring(store, KohaOnlineBatch::Ties(ties.to_vec()), done)?;
    }
    let mut after = None;
    loop {
        let looked = send(TitleCommand::LookAgain { package, after })?;
        if looked.is_finished {
            break;
        }
        after = looked.next;
    }
    Ok(())
}

/// A report of usage, read as if it were sent again: a month in a later one takes the place
/// of the same month in one before.
fn usage(
    store: &ElzevirStore,
    koha: &KohaCounterFile,
    today: Date,
    done: &mut Done,
) -> Result<(), String> {
    let read = match read_usage_file(&koha.bytes) {
        Ok(read) => read,
        Err(why) => {
            done.refused_count += 1;
            done.refused.insert(why.to_string());
            return Ok(());
        }
    };
    let send = |command| match send(store, OnlineCommand::Usage(command))? {
        OnlineOutput::Usage(usage) => Ok(usage),
        _ => Err("unexpected answer from the store".to_owned()),
    };
    let platform = PlatformId(koha.platform);
    let load = send(UsageCommand::Begin(UsageHead {
        platform,
        file: koha.name.clone(),
        report: read.id,
        release: read.release,
        institution: read.institution,
        months: read.months,
        on: koha.on.unwrap_or(today),
    }))?
    .load
    .ok_or("a report without a number")?;
    for slice in keyed_usage(read.usage).chunks(USAGE_SLICE) {
        send(UsageCommand::Read {
            load,
            usage: slice.to_vec(),
            end: None,
        })?;
    }
    send(UsageCommand::Read {
        load,
        usage: Vec::new(),
        end: Some(UsageEnd::of(read.problems, read.problem_count)),
    })?;
    send(UsageCommand::Use { load })?;
    while !send(UsageCommand::Clean { platform })?.is_finished {}
    done.reports += 1;
    Ok(())
}

/// The documents of the agreements, into the files of the library.
fn documents(
    store: &Arc<ElzevirStore>,
    (data_dir, lock): (&Path, Arc<crate::InstitutionLock>),
    read: &KohaOnline,
    done: &mut Done,
) -> Result<(), String> {
    if read.files.is_empty() {
        return Ok(());
    }
    let objects = FsObjectStore::new(data_dir, lock, MAX_DOCUMENT_BYTES as u64, MIN_FREE)
        .map_err(|e| format!("repository: {e}"))?;
    let files = KeptPurchaseFiles::new(Arc::clone(store), objects);
    let now = jiff::Timestamp::now();
    for file in &read.files {
        let brought = files.bring(
            FileOwner::Agreement(AgreementId(file.agreement)),
            SentDocument {
                name: file.name.clone(),
                description: file.description.clone(),
                bytes: file.bytes.clone(),
            },
            file.added_at.unwrap_or(now).as_second(),
        );
        match brought {
            // The same file twice in an agreement is one document.
            Ok(()) | Err(PurchaseFilesError::Refused(PurchaseFileRefusal::AlreadyHere)) => {
                done.documents += 1;
            }
            Err(PurchaseFilesError::Refused(
                PurchaseFileRefusal::Empty
                | PurchaseFileRefusal::TooLarge
                | PurchaseFileRefusal::TooMany,
            )) => done.documents_left += 1,
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(())
}

fn report(done: &Done, read: &KohaOnline) -> String {
    let written = &done.written;
    let mut text = format!(
        "agreements about electronic resources: {} brought, with {} documents; packages: {}, \
         with {} titles; reports of usage: {}\n\
         the module of the electronic resources is {}\n",
        written.agreements,
        done.documents,
        written.packages,
        done.titles,
        done.reports,
        if read.used { "on" } else { "off, as in Koha" }
    );
    let left = &read.left;
    let counts = [
        (
            left.overlaps,
            "agreements with two periods that share a day, to correct when they next change",
        ),
        (
            left.own_words,
            "words of the library's own lists, which are in the note of the agreement or package",
        ),
        (
            left.people,
            "people of an agreement without an account here, left out",
        ),
        (
            written.without_vendor,
            "agreements and packages whose vendor did not come, which name none",
        ),
        (
            left.past_the_most,
            "periods, licenses, people, or relations past the most an agreement takes, left out",
        ),
        (written.tied, "titles tied to the record Koha says"),
        (
            written.without_record,
            "titles whose record did not come, tied by their number when another has it",
        ),
        (left.titles_in_no_package, "titles in no package, left out"),
        (
            left.odd_titles,
            "titles with a day, an address, or a moving wall that is none, which came without it",
        ),
        (
            left.unread + done.documents_left,
            "documents and reports without their file, or larger than is read, left out",
        ),
        (
            done.refused_count,
            "reports of usage that are not read here, left out",
        ),
        (left.cut, "texts past the limit, cut"),
    ];
    for (count, what) in counts {
        if count > 0 {
            // Writing to a String cannot fail.
            writeln!(text, "{what}: {count}").unwrap_or_default();
        }
    }
    for why in &done.refused {
        writeln!(text, "a report of usage was not read: {why}").unwrap_or_default();
    }
    let names = [
        (
            &left.licenses,
            "licenses of no agreement, left out: here the terms are written in the agreement",
        ),
        (
            &left.providers,
            "services of usage without an address on the web, left out with their reports",
        ),
    ];
    for (names, what) in names {
        if !names.is_empty() {
            writeln!(text, "{what}: {}", names.join(", ")).unwrap_or_default();
        }
    }
    if !read.platforms.is_empty() {
        writeln!(
            text,
            "services of usage, which are platforms out of use until somebody says where one \
             reads; their keys stay in Koha: {}",
            written.platforms
        )
        .unwrap_or_default();
    }
    text
}
