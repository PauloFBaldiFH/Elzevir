// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_app::system_health::{Refusals, SearchHealth, ServerZone, WaitingChanges};

use super::*;
use crate::tasks::CopyHealth;

fn at(text: &str) -> jiff::Timestamp {
    text.parse().unwrap()
}

fn now() -> Zoned {
    at("2026-12-24T12:00:00Z").to_zoned(jiff::tz::TimeZone::UTC)
}

fn copy(behind: Option<&str>, ever: bool, off: bool) -> CopyHealth {
    CopyHealth {
        last: "yesterday".to_owned(),
        behind: behind.map(ToOwned::to_owned),
        ever,
        off,
    }
}

fn tasks() -> TasksHealth {
    TasksHealth {
        total: 17,
        behind: 0,
        backup: copy(None, true, false),
        remote: copy(None, true, false),
        rehearsal: copy(None, true, false),
        database: copy(None, true, false),
    }
}

fn channel(channel: Transport, set_up: ChannelSetUp) -> (ChannelNotices, ChannelSetUp) {
    let notices = ChannelNotices {
        channel,
        sent: 4,
        failed: 1,
        waiting: 0,
        oldest: None,
        keeps_failing: false,
    };
    (notices, set_up)
}

fn well() -> ServerHealth {
    ServerHealth {
        names_gone: Some(Vec::new()),
        has_file: true,
        has_certificates: true,
        search: Some(SearchHealth {
            changes: WaitingChanges {
                waiting: 0,
                oldest: None,
            },
            failed: false,
        }),
        indexes: IndexName::ALL
            .iter()
            .map(|index| IndexCount {
                index: *index,
                documents: Some(3),
                rows: Some(3),
                unread: 0,
            })
            .collect(),
        remade: Vec::new(),
        unread: Vec::new(),
        unharvested: Vec::new(),
        notices: Some(vec![
            channel(Transport::Email, ChannelSetUp::On),
            channel(Transport::Mobile, ChannelSetUp::Off),
            channel(Transport::Print, ChannelSetUp::On),
        ]),
        queue: Some(WriteQueue {
            capacity: 1024,
            peak: 12,
            refusals: Refusals::default(),
        }),
        disk: Some(DiskSpace {
            free: 50_000_000_000,
            database: 2_000_000,
            uncleaned: false,
        }),
        lines_lost: Some(0),
        last_change: Some(at("2026-12-24T11:59:00Z")),
        zone: ServerZone {
            name: Some("America/Sao_Paulo".to_owned()),
            chosen: true,
            no_place: false,
        },
        version: "1.2.3".to_owned(),
        up_since: at("2026-12-24T08:00:00Z"),
    }
}

/// How many parts there are, and the names of those that need attention.
fn troubled(tasks: Option<&TasksHealth>, server: &ServerHealth) -> (usize, Vec<String>) {
    let t = I18n::english().unwrap();
    let parts = parts(&t, tasks, server, (true, None), &now());
    let named = parts.iter().filter(|part| !part.troubles.is_empty());
    (parts.len(), named.map(|part| part.name.clone()).collect())
}

#[test]
fn a_part_speaks_up_only_when_something_is_wrong() {
    assert_eq!(troubled(Some(&tasks()), &well()), (10, Vec::new()));
    let mut damaged = tasks();
    damaged.database = copy(Some("The database has damaged parts."), true, false);
    let named = troubled(Some(&damaged), &well()).1;
    assert_eq!(named, ["Database"]);
    let mut server = well();
    server.last_change = Some(at("2026-12-24T13:00:00Z"));
    let (parts, named) = troubled(Some(&tasks()), &server);
    assert_eq!(
        (parts, named),
        (10, vec!["The computer's clock".to_owned()])
    );
}

#[test]
fn a_database_that_waits_to_be_cleaned_is_told_and_is_no_failure() {
    let t = I18n::english().unwrap();
    let waits = |uncleaned| {
        let mut server = well();
        server.disk.as_mut().unwrap().uncleaned = uncleaned;
        let parts = parts(&t, Some(&tasks()), &server, (true, None), &now());
        let disk = parts.into_iter().find(|part| part.name == "Disk").unwrap();
        assert!(disk.troubles.is_empty());
        disk.now.iter().any(|line| line.contains("deleted"))
    };
    assert!(waits(true));
    assert!(!waits(false));
}

/// The row of the History is there only when lines are missing (item 12d).
#[test]
fn a_history_that_lost_lines_is_told_and_a_whole_one_takes_no_room() {
    let t = I18n::english().unwrap();
    let shown = |lost| {
        let server = ServerHealth {
            lines_lost: lost,
            ..well()
        };
        trail(&t, &server).map(|part| part.troubles.join(" "))
    };
    assert_eq!(shown(Some(0)), None);
    assert!(shown(Some(2)).unwrap().starts_with("2 lines are missing."));
    assert!(shown(None).is_some());
}

#[test]
fn a_part_that_could_not_be_read_says_so_and_the_others_still_show() {
    let server = ServerHealth {
        search: None,
        indexes: vec![IndexCount {
            index: IndexName::Records,
            documents: None,
            rows: Some(1),
            unread: 0,
        }],
        notices: None,
        queue: None,
        disk: None,
        last_change: None,
        names_gone: None,
        ..well()
    };
    let (parts, named) = troubled(None, &server);
    assert_eq!(
        (parts, named.len()),
        (11, 9),
        "every one but the clock and the version"
    );
}

#[test]
fn a_new_library_is_told_of_the_backup_and_of_the_copy_outside() {
    let t = I18n::english().unwrap();
    let mut new = tasks();
    new.backup = copy(None, false, false);
    new.remote = copy(None, false, true);
    new.rehearsal = copy(None, false, true);
    let row = copies(&t, Some(&new));
    assert_eq!(row.troubles.len(), 2, "{row:?}");
    let open = t.get("health-backup-open");
    assert!(!row.now.contains(&open), "there is no file to open");
    // The failure of the last one says more than that there is none.
    new.backup = copy(Some("It failed."), false, false);
    let row = copies(&t, Some(&new));
    assert_eq!(row.troubles.first().map(String::as_str), Some("It failed."));
    // With a backup made, whether it opens is the next question.
    let mut made = tasks();
    made.rehearsal = copy(None, false, false);
    let row = copies(&t, Some(&made));
    assert_eq!((row.now.len(), row.troubles.len()), (4, 1), "{row:?}");
    assert_eq!(
        row.now.last(),
        Some(&open),
        "anyone who has the file reads it"
    );
}

#[test]
fn a_size_is_told_in_the_unit_that_fits() {
    assert_eq!(size(0), "0 MB");
    assert_eq!(size(1_999_999), "1 MB");
    assert_eq!(size(9_999_999_999), "9999 MB");
    assert_eq!(size(52_900_000_000), "52 GB");
}

#[test]
fn what_the_full_queue_refused_is_told_with_its_number() {
    let t = I18n::english().unwrap();
    let queue = |refused, last: Option<&str>| WriteQueue {
        capacity: 1024,
        peak: 1024,
        refusals: Refusals {
            refused,
            last: last.map(at),
        },
    };
    let row = writes(&t, queue(3, Some("2026-12-24T11:00:00Z")), &now());
    let said = row.now.join(" ");
    assert!(
        said.contains("3 changes refused in the last 7 days."),
        "{said}"
    );
    assert!(said.contains("1024, of 1024 places"), "{said}");
    assert_eq!(row.troubles.len(), 1);
    // Days later the number stays and nothing asks for attention.
    let row = writes(&t, queue(3, Some("2026-12-20T11:00:00Z")), &now());
    assert!(row.troubles.is_empty(), "{row:?}");
}

#[test]
fn a_search_made_again_is_told_and_asks_for_nothing() {
    let t = I18n::english().unwrap();
    let mut server = well();
    server.remade = vec![
        (IndexName::Records, Remade::Damaged),
        (IndexName::Pages, Remade::Ahead),
    ];
    assert_eq!(troubled(Some(&tasks()), &server), (10, Vec::new()));
    let said = indexes(&t, &server).now.join("\n");
    assert!(
        said.contains("Records: the files of this search were damaged"),
        "{said}"
    );
    assert!(
        said.contains("Pages of the portal: when the server started"),
        "{said}"
    );
}

#[test]
fn records_that_cannot_be_read_are_named_once() {
    let t = I18n::english().unwrap();
    let mut server = well();
    server.unread = (1..=12).map(InstanceId).collect();
    let records = server.indexes.first_mut().unwrap();
    (records.rows, records.unread) = (Some(15), 12);
    let needs = troubled(Some(&tasks()), &server).1;
    assert_eq!(needs, vec!["Changes on their way to the search".to_owned()]);
    let said = search(&t, &server, &now()).troubles.join("\n");
    assert!(said.contains("last change: 12."), "{said}");
    assert!(
        said.contains("Numbers: 1, 2, 3, 4, 5, 6, 7, 8, 9, 10."),
        "{said}"
    );
    // One more is missing than those: the index has to be made again.
    server.indexes.first_mut().unwrap().rows = Some(16);
    assert_eq!(troubled(Some(&tasks()), &server).1.len(), 2);
}
