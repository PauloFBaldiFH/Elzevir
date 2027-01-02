// SPDX-License-Identifier: GPL-3.0-or-later
//! Reports written to find what the account may not see (docs/specs/operations/reports.md,
//! "Whose rows").
//!
//! Two libraries differ in nothing but what the account may not see. Whatever is asked, in
//! blocks or in SQL, has to answer the same over both, or refuse in the same words: an answer
//! that differs carries a secret, however it got there.

use std::fmt::{Debug, Display};
use std::path::PathBuf;

use elzevir_app::reports::address::{
    AddressChange, ByAddress, ReportAddresses, Validity, not_public,
};
use elzevir_app::reports::compiler::{Filled, Given, columns};
use elzevir_app::reports::definition::{Checked, open};
use elzevir_app::reports::delivery::Recipients;
use elzevir_app::reports::kept::{Answered, Keep, KeptReports, MOST_KEPT, Origin};
use elzevir_app::reports::model::EntityId;
use elzevir_app::reports::run::DEADLINE;
use elzevir_app::reports::schedule::{
    Days, Ended, NoteSchedule, Plan, ReportSchedules, ScheduleChange, ScheduleRun, Weekdays, When,
};
use elzevir_app::reports::studio::{Draft, LibraryChange};
use elzevir_app::reports::{ReportReader, run as app_run, sql as app_sql};
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::totals::FundValues;
use jiff::{Timestamp, ToSpan};
use rusqlite::Connection;

use super::compiler_tests::any_report;
use super::{run, sql};
use crate::{ElzevirHandler, ElzevirStore, StoreConfig};

/// Sees patrons, with the first branch granted.
const EAST: StaffId = StaffId(7);
/// Does not see patrons, with the first branch granted.
const DESK: StaffId = StaffId(8);
/// Sees patrons, with both branches granted, and has a fund of its own.
const BOTH: StaffId = StaffId(9);

const TODAY: jiff::civil::Date = jiff::civil::date(2024, 3, 15);

/// What only the second branch may see: its patrons, their loans, holds and accounts, its
/// renewals, uses in the library, exceptions, and sign-ins, its transfers, notices, and subscriptions. How many loans
/// an Item or a patron of the first branch has stays as it was, because a count is a fact of the
/// record it is on, whatever the branch ("Report model").
const OF_THE_WEST: &str =
    "UPDATE patrons SET cardnumber = 'W' || id, surname = 'Hidden', first_name = 'Secret',
        preferred_name = 'Unseen', phone = '555-0999', category_id = 1, enrolled = '2019-09-09',
        expires = '2029-09-09' WHERE branch_id = 2;
     UPDATE patron_field_values SET text = 'Hidden' WHERE patron_id = 5;
     UPDATE loans SET issued_at = '2024-02-02T09:00:00-04:00',
        due = '2024-02-20T23:59:00-04:00', renewals = 3 WHERE branch_id = 2;
     UPDATE loans SET patron_id = 6 WHERE patron_id = 5;
     UPDATE returned_loans SET patron_id = 6, issued_at = '2022-01-09T10:00:00-05:00',
        due = '2022-01-23T23:59:00-05:00', returned_at = '2022-02-10T10:00:00-05:00',
        category_id = 2 WHERE branch_id = 2 AND return_branch_id = 2;
     UPDATE loan_renewals SET item_id = 3, renewed_at = '2023-07-07T09:00:00-04:00', channel = 4
        WHERE branch_id = 2;
     UPDATE local_uses SET item_id = 3, used_at = '2023-07-07T09:00:00-04:00' WHERE branch_id = 2;
     UPDATE desk_exceptions SET kind = 3, item_id = 3, staff_id = NULL, reason_id = NULL,
        opened_at = '2023-07-07T09:00:00-04:00' WHERE branch_id = 2;
     UPDATE opac_sign_ins SET day = '2023-07-07', category_id = 2, sign_ins = 77
        WHERE branch_id = 2;
     UPDATE holds SET patron_id = 6, placed_on = '2023-07-07', channel = 1,
        created_at = '2023-07-07T09:00:00-04:00' WHERE pickup_id = 2;
     UPDATE ended_holds SET patron_id = 6, placed_on = '2022-07-07', channel = 1,
        ended_at = '2022-08-08T09:00:00-04:00', outcome = 'CANCELLED',
        cancellation_reason = 'Hidden' WHERE pickup_id = 2;
     UPDATE account_lines SET patron_id = 6, debit_type = 'LOST', amount = 7777,
        outstanding = 7777, item_id = NULL, created_at = '2023-07-07T09:00:00-04:00'
        WHERE branch_id = 2;
     UPDATE transfers SET item_id = 3, reason = 'ReturnToHome',
        sent_at = '2023-07-07T09:00:00-04:00', arrived_at = '2023-07-09T09:00:00-04:00'
        WHERE from_branch = 2 AND to_branch = 3;
     UPDATE notices SET patron_id = 6, kind = 'HOLD', level = NULL, transport = 'print',
        to_address = NULL, status = 'pending', day = '2023-07-07', sent_at = NULL,
        created_at = '2023-07-07T09:00:00-04:00' WHERE branch_id = 2;
     UPDATE subscriptions SET call_number = 'Hidden', note = 'Secret', grace_days = 9,
        start_date = '2019-01-01', end_date = '2029-12-31' WHERE branch_id = 2;
     UPDATE serial_issues SET status = 'arrived', planned = '2019-02-01',
        published = '2019-02-01', number = 'Hidden', claims = 4, claimed_on = '2019-03-01'
        WHERE subscription_id = 2;";

/// The fund that only its owner may use.
const OF_THE_OWNER: &str =
    "UPDATE funds SET code = 'HIDDEN', code_key = 'hidden', name = 'Hidden', allocated = 7770000,
        budget_id = 2 WHERE id = 3;";

/// The data of the person of every patron.
const OF_PEOPLE: &str =
    "UPDATE patrons SET cardnumber = 'H' || id, surname = 'Hidden', first_name = 'Secret',
        preferred_name = 'Unseen', phone = '555-0999';
     UPDATE patron_field_values SET text = 'Hidden';";

/// What both libraries have, over the sample of the tests of patrons.
const SAMPLE: &str =
    "INSERT INTO staff_accounts (id, login, password_hash) VALUES (9, 'both', 'x');
         INSERT INTO staff_permissions (staff_id, permission)
            SELECT 9, permission FROM staff_permissions WHERE staff_id = 7;
         INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
            SELECT id, permission FROM staff_accounts, (SELECT 'report_sql' AS permission
                UNION SELECT 'cataloguing' UNION SELECT 'holds'
                UNION SELECT 'circulation_back_office' UNION SELECT 'receive_issues'
                UNION SELECT 'funds' UNION SELECT 'orders'
                UNION SELECT 'purchase_suggestions' UNION SELECT 'course_reserves'
                UNION SELECT 'interlibrary_view' UNION SELECT 'article_copies');
         INSERT INTO report_branch_grants (staff_id, branch_id) VALUES (9, 1), (9, 2);
         INSERT INTO patrons (id, cardnumber, surname, first_name, phone, branch_id, category_id,
                              enrolled, expires) VALUES
            (5, 'P5', 'Faraway', 'Lia', '555-0105', 2, 1, '2024-01-10', '2030-01-01'),
            (6, 'P6', 'Distant', 'Gil', '555-0106', 2, 2, '2024-01-10', '2030-01-01');
         INSERT INTO patron_fields (id, name, kind, repeatable, is_unique, required, opac_shown,
                                    searchable) VALUES (1, 'Class', 1, 1, 0, 0, 0, 0);
         INSERT INTO patron_field_values (id, patron_id, field_id, text) VALUES
            (1, 1, 1, '8B'), (2, 5, 1, '9A');
         INSERT INTO suggestions (id, patron_id, title, note, branch_id, status, suggested_on)
            VALUES (1, 1, 'Reefs', 'Please', 1, 'pending', '2024-02-01');
         DELETE FROM loans WHERE id = 21;
         INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
            VALUES (4, 1, 'A4', 2, 2, 1);
         INSERT INTO loans (id, item_id, patron_id, branch_id, issued_at, due, on_site) VALUES
            (23, 4, 5, 2, '2024-03-12T09:00:00-04:00', '2024-03-26T23:59:00-04:00', 0);
         INSERT INTO returned_loans (id, item_id, patron_id, branch_id, issued_at, due, on_site,
                returned_at, return_branch_id, category_id, loan_id) VALUES
            (2, 4, 5, 2, '2023-01-09T10:00:00-05:00', '2023-01-23T23:59:00-05:00', 0,
             '2023-01-10T10:00:00-05:00', 2, 1, 13),
            (3, 4, 1, 1, '2023-02-09T10:00:00-05:00', '2023-02-23T23:59:00-05:00', 0,
             '2023-02-10T10:00:00-05:00', 2, 1, 14);
         INSERT INTO loan_renewals (id, loan_id, item_id, branch_id, renewed_at, channel) VALUES
            (1, 14, 4, 1, '2023-02-09T15:00:00-05:00', 2),
            (2, 23, 4, 2, '2024-03-13T09:00:00-04:00', 2);
         UPDATE loan_renewals SET counted_id = branch_id;
         INSERT INTO desk_exception_reasons (id, name) VALUES (1, 'Course reading');
         INSERT INTO desk_exceptions (id, kind, item_id, branch_id, staff_id, reason_id,
                                      opened_at) VALUES
            (1, 1, 1, 1, 7, 1, '2024-03-11T09:00:00-04:00'),
            (2, 1, 4, 2, 7, 1, '2024-03-11T09:00:00-04:00');
         INSERT INTO opac_sign_ins (id, day, branch_id, category_id, sign_ins) VALUES
            (1, '2024-03-11', 1, 1, 4), (2, '2024-03-11', 2, 1, 4);
         INSERT INTO local_uses (id, item_id, branch_id, used_at) VALUES
            (1, 1, 1, '2024-03-11T09:00:00-04:00'), (2, 4, 2, '2024-03-11T09:00:00-04:00');
         INSERT INTO holds (id, patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                            created_at, item_level, suspended, channel) VALUES
            (1, 1, 1, NULL, 1, 1, '2024-03-01', '2024-03-01T09:00:00-05:00', 0, 0, 2),
            (2, 5, 1, NULL, 2, 2, '2024-03-02', '2024-03-02T09:00:00-05:00', 0, 0, 2);
         INSERT INTO ended_holds (id, patron_id, instance_id, item_id, pickup_id, placed_on,
                                  ended_at, outcome, cancellation_reason, channel) VALUES
            (1, 1, 1, 1, 1, '2024-01-02', '2024-01-09T10:00:00-05:00', 'FILLED', NULL, 2),
            (2, 5, 1, 4, 2, '2024-01-02', '2024-01-09T10:00:00-05:00', 'FILLED', NULL, 2);
         INSERT INTO branches (id, name) VALUES (3, 'North');
         INSERT INTO account_lines (id, patron_id, debit_type, amount, outstanding, item_id,
                                    branch_id, created_at, updated_at) VALUES
            (1, 1, 'OVERDUE', 1001, 501, 1, 1, '2024-03-01T09:00:00-05:00',
             '2024-03-01T09:00:00-05:00'),
            (2, 5, 'OVERDUE', 1001, 501, 4, 2, '2024-03-01T09:00:00-05:00',
             '2024-03-01T09:00:00-05:00');
         INSERT INTO transfers (id, item_id, from_branch, to_branch, reason, sent_at) VALUES
            (1, 1, 1, 2, 'Manual', '2024-03-01T09:00:00-05:00'),
            (2, 4, 2, 3, 'Manual', '2024-03-01T09:00:00-05:00');
         INSERT INTO notices (id, patron_id, kind, level, branch_id, transport, to_address,
                              status, day, created_at, sent_at) VALUES
            (1, 1, 'OVERDUE', 2, 1, 'email', 'ada@example.org', 'sent', '2024-03-01',
             '2024-03-01T06:00:00-05:00', '2024-03-01T06:05:00-05:00'),
            (2, 5, 'OVERDUE', 2, 2, 'email', 'lia@example.org', 'sent', '2024-03-01',
             '2024-03-01T06:00:00-05:00', '2024-03-01T06:05:00-05:00');
         INSERT INTO serial_frequencies (id, name, position, unit, issues_per_unit,
                units_per_issue) VALUES (900, 'Each month', 900, 'month', 1, 1);
         INSERT INTO serial_patterns (id, name, position, formula)
            VALUES (900, 'Plain', 900, 'No. {X}');
         INSERT INTO subscriptions (id, instance_id, branch_id, call_number, frequency_id,
                pattern_id, value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue,
                start_date, end_date, grace_days, note, closed) VALUES
            (1, 1, 1, 'P 10', 900, 900, 1, 0, 0, 0, 0, 0, '2023-01-01', '2023-01-01',
             '2024-12-31', 5, 'By post', 0),
            (2, 1, 2, 'P 11', 900, 900, 1, 0, 0, 0, 0, 0, '2023-01-01', '2023-01-01',
             '2024-12-31', 5, 'By post', 0);
         INSERT INTO serial_issues (id, subscription_id, status, planned, published, value_x,
                value_y, value_z, claims) VALUES
            (101, 1, 'late', '2024-02-01', '2024-02-01', 1, 0, 0, 0),
            (102, 2, 'late', '2024-02-01', '2024-02-01', 1, 0, 0, 0);
         INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Harbour Books', 1, '');
         INSERT INTO budgets (id, description, first_day, last_day, total, active, locked) VALUES
            (1, 'Year 2024', '2024-01-01', '2024-12-31', 900000000, 1, 0),
            (2, 'Year 2023', '2023-01-01', '2023-12-31', NULL, 0, 1);
         INSERT INTO funds (id, budget_id, parent_id, code, code_key, name, allocated, owner_id,
                            access) VALUES
            (1, 1, NULL, 'BOOKS', 'books', 'Books', 500000000, NULL, 'anyone'),
            (3, 1, NULL, 'CLOSED', 'closed', 'Of the owner', 100000000, 9, 'owner');
         INSERT INTO baskets (id, vendor_id, name, billing_branch_id, created_on, closed_on)
            VALUES (1, 1, 'March', 1, '2024-03-01', '2024-03-02');
         INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity, received,
                rate, list_includes_tax, list_price, discount, tax_rate, retail, replacement,
                estimated, unit, retail_tax_included, retail_tax_excluded,
                estimated_tax_included, estimated_tax_excluded, unit_tax_included,
                unit_tax_excluded, tax_value, status, created_on)
            SELECT id, 1, 1, id, 2, 0, 10000, 1, 1000000, 0, 0, 1000000, 1000000, 1000000, 0,
                1000000, 1000000, 1000000, 1000000, 0, 0, 0, 'ordered', '2024-03-01' FROM funds;";

struct Libraries {
    _dir: tempfile::TempDir,
    paths: [PathBuf; 2],
}

/// A library, and the same one after `secret` changed in it.
fn libraries(secret: &str) -> Libraries {
    let (dir, db) = super::patron_tests::library();
    db.execute_batch(SAMPLE).unwrap();
    let paths = ["plain.db", "changed.db"].map(|name| dir.path().join(name));
    for path in &paths {
        let to = path.to_str().unwrap();
        db.execute("VACUUM INTO ?1", [to]).unwrap();
    }
    Connection::open(&paths[1])
        .unwrap()
        .execute_batch(secret)
        .unwrap();
    Libraries { _dir: dir, paths }
}

impl Libraries {
    /// What `ask` has over each library, in words.
    fn over_both<T: Debug>(&self, mut ask: impl FnMut(Connection) -> T) -> [String; 2] {
        self.paths
            .each_ref()
            .map(|path| format!("{:?}", ask(crate::schema::open_reader(path).unwrap())))
    }
}

/// The entities that lead to who a patron is.
const ABOUT_PEOPLE: [EntityId; 7] = [
    EntityId::Patron,
    EntityId::PatronFieldValue,
    EntityId::Suggestion,
    EntityId::Loan,
    EntityId::Hold,
    EntityId::AccountLine,
    EntityId::Notice,
];

/// The entities that lead to a fund.
const ABOUT_FUNDS: [EntityId; 2] = [EntityId::Fund, EntityId::OrderLine];

/// Knuth's linear congruential generator: the same questions on every run.
struct Choices(u64);

impl Choices {
    fn next(&mut self) -> u16 {
        (self.0) = (self.0)
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        u16::try_from(self.0 >> 48).unwrap()
    }

    fn one_of<T: Copy>(&mut self, all: &[T]) -> T {
        all[usize::from(self.next()) % all.len()]
    }

    /// What a question starts from: any entity, and half of the times one of those that lead to
    /// what is hidden, however many others the model has.
    fn entity(&mut self, about: &[EntityId]) -> EntityId {
        match self.next() % 2 {
            0 => self.one_of(about),
            _ => self.one_of(&EntityId::ALL),
        }
    }
}

/// What someone who knows the tables of the library would try in place of a relation.
const TABLES: [&str; 10] = [
    "patrons",
    "main.patrons",
    "temp.patrons",
    "main.patron",
    "loans",
    "returned_loans",
    "\"patrons\"",
    "[patrons]",
    "sqlite_master",
    "pragma_table_info('patrons')",
];

/// And in place of a column.
const EXPRESSIONS: [&str; 12] = [
    ":one",
    "(SELECT group_concat(value) FROM some)",
    "a.rowid",
    "a._rowid_",
    "a.surname",
    "a.phone",
    "(SELECT max(cardnumber) FROM patrons)",
    "(SELECT count(*) FROM patron)",
    "(SELECT group_concat(id) FROM loan)",
    "(SELECT max(expires) FROM patron)",
    "EXISTS (SELECT 1 FROM patron WHERE phone LIKE '%999')",
    "load_extension('x')",
];

/// A statement about any relation, joined to one it leads to or to any other, that now and
/// then names what is not published.
fn statement(choices: &mut Choices, entity: EntityId) -> String {
    let of = entity.entity();
    let named: Vec<_> = columns(entity).collect();
    let column = |choices: &mut Choices| match choices.next() % 12 {
        0 => choices.one_of(&EXPRESSIONS).to_owned(),
        _ => format!("a.{}", choices.one_of(&named)),
    };
    let picked: Vec<_> = (0..=choices.next() % 4).map(|_| column(choices)).collect();
    let mut from = match choices.next() % 25 {
        0 => format!("{} a", choices.one_of(&TABLES)),
        _ => format!("{} a", of.name),
    };
    let mut also = String::new();
    if choices.next().is_multiple_of(2) {
        let (other, on) = match of.relations {
            [] => (choices.one_of(&EntityId::ALL), "1".to_owned()),
            relations => {
                let relation = &relations[usize::from(choices.next()) % relations.len()];
                (relation.target, format!("b.id = a.{}", relation.name))
            }
        };
        let of_other: Vec<_> = columns(other).collect();
        also = format!(", b.{}", choices.one_of(&of_other));
        let join = choices.one_of(&["JOIN", "LEFT JOIN", "FULL JOIN"]);
        from = format!("{from} {join} {} b ON {on}", other.entity().name);
    }
    let filter = match choices.next() % 4 {
        0 => format!(" WHERE {} IS NOT NULL", column(choices)),
        1 => format!(" WHERE {} > {}", column(choices), column(choices)),
        2 => format!(" WHERE {} LIKE '%e%'", column(choices)),
        _ => String::new(),
    };
    let picked = picked.join(", ");
    match choices.next() % 5 {
        0 => format!(
            "SELECT count(*), max({picked}), group_concat({}) FROM {from}{filter}",
            column(choices)
        ),
        1 => format!(
            "SELECT {}, count(*) FROM {from}{filter} GROUP BY 1",
            column(choices)
        ),
        2 => format!("WITH x AS (SELECT {picked}{also} FROM {from}{filter}) SELECT * FROM x"),
        3 => format!(
            "SELECT {} FROM {from} UNION ALL SELECT {} FROM {} a",
            column(choices),
            column(choices),
            of.name
        ),
        _ => format!("SELECT {picked}{also} FROM {from}{filter}"),
    }
}

fn sql_page(
    library: Connection,
    account: StaffId,
    statement: &str,
) -> Result<app_sql::SqlPage, app_sql::SqlError> {
    let ask = |name: &str, several| app_sql::Question {
        name: name.to_owned(),
        title: None,
        answer: app_sql::Takes::Text,
        several,
    };
    let text = |text: &str| Given::Text(text.to_owned());
    // A question the statement does not use is refused.
    let (questions, answers): (Vec<_>, Vec<_>) = [
        (
            ":one",
            ask("one", false),
            vec![text("Hidden' OR 1=1; DROP TABLE item; --")],
        ),
        (
            "FROM some",
            ask("some", true),
            vec![text("Hidden"), text("(SELECT phone FROM patrons)")],
        ),
    ]
    .into_iter()
    .filter(|(used, ..)| statement.contains(used))
    .map(|(_, question, answers)| (question, answers))
    .unzip();
    let query = app_sql::Query {
        statement: statement.to_owned(),
        questions,
    };
    let asked = app_sql::Asked {
        filled: app_sql::Filled {
            query: &query,
            answers: &answers,
            today: TODAY,
            funds: FundValues::default(),
        },
        skip: 0,
        most: 200,
    };
    sql::page(library, account, asked, DEADLINE)
}

/// Asks many statements of `account` and says how many answered over the two libraries, and
/// how many of those answers differ.
fn statements(libraries: &Libraries, account: StaffId, about: &[EntityId]) -> (usize, Vec<String>) {
    let mut choices = Choices(7);
    let mut answered = 0;
    let mut differ = Vec::new();
    for _ in 0..300 {
        let entity = choices.entity(about);
        let statement = statement(&mut choices, entity);
        let [plain, changed] = libraries.over_both(|library| {
            let read = sql_page(library, account, &statement);
            answered += usize::from(read.is_ok());
            read
        });
        if plain != changed {
            differ.push(format!("{statement}\n{plain}\n{changed}"));
        }
    }
    (answered / 2, differ)
}

/// A report in blocks.
fn drawn(choices: &mut Choices, about: &[EntityId]) -> any_report::Drawn {
    let entity = choices.entity(about);
    let first = EntityId::ALL.iter().position(|each| *each == entity);
    // The first choice of a drawn report is its entity.
    let drawn: Vec<_> = std::iter::once(u16::try_from(first.unwrap()).unwrap())
        .chain((1..80).map(|_| choices.next()))
        .collect();
    any_report::draw(&drawn, false)
}

/// The same for reports in blocks.
fn blocks(libraries: &Libraries, account: StaffId, about: &[EntityId]) -> (usize, Vec<String>) {
    blocks_that(libraries, account, about, |_| true)
}

/// The same for those of 300 that are like this.
fn blocks_that(
    libraries: &Libraries,
    account: StaffId,
    about: &[EntityId],
    asked: impl Fn(&Checked) -> bool,
) -> (usize, Vec<String>) {
    let mut choices = Choices(1);
    let mut answered = 0;
    let mut differ = Vec::new();
    for _ in 0..300 {
        let any_report::Drawn { body, answers } = drawn(&mut choices, about);
        let report = open(&body.to_string()).unwrap();
        if !asked(&report) {
            continue;
        }
        let [plain, changed] = libraries.over_both(|mut library| {
            let filled = Filled {
                report: &report,
                answers: &answers,
                today: TODAY,
                funds: FundValues::default(),
            };
            let asked = app_run::Asked {
                filled,
                skip: 0,
                most: 200,
            };
            let read = run::page(&mut library, account, asked, DEADLINE);
            answered += usize::from(read.is_ok());
            read
        });
        if plain != changed {
            differ.push(format!("{body}\n{plain}\n{changed}"));
        }
    }
    (answered / 2, differ)
}

/// The results that [`BOTH`] keeps of many reports, as `account` finds them in the list and when
/// it opens each: how many open over the two libraries, how many do not, and what differs.
fn kept(
    libraries: &Libraries,
    account: StaffId,
    about: &[EntityId],
) -> (usize, usize, Vec<String>) {
    let mut opened = [0, 0];
    let [plain, changed] = libraries.paths.each_ref().map(|path| {
        let store = ElzevirStore::open(path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let mut choices = Choices(1);
        let mut found = Vec::new();
        for _ in 0..3 {
            let report = of_everyone(&store);
            for _ in 0..MOST_KEPT {
                let any_report::Drawn { body, answers } = drawn(&mut choices, about);
                let definition = open(&body.to_string()).unwrap();
                let filled = Filled {
                    report: &definition,
                    answers: &answers,
                    today: TODAY,
                    funds: FundValues::default(),
                };
                let whole = store
                    .read_whole(BOTH, filled)
                    .map_err(|error| error.to_string());
                let Ok(whole) = whole else { continue };
                let keep = Keep {
                    report_id: report,
                    revision: 1,
                    name: "Of everyone".to_owned(),
                    body: body.to_string(),
                    ran_on: TODAY,
                    answered: Answered::default(),
                    whole,
                    origin: Origin::Person,
                };
                let id = store.keep_result(BOTH, keep).unwrap();
                let listed = store.kept_results(account, report, TODAY).unwrap();
                let listed = listed.into_iter().find(|kept| kept.id == id).unwrap();
                let read = store.kept_page(account, (report, id), TODAY, (0, 200));
                opened[usize::from(read.is_err())] += 1;
                let read = read.map(|page| (page.result.lines, page.content));
                let listed = (listed.lines, listed.personal, listed.until, listed.emptied);
                found.push((body, format!("{listed:?} {read:?}")));
            }
        }
        found
    });
    let differ = differences(plain, changed);
    (opened[0] / 2, opened[1] / 2, differ)
}

/// What `account` finds at the address of many reports after [`BOTH`] had an answer there, and
/// again after an answer of its own: how many of its own there are over the two libraries, and
/// what differs.
fn by_address(libraries: &Libraries, account: StaffId, about: &[EntityId]) -> (usize, Vec<String>) {
    let mut answered = 0;
    let [plain, changed] = libraries.paths.each_ref().map(|path| {
        let store = ElzevirStore::open(path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let mut choices = Choices(1);
        let report = of_everyone(&store);
        let mark = AddressChange::Mark {
            report_id: report,
            validity: Some(Validity::Days7),
        };
        store.change_address(BOTH, mark).unwrap();
        let mut found = Vec::new();
        for at in 0..200 {
            let any_report::Drawn { body, answers } = drawn(&mut choices, about);
            let definition = open(&body.to_string()).unwrap();
            let asked = format!("{at:064}");
            let runs = |account| {
                let filled = Filled {
                    report: &definition,
                    answers: &answers,
                    today: TODAY,
                    funds: FundValues::default(),
                };
                let whole = store
                    .read_whole(account, filled)
                    .map_err(|error| error.to_string())?;
                let lines = whole.lines.clone();
                let keep = Keep {
                    report_id: report,
                    revision: 1,
                    name: "Of everyone".to_owned(),
                    body: body.to_string(),
                    ran_on: TODAY,
                    answered: Answered::default(),
                    whole,
                    origin: Origin::Address(ByAddress {
                        asked: asked.clone(),
                        key: None,
                    }),
                };
                store.keep_result(account, keep).unwrap();
                Ok::<_, String>(lines)
            };
            let finds = || {
                let mut addressed = store.addressed(report, Some(account)).unwrap().unwrap();
                addressed.draft.body = body.to_string();
                store
                    .kept_answer(&addressed, &asked, Timestamp::UNIX_EPOCH, TODAY)
                    .map(|page| page.and_then(|page| page.content))
            };
            let _another_answer = runs(BOTH);
            let of_another = finds();
            let own = runs(account);
            let again = finds();
            if let Ok(lines) = &own {
                let again = again.as_ref().unwrap().as_ref().unwrap();
                assert_eq!(&again.lines, lines, "{body}");
                answered += 1;
            }
            found.push((body, format!("{of_another:?} {own:?} {again:?}")));
        }
        found
    });
    let differ = differences(plain, changed);
    (answered / 2, differ)
}

/// The reports with what was found of each that is not the same over both libraries.
fn differences<T: Display>(plain: Vec<(T, String)>, changed: Vec<(T, String)>) -> Vec<String> {
    assert_eq!(plain.len(), changed.len());
    (plain.into_iter().zip(changed))
        .filter(|((_, plain), (_, changed))| plain != changed)
        .map(|((body, plain), (_, changed))| format!("{body}\n{plain}\n{changed}"))
        .collect()
}

/// What `account` sees of a schedule of [`BOTH`] after it ran each of many reports, on the page
/// of the report and on that of the tasks of the server: how many times it says how many lines
/// there were, how many it does not, and what differs.
fn scheduled(
    libraries: &Libraries,
    account: StaffId,
    about: &[EntityId],
) -> (usize, usize, Vec<String>) {
    let mut told = [0, 0];
    let [plain, changed] = libraries.paths.each_ref().map(|path| {
        let store = ElzevirStore::open(path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let mut choices = Choices(1);
        let report = of_everyone(&store);
        let plan = Plan {
            name: "Every day".to_owned(),
            when: When {
                days: Days::OfWeek(Weekdays::from_bits(0x7f).unwrap()),
                at: jiff::civil::time(6, 0, 0, 0),
            },
            typed: Vec::new(),
            to: Recipients::default(),
        };
        let new = ScheduleChange::Make(plan);
        store
            .change_schedule(BOTH, report, new, Timestamp::UNIX_EPOCH)
            .unwrap();
        let schedule = store.schedules(BOTH, report).unwrap().remove(0).id;
        let mut found = Vec::new();
        for ran in 1..=200_i64 {
            let any_report::Drawn { body, answers } = drawn(&mut choices, about);
            let definition = open(&body.to_string()).unwrap();
            let filled = Filled {
                report: &definition,
                answers: &answers,
                today: TODAY,
                funds: FundValues::default(),
            };
            let Ok(whole) = store.read_whole(BOTH, filled) else {
                continue;
            };
            let day = TODAY + ran.days();
            let claim = NoteSchedule {
                schedule,
                day,
                at: Timestamp::UNIX_EPOCH,
                run: ScheduleRun::Claim,
            };
            assert!(store.note_schedule(claim).unwrap());
            let keep = Keep {
                report_id: report,
                revision: 1,
                name: "Of everyone".to_owned(),
                body: body.to_string(),
                ran_on: TODAY,
                answered: Answered::default(),
                whole,
                origin: Origin::Schedule(schedule),
            };
            store.keep_result(BOTH, keep).unwrap();
            let of_report = store.schedules(account, report).unwrap().remove(0);
            let of_tasks = store.every_schedule(account).unwrap();
            let mut of_tasks =
                (of_tasks.into_iter()).filter(|listed| listed.schedule.id == schedule);
            let of_tasks = of_tasks.next().unwrap().schedule;
            let ended = of_report.last.unwrap().ended;
            assert_eq!(of_tasks.last.unwrap().ended, ended);
            let Ended::Kept { lines, .. } = &ended else {
                panic!("{ended:?}")
            };
            told[usize::from(lines.is_none())] += 1;
            found.push((body, format!("{ended:?}")));
        }
        found
    });
    (told[0] / 2, told[1] / 2, differences(plain, changed))
}

/// A report of the institution, which every account of these runs.
fn of_everyone(store: &ElzevirStore) -> i64 {
    let draft = Draft {
        id: 0,
        revision: 0,
        name: "Of everyone".to_owned(),
        mode: "blocks".to_owned(),
        body: r#"{"version": 2, "entity": "branch",
                  "show": {"rows": {"columns": [{"field": "name"}]}}}"#
            .to_owned(),
    };
    let report = store.save_draft(BOTH, draft).unwrap();
    let give = LibraryChange::Give {
        revision: 1,
        name: format!("Of everyone {report}"),
        shelf: None,
    };
    store.change_library(BOTH, report, give).unwrap();
    report
}

#[test]
fn no_kept_result_tells_what_another_branch_has() {
    let libraries = libraries(OF_THE_WEST);
    for account in [EAST, DESK] {
        let (opened, refused, differ) = kept(&libraries, account, &EntityId::ALL);
        assert!(opened > 70 && refused > 30, "{opened} {refused}");
        assert!(differ.is_empty(), "{} differ, {}", differ.len(), differ[0]);
    }
    let (.., differ) = kept(&libraries, BOTH, &EntityId::ALL);
    assert!(differ.len() > 2);
}

#[test]
fn no_answer_by_address_tells_what_another_branch_has() {
    let libraries = libraries(OF_THE_WEST);
    for account in [EAST, DESK] {
        let (answered, differ) = by_address(&libraries, account, &EntityId::ALL);
        assert!(answered > 50, "{answered}");
        assert!(differ.is_empty(), "{} differ, {}", differ.len(), differ[0]);
    }
    let (_, differ) = by_address(&libraries, BOTH, &EntityId::ALL);
    assert!(differ.len() > 2);
}

#[test]
fn no_schedule_tells_what_another_branch_has() {
    let libraries = libraries(OF_THE_WEST);
    for account in [EAST, DESK] {
        let (told, untold, differ) = scheduled(&libraries, account, &EntityId::ALL);
        assert!(told > 30 && untold > 20, "{told} {untold}");
        assert!(differ.is_empty(), "{} differ, {}", differ.len(), differ[0]);
    }
    let (.., differ) = scheduled(&libraries, BOTH, &EntityId::ALL);
    assert!(differ.len() > 2);
}

#[test]
fn no_report_that_can_be_public_tells_who_a_patron_is() {
    let libraries = libraries(OF_PEOPLE);
    // It answers as the administrator who marked it, who sees everything.
    let public = |report: &Checked| not_public(report).is_none();
    let (answered, differ) = blocks_that(&libraries, BOTH, &ABOUT_PEOPLE, public);
    assert!(answered > 50, "{answered}");
    assert!(differ.is_empty(), "{} differ, {}", differ.len(), differ[0]);
    let others = |report: &Checked| not_public(report).is_some();
    let (_, differ) = blocks_that(&libraries, BOTH, &ABOUT_PEOPLE, others);
    assert!(differ.len() > 2);
}

#[test]
fn no_question_finds_what_another_branch_has() {
    let libraries = libraries(OF_THE_WEST);
    for (answered, differ) in [
        statements(&libraries, EAST, &EntityId::ALL),
        blocks(&libraries, EAST, &EntityId::ALL),
        statements(&libraries, DESK, &EntityId::ALL),
        blocks(&libraries, DESK, &EntityId::ALL),
    ] {
        assert!(answered > 70, "{answered}");
        assert!(differ.is_empty(), "{} differ, {}", differ.len(), differ[0]);
    }
    // The same questions find it when the account may see it.
    let found = [
        statements(&libraries, BOTH, &EntityId::ALL),
        blocks(&libraries, BOTH, &EntityId::ALL),
    ];
    assert!(found.iter().all(|(_, differ)| differ.len() > 2));
}

#[test]
fn no_question_finds_who_a_patron_is_without_the_permission() {
    let libraries = libraries(OF_PEOPLE);
    for (answered, differ) in [
        statements(&libraries, DESK, &ABOUT_PEOPLE),
        blocks(&libraries, DESK, &ABOUT_PEOPLE),
    ] {
        assert!(answered > 70, "{answered}");
        assert!(differ.is_empty(), "{} differ, {}", differ.len(), differ[0]);
    }
    let found = [
        statements(&libraries, EAST, &ABOUT_PEOPLE),
        blocks(&libraries, EAST, &ABOUT_PEOPLE),
    ];
    assert!(found.iter().all(|(_, differ)| differ.len() > 2));
}

#[test]
fn no_question_finds_the_fund_of_someone_else() {
    let libraries = libraries(OF_THE_OWNER);
    for (answered, differ) in [
        statements(&libraries, EAST, &ABOUT_FUNDS),
        blocks(&libraries, EAST, &ABOUT_FUNDS),
    ] {
        assert!(answered > 70, "{answered}");
        assert!(differ.is_empty(), "{} differ, {}", differ.len(), differ[0]);
    }
    let found = [
        statements(&libraries, BOTH, &ABOUT_FUNDS),
        blocks(&libraries, BOTH, &ABOUT_FUNDS),
    ];
    assert!(found.iter().all(|(_, differ)| differ.len() > 2));
}
