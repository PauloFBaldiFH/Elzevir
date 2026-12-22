// SPDX-License-Identifier: GPL-3.0-or-later
//! The AI Center through the real single writer (docs/specs/interface/assistant.md, 2.10).
#![allow(clippy::unwrap_used, reason = "integration test fixtures")]

use elzevir_app::ai_center::{
    AiCenterCommand, AiCenterError, AiCenterStore as _, AiChange, AiConnection, AiDialect,
    AiFunction, AiLimits, AiProtocol, AiRefusal, AiSettings,
};
use elzevir_app::commands::WriteCommand;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const ADMIN: StaffId = StaffId(1);
const PORTAL: StaffId = StaffId(2);

fn institution() -> (tempfile::TempDir, ElzevirStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let db = rusqlite::Connection::open(dir.path().join("library.db")).unwrap();
    for (id, grant) in [
        (ADMIN.0, Permission::System),
        // Whoever looks after the portal chooses the capture profile, but not the key.
        (PORTAL.0, Permission::OpacAppearance),
    ] {
        db.execute(
            "INSERT INTO staff_accounts (id,login,password_hash) VALUES (?1,'person'||?1,'x')",
            [id],
        )
        .unwrap();
        for grant in [Permission::StaffInterface, grant] {
            db.execute(
                "INSERT INTO staff_permissions VALUES (?1,?2)",
                (id, grant.as_str()),
            )
            .unwrap();
        }
    }
    (dir, store)
}

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("library.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn change(store: &ElzevirStore, change: AiChange) -> Result<AiSettings, AiCenterError> {
    let revision = store.ai_settings().unwrap().revision;
    store.change_ai(ADMIN, AiCenterCommand { revision, change })
}

fn every_choice() -> Vec<AiChange> {
    let model = |name: &str| Some(name.to_owned());
    vec![
        AiChange::Connect(AiConnection {
            provider: "Example".into(),
            protocol: AiProtocol::AnthropicMessages,
            endpoint: "https://api.example.org/v1/messages".into(),
        }),
        AiChange::Models {
            conversation: model("talks"),
            photos: model("sees"),
            suggestions: model("knows"),
        },
        AiChange::Tested {
            model: "talks".into(),
            tools: true,
            image: false,
            dialect: AiDialect::Compatible,
        },
        AiChange::Tested {
            model: "sees".into(),
            tools: false,
            image: true,
            dialect: AiDialect::Compatible,
        },
        AiChange::Functions {
            conversation: true,
            photos: true,
            suggestions: true,
        },
        AiChange::Limits(AiLimits {
            institution: Some(u32::MAX),
            operator: Some(0),
        }),
        AiChange::Patrons(true),
        AiChange::KeySaved { replaced: false },
        AiChange::TurnOn,
    ]
}

#[test]
fn every_choice_survives_a_restart_and_is_in_the_audit() {
    let (dir, store) = institution();
    assert_eq!(store.ai_settings().unwrap(), AiSettings::default());
    let mut last = AiSettings::default();
    for next in every_choice() {
        last = change(&store, next).unwrap();
        assert_eq!(store.ai_settings().unwrap(), last);
    }
    assert_eq!(last.serving(AiFunction::Suggestions), Some("knows"));
    assert_eq!(last.limits.institution, Some(u32::MAX));
    store.shutdown().unwrap();
    let store = open(&dir);
    assert_eq!(store.ai_settings().unwrap(), last);
    store.shutdown().unwrap();

    let db = rusqlite::Connection::open(dir.path().join("library.db")).unwrap();
    let mut query = db
        .prepare("SELECT kind FROM audit_log WHERE actor=1 ORDER BY seq")
        .unwrap();
    let kinds: Vec<String> = query
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        kinds,
        [
            "ai.connect",
            "ai.models",
            "ai.tested",
            "ai.tested",
            "ai.functions",
            "ai.limits",
            "ai.patrons",
            "ai.key_saved",
            "ai.turn_on"
        ]
    );
}

#[test]
fn questions_about_patrons_stop_when_the_provider_is_another() {
    let (dir, store) = institution();
    let connect = |endpoint: &str| {
        AiChange::Connect(AiConnection {
            provider: "Example".into(),
            protocol: AiProtocol::AnthropicMessages,
            endpoint: endpoint.into(),
        })
    };
    let address = "https://api.example.org/v1/messages";
    change(&store, connect(address)).unwrap();
    assert!(!store.ai_settings().unwrap().patrons, "off until chosen");
    change(&store, AiChange::Patrons(true)).unwrap();
    // The same address, as when only the key is replaced, keeps the choice.
    assert!(change(&store, connect(address)).unwrap().patrons);
    assert!(change(&store, AiChange::TurnOff).unwrap().patrons);
    store.shutdown().unwrap();

    // The step that brought the column runs again and changes nothing.
    let db = rusqlite::Connection::open(dir.path().join("library.db")).unwrap();
    db.execute_batch("PRAGMA user_version = 265;").unwrap();
    drop(db);
    let store = open(&dir);
    assert!(store.ai_settings().unwrap().patrons);

    // What the library accepted was about the other provider.
    let elsewhere = connect("https://elsewhere.example.org/v1/messages");
    assert!(!change(&store, elsewhere).unwrap().patrons);
    assert!(!store.ai_settings().unwrap().patrons);
}

#[test]
fn a_refused_change_saves_and_logs_nothing() {
    let (dir, store) = institution();
    change(&store, every_choice().remove(0)).unwrap();
    let before = store.ai_settings().unwrap();
    let off = |revision| AiCenterCommand {
        revision,
        change: AiChange::TurnOff,
    };
    assert!(matches!(
        store.change_ai(ADMIN, off(0)),
        Err(AiCenterError::Refused(AiRefusal::Stale { current: 1 }))
    ));
    assert!(matches!(
        change(&store, AiChange::TurnOn),
        Err(AiCenterError::Refused(AiRefusal::NoFunction))
    ));
    for person in [PORTAL, StaffId(999)] {
        assert!(matches!(
            store.change_ai(person, off(1)),
            Err(AiCenterError::Denied)
        ));
    }
    // A command with no person behind it, such as an import, changes nothing either.
    let nobody = WriteCommand::AiCenter(Box::new(off(1)));
    assert!(store.submit(nobody).unwrap().wait().is_err());
    assert_eq!(store.ai_settings().unwrap(), before);
    let db = rusqlite::Connection::open(dir.path().join("library.db")).unwrap();
    let logged: i64 = db
        .query_row("SELECT count(*) FROM audit_log", [], |row| row.get(0))
        .unwrap();
    assert_eq!(logged, 1);
}

#[test]
fn a_change_cannot_come_in_as_text() {
    let command = WriteCommand::AiCenter(Box::new(AiCenterCommand {
        revision: 0,
        change: AiChange::TurnOff,
    }));
    let text = serde_json::to_string(&command).unwrap();
    assert!(serde_json::from_str::<WriteCommand>(&text).is_err());
}
