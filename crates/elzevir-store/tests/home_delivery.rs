// SPDX-License-Identifier: GPL-3.0-or-later
//! Books taken to patrons at home, through the real store
//! (docs/specs/circulation/home-delivery.md). Every person is invented.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::home_delivery::{
    HomeDelivery, HomeDeliveryCommand, HomeDeliveryError, HomeDeliveryOutput, HomeDeliveryRefusal,
    MAX_TEXT, Period, Plan, Service, VisitDetails,
};
use elzevir_app::modules::{ModuleCommand, ModuleError, ModuleRefusal, ModuleSettings};
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory, Retention,
};
use elzevir_app::staff::StaffId;
use elzevir_data::module::Module;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::home_delivery::DayPart;
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::ToSpan as _;
use jiff::civil::{Date, date};

/// An account with the permission, one without it, and one of the other branch.
const VISITS: StaffId = StaffId(1);
const DESK: StaffId = StaffId(2);
const NORTH: StaffId = StaffId(3);

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    today: Date,
    /// Two patrons, and two who help.
    dora: PatronId,
    elias: PatronId,
    gil: PatronId,
    hugo: PatronId,
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn patron(
    store: &ElzevirStore,
    category: elzevir_domain::patron::PatronCategoryId,
    name: &str,
) -> PatronId {
    let fields = PatronFields {
        cardnumber: format!("C-{name}"),
        surname: "Fictícia".to_owned(),
        first_name: Some(name.to_owned()),
        preferred_name: None,
        second_email: None,
        external_id: None,
        cpf: None,
        date_of_birth: None,
        email: None,
        phone: Some("555-0100".to_owned()),
        mobile_number: None,
        address: Some(format!("Rua de {name}, 10")),
        branch: BranchId(1),
        category,
        enrolled: date(2026, 1, 31),
        expires: Some(date(2099, 12, 31)),
        staff_note: None,
        reading_history: ReadingHistory::NotKept,
        extra: Vec::new(),
    };
    match submit(
        store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(fields))),
    ) {
        WriteOutput::Patrons(PatronOutput::Added(id)) => id,
        other => panic!("{other:?}"),
    }
}

impl Library {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let open = || ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let store = open();
        let names = [("B1", "Central"), ("B2", "Norte")].map(|(code, name)| NamedCode {
            table: CodeTable::Branch,
            code: code.to_owned(),
            name: name.to_owned(),
        });
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(names.into())),
        );
        let category = PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Months(12),
        });
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(adults))) =
            submit(&store, WriteCommand::Patrons(category))
        else {
            panic!("no category");
        };
        let people = ["Dora", "Elias", "Gil", "Hugo"].map(|name| patron(&store, adults, name));
        store.shutdown().unwrap();
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(
                "INSERT INTO staff_accounts (id, login, password_hash)
                     VALUES (1, 'ana', 'x'), (2, 'bia', 'x'), (3, 'caio', 'x');
                 INSERT INTO staff_reach VALUES (3);
                 INSERT INTO staff_reach_branches VALUES (3, 2);
                 INSERT INTO staff_permissions (staff_id, permission)
                     VALUES (1, 'staff_interface'), (1, 'home_delivery'), (1, 'system'),
                            (1, 'operate_desk'), (2, 'staff_interface'), (2, 'operate_desk'),
                            (3, 'staff_interface'), (3, 'home_delivery');
                 INSERT INTO module_settings (module, is_on, row_version)
                     VALUES ('home_delivery', 1, 1);",
            )
            .unwrap();
        let [dora, elias, gil, hugo] = people;
        Self {
            store: open(),
            dir,
            today: jiff::Zoned::now().date(),
            dora,
            elias,
            gil,
            hugo,
        }
    }

    fn does(
        &self,
        command: HomeDeliveryCommand,
    ) -> Result<HomeDeliveryOutput, HomeDeliveryRefusal> {
        match self.store.change_home_delivery(VISITS, command) {
            Ok(output) => Ok(output),
            Err(HomeDeliveryError::Refused(refusal)) => Err(refusal),
            Err(other) => panic!("{other:?}"),
        }
    }

    fn join(&self, patron: PatronId) {
        let plan = plan();
        let agreed = true;
        self.does(HomeDeliveryCommand::Join {
            patron,
            plan,
            agreed,
        })
        .unwrap();
    }

    fn helps(&self, patron: PatronId, chooses: bool, delivers: bool) {
        let command = HomeDeliveryCommand::Help {
            patron,
            chooses,
            delivers,
        };
        self.does(command).unwrap();
    }

    fn service(&self, patron: PatronId) -> Option<Service> {
        self.store.service(patron, self.today).unwrap()
    }

    fn visit(
        &self,
        patron: PatronId,
        days: i64,
        who: (Option<PatronId>, Option<PatronId>),
    ) -> Result<(), HomeDeliveryRefusal> {
        let visit = VisitDetails {
            day: self.today.saturating_add(days.days()),
            part: DayPart::Morning.name().to_owned(),
            chooser: who.0,
            deliverer: who.1,
        };
        self.does(HomeDeliveryCommand::AddVisit { patron, visit })
            .map(|_| ())
    }

    fn sql(&self, sql: &str) {
        let path = self.dir.path().join("elzevir.db");
        rusqlite::Connection::open(path)
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }

    fn count(&self, what: &str) -> i64 {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .query_row(&format!("SELECT count(*) FROM {what}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    }

    /// The daily run.
    fn night(&self) {
        let command = PatronCommand::ApplyRetention {
            today: self.today,
            retention: Retention::default(),
        };
        submit(&self.store, WriteCommand::Patrons(command));
    }
}

fn plan() -> Plan {
    Plan {
        weekday: Some(5),
        weeks: 2,
        materials: "Letra grande".to_owned(),
        subjects: "Jardins".to_owned(),
        authors: "  Autora Fictícia ".to_owned(),
        note: "Portão azul".to_owned(),
    }
}

#[test]
fn nobody_joins_without_agreeing_and_what_is_kept_has_an_end() {
    let library = Library::open();
    let patron = library.dora;
    let join = |plan, agreed| HomeDeliveryCommand::Join {
        patron,
        plan,
        agreed,
    };
    let refused = library.does(join(plan(), false));
    assert_eq!(refused, Err(HomeDeliveryRefusal::NotAgreed));
    let long = Plan {
        note: "é".repeat(MAX_TEXT + 1),
        ..plan()
    };
    let refused = library.does(join(long, true));
    assert_eq!(refused, Err(HomeDeliveryRefusal::TextTooLong));
    assert_eq!(library.service(patron), None);

    library.join(patron);
    let kept = library.service(patron).unwrap();
    assert_eq!(kept.plan.authors, "Autora Fictícia");
    assert_eq!(kept.agreed_on, Some(library.today));
    assert_eq!(kept.until, library.today.saturating_add(12.months()));
    let again = library.does(join(plan(), true));
    assert_eq!(again, Err(HomeDeliveryRefusal::AlreadyIn));
    let stale = HomeDeliveryCommand::Change {
        patron,
        row_version: kept.row_version + 1,
        plan: plan(),
    };
    assert_eq!(library.does(stale), Err(HomeDeliveryRefusal::Stale));
    let nobody = HomeDeliveryCommand::Agree {
        patron: library.elias,
        row_version: 1,
    };
    assert_eq!(library.does(nobody), Err(HomeDeliveryRefusal::NotIn));
    // What was typed about a person is never in the log (item 16).
    assert_eq!(library.count("audit_log WHERE command LIKE '%azul%'"), 0);
    assert_eq!(library.count("audit_log WHERE command LIKE '%Jardins%'"), 0);
}

#[test]
fn a_visit_has_a_day_and_helpers_who_do_what_it_asks() {
    let library = Library::open();
    let (dora, gil, hugo) = (library.dora, library.gil, library.hugo);
    library.join(dora);
    library.helps(gil, true, false);
    library.helps(hugo, false, true);
    let refusals = [
        (3, (Some(hugo), None), HomeDeliveryRefusal::NotAHelper),
        (-31, (None, None), HomeDeliveryRefusal::TooOld { days: 30 }),
        (
            400,
            (None, None),
            HomeDeliveryRefusal::AfterTheEnd {
                until: library.today.saturating_add(12.months()),
            },
        ),
    ];
    for (days, who, refusal) in refusals {
        assert_eq!(library.visit(dora, days, who), Err(refusal));
    }
    library.visit(dora, 3, (Some(gil), Some(hugo))).unwrap();
    let taken = library.visit(dora, 3, (None, None));
    assert_eq!(taken, Err(HomeDeliveryRefusal::Taken));
    library.visit(dora, -2, (None, None)).unwrap();

    let visits = library.service(dora).unwrap().visits;
    let days: Vec<_> = visits.iter().map(|visit| visit.day).collect();
    let after = |days: i64| library.today.saturating_add(days.days());
    assert_eq!(days, [after(3), after(-2)]);
    let first = visits.first().unwrap();
    assert_eq!(first.chooser.as_ref().map(|one| one.patron), Some(gil));

    // Who no longer takes the books leaves the visits ahead.
    let command = HomeDeliveryCommand::StopHelping { patron: hugo };
    let done = library.does(command.clone()).unwrap();
    assert_eq!(
        done,
        HomeDeliveryOutput::HelpsNoMore {
            patron: hugo,
            visits: 1
        }
    );
    assert_eq!(library.does(command), Err(HomeDeliveryRefusal::NotAHelper));
    let visits = library.service(dora).unwrap().visits;
    assert_eq!(visits.first().unwrap().deliverer, None);
    let named = format!("audit_log WHERE command LIKE '%\"deliverer\":{}%'", hugo.0);
    assert_eq!(library.count(&named), 0);
}

#[test]
fn the_list_has_the_visits_and_who_needs_something() {
    let library = Library::open();
    let (dora, elias, gil) = (library.dora, library.elias, library.gil);
    library.join(dora);
    library.join(elias);
    library.helps(gil, true, true);
    library.visit(dora, 1, (None, Some(gil))).unwrap();
    library.visit(dora, 20, (None, None)).unwrap();
    let period = |helper| Period {
        from: library.today,
        to: library.today.saturating_add(6.days()),
        helper,
    };
    let rounds = library
        .store
        .rounds(VISITS, period(Some(gil)), library.today)
        .unwrap();
    let line = rounds.visits.first().unwrap();
    assert_eq!((rounds.visits.len(), line.person.patron), (1, dora));
    assert_eq!(line.address.as_deref(), Some("Rua de Dora, 10"));
    assert_eq!((line.phones.len(), line.note.as_str()), (1, "Portão azul"));
    let waiting: Vec<_> = (rounds.waiting.iter())
        .map(|one| (one.person.patron, one.no_visit.is_some(), one.ending))
        .collect();
    assert_eq!(waiting, [(elias, true, false)]);

    // Another branch sees none of them.
    let rounds = library
        .store
        .rounds(NORTH, period(None), library.today)
        .unwrap();
    assert_eq!((rounds.visits.len(), rounds.waiting.len()), (0, 0));
    assert!(
        library
            .store
            .helpers(NORTH, library.today)
            .unwrap()
            .is_empty()
    );
    let out = library
        .store
        .change_home_delivery(NORTH, HomeDeliveryCommand::StopHelping { patron: gil });
    assert_eq!(out, Err(HomeDeliveryError::OutOfSight(BranchId(1))));
    let denied = library
        .store
        .change_home_delivery(DESK, HomeDeliveryCommand::StopHelping { patron: gil });
    assert_eq!(denied, Err(HomeDeliveryError::Denied));
}

#[test]
fn everything_goes_with_the_service_and_the_log_forgets_who_it_was() {
    let library = Library::open();
    let (dora, gil) = (library.dora, library.gil);
    library.helps(gil, true, true);
    library.join(dora);
    library.visit(dora, 1, (Some(gil), Some(gil))).unwrap();
    let row_version = library.service(dora).unwrap().row_version;
    let end = HomeDeliveryCommand::End {
        patron: dora,
        row_version,
    };
    let done = library.does(end).unwrap();
    assert_eq!(
        done,
        HomeDeliveryOutput::Ended {
            patron: dora,
            visits: 1
        }
    );
    assert_eq!(library.service(dora), None);
    for table in ["home_delivery_visits", "home_delivery_visit_helpers"] {
        assert_eq!(library.count(table), 0, "{table}");
    }
    let named = format!(
        "audit_log WHERE kind LIKE 'home_delivery.%' AND command LIKE '%\"patron\":{}%'",
        dora.0
    );
    assert_eq!(library.count(&named), 0);
}

#[test]
fn the_daily_run_ends_what_is_past_its_day() {
    let library = Library::open();
    let (dora, elias) = (library.dora, library.elias);
    library.join(dora);
    library.join(elias);
    library.visit(elias, 2, (None, None)).unwrap();
    let day = |days: i64| library.today.saturating_add(days.days());
    library.sql(&format!(
        "UPDATE home_delivery_profiles SET until = '{}' WHERE patron_id = {};
         INSERT INTO home_delivery_visits (patron_id, day, part)
             VALUES ({1}, '{2}', 'morning'), ({3}, '{4}', 'morning'), ({3}, '{5}', 'morning');",
        day(-1),
        dora.0,
        day(4),
        elias.0,
        day(-31),
        day(-30),
    ));
    library.night();
    assert_eq!(library.service(dora), None);
    assert_eq!(library.count("home_delivery_visits"), 2);
    let days: Vec<_> = (library.service(elias).unwrap().visits.iter())
        .map(|visit| visit.day)
        .collect();
    assert_eq!(days, [day(2), day(-30)]);
}

#[test]
fn the_service_follows_a_record_that_is_merged_or_anonymized() {
    let library = Library::open();
    let (dora, elias, gil, hugo) = (library.dora, library.elias, library.gil, library.hugo);
    library.join(elias);
    library.helps(gil, true, false);
    library.helps(hugo, false, true);
    library.visit(elias, 1, (None, Some(hugo))).unwrap();
    let merge = |keeper, name: &str| {
        let command = EnrolmentCommand::Merge {
            keeper,
            cardnumber: format!("C-{name}"),
            today: library.today,
        };
        submit(
            &library.store,
            WriteCommand::Patrons(PatronCommand::Enrolment(command)),
        );
    };
    merge(dora, "Elias");
    merge(gil, "Hugo");
    assert_eq!(library.service(elias), None);
    let kept = library.service(dora).unwrap();
    let visit = kept.visits.first().unwrap();
    assert_eq!(visit.deliverer.as_ref().map(|one| one.patron), Some(gil));
    let helpers = library.store.helpers(VISITS, library.today).unwrap();
    let helps: Vec<_> = helpers
        .iter()
        .map(|one| (one.chooses, one.delivers))
        .collect();
    assert_eq!(helps, [(true, true)]);

    for patron in [dora, gil] {
        let command = PatronCommand::Anonymize(patron);
        submit(&library.store, WriteCommand::Patrons(command));
    }
    for table in ["profiles", "helpers", "visits", "visit_helpers"] {
        let table = format!("home_delivery_{table}");
        assert_eq!(library.count(&table), 0, "{table}");
    }
}

#[test]
fn the_module_stays_on_while_somebody_is_in_the_service() {
    let library = Library::open();
    library.join(library.dora);
    let off = || {
        let command = ModuleCommand::Switch {
            module: Module::HomeDelivery,
            on: false,
            row_version: 1,
        };
        library.store.change_module(VISITS, command)
    };
    assert_eq!(
        off().unwrap_err(),
        ModuleError::Refused(ModuleRefusal::PatronsAtHome(1))
    );
    let row_version = library.service(library.dora).unwrap().row_version;
    library
        .does(HomeDeliveryCommand::End {
            patron: library.dora,
            row_version,
        })
        .unwrap();
    off().unwrap();
}
