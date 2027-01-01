// SPDX-License-Identifier: GPL-3.0-or-later
//! A library whose academic system calls the staff API, for the tests of what it reads and
//! writes. Everybody is fictional.

use std::net::SocketAddr;
use std::path::Path;

use crate::running_server::{Server, request, start};
use base64::Engine as _;
use elzevir_app::catalog::{CatalogCommand, CatalogReader as _};
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::modules::{ModuleCommand, ModuleSettings as _};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_app::staff_profiles::{ProfileCommand, ProfileName, Reach, StaffProfiles};
use elzevir_app::system_accounts::{
    Described, NewKey, SystemAccountCommand, SystemAccounts, Words,
};
use elzevir_data::module::Module;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Cpf, Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use rusqlite::Connection;
use serde_json::Value;

const SECRET: &str = "a-fictional-secret";
/// SHA-256 of [`SECRET`].
const SECRET_HASH: &str = "5a4f637c4f4f3d21ade8dcb0246da37839c2869a9e4bf36f0629d7bf62e0f84d";
pub(crate) const CPF: &str = "529.982.247-25";

pub(crate) fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// A patron with everything the API must leave out: a birthday, a note of the staff and an ID
/// number.
fn enrols(
    store: &ElzevirStore,
    (card, surname): (&str, &str),
    branch: BranchId,
    category: PatronCategoryId,
    cpf: Option<&str>,
) -> PatronId {
    let fields = PatronFields {
        cardnumber: card.to_owned(),
        surname: surname.to_owned(),
        first_name: Some("Zebedeu".to_owned()),
        preferred_name: None,
        second_email: None,
        external_id: Some(format!("ACAD-{card}")),
        cpf: cpf.map(|cpf| Cpf::parse(cpf).unwrap()),
        date_of_birth: Some(date(1999, 4, 3)),
        email: Some("zebedeu@example.org".to_owned()),
        phone: None,
        mobile_number: None,
        address: Some("Rua Inventada, 7".to_owned()),
        branch,
        category,
        enrolled: date(2026, 1, 31),
        expires: None,
        staff_note: Some("a note of the staff".to_owned()),
        reading_history: ReadingHistory::Kept,
        extra: Vec::new(),
    };
    let add = WriteCommand::Patrons(PatronCommand::Add(Box::new(fields)));
    match submit(store, add) {
        WriteOutput::Patrons(PatronOutput::Added(patron)) => patron,
        other => panic!("no patron: {other:?}"),
    }
}

/// The library, with the academic system reaching the first branch only.
pub(crate) struct Library {
    pub(crate) dir: tempfile::TempDir,
    server: Option<Server>,
    pub(crate) address: SocketAddr,
    pub(crate) bearer: String,
    /// The one with the reach of nothing but the catalog.
    pub(crate) without_patrons: String,
    pub(crate) contract: Value,
    pub(crate) branch: BranchId,
    pub(crate) category: PatronCategoryId,
    /// Of the branch the system reaches.
    pub(crate) near: PatronId,
    /// Of another one.
    pub(crate) far: PatronId,
}

/// Opens the account `login` with `permissions` at `branch`, and a key named as it is.
fn system(store: &ElzevirStore, login: &str, permissions: &[Permission], branch: BranchId) {
    let save = ProfileCommand::Save {
        profile: None,
        name: ProfileName::new(login).unwrap(),
        permissions: permissions.iter().copied().collect(),
        second_factor: None,
        read: None,
    };
    StaffProfiles::change(store, StaffId(1), save).unwrap();
    let profiles = store.profiles().unwrap();
    let profile = profiles.iter().find(|one| one.name == login).unwrap().id;
    let open = SystemAccountCommand::Open {
        login: login.to_owned(),
        described: Described {
            purpose: Words::new("Registers who enrolled").unwrap(),
            responsible: Words::new("IT office").unwrap(),
            networks: Vec::new(),
        },
        profile,
        reach: Reach::Only([branch].into()),
    };
    let staff = SystemAccounts::change(store, StaffId(1), open).unwrap();
    let key = NewKey {
        identifier: login.to_owned(),
        secret_hash: SECRET_HASH.to_owned(),
        made_on: date(2026, 1, 1),
        until: date(2099, 1, 1),
    };
    let add = SystemAccountCommand::AddKey { staff, key };
    SystemAccounts::change(store, StaffId(1), add).unwrap();
}

impl Library {
    /// `permissions` are of the academic system.
    pub(crate) fn new(permissions: &[Permission]) -> Self {
        let (dir, store) = crate::common::imported();
        let create = StaffCommand::Create {
            login: "ana".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: Permission::ALL.into_iter().collect(),
        };
        submit(&store, WriteCommand::Staff(create));
        let switch = ModuleCommand::Switch {
            module: Module::StaffApi,
            on: true,
            row_version: 0,
        };
        store.change_module(StaffId(1), switch).unwrap();
        let second = CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::Branch,
            code: "SECOND".to_owned(),
            name: "Second branch".to_owned(),
        }]);
        submit(&store, WriteCommand::Catalog(second));
        let branches = store.codes().unwrap().branches;
        let (branch, other) = (branches[0].id, branches[1].id);
        let rules = [
            ("reservesallowed", "5"),
            ("holds_per_record", "5"),
            ("onshelfholds", "1"),
        ];
        let rules = RuleChange {
            scope: RuleScopeKey::default(),
            values: rules
                .map(|(name, value)| (name.to_owned(), Some(value.to_owned())))
                .into(),
        };
        let rules = CirculationCommand::SetRules(rules);
        submit(&store, WriteCommand::Circulation(rules));
        let create = CategoryChange::Create {
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        };
        let create = WriteCommand::Patrons(PatronCommand::ChangeCategory(create));
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) =
            submit(&store, create)
        else {
            panic!("no category");
        };
        let near = enrols(&store, ("Z1", "Quintanilha"), branch, category, Some(CPF));
        let far = enrols(&store, ("Z2", "Longarina"), other, category, None);
        system(&store, "academic", permissions, branch);
        system(&store, "shelves", &[], branch);
        store.shutdown().unwrap();
        fixture(&dir.path().join("elzevir.db"), branch, near);
        let (server, address) = start(dir.path());
        let contract = request(address, "GET", "/api/v1/staff/openapi.json", "", "");
        Self {
            server: Some(server),
            address,
            bearer: token(address, "academic"),
            without_patrons: token(address, "shelves"),
            contract: read(&contract),
            dir,
            branch,
            category,
            near,
            far,
        }
    }

    /// Calls `path`, written in the contract as `as_written`: the answer with this status, as
    /// the contract says it is.
    #[track_caller]
    pub(crate) fn asks(&self, method: &str, path: (&str, &str), sent: &str, status: u16) -> Value {
        self.asks_with("", method, path, sent, status)
    }

    /// The same, with more lines of header.
    #[track_caller]
    pub(crate) fn asks_with(
        &self,
        head: &str,
        method: &str,
        (as_written, path): (&str, &str),
        sent: &str,
        status: u16,
    ) -> Value {
        let answer = self.sends((&self.bearer, head), method, path, sent);
        assert!(
            answer.starts_with(&format!("HTTP/1.0 {status} ")),
            "{path} {sent}: {answer}"
        );
        assert_eq!(
            crate::running_server::header(&answer, "cache-control"),
            Some("no-store")
        );
        let body = read(&answer);
        let schema = &self.contract["paths"][as_written][method.to_lowercase()]["responses"]
            [status.to_string()]["content"]["application/json"]["schema"];
        assert!(!schema.is_null(), "{as_written} {status} is not described");
        if let Err(error) = crate::contract::fits(&self.contract, schema, &body) {
            panic!("{path}: {error}");
        }
        body
    }

    pub(crate) fn answers(&self, bearer: &str, method: &str, path: &str, sent: &str) -> String {
        self.sends((bearer, ""), method, path, sent)
    }

    fn sends(&self, (bearer, more): (&str, &str), method: &str, path: &str, sent: &str) -> String {
        let head =
            format!("Authorization: Bearer {bearer}\r\nContent-Type: application/json\r\n{more}");
        request(self.address, method, path, &head, sent)
    }

    /// Stops the server and starts it again.
    pub(crate) fn starts_again(&mut self) {
        self.while_stopped(|_| ());
    }

    /// Changes the library by `change` with the server stopped, and starts it again.
    pub(crate) fn while_stopped<T>(&mut self, change: impl FnOnce(&ElzevirStore) -> T) -> T {
        self.server = None;
        let file = self.dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&file, &StoreConfig::default(), ElzevirHandler).unwrap();
        let changed = change(&store);
        store.shutdown().unwrap();
        let (server, address) = start(self.dir.path());
        self.server = Some(server);
        self.address = address;
        self.bearer = token(address, "academic");
        changed
    }

    pub(crate) fn finds(&self, sent: &Value, status: u16) -> Value {
        let sent = sent.to_string();
        let lookup = "/api/v1/staff/patrons/lookup";
        self.asks("POST", (lookup, lookup), &sent, status)
    }

    pub(crate) fn database(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// How many lines of the History of `patron` are of the system reading it.
    pub(crate) fn opened(&self, patron: PatronId) -> i64 {
        let sql = "SELECT count(*) FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
                   WHERE e.entity_kind = 5 AND e.entity_id = ?1
                     AND l.kind IN ('patrons.view', 'patrons.view_listed')";
        self.database()
            .query_row(sql, [patron.0], |row| row.get(0))
            .unwrap()
    }
}

#[track_caller]
pub(crate) fn read(answer: &str) -> Value {
    let body = answer.split_once("\r\n\r\n").unwrap().1;
    serde_json::from_str(body).unwrap_or_else(|_| panic!("{answer}"))
}

fn token(address: SocketAddr, identifier: &str) -> String {
    let pair = format!("{identifier}:{SECRET}");
    let pair = base64::engine::general_purpose::STANDARD.encode(pair);
    let head = format!(
        "Authorization: Basic {pair}\r\nContent-Type: application/x-www-form-urlencoded\r\n"
    );
    let grant = "grant_type=client_credentials";
    let given = read(&request(
        address,
        "POST",
        "/api/v1/staff/tokens",
        &head,
        grant,
    ));
    given["access_token"].as_str().unwrap().to_owned()
}

/// Item 1 on loan to `patron`, who owes and is restricted; Item 2 with a barcode of its own,
/// a hold on it and another on its record, and a note of the staff.
fn fixture(database: &Path, BranchId(branch): BranchId, PatronId(patron): PatronId) {
    Connection::open(database)
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
                 VALUES (1, {patron}, {branch}, '2026-12-01T10:00:00-03:00[America/Sao_Paulo]',
                         '2099-12-15T23:59:00-03:00[America/Sao_Paulo]', 0);
             UPDATE items SET barcode = 'A/1 ç' WHERE id = 2;
             INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                                created_at)
                 SELECT {patron}, instance_id, id, {branch}, 1, '2026-12-01',
                        '2026-12-01T10:00:00-03:00[America/Sao_Paulo]'
                 FROM items WHERE id = 2;
             INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, branch_id,
                                        created_at, updated_at)
                 VALUES ({patron}, 'MANUAL', 1847, 1847, {branch},
                         '2026-12-01T10:00:00-03:00[America/Sao_Paulo]',
                         '2026-12-01T10:00:00-03:00[America/Sao_Paulo]');
             INSERT INTO patron_restrictions (patron_id, kind, created_at)
                 VALUES ({patron}, 'SUSPENSION', '2026-12-01T10:00:00-03:00[America/Sao_Paulo]');"
        ))
        .unwrap();
}
