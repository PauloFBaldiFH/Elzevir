// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron renewing their own enrolment, through the real store
//! (docs/specs/circulation/self-renewal.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::accounts::{ManualEntry, SendId};
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::plan;
use elzevir_app::notices::{NoticeAbout, NoticeQueue};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, PatronRefusal,
    ReadingHistory,
};
use elzevir_app::restrictions::{RestrictPatron, StaffRestrictionCommand};
use elzevir_app::self_renewal::{OwnEnrolments, OwnRenewal};
use elzevir_app::trail::TrailReader;
use elzevir_domain::account::ManualKind;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::guarantor::{GuaranteeLimits, GuaranteeRule, Guarantor};
use elzevir_domain::patron::{Enrolment, EnrolmentRenewalBase, PatronCategoryId, PatronId};
use elzevir_domain::self_renewal::{BadSelfRenewal, SelfRenewal, SelfRenewalBlock};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use jiff::{ToSpan as _, Zoned};

/// The day the patrons of these tests renew.
const TODAY: Date = date(2026, 12, 23);
/// Koha's default base: the new period starts today.
const NOW: EnrolmentRenewalBase = EnrolmentRenewalBase::Now;

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

fn at(day: Date) -> Zoned {
    format!("{day}T10:00:00-03:00[America/Sao_Paulo]")
        .parse()
        .unwrap()
}

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    category: PatronCategoryId,
}

fn category(store: &ElzevirStore, enrolment: Enrolment) -> PatronCategoryId {
    let done = submit(
        store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: format!("Categoria {enrolment:?}"),
            enrolment,
        })),
    );
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = done else {
        panic!("no category: {done:?}");
    };
    category
}

/// The rule of a library that only says that the patrons of the category may renew.
fn offered() -> SelfRenewal {
    SelfRenewal {
        offered: true,
        ..SelfRenewal::default()
    }
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let done = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Biblioteca Central".to_owned(),
        }),
    );
    let Ok(WriteOutput::Catalog(CatalogOutput::Branch(branch))) = done else {
        panic!("no branch: {done:?}");
    };
    let category = category(&store, Enrolment::Months(12));
    Library {
        dir,
        store,
        branch,
        category,
    }
}

impl Library {
    fn sql(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn set(&self, category: PatronCategoryId, rule: SelfRenewal) -> Result<(), PatronRefusal> {
        let change = CategoryChange::SetSelfRenewal {
            category,
            rule,
            read: None,
        };
        match submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(change)),
        ) {
            Ok(_) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Err(refusal),
            Err(other) => panic!("{other:?}"),
        }
    }

    fn stored(&self, category: PatronCategoryId) -> SelfRenewal {
        self.store
            .categories()
            .unwrap()
            .into_iter()
            .find(|one| one.id == category)
            .unwrap()
            .self_renewal
    }

    /// A fictitious patron whose enrolment ends on `expires`.
    fn patron(&self, cardnumber: &str, category: PatronCategoryId, expires: Date) -> PatronId {
        let done = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: cardnumber.to_owned(),
                surname: "Silva".to_owned(),
                first_name: Some("Ana".to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: Some("ana@example.org".to_owned()),
                phone: None,
                mobile_number: None,
                address: Some("Rua das Flores, 10".to_owned()),
                branch: self.branch,
                category,
                enrolled: date(2026, 1, 31),
                expires: Some(expires),
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        );
        let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = done else {
            panic!("no patron: {done:?}");
        };
        patron
    }

    fn own(&self, patron: PatronId, today: Date) -> OwnRenewal {
        self.store.own_renewal(patron, today, NOW).unwrap().unwrap()
    }

    /// What stops the patron on `today`. The write has to agree with what the account says.
    fn block(&self, patron: PatronId, today: Date) -> Option<SelfRenewalBlock> {
        let block = self.own(patron, today).block;
        if let Some(block) = block {
            assert_eq!(
                self.store
                    .renew_own(patron, (&at(today), false), NOW)
                    .unwrap(),
                Err(PatronRefusal::OwnRenewal(block))
            );
        }
        block
    }

    fn charge(&self, patron: PatronId, cents: i64, send: char) {
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::PostManual(ManualEntry {
                patron,
                kind: ManualKind::Charge,
                amount: Money(cents),
                reason: "Chave perdida".to_owned(),
                barcode: None,
                desk: self.branch,
                at: at(TODAY),
                send: SendId::parse(&send.to_string().repeat(64)).unwrap(),
            })),
        )
        .unwrap();
    }
}

/// Items 1, 5, 8 and 10: nobody may before the library says so; who may gets the period of
/// the category, once, and the History says that the patron did it.
#[test]
fn a_patron_renews_once_when_the_category_offers_it() {
    let library = library();
    let ends = TODAY + 10.days();
    let patron = library.patron("A1", library.category, ends);
    assert_eq!(
        library.block(patron, TODAY),
        Some(SelfRenewalBlock::NotOffered)
    );

    library.set(library.category, offered()).unwrap();
    let own = library.own(patron, TODAY);
    assert_eq!((own.expires, own.block), (ends, None));
    assert_eq!(own.renewed, Some(date(2027, 12, 23)));
    assert_eq!(own.email.as_deref(), Some("ana@example.org"));
    assert_eq!(own.address.as_deref(), Some("Rua das Flores, 10"));
    // From the last day of the enrolment, when the library counts from there.
    let from_expiry = EnrolmentRenewalBase::Expiry;
    let later = library
        .store
        .own_renewal(patron, TODAY, from_expiry)
        .unwrap()
        .unwrap();
    assert_eq!(later.renewed, Some(date(2028, 1, 2)));

    let renewed = library
        .store
        .renew_own(patron, (&at(TODAY), false), NOW)
        .unwrap();
    assert_eq!(renewed, Ok(date(2027, 12, 23)));
    // The button pressed twice: it is too early again.
    assert!(matches!(
        library.block(patron, TODAY),
        Some(SelfRenewalBlock::TooEarly(_))
    ));
    assert_eq!(library.own(patron, TODAY).expires, date(2027, 12, 23));

    let trail = library
        .store
        .trail(AuditEntity::Patron, patron.0, 0, 10)
        .unwrap();
    let entry = &trail.entries[0];
    assert_eq!(entry.kind, "patrons.renew_own_enrolment");
    assert_eq!(entry.actor, None);
    let trail = library
        .store
        .trail(AuditEntity::PatronCategory, library.category.0, 0, 10)
        .unwrap();
    assert_eq!(trail.entries[0].kind, "patrons.set_category_self_renewal");
}

/// Edge cases 1 to 3: the days come from the category, or from the library's warning.
#[test]
fn the_days_are_the_categorys_or_those_of_the_warning() {
    let library = library();
    library.set(library.category, offered()).unwrap();
    let ends = TODAY;
    let patron = library.patron("A1", library.category, ends);
    let warned = |days: u32| {
        library
            .sql()
            .execute(
                "UPDATE circulation_settings SET notify_borrower_departure = ?1",
                [days],
            )
            .unwrap();
    };
    warned(30);
    let first = ends - 30.days();
    assert_eq!(library.own(patron, ends).window, (first, ends));
    assert_eq!(
        library.block(patron, first - 1.days()),
        Some(SelfRenewalBlock::TooEarly(first))
    );
    assert_eq!(library.block(patron, first), None);
    assert_eq!(library.block(patron, ends), None);
    assert_eq!(
        library.block(patron, ends + 1.days()),
        Some(SelfRenewalBlock::TooLate(ends))
    );
    // The library does not warn: only on the last day.
    warned(0);
    assert_eq!(library.own(patron, ends).window, (ends, ends));

    let rule = SelfRenewal {
        days_before: Some(5),
        days_after: 10,
        ..offered()
    };
    library.set(library.category, rule).unwrap();
    let last = ends + 10.days();
    assert_eq!(library.own(patron, ends).window, (ends - 5.days(), last));
    assert_eq!(library.block(patron, last), None);
    assert_eq!(
        library.block(patron, last + 1.days()),
        Some(SelfRenewalBlock::TooLate(last))
    );
}

/// Edge case 4 and item 4: a restriction and the patron's own debt.
#[test]
fn restrictions_and_debts_stop_it() {
    let library = library();
    library.set(library.category, offered()).unwrap();
    library
        .sql()
        .execute(
            "UPDATE circulation_settings SET checkout_debt_limit = 1000",
            [],
        )
        .unwrap();
    let debtor = library.patron("A1", library.category, TODAY);
    library.charge(debtor, 1000, 'a');
    assert_eq!(library.block(debtor, TODAY), None);
    library.charge(debtor, 100, 'b');
    let over = Some(SelfRenewalBlock::Debt {
        owed: Money(1100),
        limit: Money(1000),
    });
    assert_eq!(library.block(debtor, TODAY), over);
    // It takes a debt below the amount of the category.
    for (below, stopped) in [(1100, true), (1200, false), (500, true)] {
        let rule = SelfRenewal {
            debt: Some(Money(below)),
            ..offered()
        };
        library.set(library.category, rule).unwrap();
        assert_eq!(
            library.block(debtor, TODAY).is_some(),
            stopped,
            "below {below}"
        );
    }

    let restricted = library.patron("A2", library.category, TODAY);
    assert_eq!(library.block(restricted, TODAY), None);
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::StaffRestriction(
            StaffRestrictionCommand::Place(RestrictPatron {
                patron: restricted,
                kind: None,
                reason: "Livro molhado".to_owned(),
                patron_text: None,
                until: None,
                at: at(TODAY),
                send: None,
            }),
        )),
    )
    .unwrap();
    assert_eq!(
        library.block(restricted, TODAY),
        Some(SelfRenewalBlock::Restricted)
    );
}

/// Item 4: what the people a patron answers for owe counts too, over the category's limit.
#[test]
fn what_the_guarantees_owe_stops_it() {
    let library = library();
    library.set(library.category, offered()).unwrap();
    let run = |command| submit(&library.store, WriteCommand::Patrons(command)).unwrap();
    run(PatronCommand::ChangeCategory(
        CategoryChange::SetGuarantee {
            category: library.category,
            rule: GuaranteeRule::Allowed,
            may_guarantee: true,
            limits: GuaranteeLimits {
                guarantees: Some(Money(500)),
                family: None,
            },
        },
    ));
    run(PatronCommand::SetRelationships {
        names: vec!["mother".to_owned()],
        read: None,
    });
    let mother = library.patron("M1", library.category, TODAY);
    let child = library.patron("C1", library.category, TODAY);
    run(PatronCommand::SetGuarantors {
        patron: child,
        guarantors: vec![Guarantor::Patron {
            patron: mother,
            relationship: "mother".to_owned(),
        }],
        read: None,
    });
    assert_eq!(library.block(mother, TODAY), None);
    library.charge(child, 600, 'a');
    assert_eq!(
        library.block(mother, TODAY),
        Some(SelfRenewalBlock::Debt {
            owed: Money(600),
            limit: Money(500),
        })
    );
}

/// Edge cases 5 and 7.
#[test]
fn a_renewal_gives_a_later_day_and_needs_a_patron() {
    let library = library();
    for until in [TODAY - 1.days(), TODAY] {
        let fixed = category(&library.store, Enrolment::Until(until));
        library.set(fixed, offered()).unwrap();
        let patron = library.patron(&format!("F{until}"), fixed, TODAY);
        assert_eq!(
            library.block(patron, TODAY),
            Some(SelfRenewalBlock::NoLaterDay)
        );
    }
    let gone = PatronId(999);
    assert_eq!(library.store.own_renewal(gone, TODAY, NOW).unwrap(), None);
    assert_eq!(
        library
            .store
            .renew_own(gone, (&at(TODAY), false), NOW)
            .unwrap(),
        Err(PatronRefusal::UnknownPatron)
    );
}

/// Items 1 and 2: the rule is stored as written and its limits hold in the command.
#[test]
fn the_rule_of_a_category_is_kept_and_limited() {
    let library = library();
    assert_eq!(library.stored(library.category), SelfRenewal::default());
    let rule = SelfRenewal {
        offered: true,
        days_before: Some(0),
        days_after: 7,
        debt: Some(Money(1250)),
        questions: vec![
            "Mora no mesmo endereço?".to_owned(),
            "Ainda estuda aqui?".to_owned(),
        ],
        refusal: "Venha ao balcão.".to_owned(),
    };
    library.set(library.category, rule.clone()).unwrap();
    assert_eq!(library.stored(library.category), rule);

    let bad = SelfRenewal {
        days_after: 40_000,
        ..rule.clone()
    };
    assert_eq!(
        library.set(library.category, bad),
        Err(PatronRefusal::BadSelfRenewal(BadSelfRenewal::Days))
    );
    assert_eq!(library.stored(library.category), rule);
    assert_eq!(
        library.set(PatronCategoryId(999), rule),
        Err(PatronRefusal::UnknownCategory)
    );
}

/// Item 12: the six columns of Koha's categories, on the dump of the fictitious patrons.
#[test]
fn the_switch_brings_the_rule_with_the_category() {
    const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");
    let dump = PATRONS
        .replace(
            "  PRIMARY KEY (`categorycode`)",
            "  `self_renewal_enabled` tinyint(1) NOT NULL DEFAULT 0,
  `self_renewal_availability_start` smallint(6) DEFAULT NULL,
  `self_renewal_if_expired` smallint(6) DEFAULT NULL,
  `self_renewal_fines_block` int(11) DEFAULT NULL,
  `self_renewal_information_message` mediumtext DEFAULT NULL,
  `self_renewal_failure_message` mediumtext DEFAULT NULL,
  PRIMARY KEY (`categorycode`)",
        )
        .replace(
            "'A','default'),",
            "'A','default',1,15,7,12,'Mora no mesmo endereço?|Ainda estuda aqui?','Venha ao balcão.'),",
        )
        .replace(
            "'C','never'),",
            "'C','never',1,NULL,NULL,NULL,NULL,'Your self-renewal can\\'t be processed at this time. Please visit your library to complete your renewal.'),",
        )
        .replace("'I','default');", "'I','default',0,15,7,12,'Uma?','Não.');");
    let plan = plan(
        dump.as_bytes(),
        date(2026, 12, 3),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap();
    let library = library();
    for batch in plan.batches() {
        submit(
            &library.store,
            WriteCommand::Patrons(PatronCommand::MigrateKoha(Box::new(batch))),
        )
        .unwrap();
    }
    let categories = library.store.categories().unwrap();
    let rule = |name: &str| {
        categories
            .iter()
            .find(|category| category.name == name)
            .unwrap()
            .self_renewal
            .clone()
    };
    assert_eq!(
        rule("Adulto"),
        SelfRenewal {
            offered: true,
            days_before: Some(15),
            days_after: 7,
            debt: Some(Money(1200)),
            questions: vec![
                "Mora no mesmo endereço?".to_owned(),
                "Ainda estuda aqui?".to_owned(),
            ],
            refusal: "Venha ao balcão.".to_owned(),
        }
    );
    // The text Koha fills in by itself is left out.
    assert_eq!(rule("Estudante"), offered());
    // Koha does not offer it there.
    assert_eq!(rule("INS"), SelfRenewal::default());
}

/// Items 13 and 14: the message goes once, with the new last day, by the ways the patron
/// chose for the end of the enrolment, else by the first that reaches them.
#[test]
fn who_renews_gets_the_confirmation_by_the_ways_they_chose() {
    let library = library();
    library.set(library.category, offered()).unwrap();
    let sql = library.sql();
    let told = |card: &str, change: &str, phone: bool| -> Vec<(String, Option<String>, String)> {
        let patron = library.patron(card, library.category, TODAY + 10.days());
        if !change.is_empty() {
            sql.execute(change, [patron.0]).unwrap();
        }
        library
            .store
            .renew_own(patron, (&at(TODAY), phone), NOW)
            .unwrap()
            .unwrap();
        // The second press is refused, and queues nothing.
        library
            .store
            .renew_own(patron, (&at(TODAY), phone), NOW)
            .unwrap()
            .unwrap_err();
        let mut notices = sql
            .prepare(
                "SELECT transport, to_address, expires FROM notices
                 WHERE patron_id = ?1 AND kind = 'MEMBERSHIP_RENEWED' ORDER BY id",
            )
            .unwrap();
        notices
            .query_map([patron.0], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let by = |transport: &str, to: Option<&str>| {
        (
            transport.to_owned(),
            to.map(str::to_owned),
            "2027-12-23".to_owned(),
        )
    };
    let email = by("email", Some("ana@example.org"));

    assert_eq!(told("A1", "", false), std::slice::from_ref(&email));
    let number = "UPDATE patrons SET email = NULL, mobile_number = '5511999990000' WHERE id = ?1";
    assert_eq!(
        told("A2", number, true),
        [by("mobile", Some("5511999990000"))]
    );
    assert_eq!(told("A3", number, false), [by("print", None)]);
    let both = "INSERT OR REPLACE INTO due_notice_preferences (patron_id, kind, digest, email, sms)
                VALUES (?1, 'MEMBERSHIP_EXPIRY', 0, 1, 1)";
    assert_eq!(told("A4", both, true), [email, by("print", None)]);

    // The sender reads it with the day it had.
    let pending = library.store.pending_emails(50).unwrap();
    assert!(pending.iter().any(|notice| matches!(
        notice.about,
        NoticeAbout::EnrolmentRenewed(day) if day == date(2027, 12, 23)
    )));
}
