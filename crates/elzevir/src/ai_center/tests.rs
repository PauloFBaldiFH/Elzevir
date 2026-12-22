// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used, reason = "synthetic institution fixtures")]

use super::*;
use elzevir_app::{
    ai_center::{AiConnection, AiLimits},
    staff::Permission,
};
use elzevir_store::{ElzevirHandler, StoreConfig};

const ADMIN: StaffId = StaffId(1);
const CATALOGER: StaffId = StaffId(2);
const KEY: &str = "fictional-key-0123456789-wxyz";
const ADDRESS: &str = "https://never-contact.example.org/v1/messages";

struct Library {
    dir: tempfile::TempDir,
    center: AiCenter,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let db = rusqlite::Connection::open(path).unwrap();
        for (id, grant) in [
            (ADMIN.0, Permission::Administration),
            (CATALOGER.0, Permission::Cataloguing),
        ] {
            db.execute(
                "INSERT INTO staff_accounts (id,login,password_hash)
                 VALUES (?1,'person'||?1,'fixture')",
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
        let center = center(dir.path(), Arc::new(store));
        Self { dir, center }
    }

    fn change(&self, change: AiChange) -> Result<AiSettings, CenterError> {
        let revision = self.center.settings().unwrap().revision;
        self.center.change(ADMIN, revision, change)
    }

    fn save_key(&self, key: &str) -> Result<AiSettings, CenterError> {
        let revision = self.center.settings().unwrap().revision;
        self.center.save_key(ADMIN, revision, key)
    }

    fn open(&self) -> bool {
        self.center.station.is_open()
    }

    /// Everything but the key and the last switch.
    fn prepare(&self) {
        let model = || Some("example/model".to_owned());
        for change in [
            connect(ADDRESS),
            AiChange::Models {
                conversation: None,
                photos: model(),
                suggestions: model(),
            },
            AiChange::Tested {
                model: "example/model".into(),
                tools: false,
                image: true,
                dialect: AiDialect::OpenAi,
            },
            AiChange::Functions {
                conversation: false,
                photos: true,
                suggestions: true,
            },
        ] {
            self.change(change).unwrap();
        }
    }

    /// The whole folder of the institution, except the key file, as raw bytes.
    fn holds(&self, text: &str) -> bool {
        std::fs::read_dir(self.dir.path())
            .unwrap()
            .map(|entry| entry.unwrap())
            .filter(|entry| entry.file_name() != crate::ai_key::KEY_FILE)
            .any(|entry| {
                std::fs::read(entry.path())
                    .unwrap()
                    .windows(text.len())
                    .any(|bytes| bytes == text.as_bytes())
            })
    }
}

fn center(folder: &Path, store: Arc<ElzevirStore>) -> AiCenter {
    AiCenter::new(
        folder,
        store,
        PhotoStation::default(),
        Quota {
            file: None,
            zone: jiff::tz::TimeZone::UTC,
        },
    )
}

fn connect(endpoint: &str) -> AiChange {
    AiChange::Connect(AiConnection {
        provider: "Example".into(),
        protocol: AiProtocol::AnthropicMessages,
        endpoint: endpoint.into(),
    })
}

#[test]
fn from_nothing_to_on_and_off_again_without_a_restart() {
    let library = Library::new();
    assert_eq!(library.center.apply().unwrap(), AiState::Off);
    library.prepare();
    assert!(!library.open());
    assert!(matches!(
        library.change(AiChange::TurnOn),
        Err(CenterError::NoKey)
    ));
    library.save_key(KEY).unwrap();
    assert!(!library.open(), "saving a key does not turn AI on");
    library.change(AiChange::TurnOn).unwrap();
    assert!(library.open());

    // Another start of the server finds everything in place.
    let again = center(library.dir.path(), Arc::clone(&library.center.store));
    assert_eq!(again.apply().unwrap(), AiState::On);
    assert!(again.station.is_open());

    library.change(AiChange::TurnOff).unwrap();
    assert!(!library.open());
    library.change(AiChange::TurnOn).unwrap();
    assert!(library.open());
    let revision = library.center.settings().unwrap().revision;
    library.center.remove_key(ADMIN, revision).unwrap();
    assert!(!library.open());
    assert!(library.center.key().unwrap().is_none());
    assert!(!library.center.settings().unwrap().enabled);
}

#[test]
fn a_replaced_key_is_in_force_and_no_key_reaches_the_database() {
    let library = Library::new();
    library.prepare();
    library.save_key(KEY).unwrap();
    library.change(AiChange::TurnOn).unwrap();
    library.save_key("another-fictional-key-9876-abcd").unwrap();
    assert!(library.open());
    let stored = library.center.key().unwrap().unwrap();
    assert_eq!(stored.ending(), Some("abcd"));
    assert!(library.holds("ai.key_saved"), "the audit is in the folder");
    assert!(library.holds(r#""key_saved":{"replaced":true}"#));
    for text in [KEY, "another-fictional-key", "wxyz", "9876-abcd"] {
        assert!(!library.holds(text), "{text}");
    }
}

#[test]
fn a_key_is_never_used_at_another_address() {
    let library = Library::new();
    library.prepare();
    library.save_key(KEY).unwrap();
    library.change(AiChange::TurnOn).unwrap();
    // A restored or edited database names another address, keeping everything else.
    let db = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    db.execute(
        "UPDATE ai_center SET endpoint='https://elsewhere.example.org/v1/messages'",
        [],
    )
    .unwrap();
    assert_eq!(
        library.center.apply().unwrap(),
        AiState::KeyForAnotherAddress
    );
    assert!(!library.open());
    library.change(AiChange::TurnOff).unwrap();
    assert!(matches!(
        library.change(AiChange::TurnOn),
        Err(CenterError::NoKey)
    ));
}

#[test]
fn a_damaged_key_file_leaves_ai_off_and_can_be_replaced() {
    let library = Library::new();
    library.prepare();
    library.save_key(KEY).unwrap();
    library.change(AiChange::TurnOn).unwrap();
    std::fs::write(library.dir.path().join(crate::ai_key::KEY_FILE), "damaged").unwrap();
    assert!(matches!(
        library.center.apply(),
        Err(CenterError::Key(KeyError::Malformed))
    ));
    assert!(!library.open());
    library.save_key(KEY).unwrap();
    assert!(library.open());
    std::fs::remove_file(library.dir.path().join(crate::ai_key::KEY_FILE)).unwrap();
    assert_eq!(library.center.apply().unwrap(), AiState::NoKey);
    assert!(!library.open());
}

#[test]
fn whoever_may_not_administer_changes_neither_the_key_nor_the_choices() {
    let library = Library::new();
    library.prepare();
    library.save_key(KEY).unwrap();
    let revision = library.center.settings().unwrap().revision;
    let denied = |result: Result<AiSettings, CenterError>| {
        assert!(matches!(
            result,
            Err(CenterError::Settings(AiCenterError::Denied))
        ));
    };
    denied(
        library
            .center
            .save_key(CATALOGER, revision, "x-other-key-000"),
    );
    denied(library.center.remove_key(CATALOGER, revision));
    denied(
        library
            .center
            .change(CATALOGER, revision, AiChange::TurnOff),
    );
    // A page left open since before another change does not replace the key either.
    assert!(matches!(
        library
            .center
            .save_key(ADMIN, revision - 1, "x-other-key-000"),
        Err(CenterError::Settings(AiCenterError::Refused(
            AiRefusal::Stale { .. }
        )))
    ));
    let stored = library.center.key().unwrap().unwrap();
    assert_eq!(stored.for_address(ADDRESS), Some(KEY));
    assert_eq!(
        std::fs::read_dir(library.dir.path())
            .unwrap()
            .filter(|entry| entry
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".tmp"))
            .count(),
        0
    );
}

#[test]
fn addresses_inside_the_network_and_key_changes_by_the_side_door_are_refused() {
    let library = Library::new();
    for address in [
        "https://127.0.0.1/v1/messages",
        "https://server.internal/v1/messages",
        "https://name@api.example.org/v1/messages",
        "http://api.example.org/v1/messages",
    ] {
        assert!(matches!(
            library.change(connect(address)),
            Err(CenterError::Settings(AiCenterError::Refused(
                AiRefusal::InvalidAddress
            )))
        ));
    }
    assert!(matches!(
        library.save_key(KEY),
        Err(CenterError::Settings(AiCenterError::Refused(
            AiRefusal::NoProvider
        )))
    ));
    for change in [AiChange::KeySaved { replaced: false }, AiChange::KeyRemoved] {
        assert!(matches!(
            library.change(change),
            Err(CenterError::KeyOperation)
        ));
    }
}

#[test]
fn a_change_of_limits_keeps_the_readers_in_service() {
    let library = Library::new();
    library.prepare();
    library.save_key(KEY).unwrap();
    library.change(AiChange::TurnOn).unwrap();
    let limits = AiLimits {
        institution: Some(10),
        operator: Some(3),
    };
    library.change(AiChange::Limits(limits)).unwrap();
    assert!(library.open());
    assert_eq!(library.center.settings().unwrap().limits, limits);
}
