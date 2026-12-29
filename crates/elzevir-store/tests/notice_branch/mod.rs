// SPDX-License-Identifier: GPL-3.0-or-later
//! The branch an overdue notice is of, against the 288 cases Koha answered
//! (docs/specs/circulation/notices.md, item 6; `tools/koha-parity/overdue_from.pl`).

use std::collections::BTreeMap;

use elzevir_app::catalog::CatalogReader;
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore,
    OptionName,
};
use elzevir_app::codes::CodeTable;
use elzevir_app::commands::WriteCommand;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::notice::{NoticeLevel, OverdueLevel, Transports};
use elzevir_domain::patron::PatronId;
use jiff::ToSpan;
use jiff::civil::date;

use super::{Library, level, library, named, submit};

const RECORDED: &str = include_str!("../data/koha-overdue-from-oracle.tsv");

const PRINT: Transports = Transports {
    email: false,
    print: true,
};

/// A recorded patron: the branch, the loans, the notices and whether it was restricted.
struct Case<'a> {
    of: &'a str,
    loans: &'a str,
    notices: &'a str,
    restricted: bool,
}

/// The recorded patrons of each value of the preference and number of days late.
fn recorded() -> BTreeMap<(&'static str, u16), Vec<Case<'static>>> {
    let mut found: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for line in RECORDED.lines().filter(|line| !line.starts_with('#')) {
        let cells: Vec<&str> = line.split('\t').collect();
        let [from, of, loans, days, notices, restricted] = cells[..] else {
            panic!("{line}");
        };
        found
            .entry((from, days.parse().unwrap()))
            .or_default()
            .push(Case {
                of,
                loans,
                notices,
                restricted: restricted == "yes",
            });
    }
    found
}

/// The three branches of the recording, as they are here: the name there, the code and the id.
type Branches = [(&'static str, &'static str, BranchId); 3];

/// The library of the recording: a rule for any branch on the 3rd day, one of the first
/// branch that also restricts and one of the second on the 5th.
fn network(dir: &tempfile::TempDir) -> (Library, Branches) {
    let library = library(dir);
    named(&library.store, CodeTable::Branch, "B3", "Terceira");
    let third = library
        .store
        .codes()
        .unwrap()
        .branches
        .iter()
        .find(|branch| branch.name == "Terceira")
        .unwrap()
        .id;
    let first = |days: u16, restrict: bool| {
        vec![OverdueLevel {
            restrict,
            ..level(NoticeLevel::First, days, PRINT)
        }]
    };
    for (branch, levels) in [
        (None, first(3, false)),
        (Some(library.central), first(3, true)),
        (Some(library.annex), first(5, false)),
    ] {
        library.rule(branch, library.adults, levels).unwrap();
    }
    let branches = [
        ("FICTA", "B1", library.central),
        ("FICTB", "B2", library.annex),
        ("FICTC", "B3", third),
    ];
    (library, branches)
}

fn choose(library: &Library, value: &'static str) {
    let row_version = library.store.circulation_row().unwrap().row_version;
    submit(
        &library.store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::OverdueNoticeOf),
            value: ChoiceValue::Option(OptionName(value)),
            row_version,
            reason: Some("board decision".to_owned()),
        }),
    )
    .unwrap();
}

/// The notices of a patron as the recording writes them, and whether the patron is restricted.
fn answered(library: &Library, patron: PatronId, branches: &Branches) -> (String, bool) {
    let (notices, restricted) = library
        .store
        .readers()
        .read(|c| {
            let notices = c
                .prepare(
                    "SELECT n.branch_id, group_concat(substr(i.barcode, -1), ',' ORDER BY i.barcode)
                     FROM notices n JOIN notice_items x ON x.notice_id = n.id
                     JOIN items i ON i.id = x.item_id
                     WHERE n.patron_id = ?1 GROUP BY n.id",
                )?
                .query_map([patron.0], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let restricted: bool = c.query_row(
                "SELECT EXISTS (SELECT 1 FROM patron_restrictions
                                WHERE patron_id = ?1 AND kind = 'OVERDUES')",
                [patron.0],
                |row| row.get(0),
            )?;
            Ok::<_, rusqlite::Error>((notices, restricted))
        })
        .unwrap();
    let mut written: Vec<String> = notices
        .iter()
        .map(|(branch, items)| {
            let (name, ..) = branches.iter().find(|(.., id)| id.0 == *branch).unwrap();
            format!("{name}:{items}")
        })
        .collect();
    written.sort();
    if written.is_empty() {
        written.push("-".to_owned());
    }
    (written.join(" "), restricted)
}

/// All in one library: the patrons and loans of each value and number of days are new and ten
/// days after the ones before, whose days late no rule names any more.
#[test]
fn a_notice_is_of_the_branch_koha_sends_it_for() {
    let dir = tempfile::tempdir().unwrap();
    let (library, branches) = network(&dir);
    let branch = |name: &str| {
        *branches
            .iter()
            .find(|(recorded, ..)| *recorded == name)
            .unwrap()
    };
    let mut lent_on = date(2026, 11, 16);
    let mut checked = 0;
    for ((from, days), cases) in recorded() {
        // The two names Koha has for the branch of the checkout are one here.
        choose(
            &library,
            if from == "item-issuebranch" {
                "cron"
            } else {
                from
            },
        );
        // The day before was looked at, before these loans were there, so the run below looks at
        // one day, as Koha's does; the days no run saw are DEV-0074.
        let day = lent_on + (14 + i64::from(days)).days();
        library.run(&day.yesterday().unwrap().to_string());
        let mut patrons = Vec::new();
        for case in &cases {
            let card = format!("{}", checked + patrons.len());
            let (.., of) = branch(case.of);
            let patron = library.patron_of(of, &card, library.adults, None);
            for (nth, loan) in (1..).zip(case.loans.split(' ')) {
                let (desk, home) = loan.split_once('>').unwrap();
                let ((.., desk), (_, home, _)) = (branch(desk), branch(home));
                let barcode = format!("{card}-{nth}");
                library.lend_of(home, &barcode, patron, desk, &lent_on.to_string());
            }
            patrons.push(patron);
        }
        library.run(&day.to_string());
        for (case, patron) in cases.iter().zip(patrons) {
            assert_eq!(
                answered(&library, patron, &branches),
                (case.notices.to_owned(), case.restricted),
                "{from}, {days} days, patron of {}, {}",
                case.of,
                case.loans
            );
            checked += 1;
        }
        lent_on += 10.days();
    }
    assert_eq!(checked, 288);
}
