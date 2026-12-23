// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron whose notice failed is restricted, when the library chose so
//! (docs/specs/circulation/notices.md, items 17a to 17e), beside what Koha's job did on the
//! oracle (`tools/koha-parity/failed_notice_restrictions.pl`).

use elzevir_app::circulation_settings::{Choice, CirculationSettingsCommand};
use elzevir_app::loans::LoanDesk;
use elzevir_app::restrictions::RestrictionCause;
use elzevir_domain::suspension::{RestrictionKind, SuspensionEnd};

use super::*;

const KOHA: &str = include_str!("../data/koha-failed-notices-oracle.tsv");
const REFUSED: NoticeFailure = NoticeFailure::Refused { code: Some(550) };
const RESTRICTED: [(RestrictionKind, SuspensionEnd); 1] =
    [(RestrictionKind::FailedNotice, SuspensionEnd::WhenLifted)];

impl Library {
    fn restrict_failures(&self, on: bool) {
        submit(
            &self.store,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
                choice: Choice(ChoiceKey::RestrictFailedNotices),
                value: ChoiceValue::Boolean(on),
                row_version: self.store.circulation_row().unwrap().row_version,
                reason: Some("addresses go stale".to_owned()),
            }),
        )
        .unwrap();
    }

    fn restrictions(&self, patron: PatronId) -> Vec<(RestrictionKind, SuspensionEnd)> {
        self.store
            .restrictions(patron, date(2026, 12, 3))
            .unwrap()
            .into_iter()
            .map(|held| match held.cause {
                RestrictionCause::Rule(made) => (made.kind, held.end),
                RestrictionCause::Staff(placed) => panic!("{placed:?}"),
            })
            .collect()
    }

    /// A notice of a checkout, waiting to go to an address of the patron.
    fn waiting(&self, patron: PatronId, transport: &str, day: &str) -> NoticeId {
        let connection = self.sql();
        connection
            .execute(
                "INSERT INTO notices (patron_id, kind, branch_id, transport, to_address, status,
                                      day, created_at)
                 VALUES (?1, 'CHECKOUT', ?2, ?3, 'somewhere', 'pending', ?4, ?5)",
                rusqlite::params![patron.0, self.annex.0, transport, day, at(day).to_string()],
            )
            .unwrap();
        NoticeId(connection.last_insert_rowid())
    }

    fn lift_failed_notice(&self, patron: PatronId) {
        self.circulate(CirculationCommand::LiftRestriction {
            patron,
            kind: RestrictionKind::FailedNotice,
        })
        .unwrap();
    }
}

/// The recorded restrictions, `kind,comment,end` each, as Elzevir keeps them.
fn recorded(text: &str) -> Vec<(RestrictionKind, SuspensionEnd)> {
    text.split("; ")
        .filter(|one| *one != "none")
        .map(|one| {
            let mut parts = one.split(',');
            let kind = RestrictionKind::from_name(parts.next().unwrap()).unwrap();
            let end = match parts.next_back().unwrap() {
                "-" => SuspensionEnd::WhenLifted,
                day => SuspensionEnd::Day(day.parse().unwrap()),
            };
            (kind, end)
        })
        .collect()
}

/// Plays one message of the recorded queue: what Elzevir does in the same case.
fn play(library: &Library, patron: PatronId, message: &str) {
    let parts: Vec<_> = message.split(',').collect();
    let [transport, status, code, _] = parts[..] else {
        panic!("{message}");
    };
    let transport = if transport == "sms" {
        "mobile"
    } else {
        transport
    };
    let missing = |column: &str| {
        library
            .sql()
            .execute(&format!("UPDATE patrons SET {column} = NULL"), [])
            .unwrap();
        library.item("0009");
        library.lend("0009", patron, DAY);
    };
    let why = match (status, code) {
        // A printed notice has no sender, so it never fails; a notice in the queue twice is
        // one notice; nothing deletes one.
        ("failed", "DUPLICATE_MESSAGE") | ("deleted", _) => return,
        _ if transport == "print" => return,
        ("failed", "NO_EMAIL") => return missing("email"),
        ("failed", "MISSING_SMS") => return missing("mobile_number"),
        ("failed", "INVALID_EMAIL") => NoticeFailure::BadAddress,
        ("failed", "FROM_MISSING") => NoticeFailure::NotWritten,
        ("failed", "SMS_SEND_DRIVER_MISSING") => NoticeFailure::NoChannel,
        ("failed", "SENDMAIL") if transport == "mobile" => NoticeFailure::NotTaken,
        ("failed", "SENDMAIL") => REFUSED,
        ("pending" | "sent", _) => {
            let notice = library.waiting(patron, transport, DAY);
            if status == "sent" {
                library.mark(notice, NoticeOutcome::Sent);
            }
            return;
        }
        other => panic!("{other:?}"),
    };
    let notice = library.waiting(patron, transport, DAY);
    library.mark(notice, NoticeOutcome::NotDelivered(why));
}

/// Items 17a to 17c and DEV-0019: the recorded cases, and the three where the fault may be
/// the library's, which restrict in Koha and not here.
#[test]
fn a_failed_notice_restricts_as_in_koha_but_for_the_librarys_own_failures() {
    let mut deviations = Vec::new();
    let mut cases = 0;
    for line in KOHA.lines().filter(|line| !line.starts_with('#')) {
        cases += 1;
        let fields: Vec<_> = line.split('\t').collect();
        let [preference, queue, before, after, _] = fields[..] else {
            panic!("{line}");
        };
        let library = library();
        let wanted = DueNotices {
            checkout: Some(DueNotice {
                by: Transports {
                    email: true,
                    sms: true,
                },
                ..DueNotice::email(false)
            }),
            ..DueNotices::default()
        };
        let ana = library.patron_with("1", (ANA, Some("+5511999990000")), wanted);
        // The job looks back seven days; here an older failure is one from before the
        // choice was on (item 17c).
        let old = queue.ends_with(",8");
        if old {
            play(&library, ana, queue);
        }
        library.restrict_failures(preference == "1");
        for (kind, end) in recorded(before) {
            let end = match end {
                SuspensionEnd::Day(day) => Some(day.to_string()),
                SuspensionEnd::WhenLifted => None,
            };
            library
                .sql()
                .execute(
                    "INSERT INTO patron_restrictions (patron_id, kind, expires, created_at)
                     VALUES (?1, ?2, ?3, '2026-12-01')",
                    rusqlite::params![ana.0, kind.as_str(), end],
                )
                .unwrap();
        }
        if !old {
            for message in queue.split("; ") {
                play(&library, ana, message);
            }
        }
        if library.restrictions(ana) != recorded(after) {
            assert_eq!(library.restrictions(ana), recorded(before), "{line}");
            deviations.push(queue);
        }
    }
    assert_eq!(cases, 20);
    assert_eq!(
        deviations,
        [
            "sms,failed,SENDMAIL,0",
            "email,failed,FROM_MISSING,0",
            "sms,failed,SMS_SEND_DRIVER_MISSING,0",
        ]
    );
}

/// Item 17b: of the mail server's refusals, only the ones that say nobody receives there.
#[test]
fn only_a_refused_address_restricts_among_the_refusals() {
    for (code, restricts) in [
        (Some(550), true),
        (Some(551), true),
        (Some(553), true),
        (Some(535), false),
        (Some(552), false),
        (Some(554), false),
        (None, false),
    ] {
        let library = library();
        library.restrict_failures(true);
        let ana = library.patron("1", ANA, CHECKOUTS);
        let notice = library.waiting(ana, "email", DAY);
        library.mark(
            notice,
            NoticeOutcome::NotDelivered(NoticeFailure::Refused { code }),
        );
        assert_eq!(!library.restrictions(ana).is_empty(), restricts, "{code:?}");
    }
}

/// Items 17a, 17c and 17e: the restriction refuses a checkout, the staff lift it, and only a
/// new failure brings it back.
#[test]
fn a_lifted_restriction_comes_back_only_with_a_new_failure() {
    let library = library();
    library.item("0001");
    let ana = library.patron("1", ANA, CHECKOUTS);
    let before = library.waiting(ana, "email", DAY);
    library.mark(before, NoticeOutcome::NotDelivered(REFUSED));
    library.restrict_failures(true);
    assert!(library.restrictions(ana).is_empty(), "nobody for the past");

    let notice = library.waiting(ana, "email", DAY);
    library.mark(notice, NoticeOutcome::NotDelivered(REFUSED));
    assert_eq!(library.restrictions(ana), RESTRICTED);
    let origin: String = library
        .sql()
        .query_row("SELECT origin FROM patron_restrictions", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(origin, "\"failed_notice\"");
    let refused = library.circulate(CirculationCommand::Checkout(CheckoutRequest {
        patron: ana,
        barcode: "0001".to_owned(),
        desk: library.annex,
        on_site: false,
        confirmed: true,
        exception: None,
        keep_loan_period: false,
        at: at(DAY),
        chosen_due: None,
        automatic_renewal: false,
        later_in_list: false,
    }));
    assert!(
        matches!(refused, Err(CommandFailed::Rejected(_))),
        "{refused:?}"
    );

    library.lift_failed_notice(ana);
    assert!(library.restrictions(ana).is_empty());
    // The same notice told again as failed changes nothing.
    library.mark(notice, NoticeOutcome::NotDelivered(REFUSED));
    assert!(library.restrictions(ana).is_empty());
    let again = library.waiting(ana, "email", DAY);
    library.mark(again, NoticeOutcome::NotDelivered(REFUSED));
    assert_eq!(library.restrictions(ana), RESTRICTED);
}

/// Item 17b: the message to the library failing is not about the patron.
#[test]
fn the_message_to_the_library_never_restricts_the_patron() {
    let library = library();
    library.item("0001");
    library.set_hold_rules();
    library.branch_email(library.central, Some("balcao@example.org"));
    library.turn_on(&["hold_placed_library_email"]);
    library.restrict_failures(true);
    let ana = library.patron("1", ANA, DueNotices::default());
    assert!(library.hold(ana, "0001"));
    library.mark(library.emails()[0].id, NoticeOutcome::NotDelivered(REFUSED));
    assert!(library.restrictions(ana).is_empty());
}

/// Item 17d: the preview counts who would be restricted at the next notice.
#[test]
fn the_preview_counts_who_asked_for_notices_without_an_address() {
    let library = library();
    library.patron("1", ANA, CHECKOUTS);
    library.patron("2", None, CHECKOUTS);
    library.patron("3", None, BOTH);
    library.patron("4", None, DueNotices::default());
    // The second address serves where the library's choice takes it (patrons.md, item 76).
    let second = library.patron("5", None, CHECKOUTS);
    library
        .sql()
        .execute(
            "UPDATE patrons SET second_email = 'quinta@example.org' WHERE id = ?1",
            [second.0],
        )
        .unwrap();
    let preview = |on| {
        library
            .store
            .impact(
                ChoiceKey::RestrictFailedNotices,
                ChoiceValue::Boolean(on),
                &at(DAY),
            )
            .unwrap()
    };
    assert_eq!(
        preview(true),
        Some(Impact::PatronsWithoutAddress { patrons: 2 })
    );
    assert_eq!(preview(false), None);
    library
        .sql()
        .execute("UPDATE circulation_settings SET notice_email = 'first'", [])
        .unwrap();
    assert_eq!(
        preview(true),
        Some(Impact::PatronsWithoutAddress { patrons: 3 })
    );
}
