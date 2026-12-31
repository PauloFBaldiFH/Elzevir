// SPDX-License-Identifier: GPL-3.0-or-later
//! How much the titles of a platform were used (docs/specs/acquisitions/electronic-resources.md,
//! section 9): the same report twice, a month that changes hands, and what is left to clean.

use elzevir_app::online_collection::platforms::{
    PlatformCommand, PlatformDetails, PlatformId, PlatformRefusal,
};
use elzevir_app::online_collection::usage::{
    LoadState, USAGE_SLICE, UsageCommand, UsageCommandRefusal, UsageDone, UsageEnd, UsageHead,
    UsageLoadId, UsagePage, UsageQuery, keyed_usage, read_usage_file,
};
use elzevir_app::online_collection::{
    OnlineCollection as _, OnlineCommand, OnlineError, OnlineOutput, OnlineRefusal,
};
use elzevir_domain::acquisitions::counter::{Metric, Month};
use rusqlite::Connection;

use super::{Library, TODAY};

impl Library {
    pub(super) fn platform(&self) -> PlatformId {
        let details = PlatformDetails {
            name: "Plataforma Fictícia".to_owned(),
            address: "https://plataforma.example".to_owned(),
            in_use: true,
            ..PlatformDetails::default()
        };
        let command = OnlineCommand::Platform(PlatformCommand::Add(details));
        match self.store.change_online(self.staff, command) {
            Ok(OnlineOutput::Platform(platform)) => platform,
            other => panic!("expected a platform, got {other:?}"),
        }
    }

    fn count_use(&self, command: UsageCommand) -> Result<UsageDone, UsageCommandRefusal> {
        let command = OnlineCommand::Usage(command);
        match self.store.change_online(self.staff, command) {
            Ok(OnlineOutput::Usage(done)) => Ok(done),
            Err(OnlineError::Refused(OnlineRefusal::Usage(refusal))) => Err(refusal),
            other => panic!("unexpected {other:?}"),
        }
    }

    /// Reads a report with these months and rows to its end.
    pub(super) fn report(&self, platform: PlatformId, months: &str, rows: &str) -> UsageLoadId {
        let text = format!(
            "Report_ID\tTR_J1\nRelease\t5.1\nInstitution_Name\tBiblioteca Fictícia\n\n\
             Title\tOnline_ISSN\tMetric_Type\t{months}\n{rows}"
        );
        let read = read_usage_file(text.as_bytes()).unwrap();
        let head = UsageHead {
            platform,
            file: "uso.tsv".to_owned(),
            report: read.id,
            release: read.release,
            institution: read.institution,
            months: read.months,
            on: TODAY,
        };
        let load = self.count_use(UsageCommand::Begin(head)).unwrap();
        let load = load.load.unwrap();
        for slice in keyed_usage(read.usage).chunks(USAGE_SLICE) {
            let usage = slice.to_vec();
            let command = UsageCommand::Read {
                load,
                usage,
                end: None,
            };
            self.count_use(command).unwrap();
        }
        let command = UsageCommand::Read {
            load,
            usage: Vec::new(),
            end: Some(UsageEnd::of(read.problems, read.problem_count)),
        };
        self.count_use(command).unwrap();
        load
    }

    pub(super) fn put_to_use(&self, load: UsageLoadId) {
        self.count_use(UsageCommand::Use { load }).unwrap();
    }

    fn cleaned(&self, platform: PlatformId) {
        let command = UsageCommand::Clean { platform };
        while !self.count_use(command.clone()).unwrap().is_finished {}
    }

    fn used_in(&self, platform: PlatformId, words: &str) -> UsagePage {
        let query = UsageQuery {
            report: "TR_J1".to_owned(),
            year: 2025,
            metric: Metric::UniqueItemRequests,
            words: words.to_owned(),
            offset: 0,
        };
        self.store.usage(platform, &query).unwrap()
    }

    fn numbers_kept(&self) -> i64 {
        let connection = Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        connection
            .query_row("SELECT count(*) FROM online_usage", [], |row| row.get(0))
            .unwrap()
    }
}

fn found(page: &UsagePage) -> Vec<(&str, u64)> {
    page.lines
        .iter()
        .map(|line| (line.title.title.as_str(), line.uses))
        .collect()
}

#[test]
fn the_same_report_twice_gives_the_same_numbers() {
    let library = Library::new();
    let platform = library.platform();
    let months = "Jan-2025\tFeb-2025";
    let rows = "Revista Alfa\t2345-6789\tUnique_Item_Requests\t3\t4\n\
                Revista Beta\t1234-5679\tUnique_Item_Requests\t10\t0\n\
                Revista Beta\t1234-5679\tTotal_Item_Requests\t20\t1\n\
                \t1234-5679\tTotal_Item_Requests\t20\t1\n";
    let first = library.report(platform, months, rows);
    // Nothing counts before somebody uses it.
    assert_eq!(library.used_in(platform, ""), UsagePage::default());
    let waits = library.store.last_usage_load(platform).unwrap().unwrap();
    assert_eq!((waits.state, waits.titles), (LoadState::Waiting, 2));
    assert_eq!((waits.replaces.len(), waits.problem_count), (0, 1));
    library.put_to_use(first);
    let once = library.used_in(platform, "");
    assert_eq!(found(&once), [("Revista Beta", 10), ("Revista Alfa", 7)]);
    assert_eq!((once.total, once.uses), (2, 17));

    let second = library.report(platform, months, rows);
    let waits = library.store.last_usage_load(platform).unwrap().unwrap();
    assert_eq!(waits.replaces.len(), 2);
    assert_eq!(library.used_in(platform, ""), once);
    library.put_to_use(second);
    assert_eq!(library.used_in(platform, ""), once);
    // The same after the cleaning, which leaves only what is in use.
    assert_eq!(library.numbers_kept(), 10);
    library.cleaned(platform);
    assert_eq!(library.numbers_kept(), 5);
    assert_eq!(library.used_in(platform, ""), once);

    for (words, title) in [("alfa", "Revista Alfa"), ("1234-5679", "Revista Beta")] {
        let page = library.used_in(platform, words);
        assert_eq!(found(&page).first().unwrap().0, title, "{words}");
        assert_eq!(page.total, 1);
    }
    let years = library.store.usage_years(platform).unwrap();
    assert_eq!(years.len(), 1);
    assert_eq!(years[0].months, [1, 2]);
    assert_eq!(
        years[0].metrics,
        [Metric::UniqueItemRequests, Metric::TotalItemRequests]
    );
    let sheet = library.store.used_title(once.lines[0].id).unwrap().unwrap();
    let january = Month::new(2025, 1).unwrap();
    let total: Vec<u64> = sheet
        .months
        .iter()
        .filter(|one| one.month == january && one.metric == Metric::TotalItemRequests)
        .map(|one| one.uses)
        .collect();
    assert_eq!(total, [20]);
}

#[test]
fn a_month_changes_hands_whole_and_the_others_stay() {
    let library = Library::new();
    let platform = library.platform();
    let row = |uses: &str| format!("Revista Alfa\t2345-6789\tUnique_Item_Requests\t{uses}\n");
    let first = library.report(platform, "Jan-2025\tFeb-2025", &row("3\t4"));
    library.put_to_use(first);
    // February comes again with nothing, and March is new.
    let second = library.report(platform, "Feb-2025\tMar-2025", &row("0\t9"));
    library.put_to_use(second);
    library.cleaned(platform);
    assert_eq!(library.used_in(platform, "").uses, 12);

    // One that nobody used leaves nothing behind when another takes its place.
    let third = library.report(platform, "Jan-2025", &row("500"));
    let fourth = library.report(platform, "Jan-2025", &row("5"));
    let used = library.count_use(UsageCommand::Use { load: third });
    let gone = UsageCommandRefusal::NotNow(LoadState::Discarded);
    assert_eq!(used, Err(gone));
    library
        .count_use(UsageCommand::Discard { load: fourth })
        .unwrap();
    library.cleaned(platform);
    assert_eq!(library.used_in(platform, "").uses, 12);
    assert_eq!(library.numbers_kept(), 2);
    let used = library.count_use(UsageCommand::Use { load: fourth });
    assert_eq!(used, Err(UsageCommandRefusal::UnknownLoad));

    // The platform stays while its usage is there.
    let row_version = library
        .store
        .platform(platform)
        .unwrap()
        .unwrap()
        .row_version;
    let delete = OnlineCommand::Platform(PlatformCommand::Delete {
        id: platform,
        row_version,
    });
    assert_eq!(
        library.store.change_online(library.staff, delete),
        Err(OnlineRefusal::from(PlatformRefusal::HasUsage(3)).into())
    );
}
