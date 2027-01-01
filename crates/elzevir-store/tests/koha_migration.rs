// SPDX-License-Identifier: GPL-3.0-or-later
//! The writes of the patron migration from Koha
//! (docs/specs/migration/koha-patrons.md), with fictitious patrons.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::holds::HoldEnding;
use elzevir_app::import::{ImportOptions, import_marc_text};
use elzevir_app::koha_auto_renewals::KohaRenewedLoan;
use elzevir_app::koha_due_notices::KohaDueNotice;
use elzevir_app::koha_migration::{
    CirculationLeftover, KohaAccountsMigrated, KohaCirculationMigrated, KohaHistoryMigrated,
    KohaMigrated, KohaPlan, TransferLeftover, plan,
};
use elzevir_app::loans::LoanDesk;
use elzevir_app::matching::Matching;
use elzevir_app::patron_account::log_in;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronOutput, PatronRefusal,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::MatchRule;
use elzevir_domain::circulation::RenewalBase;
use elzevir_domain::due_notice::{AdvanceNotice, DueNotice, DueNotices, Transports};
use elzevir_domain::patron::Enrolment;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationFile;
use elzevir_store::CommandFailed;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;

const DUMP: &[u8] = include_bytes!("../../elzevir-app/tests/data/koha-patrons.sql");
/// The ended holds and cancellation reasons, read after [`DUMP`].
const ENDED_HOLDS: &[u8] = include_bytes!("../../elzevir-app/tests/data/koha-ended-holds.sql");
/// The in-house uses, read after [`DUMP`].
const LOCAL_USES: &[u8] = include_bytes!("../../elzevir-app/tests/data/koha-local-uses.sql");
/// The open transfers, read after [`DUMP`].
const TRANSFERS: &[u8] = include_bytes!("../../elzevir-app/tests/data/koha-transfers.sql");
/// The return claims, read after [`DUMP`]: two on loans that come, one on a loan whose patron
/// does not, one whose loan ended and one settled (return-claims.md, items 30 to 32).
const CLAIMS: &[u8] = b"CREATE TABLE `return_claims` (`id` int, `itemnumber` int, \
`issue_id` int, `borrowernumber` int, `notes` mediumtext, `created_on` timestamp, \
`resolution` varchar(80));
INSERT INTO `return_claims` VALUES (1,100,1,1,'In the book drop','2026-11-26 13:00:00',NULL),\
(2,120,2,6,NULL,'2026-11-26 14:00:00',NULL),(3,101,3,3,NULL,'2026-11-26 13:00:00',NULL),\
(4,110,90,2,NULL,'2026-10-01 13:00:00',NULL),(5,110,91,2,NULL,'2026-10-01 13:00:00','FOUND');
";
/// What patrons answered to the privacy policy, read after [`DUMP`]; the third row is of a
/// plugin, and the fourth of a patron who does not come (privacy-policy-consent.md, item 13).
const POLICY_ANSWERS: &[u8] = b"CREATE TABLE `patron_consent` (`id` int, `borrowernumber` int, \
`type` tinytext, `given_on` datetime, `refused_on` datetime);
INSERT INTO `patron_consent` VALUES (1,1,'GDPR_PROCESSING','2026-05-04 14:00:00',NULL),\
(2,2,'GDPR_PROCESSING',NULL,'2026-05-05 09:00:00'),(3,2,'NEWSLETTER','2026-05-05 09:00:00',NULL),\
(4,999,'GDPR_PROCESSING','2026-05-04 14:00:00',NULL);
";

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    open_with(dir, CirculationFile::default())
}

/// A file whose automatic renewals start their period at the run.
const RENEWING_FROM_NOW: CirculationFile = CirculationFile {
    automatic_renewal_base: Some(RenewalBase::Now),
    renewal_base: None,
    automatic_renewal_notices: None,
    patrons_control_automatic_renewal: None,
    on_site_checkouts: None,
    record_local_use: None,
    enrolment_renewal_base: None,
    expire_waiting_holds: None,
    patrons_suspend_holds: None,
};

/// The store of a library whose `elzevir.toml` sets `circulation`.
fn open_with(dir: &tempfile::TempDir, circulation: CirculationFile) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig {
            circulation,
            ..StoreConfig::default()
        },
        ElzevirHandler,
    )
    .unwrap()
}

fn run(store: &ElzevirStore, command: PatronCommand) -> PatronOutput {
    match store
        .submit(WriteCommand::Patrons(command))
        .unwrap()
        .wait()
        .unwrap()
    {
        WriteOutput::Patrons(output) => output,
        other => panic!("unexpected output {other:?}"),
    }
}

fn the_plan() -> KohaPlan {
    plan(
        &[
            DUMP,
            ENDED_HOLDS,
            LOCAL_USES,
            TRANSFERS,
            CLAIMS,
            POLICY_ANSWERS,
        ]
        .concat()[..],
        date(2026, 11, 26),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
}

fn migrate(store: &ElzevirStore, plan: &KohaPlan) -> KohaMigrated {
    let mut done = KohaMigrated::default();
    for batch in plan.batches() {
        let PatronOutput::KohaMigrated(write) =
            run(store, PatronCommand::MigrateKoha(Box::new(batch)))
        else {
            panic!("not a migration");
        };
        done.add(write);
    }
    done
}

fn rows(store: &ElzevirStore, sql: &str) -> Vec<String> {
    store
        .readers()
        .read(|c| {
            let mut statement = c.prepare(sql)?;
            let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap()
}

/// The answers to the privacy policy come with their days and without an address, and once
/// (privacy-policy-consent.md, item 13).
#[test]
fn what_patrons_answered_to_the_privacy_policy_comes_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let plan = the_plan();
    assert_eq!(migrate(&store, &plan).policy_answers, 2);
    assert_eq!(migrate(&store, &plan).policy_answers, 0);
    // The library's time is three hours behind.
    assert_eq!(
        rows(
            &store,
            "SELECT p.cardnumber || '|' || a.accepted || '|' ||
                    strftime('%Y-%m-%dT%H:%M', a.answered_at, 'unixepoch') || '|' ||
                    coalesce(a.policy_url, 'no address')
             FROM patron_policy_answers a JOIN patrons p ON p.id = a.patron_id
             ORDER BY p.cardnumber"
        ),
        [
            "A0001|1|2026-05-04T17:00|no address",
            "A0002|0|2026-05-05T12:00|no address"
        ]
    );
}

/// Koha's discharges, read after [`DUMP`]: patron 1 has the restriction `DISCHARGE`, and
/// patron 2 has none; the last row is of a patron who does not come.
const DISCHARGES: &[u8] = b"CREATE TABLE `discharges` (`discharge_id` int, `borrower` int, \
`needed` timestamp, `validated` timestamp);
INSERT INTO `discharges` VALUES (1,1,NULL,'2023-02-01 15:00:00'),\
(2,1,'2024-04-30 15:00:00','2024-05-01 15:00:00'),(3,1,'2024-06-01 15:00:00',NULL),\
(4,2,'2025-03-01 15:00:00','2025-03-02 15:00:00'),(5,2,'2026-10-01 15:00:00',NULL),\
(6,2,'2026-10-02 15:00:00',NULL),(7,999,NULL,'2026-10-02 15:00:00');
";

/// The last statement holds with its restriction, the others come reversed on the day of
/// the switch, and one request waits (discharge.md, items 25 and 25a).
#[test]
fn the_discharges_of_koha_come_with_the_restriction_that_holds_them() {
    use elzevir_app::discharges::{Discharges, ReverseDischarge};

    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let plan = plan(
        &[DUMP, DISCHARGES].concat()[..],
        date(2026, 11, 26),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap();
    assert_eq!(plan.discharges_left, 3);
    assert_eq!(migrate(&store, &plan).discharges, 4);
    assert_eq!(migrate(&store, &plan).discharges, 0);
    assert_eq!(
        rows(
            &store,
            "SELECT p.cardnumber || '|' || d.kind || '|' || coalesce(substr(requested_at, 1, 16), '-')
                 || '|' || coalesce(substr(issued_at, 1, 16), '-')
                 || '|' || coalesce(substr(reversed_at, 1, 16), '-')
                 || '|' || coalesce(r.type_name, '-') || '|' || coalesce(d.code, 'no code')
             FROM patron_discharges d JOIN patrons p ON p.id = d.patron_id
             LEFT JOIN patron_restrictions r ON r.id = d.restriction_id ORDER BY d.id"
        ),
        [
            "A0001|closing|-|2023-02-01T12:00|2026-11-26T00:00|-|no code",
            "A0001|closing|2024-04-30T12:00|2024-05-01T12:00|-|Discharge|no code",
            "A0002|closing|2025-03-01T12:00|2025-03-02T12:00|2026-11-26T00:00|-|no code",
            "A0002|closing|2026-10-01T12:00|-|-|-|no code",
        ]
    );
    // The first is closed here too, and the reversal takes off the restriction Koha placed.
    let first = PatronId(1);
    assert_eq!(
        rows(&store, "SELECT cardnumber FROM patrons WHERE id = 1"),
        ["A0001"]
    );
    let at = date(2026, 11, 27)
        .at(9, 0, 0, 0)
        .in_tz("America/Sao_Paulo")
        .unwrap();
    let reversal = CirculationCommand::Discharge(
        elzevir_app::discharges::DischargeCommand::Reverse(ReverseDischarge {
            patron: first,
            discharge: store.discharges(first).unwrap()[0].id,
            reason: "Voltou".to_owned(),
            desk: elzevir_domain::catalog::BranchId(1),
            at,
        }),
    );
    let ends = "SELECT expires FROM patrons WHERE id = 1";
    let before = rows(&store, ends);
    store
        .submit(WriteCommand::Circulation(reversal))
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(rows(&store, ends), before);
    assert!(
        rows(
            &store,
            "SELECT type_name FROM patron_restrictions WHERE type_name = 'Discharge'"
        )
        .is_empty()
    );
}

/// Every restriction with its type, reason and origin, and the types the library made.
fn restrictions_come_with_their_types(store: &ElzevirStore) {
    assert_eq!(
        rows(
            store,
            "SELECT kind || '|' || coalesce(expires, '-') || '|' || substr(created_at, 1, 16)
                 || '|' || coalesce(type_name, '-') || '|' || coalesce(reason, '-')
                 || '|' || coalesce(patron_text, '-') || '|' || coalesce(staff_id, '-')
                 || '|' || coalesce(origin, '-')
             FROM patron_restrictions ORDER BY kind, id"
        ),
        [
            "MANUAL|-|2024-02-01T06:30|-|Bloqueio|Bloqueio|-|-",
            "MANUAL|2099-06-30|2024-05-01T12:00|Discharge|-|-|-|-",
            "MANUAL|2099-06-30|2024-05-02T12:00|Dano ao acervo|Livro devolvido molhado\
             |Livro devolvido molhado|-|-",
            "MANUAL|-|2026-11-26T00:00|-|-|-|-|-",
            "NOTICE_FAILURE_SUSPENSION|-|2024-05-01T05:00|-|-|-|-|\"koha\"",
            "OVERDUES|-|2024-04-01T05:00|-|-|-|-|\"koha\"",
            "SUSPENSION|2099-01-01|2024-03-01T07:00|-|-|-|-|\"koha\"",
        ]
    );
    assert_eq!(
        rows(store, "SELECT name FROM restriction_types"),
        ["Dano ao acervo"]
    );
}

/// koha-patrons.md, item 7. The code determines the category and its expiry.
#[test]
fn same_name_categories_keep_their_patrons_and_enrolment() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let dump = std::str::from_utf8(DUMP)
        .unwrap()
        .replace("'EST','Estudante'", "'EST','Adulto'");
    let plan = plan(dump.as_bytes(), date(2026, 11, 26), &TimeZone::UTC).unwrap();
    let first = migrate(&store, &plan);
    assert_eq!(first.categories_created, 3);
    assert_eq!(migrate(&store, &plan).categories_created, 0);
    assert_eq!(
        rows(
            &store,
            "SELECT p.cardnumber || '|' || c.name || '|' || p.expires FROM patrons p
         JOIN patron_categories c ON c.id = p.category_id
         WHERE p.cardnumber IN ('A0001','A0006') ORDER BY p.cardnumber"
        ),
        ["A0001|Adulto|2030-01-15", "A0006|Adulto (EST)|2027-12-31"]
    );
}

#[test]
fn migrates_and_runs_again_without_doubling() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    // A category the library already has, by the name Koha uses.
    run(
        &store,
        PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Months(24),
        }),
    );
    let plan = the_plan();
    let done = migrate(&store, &plan);
    assert_eq!(
        done,
        KohaMigrated {
            messages: 0,
            discharges: 0,
            policy_answers: 2,
            branches_created: 2,
            branches_updated: 0,
            categories_created: 2,
            categories_linked: 1,
            patrons_added: 3,
            already_migrated: 0,
            restrictions: 7,
            restriction_types: 1,
            payment_methods: 2,
            passwords: 1,
            cardnumber_taken: Vec::new(),
        }
    );
    assert_eq!(
        rows(
            &store,
            "SELECT b.name || '|' || coalesce(b.address, '') FROM branches b
             JOIN koha_codes k ON k.kind = 1 AND k.local_id = b.id ORDER BY k.code"
        ),
        [
            "Biblioteca Central|Rua das Flores, 100, Cidade Exemplo, PR, 85950-000, Brasil",
            "Ramal Norte|"
        ]
    );
    assert_eq!(
        rows(
            &store,
            "SELECT p.cardnumber || '|' || c.name || '|' || p.enrolled || '|' || p.expires
                 || '|' || p.reading_history
             FROM patrons p JOIN patron_categories c ON c.id = p.category_id ORDER BY p.cardnumber"
        ),
        [
            "A0001|Adulto|2020-01-15|2030-01-15|1",
            // Enrolled today; the expiry comes from the category's 12 months.
            "A0002|INS|2026-11-26|2027-11-26|0",
            // The expiry before the enrolment went; the category's fixed day stands.
            "A0006|Estudante|2025-01-10|2027-12-31|0",
        ]
    );
    restrictions_come_with_their_types(&store);
    assert_eq!(
        rows(
            &store,
            "SELECT name FROM patron_payment_methods ORDER BY id"
        ),
        ["Pix", "Dinheiro"]
    );
    assert_eq!(
        rows(
            &store,
            "SELECT koha_key FROM koha_keys WHERE kind = 2 ORDER BY koha_key"
        ),
        ["1", "2", "6"]
    );
    assert_eq!(
        rows(
            &store,
            "SELECT kind FROM audit_log WHERE kind LIKE 'patrons.migrate%'"
        ),
        ["patrons.migrate_koha"]
    );

    // Koha's password signs in once and is then Argon2id.
    let identity = log_in(&store, "A0001", "Senha fictícia 1").unwrap();
    assert_eq!(identity.greeting, "Ana Maria");
    assert_eq!(
        rows(
            &store,
            "SELECT substr(password_hash, 1, 9) FROM patrons WHERE cardnumber = 'A0001'"
        ),
        ["$argon2id"]
    );
    assert!(log_in(&store, "A0001", "Senha fictícia 1").is_ok());
    assert!(log_in(&store, "A0006", "").is_err());

    // A second run adds nobody, keeps the new password and updates the branches.
    let again = migrate(&store, &plan);
    assert_eq!(
        (
            again.branches_updated,
            again.patrons_added,
            again.already_migrated
        ),
        (2, 0, 3)
    );
    assert_eq!(rows(&store, "SELECT count(*) || '' FROM patrons"), ["3"]);
}

/// What the staff wrote about the patron in Koha leaves the restriction and the log with them
/// (docs/specs/circulation/suspension.md, item 21).
#[test]
fn anonymizing_a_migrated_patron_takes_the_comments_of_their_restrictions() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    migrate(&store, &the_plan());
    let left = |store: &ElzevirStore| {
        rows(
            store,
            "SELECT count(*) || '' FROM audit_log WHERE command LIKE '%molhado%'
             UNION ALL
             SELECT count(*) || '' FROM patron_restrictions
             WHERE reason LIKE '%molhado%' OR patron_text LIKE '%molhado%'",
        )
    };
    assert_eq!(left(&store), ["1", "1"]);
    let id = rows(
        &store,
        "SELECT id || '' FROM patrons WHERE cardnumber = 'A0001'",
    );
    run(
        &store,
        PatronCommand::Anonymize(PatronId(id[0].parse().unwrap())),
    );
    assert_eq!(left(&store), ["0", "0"]);
}

#[test]
fn a_taken_card_leaves_the_patron_out() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let mut plan = the_plan();
    let first = migrate(&store, &plan);
    assert_eq!(first.patrons_added, 3);
    // Another Koha patron with a card the Elzevir already has.
    let mut twin = plan.patrons[0].clone();
    twin.borrowernumber = 99;
    plan.patrons = vec![twin];
    let done = migrate(&store, &plan);
    assert_eq!((done.patrons_added, done.cardnumber_taken), (0, vec![99]));
}

/// The catalog as Koha exported it: two records with their `biblionumber` and Items with
/// their `itemnumber`, one only with its barcode.
const CATALOG: &str = "=LDR  00000nam a2200000 a 4500
=245  10$aPrimeiro livro fictício
=952  \\\\$9100$aCTR$bCTR$pB100
=952  \\\\$9101$aCTR$bCTR$pB101
=942  \\\\$cLIVRO
=999  \\\\$c10$d10

=LDR  00000nam a2200000 a 4500
=245  10$aSegundo livro fictício
=952  \\\\$9110$aCTR$bCTR$pB110
=952  \\\\$12$aNRT$bNRT$pB120
=942  \\\\$cLIVRO
=999  \\\\$c11$d11
";

fn circulate(store: &ElzevirStore, plan: &KohaPlan) -> KohaCirculationMigrated {
    let mut done = KohaCirculationMigrated::default();
    for batch in plan.circulation_batches() {
        let PatronOutput::KohaCirculationMigrated(write) = run(
            store,
            PatronCommand::MigrateKohaCirculation(Box::new(batch)),
        ) else {
            panic!("not a circulation migration");
        };
        done.add(write);
    }
    done
}

/// The notices the run would give, by Koha's numbers (due-notices.md, item 19): 5 days
/// before B100 is due, for the patron who wants that by e-mail and SMS.
fn due_notices_by_koha_numbers(store: &ElzevirStore) {
    let id: i64 = rows(
        store,
        "SELECT CAST(id AS TEXT) FROM patrons WHERE cardnumber = 'A0001'",
    )
    .first()
    .unwrap()
    .parse()
    .unwrap();
    let notices = DueNotices {
        advance: Some(AdvanceNotice {
            by: Transports {
                email: true,
                sms: true,
            },
            ..AdvanceNotice::email(5, false)
        }),
        due: None,
        renewal: None,
        ..DueNotices::default()
    };
    run(
        store,
        PatronCommand::SetDueNotices {
            patron: PatronId(id),
            notices,
            read: None,
        },
    );
    let zone = TimeZone::get("America/Sao_Paulo").unwrap();
    let at = date(2026, 12, 5).at(9, 0, 0, 0).to_zoned(zone).unwrap();
    assert_eq!(
        store.koha_due_notices(&at).unwrap(),
        ["email", "sms"].map(|transport| KohaDueNotice {
            borrowernumber: 1,
            letter_code: "PREDUE".to_owned(),
            branchcode: "CTR".to_owned(),
            itemnumbers: vec![100],
            message_transport_type: transport.to_owned(),
        })
    );
    // Nothing is queued.
    assert!(rows(store, "SELECT CAST(id AS TEXT) FROM notices").is_empty());
}

/// docs/specs/circulation/automatic-renewal.md, item 22: the loans marked for automatic
/// renewal and the result notices of the day, by Koha's numbers, after a run.
fn auto_renewals_by_koha_numbers(store: &ElzevirStore) {
    let zone = TimeZone::get("America/Sao_Paulo").unwrap();
    let id: i64 = rows(
        store,
        "SELECT CAST(id AS TEXT) FROM patrons WHERE cardnumber = 'A0001'",
    )
    .first()
    .unwrap()
    .parse()
    .unwrap();
    run(
        store,
        PatronCommand::SetDueNotices {
            patron: PatronId(id),
            notices: DueNotices {
                renewal: Some(DueNotice::email(true)),
                ..DueNotices::default()
            },
            read: None,
        },
    );
    let at = date(2026, 12, 11)
        .at(10, 0, 0, 0)
        .to_zoned(zone.clone())
        .unwrap();
    let answer = store
        .submit(WriteCommand::Circulation(CirculationCommand::AutoRenew {
            at: at.clone(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    assert!(matches!(answer, WriteOutput::Circulation(_)), "{answer:?}");
    let (loans, notices) = store.koha_auto_renewals(at.date(), &zone).unwrap();
    // No renewals left in the fixture's rules: `too_many`, which changes Koha's
    // `on_reserve` and goes in the digest. The loan found by its barcode has no Koha
    // number to be compared by.
    assert_eq!(
        loans,
        [KohaRenewedLoan {
            itemnumber: 100,
            borrowernumber: 1,
            result: Some("too_many".to_owned()),
            due: "2026-12-10 23:59:00".to_owned(),
            renewals: 1,
        }]
    );
    assert_eq!(
        notices,
        [KohaDueNotice {
            borrowernumber: 1,
            letter_code: "AUTO_RENEWALS_DGST".to_owned(),
            branchcode: "CTR".to_owned(),
            itemnumbers: vec![100],
            message_transport_type: "email".to_owned(),
        }]
    );
}

fn accounts(store: &ElzevirStore, plan: &KohaPlan) -> KohaAccountsMigrated {
    let mut done = KohaAccountsMigrated::default();
    for batch in plan.account_batches() {
        let PatronOutput::KohaAccountsMigrated(write) =
            run(store, PatronCommand::MigrateKohaAccounts(Box::new(batch)))
        else {
            panic!("not an account migration");
        };
        done.add(write);
    }
    done
}

/// The requests to cancel come with their holds (koha-circulation.md, item 5a).
fn requests_to_cancel_come(store: &ElzevirStore) {
    assert_eq!(
        rows(
            store,
            "SELECT coalesce(h.found, '-') || '|' || r.requested_at
             FROM hold_cancellation_requests r JOIN holds h ON h.id = r.hold_id
             ORDER BY r.requested_at"
        ),
        [
            "-|2026-11-20T05:30:00-03:00[America/Sao_Paulo]",
            "W|2026-11-25T06:00:00-03:00[America/Sao_Paulo]",
        ]
    );
}

#[test]
fn loans_holds_and_accounts_follow_the_patrons_and_the_catalog() {
    let dir = tempfile::tempdir().unwrap();
    // The automatic renewals start their period at the run, as the copy's Koha does.
    let store = open_with(&dir, RENEWING_FROM_NOW);
    let plan = the_plan();
    migrate(&store, &plan);
    store
        .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
            NamedCode {
                table: CodeTable::ItemType,
                code: "LIVRO".to_owned(),
                name: "Livro".to_owned(),
            },
        ])))
        .unwrap()
        .wait()
        .unwrap();
    let options = ImportOptions {
        origin: Some("koha".into()),
        matching: Some(Matching::new(MatchRule::KohaBiblionumber)),
        ..ImportOptions::default()
    };
    let loaded = import_marc_text(CATALOG.as_bytes(), &store, &options).unwrap();
    assert_eq!((loaded.imported, loaded.items), (2, 4), "{loaded:?}");

    let done = circulate(&store, &plan);
    assert_eq!(
        done,
        KohaCirculationMigrated {
            loans: 2,
            holds: 4,
            already_migrated: 0,
            groups: 0,
            partial_groups: Vec::new(),
            unformed_groups: Vec::new(),
            loans_left: vec![
                (3, CirculationLeftover::Patron),
                (4, CirculationLeftover::Item),
                (5, CirculationLeftover::ItemOnLoan),
            ],
            holds_left: vec![
                (6, CirculationLeftover::Branch),
                (5, CirculationLeftover::Record),
            ],
            transfers: 1,
            transfers_existing: 0,
            transfers_left: Vec::new(),
            claims: 2,
            claims_existing: 0,
            claims_left: vec![(3, CirculationLeftover::Patron)],
            recalls_queued: Vec::new(),
            recalls_without_loan: Vec::new(),
            recalls_set_aside: 0,
            recalls_existing: 0,
            recalls_left: Vec::new(),
        }
    );
    assert_eq!(
        rows(
            &store,
            "SELECT i.barcode || '|' || p.cardnumber || '|' || l.due || '|' || l.renewals
                 || '|' || l.on_site || '|' || l.auto_renew || '|'
                 || coalesce(l.auto_renew_result, '-')
             FROM loans l JOIN items i ON i.id = l.item_id JOIN patrons p ON p.id = l.patron_id
             ORDER BY i.barcode"
        ),
        [
            // Marked for automatic renewal, with Koha's last result.
            "B100|A0001|2026-12-10T23:59:00-03:00[America/Sao_Paulo]|1|0|1|on_reserve",
            // Found by its barcode, lent on site at the other branch.
            // A result the Elzevir does not have comes without one.
            "B120|A0006|2026-11-27T18:00:00-03:00[America/Sao_Paulo]|0|1|1|-",
        ]
    );
    // `autorenew_checkouts` 0 turns the patron's automatic renewal off.
    assert_eq!(
        rows(
            &store,
            "SELECT cardnumber || '|' || auto_renew FROM patrons ORDER BY cardnumber"
        ),
        ["A0001|1", "A0002|1", "A0006|0"]
    );
    due_notices_by_koha_numbers(&store);
    holds_come(&store);
    requests_to_cancel_come(&store);
    transfers_come(&store, &plan);
    claims_come(&store, &plan);

    accounts_come_whole(&store, &plan);
    history_keeps_only_consenting_patrons(&store, &plan);
    auto_renewals_by_koha_numbers(&store);

    // A second run adds nothing.
    assert_eq!(accounts(&store, &plan).already_migrated, 2);
    let again = circulate(&store, &plan);
    assert_eq!(
        (again.loans, again.holds, again.already_migrated),
        (0, 0, 6)
    );
    assert_eq!((again.transfers, again.transfers_existing), (0, 1));
    assert_eq!(rows(&store, "SELECT count(*) || '' FROM transfers"), ["1"]);
    assert_eq!((again.claims, again.claims_existing), (0, 2));
    assert_eq!(
        rows(&store, "SELECT count(*) || '' FROM return_claims"),
        ["2"]
    );
    assert_eq!(rows(&store, "SELECT count(*) || '' FROM holds"), ["4"]);
    anonymizing_keeps_the_history_without_the_patron(&store, &dir);
}

/// The holds in Koha's order, each with its Item and pickup day (koha-circulation.md, items
/// 4 and 5).
fn holds_come(store: &ElzevirStore) {
    assert_eq!(
        rows(
            store,
            "SELECT p.cardnumber || '|' || h.priority || '|' || coalesce(h.found, '-') || '|'
                 || coalesce(i.barcode, '-') || '|' || coalesce(h.expires_on, '-')
             FROM holds h JOIN patrons p ON p.id = h.patron_id
             LEFT JOIN items i ON i.id = h.item_id
             ORDER BY h.instance_id, h.priority"
        ),
        [
            "A0001|0|T|B101|-",
            "A0002|1|-|-|-",
            // The day it ends by itself comes too (holds.md, item 9a).
            "A0006|2|-|-|2027-01-31",
            "A0001|0|W|B110|2026-12-01",
        ]
    );
}

/// Koha's open transfer replaces the one the hold in transit opened, sent when Koha sent
/// it; the one never sent is left out (transfers.md, item 17).
fn transfers_come(store: &ElzevirStore, plan: &KohaPlan) {
    assert_eq!(plan.transfers_left, [(2, TransferLeftover::NotSent)]);
    assert_eq!(
        rows(
            store,
            "SELECT t.reason || '|' || k.code || '|' || t.sent_at FROM transfers t
             JOIN koha_codes k ON k.kind = 1 AND k.local_id = t.to_branch
             WHERE t.arrived_at IS NULL"
        ),
        ["Reserve|NRT|2026-11-25T10:00:00-03:00[America/Sao_Paulo]"]
    );
}

/// Each open claim comes on its loan, still open, with its day and note; the Item lost in
/// Koha got that status from the claim, and one not lost got none (return-claims.md, items
/// 30 to 32).
fn claims_come(store: &ElzevirStore, plan: &KohaPlan) {
    assert_eq!(plan.claims_left, [(4, CirculationLeftover::LoanEnded)]);
    assert_eq!(
        rows(
            store,
            "SELECT i.barcode || '|' || p.cardnumber || '|' || r.made_at || '|'
                 || coalesce(r.note, '-') || '|' || coalesce(r.status_given, '-') || '|'
                 || r.charged || '|' || coalesce(r.outcome, 'open')
             FROM return_claims r JOIN loans l ON l.id = r.loan_id AND l.patron_id = r.patron_id
             JOIN items i ON i.id = r.item_id JOIN patrons p ON p.id = r.patron_id
             ORDER BY i.barcode"
        ),
        [
            "B100|A0001|2026-11-26T10:00:00-03:00[America/Sao_Paulo]|In the book drop|-|0|open",
            "B120|A0006|2026-11-26T11:00:00-03:00[America/Sao_Paulo]|-|2|0|open",
        ]
    );
}

/// The accounts, after the loans (circulacao-do-koha.md, items 9 to 12).
fn accounts_come_whole(store: &ElzevirStore, plan: &KohaPlan) {
    // The accounts, after the loans: the open fine follows its loan.
    let done = accounts(store, plan);
    assert_eq!(
        done,
        KohaAccountsMigrated {
            accounts: 2,
            lines: 5,
            offsets: 4,
            already_migrated: 0,
            accounts_left: vec![3],
        }
    );
    assert_eq!(
        rows(
            store,
            "SELECT p.cardnumber || '|' || coalesce(a.debit_type, a.credit_type) || '|'
                 || coalesce(a.status, '-') || '|' || a.amount || '|' || a.outstanding || '|'
                 || coalesce(i.barcode, '-') || '|' || (a.loan_id IS NOT NULL)
             FROM account_lines a JOIN patrons p ON p.id = a.patron_id
             LEFT JOIN items i ON i.id = a.item_id ORDER BY a.id"
        ),
        [
            "A0001|OVERDUE|UNRETURNED|200|200|B100|1",
            "A0001|PAYMENT|-|-100|0|-|0",
            "A0001|OVERDUE|RETURNED|300|200|B101|0",
            "A0006|MANUAL|-|33|33|-|0",
            "A0006|CREDIT|-|-100|-100|-|0",
        ]
    );
    assert_eq!(
        rows(
            store,
            "SELECT o.kind || '|' || coalesce(c.credit_type, '-') || '|'
                 || coalesce(d.debit_type || d.amount, '-') || '|' || o.amount
             FROM account_offsets o LEFT JOIN account_lines c ON c.id = o.credit_id
             LEFT JOIN account_lines d ON d.id = o.debit_id ORDER BY o.id"
        ),
        [
            "CREATE|-|OVERDUE200|200",
            "CREATE|PAYMENT|-|-100",
            "APPLY|PAYMENT|OVERDUE300|-100",
            "CREATE|-|OVERDUE300|300",
        ]
    );
}

fn history(store: &ElzevirStore, plan: &KohaPlan) -> KohaHistoryMigrated {
    let mut done = KohaHistoryMigrated::default();
    for batch in plan.history_batches() {
        let PatronOutput::KohaHistoryMigrated(write) =
            run(store, PatronCommand::MigrateKohaHistory(Box::new(batch)))
        else {
            panic!("not a history migration");
        };
        done.add(write);
    }
    done
}

/// The returned loans (circulacao-do-koha.md, items 14 to 16): the patron stays only when
/// they keep a reading history.
fn history_keeps_only_consenting_patrons(store: &ElzevirStore, plan: &KohaPlan) {
    assert_eq!(
        history(store, plan),
        KohaHistoryMigrated {
            returned: 4,
            with_patron: 1,
            already_migrated: 0,
            left: vec![(14, CirculationLeftover::Item)],
            ended_holds: 4,
            ended_with_patron: 2,
            ended_already_migrated: 0,
            ended_left: vec![
                (24, CirculationLeftover::Record),
                (26, CirculationLeftover::Item),
                (27, CirculationLeftover::Branch),
            ],
            reasons: 3,
            reasons_existing: 0,
            // Item 999 did not come, nor did the branch ZZZ.
            local_uses: 3,
            local_uses_existing: 0,
            local_uses_left: 2,
        }
    );
    assert_eq!(
        rows(
            store,
            "SELECT i.barcode || '|' || coalesce(p.cardnumber, '-') || '|' || r.returned_at
                 || '|' || k.code || '|' || r.renewals
             FROM returned_loans r JOIN items i ON i.id = r.item_id
             LEFT JOIN patrons p ON p.id = r.patron_id
             JOIN koha_codes k ON k.kind = 1 AND k.local_id = r.return_branch_id
             ORDER BY r.issued_at"
        ),
        [
            "B100|-|2026-08-10T10:00:00-03:00[America/Sao_Paulo]|CTR|0",
            "B101|-|2026-09-10T10:00:00-03:00[America/Sao_Paulo]|CTR|0",
            "B110|A0001|2026-10-10T16:00:00-03:00[America/Sao_Paulo]|NRT|1",
            // The school does not keep a reading history.
            "B110|-|2026-10-20T10:00:00-03:00[America/Sao_Paulo]|CTR|0",
        ]
    );
    ended_holds_keep_their_reasons(store, plan);
    // Items 22 and 23: the uses without a patron; the same moment twice stays twice.
    assert_eq!(plan.local_uses_left, 1);
    assert_eq!(
        rows(
            store,
            "SELECT i.barcode || '|' || k.code || '|' || u.used_at
             FROM local_uses u JOIN items i ON i.id = u.item_id
             JOIN koha_codes k ON k.kind = 1 AND k.local_id = u.branch_id
             ORDER BY u.used_at, u.id"
        ),
        [
            "B100|CTR|2026-10-01T10:00:00-03:00[America/Sao_Paulo]",
            "B100|CTR|2026-10-01T10:00:00-03:00[America/Sao_Paulo]",
            "B110|NRT|2026-10-02T14:30:00-03:00[America/Sao_Paulo]",
        ]
    );
    let again = history(store, plan);
    assert_eq!(
        (
            again.already_migrated,
            again.ended_already_migrated,
            again.reasons_existing,
            again.local_uses,
            again.local_uses_existing
        ),
        (4, 4, 3, 0, 3)
    );
}

/// The ended holds and reasons (koha-circulation.md, items 18 to 20).
fn ended_holds_keep_their_reasons(store: &ElzevirStore, plan: &KohaPlan) {
    // A row with neither ending, and a name repeated ignoring case, are left out.
    assert_eq!(
        plan.ended_holds_left,
        [(25, CirculationLeftover::Incomplete)]
    );
    assert_eq!(plan.cancellation_reasons_left, 1);
    assert_eq!(
        rows(
            store,
            "SELECT coalesce(p.cardnumber, '-') || '|' || h.outcome || '|'
                 || coalesce(h.cancellation_reason, '-') || '|' || coalesce(i.barcode, '-')
                 || '|' || k.code || '|' || h.placed_on || '|' || h.ended_at
             FROM ended_holds h LEFT JOIN patrons p ON p.id = h.patron_id
             LEFT JOIN items i ON i.id = h.item_id
             JOIN koha_codes k ON k.kind = 1 AND k.local_id = h.pickup_id
             ORDER BY h.placed_on"
        ),
        [
            "A0001|FILLED|-|B100|CTR|2026-10-01|2026-10-05T07:00:00-03:00[America/Sao_Paulo]",
            "A0001|CANCELLED|Exemplar danificado|-|NRT|2026-10-02|2026-10-06T12:30:00-03:00[America/Sao_Paulo]",
            // A code no value names comes as it is; the school keeps no history.
            "-|CANCELLED|OLD|-|CTR|2026-10-03|2026-10-07T06:00:00-03:00[America/Sao_Paulo]",
            "-|CANCELLED|-|B110|CTR|2026-10-04|2026-10-08T08:00:00-03:00[America/Sao_Paulo]",
        ]
    );
    assert_eq!(
        rows(
            store,
            "SELECT name FROM hold_cancellation_reasons ORDER BY id"
        ),
        ["Exemplar danificado", "Não encontrado", "PATRON"]
    );
    // holds.md, item 25: the patron's history, the latest first, without the anonymous.
    let ana = PatronId(
        rows(
            store,
            "SELECT id || '' FROM patrons WHERE cardnumber = 'A0001'",
        )
        .first()
        .unwrap()
        .parse()
        .unwrap(),
    );
    let history = store.hold_history(ana).unwrap();
    assert_eq!(history.total, 2);
    let shown: Vec<(HoldEnding, Option<&str>, Option<&str>, String)> = history
        .holds
        .iter()
        .map(|hold| {
            (
                hold.ending,
                hold.reason.as_deref(),
                hold.barcode.as_deref(),
                hold.ended_at.to_string(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (
                HoldEnding::Cancelled,
                Some("Exemplar danificado"),
                None,
                "2026-10-06T12:30:00-03:00[America/Sao_Paulo]".to_owned()
            ),
            (
                HoldEnding::Filled,
                None,
                Some("B100"),
                "2026-10-05T07:00:00-03:00[America/Sao_Paulo]".to_owned()
            ),
        ]
    );
}

/// docs/specs/circulation/lgpd.md, items 8 to 11: the copy of what is kept about the patron
/// brings the record without the password hash, the loans, holds and account, and the
/// logged export itself.
fn exporting_brings_everything_kept(store: &ElzevirStore, ana: PatronId) {
    assert_eq!(
        store.apply(StaffId(1), PatronCommand::Export(ana)).unwrap(),
        PatronOutput::Exported(ana)
    );
    let document = store.export(ana).unwrap().unwrap();
    let at = |path: &str| document.pointer(path).unwrap();
    assert_eq!(at("/format"), "elzevir-patron-export/1");
    assert_eq!(at("/patron/cardnumber"), "A0001");
    assert_eq!(at("/patron/opac_password"), true);
    assert!(document.pointer("/patron/password_hash").is_none());
    assert!(document.pointer("/patron/row_version").is_none());
    let count = |list: &str| at(list).as_array().unwrap().len();
    assert!(count("/loans") > 0 && count("/holds") > 0);
    assert_eq!(count("/account_lines"), 3);
    assert!(at("/loans/0/item_barcode").is_string());
    assert_eq!(at("/record_access/0/kind"), "patrons.export");
    let text = document.to_string();
    assert!(!text.contains("$2a$08$") && !text.contains("A0006"));
}

/// docs/specs/circulation/lgpd.md, items 1 to 7, on the migrated library: the patron's
/// data leaves the record, the history and the audit log; another patron's stays.
fn anonymizing_keeps_the_history_without_the_patron(store: &ElzevirStore, dir: &tempfile::TempDir) {
    let ana = PatronId(
        rows(
            store,
            "SELECT id || '' FROM patrons WHERE cardnumber = 'A0001'",
        )
        .first()
        .unwrap()
        .parse()
        .unwrap(),
    );
    let anonymize = || {
        store
            .submit(WriteCommand::Patrons(PatronCommand::Anonymize(ana)))
            .unwrap()
            .wait()
    };
    assert!(matches!(
        anonymize(),
        Err(CommandFailed::Rejected(WriteRefusal::Patrons(
            PatronRefusal::HasLoans
        )))
    ));
    exporting_brings_everything_kept(store, ana);
    // The desk takes the Item back and cancels the holds.
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "DELETE FROM loans WHERE patron_id = {0}; DELETE FROM holds WHERE patron_id = {0};",
            ana.0
        ))
        .unwrap();
    assert!(matches!(
        anonymize(),
        Ok(WriteOutput::Patrons(PatronOutput::Anonymized(_)))
    ));
    assert_eq!(
        rows(
            store,
            &format!(
                "SELECT cardnumber || '|' || surname || '|' || coalesce(first_name, '-') || '|'
                     || coalesce(email, '-') || '|' || coalesce(password_hash, '-') || '|'
                     || (anonymized_at IS NOT NULL)
                 FROM patrons WHERE id = {}",
                ana.0
            )
        ),
        [format!("anon-{}||-|-|-|1", ana.0)]
    );
    // The returned loan and the account stay, without a name.
    assert_eq!(
        rows(
            store,
            "SELECT count(*) || '|' || count(patron_id) FROM returned_loans"
        ),
        ["4|0"]
    );
    assert_eq!(
        rows(
            store,
            &format!(
                "SELECT count(*) || '' FROM account_lines WHERE patron_id = {}",
                ana.0
            )
        ),
        ["3"]
    );
    assert_eq!(store.export(ana).unwrap(), None);
    let log = rows(store, "SELECT command FROM audit_log").join("\n");
    for private in [
        "A0001",
        "Ana Maria",
        "Acácias",
        "ana@example.org",
        "$2a$08$",
    ] {
        assert!(!log.contains(private), "{private} still in the audit log");
    }
    // Another patron's data is untouched.
    assert!(log.contains("A0006") && log.contains("elisa@example.org"));
    assert!(matches!(
        anonymize(),
        Err(CommandFailed::Rejected(WriteRefusal::Patrons(
            PatronRefusal::UnknownPatron
        )))
    ));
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

/// docs/specs/circulation/any-edition.md, item 16.
#[test]
fn a_group_of_holds_comes_as_one_request_and_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let zone = TimeZone::get("America/Sao_Paulo").unwrap();
    let mut plan = plan(&with_hold_groups()[..], date(2026, 11, 26), &zone).unwrap();
    // An independent hold of the same patron on record 10, before the grouped one.
    let mut separate = plan
        .holds
        .iter()
        .find(|h| h.reserve_id == 1)
        .unwrap()
        .clone();
    separate.reserve_id = 7;
    separate.placed_on = date(2026, 11, 1);
    separate.item_level = true;
    separate.item = Some(elzevir_app::koha_migration::KohaItem {
        itemnumber: 100,
        barcode: None,
    });
    let grouped = plan.holds.iter_mut().find(|h| h.reserve_id == 1).unwrap();
    grouped.item_level = true;
    grouped.item = Some(elzevir_app::koha_migration::KohaItem {
        itemnumber: 101,
        barcode: None,
    });
    // Patron 1 also has hold 3 waiting on record 11.
    let mut queued = separate.clone();
    queued.reserve_id = 8;
    queued.borrowernumber = 1;
    queued.biblionumber = 11;
    queued.item_level = false;
    queued.item = None;
    plan.holds.insert(0, separate);
    plan.holds.push(queued);
    migrate(&store, &plan);
    // The Items come only when their type is known.
    store
        .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
            NamedCode {
                table: CodeTable::ItemType,
                code: "LIVRO".to_owned(),
                name: "Livro".to_owned(),
            },
        ])))
        .unwrap()
        .wait()
        .unwrap();
    let options = ImportOptions {
        origin: Some("koha".into()),
        matching: Some(Matching::new(MatchRule::KohaBiblionumber)),
        ..ImportOptions::default()
    };
    import_marc_text(CATALOG.as_bytes(), &store, &options).unwrap();
    let done = circulate(&store, &plan);
    assert_eq!((done.holds, done.groups), (7, 1), "{done:?}");
    assert_eq!(done.unformed_groups, [8]);
    assert!(done.partial_groups.is_empty());
    let requests = "SELECT p.cardnumber || '|' || r.placed_on || '|' || count(*) || '|'
             || coalesce(r.work_id, 'no work')
         FROM hold_requests r JOIN holds h ON h.request_id = r.id
         JOIN patrons p ON p.id = h.patron_id GROUP BY r.id";
    let joined = rows(&store, requests);
    assert_eq!(joined.len(), 1, "{joined:?}");
    assert!(joined[0].ends_with("|2026-11-10|2|no work"), "{joined:?}");

    let again = circulate(&store, &plan);
    assert_eq!((again.holds, again.groups), (0, 0), "{again:?}");
    assert_eq!(again.unformed_groups, [8]);
    assert!(again.partial_groups.is_empty());
    assert_eq!(rows(&store, requests), joined);
    assert_eq!(rows(&store,
        "SELECT k.koha_key || '|' || coalesce(i.barcode, '-') || '|' || coalesce(h.found, 'queued')
         FROM holds h JOIN koha_keys k ON k.local_id = h.id AND k.kind = 31
         LEFT JOIN items i ON i.id = h.item_id WHERE k.koha_key IN ('1','3','7','8') ORDER BY k.koha_key"),
        ["1|B101|queued", "3|B110|W", "7|B100|queued", "8|-|queued"]);

    // A later run can finish a partial request without making a second request.
    plan.hold_groups[0].reserve_ids.push(9);
    assert_eq!(circulate(&store, &plan).partial_groups, [7]);
    let mut late = plan
        .holds
        .iter()
        .find(|h| h.reserve_id == 5)
        .unwrap()
        .clone();
    late.reserve_id = 9;
    plan.holds.push(late);
    let completed = circulate(&store, &plan);
    assert_eq!((completed.holds, completed.groups), (1, 0));
    assert!(completed.partial_groups.is_empty());
    assert_eq!(
        rows(
            &store,
            "SELECT CAST(count(*) AS TEXT) FROM holds WHERE request_id IS NOT NULL GROUP BY request_id"
        ),
        ["3"]
    );
}
