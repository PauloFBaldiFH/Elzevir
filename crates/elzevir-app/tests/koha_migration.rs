// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading a whole Koha dump for the patron migration
//! (docs/specs/migration/koha-patrons.md, circulacao-do-koha.md), with fictitious
//! patrons.
#![expect(clippy::unwrap_used, reason = "fixed synthetic dump")]

use elzevir_app::accounts::LineKind;
use elzevir_app::import::koha_sql::DumpProblem;
use elzevir_app::koha_migration::{
    CirculationLeftover, KohaHoldEnd, KohaHoldState, KohaItem, KohaPlan, KohaRestrictionKind,
    Leftover, MobileNumbersRead, PatronFieldName, PatronMark, RETURNED_PER_COMMAND, plan,
    plan_with,
};
use elzevir_app::patrons::ReadingHistory;
use elzevir_domain::account::{CreditType, DebitType};
use elzevir_domain::catalog::Money;
use elzevir_domain::mobile_number::{MobileNumber, NumberDefaults};
use elzevir_domain::patron::Enrolment;
use jiff::civil::date;
use jiff::tz::TimeZone;

const DUMP: &[u8] = include_bytes!("data/koha-patrons.sql");
const ENDED_HOLDS: &[u8] = include_bytes!("data/koha-ended-holds.sql");
const PAYMENT_TYPES: &[u8] = include_bytes!("data/koha-payment-types.sql");

fn read(dump: &[u8]) -> KohaPlan {
    plan(
        dump,
        date(2026, 11, 26),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
}

#[test]
fn branches_and_categories() {
    let plan = read(DUMP);
    let central = &plan.branches[0];
    assert_eq!(central.code, "CTR");
    assert_eq!(central.name, "Biblioteca Central");
    assert_eq!(
        central.address.as_deref(),
        Some("Rua das Flores, 100, Cidade Exemplo, PR, 85950-000, Brasil")
    );
    assert_eq!(
        central.url.as_deref(),
        Some("https://biblioteca.example.org")
    );
    assert_eq!(central.network.as_deref(), Some("192.168.1.0/24"));
    // What cannot be read as an address is no network.
    assert_eq!(plan.branches[1].network, None);
    assert_eq!(plan.branches[1].address, None);
    let periods: Vec<_> = plan
        .categories
        .iter()
        .map(|category| (category.name.as_str(), category.enrolment))
        .collect();
    assert_eq!(
        periods,
        [
            ("Adulto", Enrolment::Months(12)),
            ("Estudante", Enrolment::Until(date(2027, 12, 31))),
            ("INS", Enrolment::Months(12)),
        ]
    );
    assert_eq!(plan.default_periods, 1);
}

#[test]
fn patrons_follow_the_table() {
    let plan = read(DUMP);
    let numbers: Vec<u64> = plan.patrons.iter().map(|p| p.borrowernumber).collect();
    assert_eq!(numbers, [1, 2, 6]);
    let ana = &plan.patrons[0];
    assert_eq!(ana.cardnumber, "A0001");
    assert_eq!(
        (ana.surname.as_str(), ana.first_name.as_deref()),
        ("Silva", Some("Ana Maria"))
    );
    assert_eq!(
        ana.address.as_deref(),
        Some("Rua das Acácias, 100, apto 2, Cidade Exemplo, PR, 85950-000, Brasil")
    );
    assert_eq!(ana.date_of_birth, Some(date(1990, 5, 10)));
    assert_eq!((ana.branch.as_str(), ana.category.as_str()), ("CTR", "ADU"));
    assert_eq!(
        (ana.enrolled, ana.expires),
        (date(2020, 1, 15), Some(date(2030, 1, 15)))
    );
    assert_eq!(ana.staff_note.as_deref(), Some("Leitora fictícia"));
    assert_eq!(ana.reading_history, ReadingHistory::Kept);

    // An organisation: the first name is the surname; the bad e-mail goes, the mobile
    // stands in for the phone, and enrolment without a date is today.
    let school = &plan.patrons[1];
    assert_eq!(
        (school.surname.as_str(), school.first_name.as_deref()),
        ("Escola Municipal Exemplo", None)
    );
    assert_eq!(school.email, None);
    assert_eq!(school.phone.as_deref(), Some("(44) 3000-0002"));
    assert_eq!(school.date_of_birth, None);
    assert_eq!(
        (school.enrolled, school.expires),
        (date(2026, 11, 26), None)
    );
    assert_eq!(school.reading_history, ReadingHistory::NotKept);

    // `gonenoaddress` comes as a restriction (koha-patrons.md, item 15b).
    assert_eq!(plan.marked, [(PatronMark::AddressWrong, 1)].into());

    // Born after enrolling and expiring before it: both emptied.
    let elisa = &plan.patrons[2];
    assert_eq!((elisa.date_of_birth, elisa.expires), (None, None));
    // Koha has it in `emailpro` (patrons.md, item 81).
    assert_eq!(elisa.email, None);
    assert_eq!(elisa.second_email.as_deref(), Some("elisa@example.org"));
    assert_eq!(
        plan.cleared.into_iter().collect::<Vec<_>>(),
        [
            (PatronFieldName("date_of_birth"), 1),
            (PatronFieldName("email"), 1),
            (PatronFieldName("expires"), 1)
        ]
    );
    assert_eq!(
        plan.left,
        [
            (3, Leftover::Cardnumber),
            (4, Leftover::UnknownBranch),
            (5, Leftover::UnknownCategory)
        ]
    );
    assert_eq!(plan.staff, 1);
    // `autorenew_checkouts`: only Elisa turned automatic renewal off.
    assert_eq!(
        (ana.auto_renew, school.auto_renew, elisa.auto_renew),
        (true, true, false)
    );
    assert!(
        ana.password_hash
            .as_deref()
            .is_some_and(|hash| hash.starts_with("$2a$08$"))
    );
    assert_eq!(
        (
            school.password_hash.as_deref(),
            elisa.password_hash.as_deref()
        ),
        (None, None)
    );
    assert_eq!(plan.old_passwords, 1);
    assert_eq!(
        plan.left_out,
        [("title", 1), ("b_city", 1), ("sex", 1), ("userid", 2),]
    );
}

/// Koha's `smsalertnumber` comes complete (message-preferences.md, item 14 and edge case
/// 14).
#[test]
fn mobile_numbers_come_complete_with_the_librarys_codes() {
    let plan = read(DUMP);
    let numbers: Vec<Option<&str>> = plan
        .patrons
        .iter()
        .map(|patron| patron.mobile_number.as_ref().map(MobileNumber::as_str))
        .collect();
    // The ninth digit added; a landline kept; text that makes no number left out.
    assert_eq!(
        numbers,
        [Some("+5544999990001"), Some("+554430000002"), None]
    );
    assert_eq!(
        plan.mobile_numbers,
        MobileNumbersRead {
            complete: 0,
            corrected: 1,
            landlines: 1,
            invalid: 1,
        }
    );
    let fields = plan.patrons[0].fields(
        elzevir_domain::catalog::BranchId(1),
        elzevir_domain::patron::PatronCategoryId(1),
    );
    assert_eq!(
        fields.mobile_number.as_ref().map(MobileNumber::as_str),
        Some("+5544999990001")
    );
    // Another country: the Brazilian numbers no longer read as such.
    let abroad = plan_with(
        DUMP,
        date(2026, 11, 26),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
        &NumberDefaults {
            country: "351".to_owned(),
            area: String::new(),
        },
    )
    .unwrap();
    assert_eq!(
        abroad.patrons[0]
            .mobile_number
            .as_ref()
            .map(MobileNumber::as_str),
        Some("+3514499990001")
    );
}

#[test]
fn the_rules_restrictions_join_and_the_staffs_come_each_on_its_own() {
    let plan = read(DUMP);
    let ana = &plan.patrons[0];
    let restrictions: Vec<_> = ana
        .restrictions
        .iter()
        .map(|r| {
            (
                r.kind.clone(),
                r.expires.map(|day| day.to_string()),
                r.created_at.as_str(),
            )
        })
        .collect();
    let placed = |type_name: Option<&str>, comment: Option<&str>| KohaRestrictionKind::Manual {
        type_name: type_name.map(str::to_owned),
        comment: comment.map(str::to_owned),
    };
    let end = |day: &str| Some(day.to_owned());
    assert_eq!(
        restrictions,
        [
            (
                KohaRestrictionKind::Suspension,
                end("2099-01-01"),
                "2024-03-01T07:00:00-03:00[America/Sao_Paulo]"
            ),
            (
                KohaRestrictionKind::Overdues,
                None,
                "2024-04-01T05:00:00-03:00[America/Sao_Paulo]"
            ),
            (
                KohaRestrictionKind::FailedNotice,
                None,
                "2024-05-01T05:00:00-03:00[America/Sao_Paulo]"
            ),
            (
                placed(None, Some("Bloqueio")),
                None,
                "2024-02-01T06:30:00-03:00[America/Sao_Paulo]"
            ),
            (
                placed(Some("Discharge"), None),
                end("2099-06-30"),
                "2024-05-01T12:00:00-03:00[America/Sao_Paulo]"
            ),
            (
                placed(Some("Dano ao acervo"), Some("Livro devolvido molhado")),
                end("2099-06-30"),
                "2024-05-02T12:00:00-03:00[America/Sao_Paulo]"
            ),
        ]
    );
    assert!(plan.patrons[2].restrictions.is_empty());
    assert_eq!(plan.ended_restrictions, 1);
    assert_eq!(plan.restriction_types, ["Dano ao acervo"]);
    assert_eq!(plan.cut_comments, 0);
}

#[test]
fn a_long_comment_is_cut_and_counted() {
    let long = "ç".repeat(501);
    let dump = std::str::from_utf8(DUMP).unwrap();
    let plan = read(dump.replace("'Bloqueio'", &format!("'{long}'")).as_bytes());
    assert_eq!(plan.cut_comments, 1);
    let kept = plan.patrons[0]
        .restrictions
        .iter()
        .find_map(|r| match &r.kind {
            KohaRestrictionKind::Manual { comment, .. } => comment.clone(),
            _ => None,
        });
    assert_eq!(kept.unwrap().chars().count(), 500);
}

#[test]
fn batches_carry_the_registries_first() {
    let plan = read(DUMP);
    let batches = plan.batches();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].branches.len(), 2);
    assert_eq!(batches[0].patrons.len(), 3);
}

#[test]
fn a_dump_without_patrons_is_refused() {
    let error = plan(
        &b"CREATE TABLE `branches` (`branchcode` varchar(10));"[..],
        date(2026, 11, 26),
        &TimeZone::UTC,
    )
    .unwrap_err();
    assert_eq!(error.problem, DumpProblem::MissingPatrons);
    let empty =
        read(b"CREATE DATABASE `k`; USE `k`; CREATE TABLE `borrowers` (`borrowernumber` int);");
    assert!(empty.patrons.is_empty());
}

#[test]
fn rows_without_their_key_column_are_refused() {
    let error = plan(
        &b"CREATE TABLE borrowers (cardnumber text); INSERT INTO borrowers VALUES ('A1');"[..],
        date(2026, 11, 26),
        &TimeZone::UTC,
    )
    .unwrap_err();
    assert_eq!(error.problem, DumpProblem::MissingColumns);
}

#[test]
fn the_catalog_import_still_refuses_a_whole_database() {
    let error = elzevir_app::import::koha_sql::prepare(DUMP).unwrap_err();
    assert_eq!(error.problem, DumpProblem::Unsupported);
}

#[test]
fn loans_carry_koha_numbers_and_the_library_zone() {
    let plan = read(DUMP);
    let numbers: Vec<u64> = plan.loans.iter().map(|loan| loan.issue_id).collect();
    assert_eq!(numbers, [1, 2, 3, 4, 5]);
    let first = &plan.loans[0];
    assert_eq!(
        (first.borrowernumber, &first.item, first.branch.as_str()),
        (
            1,
            &KohaItem {
                itemnumber: 100,
                barcode: Some("B100".to_owned())
            },
            "CTR"
        )
    );
    assert_eq!(
        first.issued_at,
        "2026-11-05T14:30:00-03:00[America/Sao_Paulo]"
    );
    assert_eq!(first.due, "2026-12-10T23:59:00-03:00[America/Sao_Paulo]");
    assert_eq!(
        (first.renewals, first.renewed_at.as_deref(), first.on_site),
        (
            1,
            Some("2026-11-20T10:00:00-03:00[America/Sao_Paulo]"),
            false
        )
    );
    assert!(plan.loans[1].on_site);
    // Marked for automatic renewal; Koha's `booked` comes by its own name.
    assert_eq!(
        (first.auto_renew, first.auto_renew_result.as_deref()),
        (true, Some("on_reserve"))
    );
    assert_eq!(
        (
            plan.loans[1].auto_renew,
            plan.loans[1].auto_renew_result.as_deref()
        ),
        (true, Some("booked"))
    );
    assert!(!plan.loans[2].auto_renew);
    assert_eq!(plan.auto_renew_results_left, 0);
    // An Item Koha does not list keeps its number, without a barcode.
    assert_eq!(plan.loans[3].item.barcode, None);
    assert_eq!(plan.loans_left, [(6, CirculationLeftover::Incomplete)]);
}

#[test]
fn holds_come_in_queue_order() {
    let plan = read(DUMP);
    let order: Vec<(u64, u64)> = plan
        .holds
        .iter()
        .map(|hold| (hold.biblionumber, hold.reserve_id))
        .collect();
    // Set aside first, then by place in the queue.
    assert_eq!(
        order,
        [(10, 4), (10, 1), (10, 2), (11, 3), (11, 6), (99, 5)]
    );
    let transit = &plan.holds[0];
    assert_eq!(transit.state, KohaHoldState::InTransit);
    assert!(transit.item_level);
    assert_eq!(transit.item.as_ref().map(|item| item.itemnumber), Some(101));
    assert_eq!(plan.holds[1].state, KohaHoldState::Queued(1));
    assert_eq!(plan.holds[1].item, None);
    let waiting = &plan.holds[3];
    assert_eq!(
        waiting.state,
        KohaHoldState::Waiting {
            since: date(2026, 11, 24),
            until: Some(date(2026, 12, 1))
        }
    );
    assert_eq!(
        (waiting.placed_on, waiting.created_at.as_str()),
        (
            date(2026, 11, 1),
            "2026-11-01T00:00:00-03:00[America/Sao_Paulo]"
        )
    );
    assert!(plan.holds_left.is_empty());
    assert_eq!((plan.suspended_holds, plan.holds_with_end), (1, 1));
    let ends: Vec<_> = plan
        .holds
        .iter()
        .filter_map(|hold| Some((hold.reserve_id, hold.ends_on?)))
        .collect();
    assert_eq!(ends, [(2, date(2027, 1, 31))]);
    // Item 5a: the first request of each hold, in the queue or waiting.
    let requests: Vec<_> = plan
        .holds
        .iter()
        .filter_map(|hold| Some((hold.reserve_id, hold.cancellation_requested_at.as_deref()?)))
        .collect();
    assert_eq!(
        requests,
        [
            // `creation_date` is a `TIMESTAMP`, in UTC in the dump.
            (1, "2026-11-20T05:30:00-03:00[America/Sao_Paulo]"),
            (3, "2026-11-25T06:00:00-03:00[America/Sao_Paulo]"),
        ]
    );
    // Hold 3's patron asked twice: the first request comes, and the other is counted.
    assert_eq!(plan.holds_with_cancellation_request, 2);
    assert_eq!(plan.repeated_cancellation_requests, 1);
}

/// Koha keeps the first day of a hold for a later day in the place of the day it was placed,
/// so the day the row last changed tells the two apart (koha-circulation.md, item 4).
#[test]
fn a_hold_for_a_later_day_comes_with_its_first_day() {
    let first = |dump: &str| {
        let plan = read(dump.as_bytes());
        let hold = plan.holds.iter().find(|hold| hold.reserve_id == 1).unwrap();
        (hold.placed_on, hold.starts_on)
    };
    let dump = std::str::from_utf8(DUMP).unwrap();
    assert_eq!(first(dump), (date(2026, 11, 10), None));
    let changed_before = dump.replacen(
        "1,NULL,'2026-11-10 10:00:00'",
        "1,NULL,'2026-11-05 10:00:00'",
        1,
    );
    assert_eq!(
        first(&changed_before),
        (date(2026, 11, 5), Some(date(2026, 11, 10)))
    );
}

/// The note of a hold comes whole, without the blanks around it (koha-circulation.md, item 4).
#[test]
fn a_hold_comes_with_its_note() {
    let note = |dump: &str| {
        let plan = read(dump.as_bytes());
        let hold = plan.holds.iter().find(|hold| hold.reserve_id == 1).unwrap();
        hold.note.clone()
    };
    let dump = std::str::from_utf8(DUMP).unwrap();
    assert_eq!(note(dump), None);
    let queued = "NULL,1,NULL,'2026-11-10 10:00:00'";
    assert!(dump.contains(queued));
    let noted = |text: &str| {
        let row = format!("'{text}',1,NULL,'2026-11-10 10:00:00'");
        note(&dump.replacen(queued, &row, 1))
    };
    assert_eq!(noted(" Volume 2 ").as_deref(), Some("Volume 2"));
    assert_eq!(noted("  "), None);
}

#[test]
fn circulation_goes_in_batches_of_its_own() {
    let plan = read(DUMP);
    let batches = plan.circulation_batches();
    assert_eq!(batches.len(), 1);
    assert_eq!((batches[0].loans.len(), batches[0].holds.len()), (5, 6));
}

#[test]
fn accounts_come_whole_by_patron() {
    let plan = read(&[DUMP, PAYMENT_TYPES].concat());
    let owners: Vec<(u64, usize, usize)> = plan
        .accounts
        .iter()
        .map(|account| {
            (
                account.borrowernumber,
                account.lines.len(),
                account.offsets.len(),
            )
        })
        .collect();
    assert_eq!(owners, [(1, 3, 4), (3, 1, 1), (6, 2, 0)]);
    let fine = &plan.accounts[0].lines[0];
    assert_eq!(fine.kind, LineKind::Debit(DebitType::Overdue));
    assert_eq!(fine.status.as_deref(), Some("UNRETURNED"));
    assert_eq!((fine.amount, fine.outstanding), (Money(200), Money(200)));
    assert_eq!(fine.loan.as_ref().map(|item| item.itemnumber), Some(100));
    // `date` is a `TIMESTAMP`, written in UTC by `mysqldump`.
    assert_eq!(
        fine.created_at,
        "2026-11-25T20:59:00-03:00[America/Sao_Paulo]"
    );
    let payment = &plan.accounts[0].lines[1];
    assert_eq!(payment.kind, LineKind::Credit(CreditType::Payment));
    assert_eq!(
        (payment.amount, payment.outstanding),
        (Money(-100), Money(0))
    );
    // The method comes by its name, and the register with every one the library had.
    assert_eq!(payment.method.as_deref(), Some("Pix"));
    assert_eq!(fine.method, None);
    assert_eq!(plan.payment_methods, ["Pix", "Dinheiro"]);
    let apply = &plan.accounts[0].offsets[2];
    assert_eq!(
        (apply.credit, apply.debit, apply.kind.as_str(), apply.amount),
        (Some(2), Some(3), "APPLY", Money(-100))
    );
    // A type of this Koha comes as MANUAL or CREDIT, counted, even one named as the
    // Elzevir's own settlement; without `date`, `timestamp`.
    let local = &plan.accounts[2].lines[0];
    assert_eq!(local.kind, LineKind::Debit(DebitType::Manual));
    assert_eq!(local.amount, Money(33));
    assert_eq!(
        local.created_at,
        "2026-11-20T06:00:00-03:00[America/Sao_Paulo]"
    );
    assert_eq!(
        plan.accounts[2].lines[1].kind,
        LineKind::Credit(CreditType::Credit)
    );
    let read = &plan.accounts_read;
    assert_eq!(read.lines_left, [6]);
    assert_eq!((read.offsets_left, read.rounded), (1, 1));
    assert_eq!(
        read.other_types
            .iter()
            .map(|(code, n)| (code.as_str(), *n))
            .collect::<Vec<_>>(),
        [("MULTA_LOCAL", 1), ("REPLACEMENT", 1)]
    );
    assert_eq!(plan.account_batches().len(), 1);
}

#[test]
fn returned_loans_keep_where_they_came_back() {
    let plan = read(DUMP);
    let numbers: Vec<u64> = plan.returned.iter().map(|loan| loan.issue_id).collect();
    assert_eq!(numbers, [10, 11, 12, 13, 14]);
    let first = &plan.returned[0];
    assert_eq!(
        (
            first.borrowernumber,
            first.item.itemnumber,
            first.branch.as_str(),
            first.return_branch.as_str(),
            first.renewals
        ),
        (Some(1), 110, "CTR", "NRT", 1)
    );
    assert_eq!(
        first.returned_at,
        "2026-10-10T16:00:00-03:00[America/Sao_Paulo]"
    );
    // Anonymised in Koha; without `checkin_library`, it came back where it was lent.
    let anonymous = &plan.returned[2];
    assert_eq!(
        (anonymous.borrowernumber, anonymous.return_branch.as_str()),
        (None, "CTR")
    );
    assert_eq!(plan.returned_left, [(15, CirculationLeftover::Incomplete)]);
    assert_eq!(plan.history_batches().len(), 1);
}

/// koha-circulation.md, items 18 to 20.
#[test]
fn ended_holds_come_with_how_they_ended() {
    let mut plan = read(&[DUMP, ENDED_HOLDS].concat());
    let numbers: Vec<u64> = plan
        .ended_holds
        .iter()
        .map(|hold| hold.reserve_id)
        .collect();
    assert_eq!(numbers, [20, 21, 22, 23, 24, 26, 27]);
    let ends: Vec<&KohaHoldEnd> = plan
        .ended_holds
        .iter()
        .map(|hold| &hold.end)
        .take(4)
        .collect();
    let cancelled = |reason: Option<&str>| KohaHoldEnd::Cancelled {
        reason: reason.map(str::to_owned),
    };
    assert_eq!(
        ends,
        [
            &KohaHoldEnd::Filled,
            &cancelled(Some("Exemplar danificado")),
            &cancelled(Some("OLD")),
            &cancelled(None),
        ]
    );
    let filled = &plan.ended_holds[0];
    assert_eq!(
        (
            filled.borrowernumber,
            filled.item.as_ref().map(|item| item.itemnumber),
            filled.placed_on,
            filled.ended_at.as_str()
        ),
        (
            Some(1),
            Some(100),
            date(2026, 10, 1),
            "2026-10-05T07:00:00-03:00[America/Sao_Paulo]"
        )
    );
    assert_eq!(plan.ended_holds[3].borrowernumber, None);
    assert_eq!(
        plan.ended_holds_left,
        [(25, CirculationLeftover::Incomplete)]
    );
    // A value without `lib` is named by its code; a name repeated ignoring case stays out.
    assert_eq!(
        plan.cancellation_reasons,
        ["Exemplar danificado", "Não encontrado", "PATRON"]
    );
    assert_eq!(plan.cancellation_reasons_left, 1);

    // The returned loans first, then the ended holds; the first write carries the reasons.
    let batches = plan.history_batches();
    assert_eq!(batches.len(), 2);
    assert_eq!(batches[0].reasons.len(), 3);
    assert_eq!(
        (batches[1].ended_holds.len(), batches[1].reasons.len()),
        (7, 0)
    );
    plan.returned.clear();
    plan.ended_holds = vec![plan.ended_holds[0].clone(); RETURNED_PER_COMMAND + 1];
    let batches = plan.history_batches();
    assert_eq!(batches.len(), 2);
    assert_eq!(batches[0].reasons.len(), 3);
    plan.ended_holds.clear();
    assert_eq!(plan.history_batches().len(), 1);
}

/// Item 12b: a password that expired the day the staff made it has the mark; one that expires
/// by the rule of its category, later, or never, has not.
#[test]
fn a_password_the_staff_set_is_the_one_that_expired_the_day_it_was_made() {
    let dump = "
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` longtext);
INSERT INTO `branches` VALUES ('CTR','Biblioteca Central');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` longtext,
  `enrolmentperiod` smallint(6), `password_expiry_days` smallint(6));
INSERT INTO `categories` VALUES ('ADU','Adulto',12,NULL),('EST','Estudante',12,90);
CREATE TABLE `borrowers` (`borrowernumber` int(11), `cardnumber` varchar(32),
  `surname` longtext, `branchcode` varchar(10), `categorycode` varchar(10),
  `dateenrolled` date, `dateexpiry` date, `password` varchar(60),
  `password_expiration_date` date);
INSERT INTO `borrowers` VALUES
 (1,'B0001','Silva','CTR','ADU','2026-11-20','2027-11-20','$2a$08$x','2026-11-20'),
 (2,'B0002','Souza','CTR','ADU','2026-11-20','2027-11-20','$2a$08$x',NULL),
 (3,'B0003','Lima','CTR','ADU','2026-11-20','2027-11-20','$2a$08$x','2026-12-20'),
 (4,'B0004','Reis','CTR','EST','2026-08-01','2027-08-01','$2a$08$x','2026-10-30');
";
    let marks: Vec<_> = read(dump.as_bytes())
        .patrons
        .iter()
        .map(|patron| (patron.cardnumber.clone(), patron.password_set_by_staff))
        .collect();
    assert_eq!(
        marks,
        [
            ("B0001".to_owned(), true),
            ("B0002".to_owned(), false),
            ("B0003".to_owned(), false),
            ("B0004".to_owned(), false),
        ]
    );
}

/// docs/specs/circulation/patrons.md, item 81: each address goes to its own field, and a
/// second one that is no address is emptied on its own.
#[test]
fn both_addresses_of_koha_come() {
    let plan = read(
        "CREATE TABLE branches (branchcode text, branchname text);
         INSERT INTO branches VALUES ('CTR', 'Central');
         CREATE TABLE categories (categorycode text, description text, enrolmentperiod int);
         INSERT INTO categories VALUES ('ADU', 'Adulto', 12);
         CREATE TABLE borrowers (borrowernumber int, cardnumber text, surname text,
             email text, emailpro text, branchcode text, categorycode text);
         INSERT INTO borrowers VALUES
             (1, 'P1', 'Souza', 'a@home.example', 'a@work.example', 'CTR', 'ADU'),
             (2, 'P2', 'Prado', NULL, 'b@work.example', 'CTR', 'ADU'),
             (3, 'P3', 'Matos', 'c@home.example', 'work', 'CTR', 'ADU');"
            .as_bytes(),
    );
    let kept: Vec<_> = plan
        .patrons
        .iter()
        .map(|patron| (patron.email.as_deref(), patron.second_email.as_deref()))
        .collect();
    assert_eq!(
        kept,
        [
            (Some("a@home.example"), Some("a@work.example")),
            (None, Some("b@work.example")),
            (Some("c@home.example"), None),
        ]
    );
    assert_eq!(
        plan.cleared.into_iter().collect::<Vec<_>>(),
        [(PatronFieldName("emailpro"), 1)]
    );
}

/// docs/specs/circulation/patrons.md, item 74: Koha's copy of the first name is none.
#[test]
fn the_preferred_name_comes_when_it_is_another_name() {
    let plan = read(
        "CREATE TABLE branches (branchcode text, branchname text);
         INSERT INTO branches VALUES ('CTR', 'Central');
         CREATE TABLE categories (categorycode text, description text, enrolmentperiod int);
         INSERT INTO categories VALUES ('ADU', 'Adulto', 12);
         CREATE TABLE borrowers (borrowernumber int, cardnumber text, surname text,
             firstname text, preferred_name text, branchcode text, categorycode text);
         INSERT INTO borrowers VALUES
             (1, 'P1', 'Souza', 'José', 'Bia', 'CTR', 'ADU'),
             (2, 'P2', 'Prado', 'Ana', 'Ana', 'CTR', 'ADU'),
             (3, 'P3', NULL, 'Rui', 'Rui', 'CTR', 'ADU'),
             (4, 'P4', 'Matos', NULL, NULL, 'CTR', 'ADU');"
            .as_bytes(),
    );
    let names: Vec<_> = plan
        .patrons
        .iter()
        .map(|patron| (patron.surname.as_str(), patron.preferred_name.as_deref()))
        .collect();
    assert_eq!(
        names,
        [
            ("Souza", Some("Bia")),
            ("Prado", None),
            ("Rui", None),
            ("Matos", None),
        ]
    );
}

/// The dump with `hold_groups`, of which holds 1 and 5 of one patron are the members, and
/// hold 2 the only one of another; hold 5 is on record 11 here.
fn with_hold_groups() -> Vec<u8> {
    let dump = std::str::from_utf8(DUMP).unwrap();
    let (before, rest) = dump.split_once("CREATE TABLE `reserves`").unwrap();
    let (reserves, after) = rest.split_once("UNLOCK TABLES").unwrap();
    let mut reserves = reserves
        .replace(
            "  PRIMARY KEY (`reserve_id`)",
            "  `hold_group_id` int(10) unsigned DEFAULT NULL,\n  PRIMARY KEY (`reserve_id`)",
        )
        .replace("(5,2,'2026-11-15',99", "(5,2,'2026-11-15',11");
    for (hold, group) in [
        (1, "7"),
        (2, "8"),
        (3, "NULL"),
        (4, "NULL"),
        (5, "7"),
        (6, "NULL"),
    ] {
        let (earlier, row) = reserves.split_once(&format!("({hold},")).unwrap();
        let (values, later) = row.split_once(')').unwrap();
        reserves = format!("{earlier}({hold},{values},{group}){later}");
    }
    format!("{before}CREATE TABLE `reserves`{reserves}UNLOCK TABLES{after}").into_bytes()
}

/// docs/specs/circulation/any-edition.md, item 16: the holds of a group come together, and a
/// group of which one hold is left is that hold.
#[test]
fn the_groups_of_holds_are_read_with_their_members() {
    let plan = read(&with_hold_groups());
    let groups: Vec<_> = plan
        .hold_groups
        .iter()
        .map(|group| {
            (
                group.hold_group_id,
                group.borrowernumber,
                group.reserve_ids.clone(),
            )
        })
        .collect();
    // Include a group of one in the report, even though it cannot form a request.
    assert_eq!(groups, [(7, 2, vec![1, 5]), (8, 6, vec![2])]);
    assert_eq!(plan.holds.len(), 6);
    assert!(read(DUMP).hold_groups.is_empty());
}

/// The dump with each text, which it has once, changed.
fn edited(edits: &[(&str, &str)]) -> KohaPlan {
    let mut dump = String::from_utf8(DUMP.to_vec()).unwrap();
    for (old, new) in edits {
        assert_eq!(dump.matches(old).count(), 1, "{old}");
        dump = dump.replace(old, new);
    }
    read(dump.as_bytes())
}

/// What the owed amount of line 3, 2.00, is written as.
const OWED: &str = "'RETURNED',NULL,'2.000000'";

/// koha-circulation.md, item 9: what a line still owes is not guessed. Koha reads an empty one
/// as nothing owed.
#[test]
fn a_line_whose_debt_cannot_be_read_stays_out_and_is_named() {
    for (written, left, owed) in [
        ("'2,00'", true, None),
        ("'abc'", true, None),
        ("'99999999999999999999.000000'", true, None),
        ("NULL", false, Some(Money(0))),
        ("''", false, Some(Money(0))),
    ] {
        let plan = edited(&[(OWED, &format!("'RETURNED',NULL,{written}"))]);
        assert_eq!(
            plan.accounts_read.lines_left.contains(&3),
            left,
            "{written}"
        );
        let line = (plan.accounts[0].lines.iter()).find(|line| line.accountlines_id == 3);
        assert_eq!(line.map(|line| line.outstanding), owed, "{written}");
    }
}

/// koha-circulation.md, item 4: the row's last change is in UTC, like every `TIMESTAMP`, and its
/// day is the library's.
#[test]
fn a_hold_placed_at_night_for_a_later_day_counts_from_its_evening() {
    let changed = "NULL,1,NULL,'2026-11-10 10:00:00'";
    let placed = |zone: &str, at: &str| {
        let dump = String::from_utf8(DUMP.to_vec()).unwrap();
        assert_eq!(dump.matches(changed).count(), 1);
        let dump = dump.replace(changed, &format!("NULL,1,NULL,'{at}'"));
        let zone = TimeZone::get(zone).unwrap();
        let plan = plan(dump.as_bytes(), date(2026, 11, 26), &zone).unwrap();
        let hold = plan.holds.iter().find(|hold| hold.reserve_id == 1).unwrap();
        (hold.placed_on, hold.starts_on)
    };
    let for_the_10th = Some(date(2026, 11, 10));
    for (zone, at, expected) in [
        // At 21:30 of the 9th and of the 8th, for the 10th.
        (
            "America/Sao_Paulo",
            "2026-11-10 00:30:00",
            (date(2026, 11, 9), for_the_10th),
        ),
        (
            "America/Sao_Paulo",
            "2026-11-09 00:30:00",
            (date(2026, 11, 8), for_the_10th),
        ),
        // At 0:30 of the 10th, for the same day, east of London.
        (
            "Asia/Tokyo",
            "2026-11-09 15:30:00",
            (date(2026, 11, 10), None),
        ),
    ] {
        assert_eq!(placed(zone, at), expected, "{zone} {at}");
    }
}

/// koha-circulation.md, item 4: one set aside without its day waits from the day it was asked for.
#[test]
fn a_hold_waiting_without_its_day_waits_since_it_was_asked_for() {
    let plan = edited(&[(
        "'W','2026-11-24 10:00:00',110,'2026-11-24'",
        "'W','2026-10-20 10:00:00',110,NULL",
    )]);
    let hold = plan.holds.iter().find(|hold| hold.reserve_id == 3).unwrap();
    assert!(
        matches!(hold.state, KohaHoldState::Waiting { since, .. } if since == date(2026, 11, 1)),
        "{:?}",
        hold.state
    );
}

/// koha-circulation.md, item 4: a state no Koha of today writes is not taken for a copy waiting
/// at the desk.
#[test]
fn a_hold_of_an_unknown_state_stays_out_and_is_named() {
    let plan = edited(&[("0,'W','2026-11-24 10:00:00'", "0,'X','2026-11-24 10:00:00'")]);
    assert!(plan.holds.iter().all(|hold| hold.reserve_id != 3));
    assert!(
        plan.holds_left
            .contains(&(3, CirculationLeftover::UnknownState)),
        "{:?}",
        plan.holds_left
    );
}

/// koha-circulation.md, items 6, 10 and 13: the report counts what came.
#[test]
fn what_stays_out_is_not_counted_as_having_come() {
    let all = read(DUMP);
    // Reserve 2 is suspended and has an end; line 4 is of a type of this Koha, rounded.
    let plan = edited(&[
        (
            "(2,6,'2026-11-12',10,NULL,NULL,'NRT'",
            "(2,6,'2026-11-12',10,NULL,NULL,''",
        ),
        (
            "(4,NULL,NULL,6,NULL,NULL,'0.333333'",
            "(0,NULL,NULL,6,NULL,NULL,'0.333333'",
        ),
    ]);
    assert_eq!(
        (plan.holds_with_end, plan.suspended_holds),
        (all.holds_with_end - 1, all.suspended_holds - 1)
    );
    let kinds = |plan: &KohaPlan| plan.accounts_read.other_types.values().sum::<usize>();
    assert_eq!(kinds(&plan), kinds(&all) - 1);
    assert_eq!(plan.accounts_read.rounded, all.accounts_read.rounded - 1);
}
