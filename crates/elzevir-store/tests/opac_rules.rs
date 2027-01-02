// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules that hide copies from the public, decided in the database
//! (docs/specs/catalog/opac-visibility.md, items 8 to 17; evolution roadmap item W3-16).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::block_deletion::{BlockDeletion, EmptiedAbove};
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, InstanceChange, InstanceUpdate, ItemData,
    ItemNotes, ItemStatus, NewInstance, NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::export::{RecordSource, marc_record, public_marc_record};
use elzevir_app::holds::{HoldLevel, HoldRequest};
use elzevir_app::item_status::{ItemStatusChange, StatusKind};
use elzevir_app::loans::CheckoutRequest;
use elzevir_app::modules::{
    ModuleCommand, ModuleError, ModuleRefusal, ModuleSettings, ModuleState, ModuleUse,
    RepositoryUse,
};
use elzevir_app::oai::OaiCatalog;
use elzevir_app::opac_rules::{
    HiddenCount, ItemRule, MAX_RULES, OpacRulesCommand, OpacRulesRefusal, OpacRulesStore,
    OpacSight, RuleStatus,
};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::registries::{RegistryChange, RegistryEntry, RegistryList};
use elzevir_app::search::OpacVisibility;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_data::module::Module;
use elzevir_domain::catalog::{BranchId, CollectionId, InstanceId, ItemId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_domain::statement::{Description, EntityKind, EntityRef, Resource, Statement, Value};
use elzevir_marc::Limits;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

/// A copy by its barcode, and what sets it apart.
type Copy<'a> = (&'a str, fn(&mut ItemData));

struct Library {
    _dir: tempfile::TempDir,
    database: std::path::PathBuf,
    store: ElzevirStore,
    branch: BranchId,
}

const ANY_LOST: ItemRule = ItemRule::Status {
    status: RuleStatus::Lost,
    number: None,
};

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&database, &StoreConfig::default(), ElzevirHandler).unwrap();
        let mut library = Self {
            _dir: dir,
            database,
            store,
            branch: BranchId(0),
        };
        for (table, name) in [
            (CodeTable::Branch, "Central"),
            (CodeTable::Branch, "Bairro"),
            (CodeTable::ItemType, "Livros"),
            (CodeTable::ItemType, "Obras raras"),
        ] {
            library.run(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
                NamedCode {
                    table,
                    code: name.to_owned(),
                    name: name.to_owned(),
                },
            ])));
        }
        library.branch = BranchId(library.number("SELECT id FROM branches WHERE name='Central'"));
        library
    }

    /// The same library after its server stopped and started.
    fn reopened(self) -> Self {
        let Self {
            _dir: dir,
            database,
            store,
            branch,
        } = self;
        store.shutdown().unwrap();
        let store = ElzevirStore::open(&database, &StoreConfig::default(), ElzevirHandler).unwrap();
        Self {
            _dir: dir,
            database,
            store,
            branch,
        }
    }

    fn account(&self, login: &str, permissions: &[Permission]) -> StaffId {
        self.run(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: "not a hash".to_owned(),
            permissions: permissions.iter().copied().collect(),
        }));
        StaffId(self.number(&format!(
            "SELECT id FROM staff_accounts WHERE login = '{login}'"
        )))
    }

    fn submit(&self, command: WriteCommand) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        self.store.submit(command).unwrap().wait()
    }

    fn run(&self, command: WriteCommand) -> WriteOutput {
        self.submit(command).unwrap()
    }

    fn number(&self, sql: &str) -> i64 {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [], |row| row.get(0)))
            .unwrap()
    }

    /// What the views in force hide, without the records hidden by their own flag.
    fn hidden_now(&self) -> HiddenCount {
        let count = |sql| u64::try_from(self.number(sql)).unwrap();
        HiddenCount {
            copies: count("SELECT count(*) FROM opac_hidden_items"),
            records: count(
                "SELECT count(*) FROM opac_hidden_instances
                 WHERE id NOT IN (SELECT id FROM instances WHERE opac_hidden = 1)",
            ),
        }
    }

    fn text(&self, sql: &str) -> String {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [], |row| row.get(0)))
            .unwrap()
    }

    /// A fictional record with one Item for each of `items`: the barcode, then what makes
    /// it differ from a common copy of the central branch.
    fn record(&self, title: &str, items: &[Copy<'_>]) -> InstanceId {
        self.described(title, Description::default(), items)
    }

    fn described(&self, title: &str, description: Description, items: &[Copy<'_>]) -> InstanceId {
        let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = self.run(
            WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
                work_title: title.to_owned(),
                work_description: Description::default(),
                hub: None,
                relations: Vec::new(),
                classification: None,
                classification_scheme: None,
                summary: None,
                audience: None,
                languages: Vec::new(),
                contributions: Vec::new(),
                subjects: Vec::new(),
                items: RecordItems::default(),
                source: None,
                instance: NewInstance {
                    title: title.to_owned(),
                    description,
                    ..NewInstance::default()
                },
            }))),
        ) else {
            panic!("no record");
        };
        for (barcode, change) in items {
            let mut item = ItemData {
                issue_statement: None,
                enumeration: None,
                chronology: None,
                barcode: Some((*barcode).to_owned()),
                inventory_number: None,
                home_branch: "Central".to_owned(),
                holding_branch: "Central".to_owned(),
                item_type: "Livros".to_owned(),
                call_number: Some(format!("CH {barcode}")),
                location: Some("Estantes".to_owned()),
                collection: Some("Geral".to_owned()),
                price: None,
                replacement_price: None,
                copy_number: None,
                status: ItemStatus::default(),
                acquired_on: None,
                notes: ItemNotes::default(),
                origin: elzevir_app::catalog::ItemOrigin::default(),
            };
            change(&mut item);
            self.run(WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(
                NewItem { instance, item },
            ))));
        }
        instance
    }

    fn save(
        &self,
        rules: &[ItemRule],
        hide_emptied_records: Option<bool>,
    ) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        self.submit(WriteCommand::OpacRules(OpacRulesCommand::Save {
            rules: rules.to_vec(),
            hide_emptied_records,
            exempt_categories: Vec::new(),
            row_version: self.store.opac_rules().unwrap().row_version,
        }))
    }

    fn hidden_barcodes(&self) -> BTreeSet<String> {
        self.store
            .readers()
            .read(|c| {
                c.prepare("SELECT barcode FROM opac_hidden_items h JOIN items i ON i.id = h.id")?
                    .query_map([], |row| row.get(0))?
                    .collect()
            })
            .unwrap()
    }

    fn is_public(&self, instance: InstanceId) -> bool {
        self.store.instance(instance).unwrap().unwrap().is_public()
    }

    fn item(&self, barcode: &str) -> ItemId {
        ItemId(self.number(&format!("SELECT id FROM items WHERE barcode = '{barcode}'")))
    }

    fn set_lost(&self, barcode: &str, from: i64, to: i64) {
        self.run(WriteCommand::Circulation(
            CirculationCommand::SetItemStatus(ItemStatusChange {
                desk: None,
                item: self.item(barcode),
                kind: StatusKind::Lost,
                from,
                to,
                at: "2026-11-21T10:00:00-03:00[America/Sao_Paulo]"
                    .parse()
                    .unwrap(),
                price: None,
            }),
        ));
    }

    fn cursor(&self) -> i64 {
        self.number("SELECT coalesce(max(id), 0) FROM effect_outbox")
    }

    fn patron(&self, card: &str) -> PatronId {
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = self.run(
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: format!("Categoria {card}"),
                enrolment: Enrolment::Until(date(2027, 12, 31)),
            })),
        ) else {
            panic!("no category");
        };
        let WriteOutput::Patrons(PatronOutput::Added(patron)) = self.run(WriteCommand::Patrons(
            PatronCommand::Add(Box::new(PatronFields {
                preferred_name: None,
                second_email: None,
                external_id: None,
                cardnumber: card.to_owned(),
                surname: "Silva".to_owned(),
                first_name: Some("Ana".to_owned()),
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: self.branch,
                category,
                enrolled: date(2026, 1, 31),
                expires: None,
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            })),
        )) else {
            panic!("no patron");
        };
        patron
    }
}

/// A rule and what makes a copy match it.
type Case = (ItemRule, fn(&mut ItemData));

fn cases(library: &Library) -> Vec<Case> {
    // The place and the collection come to exist with the first copy that names them.
    library.record(
        "Obra do cofre",
        &[("SEED", |item| {
            item.location = Some("Cofre".to_owned());
            item.collection = Some("Reservada".to_owned());
        })],
    );
    let id = |sql: &str| library.number(sql);
    let status = |status, number| ItemRule::Status { status, number };
    let bairro = BranchId(id("SELECT id FROM branches WHERE name = 'Bairro'"));
    vec![
        (ANY_LOST, |item| item.status.lost = 3),
        (status(RuleStatus::Lost, Some(2)), |i| i.status.lost = 2),
        (status(RuleStatus::Damaged, None), |i| i.status.damaged = 1),
        (status(RuleStatus::Withdrawn, Some(1)), |i| {
            i.status.withdrawn = 1;
        }),
        (status(RuleStatus::NotForLoan, Some(-1)), |i| {
            i.status.not_for_loan = -1;
        }),
        (status(RuleStatus::Restricted, None), |i| {
            i.status.restricted = 1;
        }),
        (ItemRule::HomeBranch(bairro), |item| {
            "Bairro".clone_into(&mut item.home_branch);
        }),
        (ItemRule::HoldingBranch(bairro), |item| {
            "Bairro".clone_into(&mut item.holding_branch);
        }),
        (
            ItemRule::Sublocation(elzevir_domain::catalog::SublocationId(id(
                "SELECT sublocation_id FROM items WHERE barcode = 'SEED'",
            ))),
            |item| item.location = Some("Cofre".to_owned()),
        ),
        (
            ItemRule::Collection(CollectionId(id(
                "SELECT collection_id FROM items WHERE barcode = 'SEED'",
            ))),
            |item| item.collection = Some("Reservada".to_owned()),
        ),
        (
            ItemRule::Policy(elzevir_domain::catalog::PolicyId(id(
                "SELECT id FROM circulation_policies WHERE name = 'Obras raras'",
            ))),
            |item| "Obras raras".clone_into(&mut item.item_type),
        ),
    ]
}

#[test]
fn each_criterion_hides_its_copies_and_only_them() {
    let library = Library::new();
    for (number, (rule, matching)) in cases(&library).into_iter().enumerate() {
        library.save(&[], None).unwrap();
        let (hit, kept, alone) = (
            format!("H{number}"),
            format!("K{number}"),
            format!("A{number}"),
        );
        let mixed = library.record("O farol de vidro", &[(&hit, matching), (&kept, |_| ())]);
        let emptied = library.record("Cartas do cais", &[(&alone, matching)]);
        assert!(library.hidden_barcodes().is_empty(), "no rule: {rule:?}");

        let preview = library.store.hidden_by(&[rule], None).unwrap();
        assert!(library.hidden_barcodes().is_empty(), "a preview: {rule:?}");
        library.save(&[rule], None).unwrap();
        assert_eq!(preview, library.hidden_now(), "{rule:?}");
        assert!(preview.records > 0, "{rule:?}");
        let alone_hides = library.store.copies_by_rule().unwrap()[&rule];
        assert_eq!(alone_hides, preview.copies, "{rule:?}");
        let hidden = library.hidden_barcodes();
        assert!(hidden.contains(&hit) && hidden.contains(&alone), "{rule:?}");
        assert!(!hidden.contains(&kept), "{rule:?}");
        assert_eq!(library.store.opac_rules().unwrap().rules, [rule]);
        assert!(library.is_public(mixed), "{rule:?}");
        assert!(!library.is_public(emptied), "{rule:?}");
        // The staff still read every copy; each says whether the public sees it.
        let items = library.store.items(mixed).unwrap();
        let flags: Vec<bool> = items.iter().map(|item| item.opac_hidden).collect();
        assert_eq!(flags, [true, false], "{rule:?}");
    }
}

#[test]
fn a_status_number_matches_itself_and_no_other() {
    let library = Library::new();
    library.record(
        "O farol de vidro",
        &[
            ("L1", |item| item.status.lost = 1),
            ("L2", |item| item.status.lost = 2),
            ("D2", |item| item.status.damaged = 2),
            ("N0", |_| ()),
        ],
    );
    let lost = |number| ItemRule::Status {
        status: RuleStatus::Lost,
        number,
    };
    library.save(&[lost(Some(2))], None).unwrap();
    assert_eq!(library.hidden_barcodes(), ["L2".to_owned()].into());
    library.save(&[lost(None)], None).unwrap();
    assert_eq!(
        library.hidden_barcodes(),
        ["L1".to_owned(), "L2".to_owned()].into()
    );
}

/// A `bf:electronicLocator`, as the MARC mapping writes `856`.
fn locator(address: &str) -> Statement {
    Statement {
        property: "electronicLocator".to_owned(),
        value: Value::Iri(address.to_owned()),
    }
}

fn with(statement: Statement) -> Description {
    Description {
        statements: vec![statement],
        ..Description::default()
    }
}

#[test]
fn a_record_leaves_only_when_the_rules_empty_it() {
    let library = Library::new();
    let lost: fn(&mut ItemData) = |item| item.status.lost = 1;
    let emptied = library.record("Cartas do cais", &[("E1", lost), ("E2", lost)]);
    let without_copies = library.record("Projeto sem exemplar", &[]);
    let on_the_web = library.described(
        "Atas digitais",
        with(locator("https://biblioteca.example/atas.pdf")),
        &[("W1", lost)],
    );
    // The address of a related resource, such as a table of contents, is not the resource.
    let contents = Statement {
        property: "supplementaryContent".to_owned(),
        value: Value::Resource(Resource {
            class: "SupplementaryContent".to_owned(),
            label: None,
            statements: vec![locator("https://biblioteca.example/sumario.pdf")],
        }),
    };
    let related = library.described("Atas impressas", with(contents), &[("W2", lost)]);
    let flags =
        || [emptied, without_copies, on_the_web, related].map(|record| library.is_public(record));
    assert_eq!(flags(), [true; 4]);
    library.save(&[ANY_LOST], None).unwrap();
    assert_eq!(flags(), [false, true, true, false]);
    // The library keeps the records, without their copies.
    library.save(&[ANY_LOST], Some(false)).unwrap();
    assert_eq!(flags(), [true; 4]);
    assert_eq!(library.hidden_barcodes().len(), 4);
    library.save(&[ANY_LOST], Some(true)).unwrap();
    assert_eq!(flags(), [false, true, true, false]);
    // A copy found again brings its record back.
    library.set_lost("E1", 1, 0);
    assert!(library.is_public(emptied));
}

#[test]
fn a_published_deposit_keeps_its_record_public() {
    let library = Library::new();
    let thesis = library.record("Tese do farol", &[("T1", |item| item.status.lost = 1)]);
    library.save(&[ANY_LOST], None).unwrap();
    assert!(!library.is_public(thesis));
    let database = library.database.clone();
    let deposit = |state: &str, published: &str| {
        let connection = rusqlite::Connection::open(&database).unwrap();
        connection
            .execute(
                "INSERT OR REPLACE INTO repo_deposits
                     (id, instance_id, state, created_at, published_at)
                 VALUES (zeroblob(16), ?1, ?2, 1, nullif(?3, ''))",
                rusqlite::params![thesis.0, state, published],
            )
            .unwrap();
    };
    deposit("draft", "");
    assert!(!library.is_public(thesis), "a draft is not public");
    deposit("published", "2");
    assert!(library.is_public(thesis));
}

/// Gives each record a published deposit.
fn publish(raw: &rusqlite::Connection, records: &[InstanceId]) {
    for record in records {
        raw.execute(
            "INSERT INTO repo_deposits (id, instance_id, state, created_at, published_at)
             VALUES (CAST(printf('%016d', ?1) AS BLOB), ?1, 'published', 1, 2)",
            [record.0],
        )
        .unwrap();
    }
}

/// The switch of modules (docs/specs/operations/modules.md, items 21 to 28).
#[test]
fn the_repository_off_hides_the_record_that_had_only_its_deposit() {
    let library = Library::new();
    let thesis = library.record("Tese do farol", &[("T1", |item| item.status.lost = 1)]);
    let on_the_shelf = library.record("Outro livro", &[("O1", |_| ())]);
    let without_deposit = library.record("Cartas do cais", &[("C1", |_| ())]);
    library.save(&[ANY_LOST], None).unwrap();
    let raw = rusqlite::Connection::open(&library.database).unwrap();
    raw.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
    publish(&raw, &[thesis, on_the_shelf]);
    let long_ago = || {
        raw.execute(
            "UPDATE instance_datestamps SET changed_at = '2001-01-01T00:00:00Z'",
            [],
        )
        .unwrap();
    };
    let told_again = |record: InstanceId| {
        library.number(&format!(
            "SELECT changed_at > '2001-01-01T00:00:00Z' FROM instance_datestamps
             WHERE instance_id = {}",
            record.0
        )) == 1
    };
    let admin = library.account("adm", &Permission::ALL);
    let cataloger = library.account("cat", &[Permission::Cataloguing]);
    let store = &library.store;
    let switch = |on, row_version| ModuleCommand::Switch {
        module: Module::Repository,
        on,
        row_version,
    };
    let state = |on, row_version| ModuleState {
        module: Module::Repository,
        on,
        row_version,
    };
    let now = |store: &ElzevirStore| {
        let modules = store.modules().unwrap();
        let mut found = modules
            .into_iter()
            .filter(|state| state.module == Module::Repository);
        found.next().unwrap()
    };
    let kept = ModuleUse::Repository(RepositoryUse {
        published: 2,
        drafts: 0,
        files: 0,
        only_for_deposit: 1,
    });

    // As every library starts; the preview changes nothing.
    assert_eq!(now(store), state(true, 0));
    assert_eq!(
        store
            .use_of(Module::Repository, date(2026, 11, 20))
            .unwrap(),
        kept
    );
    assert!(library.is_public(thesis));

    let before = library.cursor();
    long_ago();
    store.change_module(admin, switch(false, 0)).unwrap();
    assert_eq!(now(store), state(false, 1));
    assert!(!store.module_switches().is_on(Module::Repository));
    assert!(!library.is_public(thesis) && library.is_public(on_the_shelf));
    assert_eq!(
        store.hidden_after(before, OpacSight::Public).unwrap(),
        [thesis]
    );
    assert_eq!(
        [thesis, on_the_shelf, without_deposit].map(told_again),
        [true, true, false]
    );
    // Off, the preview says what would come back.
    assert_eq!(
        store
            .use_of(Module::Repository, date(2026, 11, 20))
            .unwrap(),
        kept
    );

    // Refused, nothing changes.
    let digest = store.digest().unwrap();
    for (actor, command, refusal) in [
        (admin, switch(true, 0), ModuleRefusal::Stale.into()),
        (
            admin,
            switch(false, 1),
            ModuleRefusal::Already { on: false }.into(),
        ),
        (cataloger, switch(true, 1), ModuleError::Denied),
    ] {
        assert_eq!(store.change_module(actor, command), Err(refusal));
    }
    assert_eq!(store.digest().unwrap(), digest);
    assert_eq!(now(store), state(false, 1));
    assert!(!store.module_switches().is_on(Module::Repository));

    // The choice outlives the server.
    let library = library.reopened();
    let store = &library.store;
    assert!(!store.module_switches().is_on(Module::Repository));
    store.change_module(admin, switch(true, 1)).unwrap();
    assert!(store.module_switches().is_on(Module::Repository));
    assert_eq!(now(store), state(true, 2));
    assert!(library.is_public(thesis));
}

#[test]
fn the_effect_says_when_a_copy_was_hidden_and_a_loan_takes_nothing_out() {
    let library = Library::new();
    let mixed = library.record(
        "O farol de vidro",
        &[
            ("H1", |item| item.status.lost = 1),
            ("K1", |_| ()),
            ("K2", |_| ()),
        ],
    );
    let emptied = library.record("Cartas do cais", &[("E1", |item| item.status.lost = 1)]);
    let other = library.record("Outro livro", &[("O1", |_| ())]);
    let before = library.cursor();
    library.save(&[ANY_LOST], None).unwrap();
    // Until the index is written, the record that lost a copy waits with the hidden one.
    assert_eq!(
        library
            .store
            .hidden_after(before, OpacSight::Public)
            .unwrap(),
        [mixed, emptied]
    );
    let _ = other;

    // Indexed: only a change that hides something takes a record out again.
    let indexed = library.cursor();
    assert!(
        library
            .store
            .hidden_after(indexed, OpacSight::Public)
            .unwrap()
            .is_empty()
    );
    let patron = library.patron("000123");
    library.run(WriteCommand::Circulation(CirculationCommand::SetRules(
        RuleChange {
            scope: RuleScopeKey::default(),
            values: [("maxissueqty", "5"), ("issuelength", "14")]
                .iter()
                .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
                .collect(),
        },
    )));
    library.run(WriteCommand::Circulation(CirculationCommand::Checkout(
        CheckoutRequest {
            later_in_list: false,
            chosen_due: None,
            patron,
            barcode: "K1".to_owned(),
            desk: library.branch,
            on_site: false,
            automatic_renewal: false,
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            at: "2026-11-19T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
        },
    )));
    assert!(library.cursor() > indexed, "the loan reindexes the record");
    assert!(
        library
            .store
            .hidden_after(indexed, OpacSight::Public)
            .unwrap()
            .is_empty()
    );
    library.set_lost("K2", 0, 1);
    assert_eq!(
        library
            .store
            .hidden_after(indexed, OpacSight::Public)
            .unwrap(),
        [mixed]
    );
    assert_eq!(library.number("SELECT count(*) FROM opac_copy_changes"), 0);
    // A copy shown again waits for the index, and takes no record out meanwhile.
    let indexed = library.cursor();
    library.set_lost("K2", 1, 0);
    assert!(
        library
            .store
            .hidden_after(indexed, OpacSight::Public)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn harvesters_learn_of_a_record_a_rule_hides_or_shows() {
    let library = Library::new();
    let emptied = library.record("Cartas do cais", &[("E1", |item| item.status.lost = 1)]);
    let other = library.record("Outro livro", &[("O1", |_| ())]);
    let database = library.database.clone();
    let age = || {
        rusqlite::Connection::open(&database)
            .unwrap()
            .execute_batch("UPDATE instance_datestamps SET changed_at = '2000-01-01T00:00:00Z'")
            .unwrap();
    };
    let moved = |instance: InstanceId| {
        library
            .text(&format!(
                "SELECT changed_at FROM instance_datestamps WHERE instance_id = {}",
                instance.0
            ))
            .as_str()
            > "2001"
    };
    let hidden = |instance| library.store.header(instance).unwrap().unwrap().deleted;
    age();
    library.save(&[ANY_LOST], None).unwrap();
    assert!(hidden(emptied) && moved(emptied));
    assert!(!hidden(other) && !moved(other));
    age();
    library.set_lost("E1", 1, 0);
    assert!(!hidden(emptied) && moved(emptied));
    age();
    library.set_lost("E1", 0, 1);
    assert!(hidden(emptied) && moved(emptied));
    age();
    library.save(&[], None).unwrap();
    assert!(!hidden(emptied) && moved(emptied));
    assert!(!moved(other));
}

/// Deletes `instance` with its copies.
fn delete(library: &Library, instance: InstanceId) {
    let block = EntityRef {
        entity: EntityKind::Instance,
        id: instance.0,
    };
    let preview = library.store.deletion_preview(block).unwrap().unwrap();
    assert!(preview.obstacles.is_empty(), "{:?}", preview.obstacles);
    library.run(WriteCommand::Catalog(CatalogCommand::DeleteBlock(
        BlockDeletion {
            block,
            read: preview.read,
            with_items: preview.items > 0,
            emptied: (!preview.emptied.is_empty()).then_some(EmptiedAbove::Stay),
        },
    )));
}

/// The bin asks what the public saw before the record lost its first copy (record-bin.md,
/// item 58).
#[test]
fn a_record_a_rule_hid_is_not_announced_as_withdrawn() {
    let library = Library::new();
    let hidden = library.record(
        "Cartas do cais",
        &[
            ("E1", |item| item.status.lost = 1),
            ("E2", |item| item.status.lost = 1),
        ],
    );
    let shown = library.record(
        "Outro livro",
        &[("O1", |_| ()), ("O2", |item| item.status.lost = 1)],
    );
    library.save(&[ANY_LOST], None).unwrap();
    delete(&library, hidden);
    delete(&library, shown);
    assert!(!library.store.withdrawn(hidden).unwrap());
    assert!(library.store.withdrawn(shown).unwrap());
    // Harvesters are told of both.
    for instance in [hidden, shown] {
        assert!(library.store.header(instance).unwrap().unwrap().deleted);
    }
    assert_eq!(
        library.number("SELECT count(*) FROM opac_record_changes"),
        0
    );
}

#[test]
fn the_public_record_leaves_out_the_hidden_copy_and_the_staff_one_keeps_it() {
    let library = Library::new();
    let mixed = library.record(
        "O farol de vidro",
        &[("K1", |_| ()), ("H1", |item| item.status.lost = 1)],
    );
    library.save(&[ANY_LOST], None).unwrap();
    assert_eq!(library.store.hidden_items(mixed).unwrap(), [1].into());
    let written = |record: Option<elzevir_marc::Record>| {
        let mut bytes = Vec::new();
        record.unwrap().write_iso2709(&mut bytes).unwrap();
        String::from_utf8(bytes).unwrap()
    };
    let limits = Limits::default();
    let public = written(public_marc_record(&library.store, mixed, &limits).unwrap());
    assert!(public.contains("CH K1") && !public.contains("H1"));
    let staff = written(marc_record(&library.store, mixed, &limits).unwrap());
    assert!(staff.contains("CH K1") && staff.contains("CH H1"));
}

#[test]
fn a_hold_placed_before_the_rule_stays_and_its_record_is_no_longer_linked() {
    let library = Library::new();
    library.record("Cartas do cais", &[("E1", |_| ())]);
    let patron = library.patron("000123");
    library.run(WriteCommand::Circulation(CirculationCommand::SetRules(
        RuleChange {
            scope: RuleScopeKey::default(),
            values: [
                ("reservesallowed", "5"),
                ("holds_per_record", "5"),
                ("onshelfholds", "1"),
            ]
            .iter()
            .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
            .collect(),
        },
    )));
    library.run(WriteCommand::Circulation(CirculationCommand::PlaceHold(
        HoldRequest {
            exception: None,
            patron,
            barcode: "E1".to_owned(),
            level: HoldLevel::Record,
            pickup: library.branch,
            until: None,
            note: None,
            from: None,
            at: "2026-11-19T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            send: None,
            by_patron: true,
        },
    )));
    let branch = ItemRule::HomeBranch(library.branch);
    library.save(&[branch], None).unwrap();
    assert_eq!(library.hidden_barcodes(), ["E1".to_owned()].into());
    assert_eq!(library.number("SELECT count(*) FROM holds"), 1);
    assert_eq!(library.number("SELECT count(*) FROM ended_holds"), 0);
}

#[test]
fn a_change_is_refused_whole() {
    let library = Library::new();
    library.save(&[ANY_LOST], None).unwrap();
    let kept = library.store.opac_rules().unwrap();
    let refusal = |result: Result<WriteOutput, CommandFailed<WriteRefusal>>| match result {
        Err(CommandFailed::Rejected(WriteRefusal::OpacRules(refusal))) => refusal,
        other => panic!("not refused: {other:?}"),
    };
    let stale = library.submit(WriteCommand::OpacRules(OpacRulesCommand::Save {
        rules: Vec::new(),
        hide_emptied_records: None,
        exempt_categories: Vec::new(),
        row_version: kept.row_version - 1,
    }));
    assert_eq!(refusal(stale), OpacRulesRefusal::Stale);
    let unknown = ItemRule::Collection(CollectionId(9_999));
    assert_eq!(
        refusal(library.save(&[ANY_LOST, unknown], None)),
        OpacRulesRefusal::Unregistered(unknown)
    );
    let zero = ItemRule::Status {
        status: RuleStatus::Damaged,
        number: Some(0),
    };
    assert_eq!(
        refusal(library.save(&[zero], None)),
        OpacRulesRefusal::NoStatus(RuleStatus::Damaged)
    );
    let many: Vec<ItemRule> = (1..)
        .take(MAX_RULES + 1)
        .map(|number| ItemRule::Status {
            status: RuleStatus::Lost,
            number: Some(number),
        })
        .collect();
    assert_eq!(
        refusal(library.save(&many, None)),
        OpacRulesRefusal::TooMany {
            given: MAX_RULES + 1,
            limit: MAX_RULES
        }
    );
    assert_eq!(library.store.opac_rules().unwrap(), kept);
    // The same rule twice is one rule.
    library.save(&[ANY_LOST, ANY_LOST], None).unwrap();
    assert_eq!(library.store.opac_rules().unwrap().rules, [ANY_LOST]);
}

#[test]
fn a_computer_that_shows_the_hidden_records_still_keeps_the_rules() {
    // docs/specs/catalog/opac-visibility.md, item 31.
    let library = Library::new();
    let emptied = library.record("Cartas do cais", &[("E1", |item| item.status.lost = 1)]);
    let flagged = library.record(
        "O farol de vidro",
        &[("H1", |item| item.status.lost = 1), ("K1", |_| ())],
    );
    library.run(WriteCommand::Catalog(CatalogCommand::UpdateInstance(
        Box::new(InstanceUpdate {
            instance: flagged,
            row_version: library.store.instance(flagged).unwrap().unwrap().version,
            changes: vec![InstanceChange::OpacHidden(true)],
        }),
    )));
    library.save(&[ANY_LOST], None).unwrap();
    let left_out = |sight| library.store.hidden_after(0, sight).unwrap();
    assert_eq!(left_out(OpacSight::Public), [emptied, flagged]);
    assert_eq!(left_out(OpacSight::Exempt), [flagged]);
    // The record comes back when the index drops the copy the rule hid.
    assert_eq!(left_out(OpacSight::Inside), [emptied, flagged]);
    assert!(left_out(OpacSight::InsideExempt).is_empty());
    let copies = |sight| {
        let found = library.store.item_statuses(&[emptied, flagged], sight);
        found.unwrap().len()
    };
    assert_eq!(copies(OpacSight::Inside), 1);
    assert_eq!(copies(OpacSight::InsideExempt), 3);

    // Naming the computers writes again the documents of the flagged records alone.
    let before = library.cursor();
    library.run(WriteCommand::CirculationSettings(
        CirculationSettingsCommand::MigrateKoha {
            values: vec![(
                Choice(ChoiceKey::HiddenRecordsNetworks),
                ChoiceValue::Text("192.0.2.0/24".to_owned()),
            )],
        },
    ));
    assert_eq!(library.cursor() - before, 1);
}

#[test]
fn a_category_the_library_marks_sees_what_the_rules_hide() {
    // docs/specs/catalog/opac-visibility.md, items 26 and 27.
    let library = Library::new();
    let emptied = library.record("Cartas do cais", &[("E1", |item| item.status.lost = 1)]);
    let mixed = library.record(
        "O farol de vidro",
        &[("H1", |item| item.status.lost = 1), ("K1", |_| ())],
    );
    let (exempt, other) = (library.patron("000001"), library.patron("000002"));
    let category = PatronCategoryId(library.number(&format!(
        "SELECT category_id FROM patrons WHERE id = {}",
        exempt.0
    )));
    let save = |categories: Vec<PatronCategoryId>| {
        library.submit(WriteCommand::OpacRules(OpacRulesCommand::Save {
            rules: vec![ANY_LOST],
            hide_emptied_records: None,
            exempt_categories: categories,
            row_version: library.store.opac_rules().unwrap().row_version,
        }))
    };
    save(Vec::new()).unwrap();
    let sight = |patron| library.store.sight_of(patron).unwrap();
    assert_eq!(sight(exempt), OpacSight::Public);

    // The first categories write again the documents of what the rules hide.
    let before = library.cursor();
    save(vec![category, category]).unwrap();
    assert_eq!(
        library.store.opac_rules().unwrap().exempt_categories,
        [category]
    );
    assert_eq!(library.cursor() - before, 2, "the two records");
    assert_eq!(
        (sight(exempt), sight(other)),
        (OpacSight::Exempt, OpacSight::Public)
    );
    assert_eq!(sight(PatronId(9_999)), OpacSight::Public);
    let copies = |sight| {
        let found = library.store.item_statuses(&[emptied, mixed], sight);
        found.unwrap().len()
    };
    assert_eq!(
        (copies(OpacSight::Public), copies(OpacSight::Exempt)),
        (1, 3)
    );
    assert_eq!(
        library.store.hidden_after(0, OpacSight::Public).unwrap(),
        [emptied, mixed]
    );
    assert!(
        library
            .store
            .hidden_after(0, OpacSight::Exempt)
            .unwrap()
            .is_empty()
    );

    // A category that is not there is refused, and one deleted leaves no exemption.
    let unknown = PatronCategoryId(9_999);
    let Err(CommandFailed::Rejected(WriteRefusal::OpacRules(refusal))) =
        save(vec![category, unknown])
    else {
        panic!("not refused");
    };
    assert_eq!(refusal, OpacRulesRefusal::UnknownCategory(unknown));
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(empty))) = library.run(
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Pesquisa".to_owned(),
            enrolment: Enrolment::Until(date(2027, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    save(vec![category, empty]).unwrap();
    library.run(WriteCommand::Patrons(PatronCommand::ChangeCategory(
        CategoryChange::Delete(empty),
    )));
    assert_eq!(
        library.store.opac_rules().unwrap().exempt_categories,
        [category]
    );
}

#[test]
fn deleting_a_registration_deletes_its_rules() {
    let library = Library::new();
    library.run(WriteCommand::Catalog(CatalogCommand::ChangeRegistry(
        RegistryChange::Create {
            list: RegistryList::Collections(library.branch),
            name: "Reservada".to_owned(),
        },
    )));
    let reserved =
        CollectionId(library.number("SELECT id FROM collections WHERE name = 'Reservada'"));
    library
        .save(&[ItemRule::Collection(reserved), ANY_LOST], None)
        .unwrap();
    library.run(WriteCommand::Catalog(CatalogCommand::ChangeRegistry(
        RegistryChange::Delete(RegistryEntry::Collection(reserved)),
    )));
    assert_eq!(library.store.opac_rules().unwrap().rules, [ANY_LOST]);
}

#[test]
fn the_preview_of_several_rules_says_what_saving_them_does() {
    let library = Library::new();
    library.record(
        "O farol de vidro",
        &[("M1", |i| i.status.lost = 1), ("M2", |_| ())],
    );
    library.record(
        "Cartas do cais",
        &[
            ("C1", |i| {
                i.status.lost = 1;
                i.status.damaged = 1;
            }),
            ("C2", |i| i.status.damaged = 2),
        ],
    );
    let flagged = library.record("Obra oculta", &[("F1", |i| i.status.lost = 1)]);
    let row_version = library.store.instance(flagged).unwrap().unwrap().version;
    library.run(WriteCommand::Catalog(CatalogCommand::UpdateInstance(
        Box::new(InstanceUpdate {
            instance: flagged,
            row_version,
            changes: vec![InstanceChange::OpacHidden(true)],
        }),
    )));
    let damaged = ItemRule::Status {
        status: RuleStatus::Damaged,
        number: None,
    };
    let count = |copies, records| HiddenCount { copies, records };
    for (rules, emptied, expected) in [
        (vec![], None, count(0, 0)),
        (vec![ANY_LOST], None, count(3, 0)),
        (vec![ANY_LOST, damaged], None, count(4, 1)),
        (vec![ANY_LOST, damaged], Some(true), count(4, 1)),
        (vec![ANY_LOST, damaged], Some(false), count(4, 0)),
    ] {
        // Whatever was saved before does not count in a preview.
        library.save(&[damaged], Some(false)).unwrap();
        let preview = library.store.hidden_by(&rules, emptied).unwrap();
        assert_eq!(preview, expected, "{rules:?}, {emptied:?}");
        library.save(&rules, emptied).unwrap();
        assert_eq!(library.hidden_now(), expected, "{rules:?}, {emptied:?}");
    }
    let copies = library.store.copies_by_rule().unwrap();
    assert_eq!((copies[&ANY_LOST], copies[&damaged]), (3, 2));
}
