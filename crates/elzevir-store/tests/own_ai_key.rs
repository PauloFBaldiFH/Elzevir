// SPDX-License-Identifier: GPL-3.0-or-later
//! The AI keys of people through the real single writer
//! (docs/specs/interface/assistant.md, item 2.11).
#![allow(clippy::unwrap_used, reason = "integration test fixtures")]

use elzevir_app::ai_center::{
    AiCenterCommand, AiCenterError, AiCenterStore as _, AiChange, AiConnection, AiDialect,
    AiProtocol, AiRefusal,
};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::own_ai_key::{OwnAi, OwnAiChange, OwnAiCommand, OwnAiStore as _};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const ADMIN: StaffId = StaffId(1);
const ANA: StaffId = StaffId(2);
const BIA: StaffId = StaffId(3);
const SHELVER: StaffId = StaffId(4);

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        for (login, grant) in [
            ("admin", Permission::System),
            ("ana", Permission::Assistant),
            ("bia", Permission::Assistant),
            ("shelver", Permission::Cataloguing),
        ] {
            let create = WriteCommand::Staff(StaffCommand::Create {
                login: login.into(),
                password_hash: "fixture".into(),
                permissions: [Permission::StaffInterface, grant].into(),
            });
            store.submit(create).unwrap().wait().unwrap();
        }
        Self { dir, store }
    }

    fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("library.db")).unwrap()
    }

    fn offer(&self, on: bool) {
        let revision = self.store.ai_settings().unwrap().revision;
        let change = AiChange::OwnKeys(on);
        let command = AiCenterCommand { revision, change };
        self.store.change_ai(ADMIN, command).unwrap();
    }

    fn own(&self, who: StaffId) -> OwnAi {
        let all = self.store.own_ai().unwrap();
        all.into_iter()
            .find_map(|(whose, own)| (whose == who).then_some(own))
            .unwrap_or_default()
    }

    fn change(&self, who: StaffId, change: OwnAiChange) -> Result<OwnAi, AiCenterError> {
        let revision = self.own(who).settings.revision;
        self.store
            .change_own_ai(who, OwnAiCommand { revision, change })
    }
}

fn saved(file: &str, opens: bool) -> OwnAiChange {
    OwnAiChange::KeySaved {
        connection: AiConnection {
            provider: "Example".into(),
            protocol: AiProtocol::ChatCompletions,
            endpoint: "https://api.example.org/v1/chat/completions".into(),
        },
        file: file.into(),
        opens,
    }
}

fn not_offered<T>(outcome: &Result<T, AiCenterError>) -> bool {
    matches!(
        outcome,
        Err(AiCenterError::Refused(AiRefusal::OwnKeysNotOffered))
    )
}

#[test]
fn each_person_changes_only_what_is_theirs() {
    let library = Library::new();
    assert!(not_offered(&library.change(ANA, saved("a", false))));
    library.offer(true);
    library.change(ANA, saved("a", false)).unwrap();
    library.change(BIA, saved("b", false)).unwrap();
    let model = OwnAiChange::Model {
        model: "talks".into(),
    };
    library.change(ANA, model).unwrap();
    let tested = OwnAiChange::Tested {
        model: "talks".into(),
        tools: true,
        dialect: AiDialect::Compatible,
    };
    let ana = library.change(ANA, tested).unwrap();
    assert_eq!(ana.serving(), Some("talks"));
    assert_eq!(library.own(ANA), ana, "what was returned is what is kept");
    assert_eq!(library.own(BIA).serving(), None);
    assert_eq!(library.own(BIA).key_file.as_deref(), Some("b"));

    // Turned off, nothing changes but by taking it away.
    library.offer(false);
    assert!(not_offered(&library.change(ANA, saved("c", false))));
    assert_eq!(library.own(ANA), ana);
    let gone = library.change(ANA, OwnAiChange::KeyRemoved).unwrap();
    assert_eq!(gone, OwnAi::default());
    assert_eq!(library.store.own_ai().unwrap().len(), 1);

    // Two people never share a file.
    library.offer(true);
    assert!(library.change(ANA, saved("b", false)).is_err());
    assert_eq!(library.own(BIA).key_file.as_deref(), Some("b"));
}

#[test]
fn it_takes_the_permission_and_only_an_administrator_opens_it_to_all() {
    let library = Library::new();
    let denied = |outcome| matches!(outcome, Err(AiCenterError::Denied));
    assert!(denied(library.change(SHELVER, saved("s", false))));
    assert!(denied(library.change(ANA, saved("a", true))));
    // The administrator has no permission of the assistant yet.
    assert!(denied(library.change(ADMIN, saved("x", true))));
    assert!(!library.store.ai_settings().unwrap().own_keys);
    let sql = "INSERT INTO staff_permissions VALUES (?1, ?2)";
    library
        .database()
        .execute(sql, (ADMIN.0, Permission::Assistant.as_str()))
        .unwrap();
    library.change(ADMIN, saved("x", true)).unwrap();
    let settings = library.store.ai_settings().unwrap();
    assert!(settings.own_keys && settings.connection.is_none());
    // Someone who lost the permission can still take the key away.
    library.change(ANA, saved("a", false)).unwrap();
    let sql = "DELETE FROM staff_permissions WHERE staff_id = ?1 AND permission = 'assistant'";
    library.database().execute(sql, [ANA.0]).unwrap();
    assert!(denied(library.change(ANA, saved("b", false))));
    library.change(ANA, OwnAiChange::KeyRemoved).unwrap();
}

#[test]
fn turning_ai_off_stops_every_key() {
    let library = Library::new();
    library.offer(true);
    library.change(ANA, saved("a", false)).unwrap();
    let revision = library.store.ai_settings().unwrap().revision;
    let off = AiCenterCommand {
        revision,
        change: AiChange::TurnOff,
    };
    assert!(!library.store.change_ai(ADMIN, off).unwrap().own_keys);
    assert_eq!(
        library.own(ANA).key_file.as_deref(),
        Some("a"),
        "it is kept"
    );
}

#[test]
fn an_account_that_is_gone_or_disabled_has_none() {
    let library = Library::new();
    library.offer(true);
    library.change(ANA, saved("a", false)).unwrap();
    library.change(BIA, saved("b", false)).unwrap();
    let db = library.database();
    db.execute("INSERT INTO disabled_staff (staff_id) VALUES (?1)", [ANA.0])
        .unwrap();
    db.pragma_update(None, "foreign_keys", true).unwrap();
    db.execute("DELETE FROM staff_permissions WHERE staff_id = ?1", [BIA.0])
        .unwrap();
    db.execute("DELETE FROM staff_accounts WHERE id = ?1", [BIA.0])
        .unwrap();
    assert!(library.store.own_ai().unwrap().is_empty());
}

#[test]
fn the_audit_names_the_provider_and_never_the_file() {
    let library = Library::new();
    library.offer(true);
    library.change(ANA, saved("drawn-name", false)).unwrap();
    library.change(ANA, OwnAiChange::KeyRemoved).unwrap();
    let db = library.database();
    let mut rows = db
        .prepare("SELECT kind, command FROM audit_log WHERE kind LIKE 'ai.own_%' ORDER BY seq")
        .unwrap();
    let rows: Vec<(String, String)> = rows
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let kinds: Vec<&str> = rows.iter().map(|(kind, _)| kind.as_str()).collect();
    assert_eq!(
        kinds,
        ["ai.own_keys", "ai.own_key_saved", "ai.own_key_removed"]
    );
    assert!(rows[1].1.contains("api.example.org"));
    assert!(
        rows.iter()
            .all(|(_, command)| !command.contains("drawn-name"))
    );
    let command = serde_json::to_string(&WriteCommand::OwnAi(Box::new(OwnAiCommand {
        revision: 0,
        change: OwnAiChange::KeyRemoved,
    })));
    assert!(serde_json::from_str::<WriteCommand>(&command.unwrap()).is_err());
}

#[test]
fn the_step_runs_again_and_changes_nothing() {
    let library = Library::new();
    library.offer(true);
    library.change(ANA, saved("a", false)).unwrap();
    let before = library.own(ANA);
    library
        .database()
        .execute_batch("PRAGMA user_version = 254;")
        .unwrap();
    let Library { dir, store } = library;
    drop(store);
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let library = Library { dir, store };
    assert!(library.store.ai_settings().unwrap().own_keys);
    assert_eq!(library.own(ANA), before);
}
