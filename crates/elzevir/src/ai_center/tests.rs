// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used, reason = "synthetic institution fixtures")]

use elzevir_ai::provider::{
    ProviderError,
    dialogue::{Dialogue, Step},
    transport::{Check, ModelList, Probe, Progress, TransportError},
};
use elzevir_app::own_ai_key::OwnAiKeys as _;
use elzevir_app::{
    ai_center::AiLimits,
    ai_control::{AiCause, AiCheck},
    staff::Permission,
};
use elzevir_store::{ElzevirHandler, StoreConfig};

use super::*;

const ADMIN: StaffId = StaffId(1);
const CATALOGER: StaffId = StaffId(2);
const KEY: &str = "fictional-key-0123456789-wxyz";
const OTHER_KEY: &str = "another-fictional-key-9876-abcd";
const ADDRESS: &str = "https://never-contact.example.org/v1/messages";

/// Answers without a network. Each test sets what the next question gets.
#[derive(Clone)]
struct Simulated(Arc<Mutex<Answers>>);

struct Answers {
    models: Result<Vec<&'static str>, TransportError>,
    answer: Check,
    image: Check,
    asked: Vec<String>,
}

impl Provider for Simulated {
    fn models(&self, _: HttpsProvider) -> Waiting<'_, Result<ModelList, TransportError>> {
        let answers = self.0.lock().unwrap();
        let models = listed(&answers.models);
        Box::pin(std::future::ready(models))
    }

    fn probe(&self, _: HttpsProvider, model: String) -> Waiting<'_, Probe> {
        let mut answers = self.0.lock().unwrap();
        answers.asked.push(model);
        let probe = Probe {
            models: listed(&answers.models),
            answer: answers.answer,
            tool: Check::Passed,
            image: answers.image,
            dialect: ChatDialect::Compatible,
        };
        Box::pin(std::future::ready(probe))
    }

    fn converse<'a>(
        &'a self,
        _: &'a HttpsProvider,
        _: &'a mut Dialogue,
        _: &'a mut (dyn FnMut(Progress<'_>) + Send),
    ) -> Waiting<'a, Result<Step, TransportError>> {
        // The conversation itself is tested by its page.
        Box::pin(std::future::ready(Err(ProviderError::InvalidReply.into())))
    }
}

fn listed(names: &Result<Vec<&'static str>, TransportError>) -> Result<ModelList, TransportError> {
    names.clone().map(|names| ModelList {
        names: names.into_iter().map(str::to_owned).collect(),
        complete: true,
    })
}

struct Library {
    dir: tempfile::TempDir,
    store: Arc<ElzevirStore>,
    simulated: Simulated,
    center: AiCenter,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let db = rusqlite::Connection::open(path).unwrap();
        for (id, grant) in [
            (ADMIN.0, Permission::System),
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
        let store = Arc::new(store);
        let simulated = Simulated(Arc::new(Mutex::new(Answers {
            models: Ok(vec!["example/model"]),
            answer: Check::Passed,
            image: Check::Passed,
            asked: Vec::new(),
        })));
        let center = center(dir.path(), Arc::clone(&store), &simulated);
        Self {
            dir,
            store,
            simulated,
            center,
        }
    }

    fn revision(&self) -> i64 {
        self.settings().revision
    }

    fn settings(&self) -> AiSettings {
        self.center.view().unwrap().settings
    }

    fn change(&self, change: AiChange) -> Result<AiSettings, AiControlError> {
        self.center.change(ADMIN, self.revision(), change)
    }

    fn connect(&self, address: &str, key: Option<&str>) -> Result<(), AiControlError> {
        self.center
            .connect(ADMIN, self.revision(), connection(address), key)
    }

    fn open(&self) -> bool {
        self.center.0.station.is_open()
    }

    /// Everything but the last switch.
    fn prepare(&self) {
        self.connect(ADDRESS, Some(KEY)).unwrap();
        self.choose("example/model");
        self.test().unwrap();
        self.change(AiChange::Functions {
            conversation: false,
            photos: true,
            suggestions: true,
        })
        .unwrap();
    }

    fn choose(&self, model: &str) {
        let model = || Some(model.to_owned());
        self.change(AiChange::Models {
            conversation: None,
            photos: model(),
            suggestions: model(),
        })
        .unwrap();
    }

    fn test(&self) -> Result<(), AiControlError> {
        wait(AiControl::test(&self.center, ADMIN))
    }

    fn turn_on(&self) {
        self.prepare();
        self.change(AiChange::TurnOn).unwrap();
        assert!(self.open());
    }

    /// Whether any file of the institution but the key's holds `text`.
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

fn wait<T>(asking: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(asking)
}

fn center(folder: &Path, store: Arc<ElzevirStore>, simulated: &Simulated) -> AiCenter {
    AiCenter::new(
        folder,
        store,
        (PhotoStation::default(), AssistantStation::default()),
        Quota {
            file: None,
            zone: jiff::tz::TimeZone::UTC,
        },
        Arc::new(simulated.clone()),
    )
}

fn connection(endpoint: &str) -> AiConnection {
    AiConnection {
        provider: "Example".into(),
        protocol: AiProtocol::AnthropicMessages,
        endpoint: endpoint.into(),
    }
}

fn refused(refusal: AiRefusal) -> AiControlError {
    AiCenterError::Refused(refusal).into()
}

#[test]
fn from_nothing_to_on_and_off_again_without_a_restart() {
    let library = Library::new();
    assert_eq!(library.center.apply(), Ok(AiState::Off));
    library.prepare();
    assert!(!library.open(), "a key and a test do not turn AI on");
    library.change(AiChange::TurnOn).unwrap();
    assert!(library.open());
    assert_eq!(library.center.view().unwrap().state, AiState::On);

    // Another start of the server finds everything in place.
    let again = center(
        library.dir.path(),
        Arc::clone(&library.store),
        &library.simulated,
    );
    assert_eq!(again.apply(), Ok(AiState::On));
    assert!(again.0.station.is_open());

    library.change(AiChange::TurnOff).unwrap();
    assert!(!library.open());
    library.change(AiChange::TurnOn).unwrap();
    assert!(library.open());
    library
        .center
        .remove_key(ADMIN, library.revision())
        .unwrap();
    assert!(!library.open());
    let view = library.center.view().unwrap();
    assert_eq!(view.key, KeyShown::None);
    assert!(!view.settings.enabled);
    assert_eq!(library.change(AiChange::TurnOn), Err(AiControlError::NoKey));
}

#[test]
fn a_replaced_key_is_in_force_and_no_key_reaches_the_database() {
    let library = Library::new();
    library.turn_on();
    library.connect(ADDRESS, Some(OTHER_KEY)).unwrap();
    assert!(library.open());
    let KeyShown::Saved { ending, in_use, .. } = library.center.view().unwrap().key else {
        panic!("a key was saved");
    };
    assert_eq!((ending.as_deref(), in_use), (Some("abcd"), true));
    assert!(library.holds("ai.key_saved"), "the audit is in the folder");
    assert!(library.holds(r#""key_saved":{"replaced":true}"#));
    let shown = format!("{:?}", library.center.view().unwrap());
    for text in [KEY, OTHER_KEY] {
        assert!(!library.holds(text) && !shown.contains(text), "{text}");
    }
    assert!(!library.holds("wxyz") && !library.holds("9876-abcd"));
}

#[test]
fn a_key_is_never_used_at_another_address() {
    const ELSEWHERE: &str = "https://elsewhere.example.org/v1/messages";
    let library = Library::new();
    library.turn_on();
    assert_eq!(
        library.connect(ELSEWHERE, None),
        Err(AiControlError::NoKey),
        "a new address asks for its own key"
    );
    assert!(library.open(), "a refused provider changes nothing");
    // A restored or edited database names another address, keeping everything else.
    let db = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    db.execute("UPDATE ai_center SET endpoint=?1", [ELSEWHERE])
        .unwrap();
    assert_eq!(library.center.apply(), Ok(AiState::KeyForAnotherAddress));
    assert!(!library.open());
    assert!(matches!(
        library.center.view().unwrap().key,
        KeyShown::Saved { in_use: false, .. }
    ));
    assert_eq!(library.test(), Err(AiControlError::NoKey));
    library.change(AiChange::TurnOff).unwrap();
    assert_eq!(library.change(AiChange::TurnOn), Err(AiControlError::NoKey));
}

#[test]
fn a_new_address_clears_the_models_and_closes_the_station() {
    let library = Library::new();
    library.turn_on();
    library
        .connect("https://elsewhere.example.org/v1/messages", Some(OTHER_KEY))
        .unwrap();
    assert!(!library.open());
    let view = library.center.view().unwrap();
    assert_eq!(view.settings.photos.model, None);
    assert!(view.listing.is_none() && view.test.is_none());
}

#[test]
fn a_damaged_key_file_leaves_ai_off_and_can_be_replaced() {
    let library = Library::new();
    library.turn_on();
    let file = library.dir.path().join(crate::ai_key::KEY_FILE);
    std::fs::write(&file, "damaged").unwrap();
    assert_eq!(library.center.apply(), Err(AiControlError::KeyFile));
    assert!(!library.open());
    let view = library.center.view().unwrap();
    assert_eq!(
        (view.key, view.state),
        (KeyShown::Unusable, AiState::Failed)
    );
    library.connect(ADDRESS, Some(KEY)).unwrap();
    assert!(library.open());
    std::fs::remove_file(file).unwrap();
    assert_eq!(library.center.apply(), Ok(AiState::NoKey));
    assert!(!library.open());
}

#[test]
fn whoever_may_not_administer_changes_neither_the_key_nor_the_choices() {
    let library = Library::new();
    library.prepare();
    let (revision, before) = (library.revision(), library.settings());
    let denied = Err(AiControlError::Settings(AiCenterError::Denied));
    let same = || connection(ADDRESS);
    let center = &library.center;
    assert_eq!(
        center.connect(CATALOGER, revision, same(), Some(OTHER_KEY)),
        denied
    );
    assert_eq!(center.remove_key(CATALOGER, revision), denied);
    assert_eq!(
        center
            .change(CATALOGER, revision, AiChange::TurnOn)
            .map(drop),
        denied
    );
    // A page left open since before another change does not replace the key either.
    assert_eq!(
        center.connect(ADMIN, revision - 1, same(), Some(OTHER_KEY)),
        Err(refused(AiRefusal::Stale { current: revision }))
    );
    assert_eq!(library.settings(), before);
    let stored = center.0.key.read().unwrap().unwrap();
    assert_eq!(stored.for_address(ADDRESS), Some(KEY));
    let left = std::fs::read_dir(library.dir.path())
        .unwrap()
        .filter(|entry| {
            let name = entry.as_ref().unwrap().file_name();
            name.to_string_lossy().starts_with(".tmp")
        })
        .count();
    assert_eq!(left, 0, "a refused key is erased");
}

#[test]
fn addresses_inside_the_network_and_unusable_keys_save_nothing() {
    let library = Library::new();
    for address in [
        "https://127.0.0.1/v1/messages",
        "https://server.internal/v1/messages",
        "https://name@api.example.org/v1/messages",
        "http://api.example.org/v1/messages",
    ] {
        assert_eq!(
            library.connect(address, Some(KEY)),
            Err(refused(AiRefusal::InvalidAddress)),
            "{address}"
        );
    }
    assert_eq!(
        library.connect(ADDRESS, Some("two words")),
        Err(AiControlError::InvalidKey)
    );
    for change in [AiChange::KeySaved { replaced: false }, AiChange::KeyRemoved] {
        assert_eq!(library.change(change), Err(AiControlError::KeyOperation));
    }
    assert_eq!(library.settings(), AiSettings::default());
    assert_eq!(library.center.view().unwrap().key, KeyShown::None);
}

#[test]
fn a_change_of_limits_keeps_the_readers_in_service() {
    let library = Library::new();
    library.turn_on();
    let limits = AiLimits {
        institution: Some(10),
        operator: Some(3),
    };
    library.change(AiChange::Limits(limits)).unwrap();
    assert!(library.open());
    assert_eq!(library.settings().limits, limits);
}

#[test]
fn the_list_of_models_says_whether_the_key_works() {
    let library = Library::new();
    assert_eq!(
        wait(library.center.list_models()),
        Err(AiControlError::NoKey)
    );
    library.connect(ADDRESS, Some(KEY)).unwrap();
    let cause = |error| {
        library.simulated.0.lock().unwrap().models = Err(error);
        wait(library.center.list_models()).unwrap();
        let listing = library.center.view().unwrap().listing.unwrap();
        listing.names.unwrap_err().cause
    };
    for (error, expected) in [
        (ProviderError::Unauthorized.into(), AiCause::Key),
        (ProviderError::RateLimited.into(), AiCause::Limit),
        (ProviderError::Http(402).into(), AiCause::Limit),
        (ProviderError::Http(404).into(), AiCause::NotFound),
        (ProviderError::InvalidReply.into(), AiCause::Provider),
        (TransportError::Unreachable, AiCause::Network),
        (TransportError::Trust, AiCause::Server),
    ] {
        assert_eq!(cause(error), expected);
    }
    library.simulated.0.lock().unwrap().models = Ok(vec!["one", "two"]);
    wait(library.center.list_models()).unwrap();
    let listing = library.center.view().unwrap().listing.unwrap();
    assert_eq!(listing.names, Ok(vec!["one".into(), "two".into()]));
}

#[test]
fn a_test_keeps_what_it_proved_and_a_lost_connection_proves_nothing() {
    let library = Library::new();
    library.connect(ADDRESS, Some(KEY)).unwrap();
    assert_eq!(library.test(), Err(AiControlError::NoModel));
    library.prepare();
    let proven = || {
        let settings = library.settings();
        (settings.photos.proven, settings.dialect)
    };
    assert_eq!(proven(), (Some(true), AiDialect::Compatible));
    // The same model serves two uses and is tested once.
    assert_eq!(library.simulated.0.lock().unwrap().asked, ["example/model"]);
    library.change(AiChange::TurnOn).unwrap();

    library.simulated.0.lock().unwrap().image = Check::Failed(TransportError::Timeout);
    library.test().unwrap();
    assert!(library.open());
    assert_eq!(proven().0, Some(true));
    let test = library.center.view().unwrap().test.unwrap();
    assert!(matches!(test.models[0].image, AiCheck::Failed(_)));

    // A model that stopped reading images stops serving at once.
    library.simulated.0.lock().unwrap().image = Check::Failed(ProviderError::Http(400).into());
    library.test().unwrap();
    assert_eq!(proven().0, Some(false));
    assert!(!library.open());
}

#[test]
fn a_second_test_waits_for_the_first() {
    let library = Library::new();
    library.prepare();
    let _running = library.center.0.asking.try_lock().unwrap();
    assert_eq!(library.test(), Err(AiControlError::Busy));
}

#[test]
fn a_damaged_key_of_a_person_stops_only_that_person() {
    const ANA: StaffId = StaffId(3);
    let library = Library::new();
    library.turn_on();
    let db = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id,login,password_hash) VALUES (3,'ana','fixture');
         INSERT INTO staff_permissions VALUES (3,'staff_interface'),(3,'assistant');",
    )
    .unwrap();
    library.change(AiChange::OwnKeys(true)).unwrap();
    let center = &library.center;
    let revision = || center.own(ANA).unwrap().own.settings.revision;
    let connect =
        |address: &str, key| center.connect_own(ANA, revision(), connection(address), key, false);
    connect(ADDRESS, Some(OTHER_KEY)).unwrap();
    center
        .choose_own(ANA, revision(), "example/model".into())
        .unwrap();
    wait(center.test_own(ANA)).unwrap();
    let own = center.own(ANA).unwrap();
    assert_eq!(own.own.serving(), Some("example/model"));
    // Each file has its own key, and a new address asks for its own.
    let stored = center.0.file_of(&own.own).unwrap();
    let key = || {
        stored
            .read()
            .map(|key| key.map(|key| key.for_address(ADDRESS).map(str::to_owned)))
    };
    assert_eq!(key().unwrap(), Some(Some(OTHER_KEY.to_owned())));
    let elsewhere = "https://elsewhere.example.org/v1/messages";
    assert_eq!(connect(elsewhere, None), Err(AiControlError::NoKey));
    assert_eq!(
        connect("https://127.0.0.1/v1/messages", Some(KEY)),
        Err(refused(AiRefusal::InvalidAddress))
    );

    let name = format!("{}.json", own.own.key_file.unwrap());
    let file = library.dir.path().join(crate::ai_key::OWN_KEYS).join(name);
    std::fs::write(file, "damaged").unwrap();
    assert_eq!(center.apply(), Ok(AiState::On));
    assert!(library.open());
    assert_eq!(center.own(ANA).unwrap().key, KeyShown::Unusable);
    connect(ADDRESS, Some(KEY)).unwrap();
    assert!(matches!(
        center.own(ANA).unwrap().key,
        KeyShown::Saved { .. }
    ));
    let left = std::fs::read_dir(library.dir.path().join(crate::ai_key::OWN_KEYS)).unwrap();
    assert_eq!(left.count(), 1, "the file replaced is erased");
}
