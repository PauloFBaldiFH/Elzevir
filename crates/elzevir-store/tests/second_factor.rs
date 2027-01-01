// SPDX-License-Identifier: GPL-3.0-or-later
//! The second factor of the staff accounts (docs/specs/operations/second-factor.md): what is
//! asked of whom, what each change keeps, and who may make it.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::circulation_settings::{
    Choice, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore, Impact, OptionName,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::second_factor::{
    Asked, RecoveryCode, SealedKey, SecondFactorCommand, SecondFactorError, SecondFactorRefusal,
    SecondFactors,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileCommand, ProfileId, ProfileName, StaffProfiles};
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;

const NOW: Timestamp = Timestamp::UNIX_EPOCH;

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    /// Keeps the accounts and the system.
    keeper: StaffId,
    /// Keeps the accounts alone.
    clerk: StaffId,
    /// Works at the desk.
    desk: StaffId,
}

fn account(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let create = WriteCommand::Staff(StaffCommand::Create {
        login: login.to_owned(),
        password_hash: "not a hash".to_owned(),
        permissions: permissions.iter().copied().collect(),
    });
    match store.submit(create).unwrap().wait().unwrap() {
        WriteOutput::StaffCreated(id) => id,
        other => panic!("expected an account, got {other:?}"),
    }
}

/// The recovery code made of this byte.
fn code(byte: u8) -> RecoveryCode {
    RecoveryCode::new([byte; 10])
}

impl Library {
    fn new() -> Self {
        use Permission::{StaffAccounts, StaffInterface, System};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        Self {
            keeper: account(&store, "keeper", &[StaffInterface, StaffAccounts, System]),
            clerk: account(&store, "clerk", &[StaffInterface, StaffAccounts]),
            desk: account(&store, "desk", &[StaffInterface]),
            dir,
            store,
        }
    }

    fn chooses(&self, choice: ChoiceKey, value: ChoiceValue) {
        let save = CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value,
            row_version: self.store.rows().unwrap().version(choice),
            reason: None,
        };
        let command = WriteCommand::CirculationSettings(save);
        let sent = self.store.submit_as(self.keeper.0, command).unwrap();
        sent.wait().unwrap();
    }

    fn uses(&self, answer: &'static str) {
        let value = ChoiceValue::Option(OptionName(answer));
        self.chooses(ChoiceKey::SecondFactor, value);
    }

    fn impact(&self, answer: &'static str) -> Option<Impact> {
        let value = ChoiceValue::Option(OptionName(answer));
        let today = NOW.to_zoned(jiff::tz::TimeZone::UTC);
        let impact = self.store.impact(ChoiceKey::SecondFactor, value, &today);
        impact.unwrap()
    }

    fn sends(&self, by: StaffId, command: SecondFactorCommand) -> Result<(), SecondFactorError> {
        self.store.change_second_factor(Some(by), command)
    }

    fn turns_on(&self, staff: StaffId, key: &str) -> Result<(), SecondFactorError> {
        self.sends(
            staff,
            SecondFactorCommand::TurnOn {
                staff,
                key: SealedKey::new(key.to_owned()),
                codes: vec![code(1).digest(), code(2).digest()],
                at: NOW,
            },
        )
    }

    fn recovers(&self, staff: StaffId, byte: u8) -> Result<(), SecondFactorError> {
        let code = code(byte).digest();
        self.sends(staff, SecondFactorCommand::Recover { staff, code })
    }

    fn asked(&self, staff: StaffId) -> (Asked, Asked) {
        let standing = self.store.standing(staff).unwrap();
        (standing.asked, standing.asked_after_institution)
    }

    /// The key kept, and how many recovery codes are left.
    fn has(&self, staff: StaffId) -> Option<(String, u32)> {
        let on = self.store.standing(staff).unwrap().on?;
        assert_eq!(on.since, NOW);
        Some((on.key.as_str().to_owned(), on.codes_left))
    }

    fn saves_profile(
        &self,
        profile: Option<ProfileId>,
        second_factor: Option<bool>,
    ) -> Option<ProfileId> {
        let save = ProfileCommand::Save {
            profile,
            name: ProfileName::new("Desk").unwrap(),
            permissions: [Permission::StaffInterface].into(),
            second_factor,
            read: None,
        };
        StaffProfiles::change(&self.store, self.keeper, save)
            .unwrap()
            .created
    }

    /// Everything the log keeps of the commands of `kind`.
    fn logged(&self, kind: &str) -> Vec<String> {
        let db = rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        let mut lines = db
            .prepare("SELECT command FROM audit_log WHERE kind = ?1 ORDER BY seq")
            .unwrap();
        let lines = lines.query_map([kind], |row| row.get(0)).unwrap();
        lines.collect::<Result<_, _>>().unwrap()
    }
}

const fn refused(refusal: SecondFactorRefusal) -> Result<(), SecondFactorError> {
    Err(SecondFactorError::Refused(refusal))
}

#[test]
fn what_is_asked_follows_the_choice_and_the_profile() {
    let library = Library::new();
    let (desk, clerk) = (library.desk, library.clerk);
    let nothing = (Asked::Nothing, Asked::Nothing);
    assert_eq!(library.asked(desk), nothing);
    assert_eq!(
        library.turns_on(desk, "key"),
        refused(SecondFactorRefusal::NotUsed)
    );

    library.uses("enabled");
    let of_who_has_it = (Asked::OfWhoTurnedItOn, Asked::OfWhoTurnedItOn);
    assert_eq!(library.asked(desk), of_who_has_it);
    let profile = library.saves_profile(None, Some(true)).unwrap();
    let give = ProfileCommand::Give {
        staff: desk,
        profile,
    };
    StaffProfiles::change(&library.store, library.keeper, give).unwrap();
    let always = (Asked::Always, Asked::Always);
    assert_eq!(library.asked(desk), always);
    assert_eq!(library.asked(clerk), of_who_has_it);
    // A save that says nothing of it leaves it, and one that says no takes it away.
    library.saves_profile(Some(profile), None);
    assert_eq!(library.asked(desk), always);
    assert!(library.store.profiles().unwrap()[0].requires_second_factor);
    library.saves_profile(Some(profile), Some(false));
    assert_eq!(library.asked(desk), of_who_has_it);
    assert!(!library.store.profiles().unwrap()[0].requires_second_factor);

    library.uses("enforced");
    assert_eq!(library.asked(clerk), always);
    let after = ChoiceKey::SecondFactorAfterInstitution;
    library.chooses(after, ChoiceValue::Boolean(false));
    assert_eq!(library.asked(clerk), (Asked::Always, Asked::Nothing));

    // What each had stays for when the choice goes back.
    library.turns_on(desk, "key").unwrap();
    library.uses("disabled");
    assert_eq!(library.asked(desk), nothing);
    assert_eq!(library.has(desk), Some(("key".to_owned(), 2)));
}

#[test]
fn the_preview_counts_who_is_asked_and_who_has_none_yet() {
    let library = Library::new();
    let counts = |accounts, without| Some(Impact::SecondFactorAsked { accounts, without });
    assert_eq!(library.impact("enforced"), counts(3, 3));
    assert_eq!(library.impact("enabled"), counts(0, 0));
    library.uses("enabled");
    library.turns_on(library.clerk, "key").unwrap();
    let profile = library.saves_profile(None, Some(true)).unwrap();
    let give = ProfileCommand::Give {
        staff: library.desk,
        profile,
    };
    StaffProfiles::change(&library.store, library.keeper, give).unwrap();
    assert_eq!(library.impact("enabled"), counts(2, 1));
    assert_eq!(library.impact("enforced"), counts(3, 2));
    assert_eq!(library.impact("disabled"), counts(0, 0));
    // Who is disabled enters nowhere.
    let disable = ProfileCommand::SetActive {
        staff: library.desk,
        active: false,
    };
    StaffProfiles::change(&library.store, library.keeper, disable).unwrap();
    assert_eq!(library.impact("enforced"), counts(2, 1));
}

#[test]
fn each_recovery_code_counts_once_and_new_ones_end_the_old() {
    let library = Library::new();
    let desk = library.desk;
    library.uses("enabled");
    let wrong = refused(SecondFactorRefusal::CodeEnded);
    assert_eq!(library.recovers(desk, 1), wrong);
    let new = SecondFactorCommand::NewCodes {
        staff: desk,
        codes: vec![code(3).digest()],
    };
    let not_on = refused(SecondFactorRefusal::NotOn);
    assert_eq!(library.sends(desk, new.clone()), not_on);

    library.turns_on(desk, "key").unwrap();
    library.recovers(desk, 1).unwrap();
    assert_eq!(library.recovers(desk, 1), wrong);
    assert_eq!(library.has(desk), Some(("key".to_owned(), 1)));
    library.sends(desk, new).unwrap();
    assert_eq!(library.recovers(desk, 2), wrong);
    // One of another account is no code of this one.
    library.turns_on(library.clerk, "other").unwrap();
    assert_eq!(library.recovers(library.clerk, 3), wrong);
    library.recovers(desk, 3).unwrap();
    assert_eq!(library.has(desk), Some(("key".to_owned(), 0)));
    // Another phone: the key and the codes are new.
    library.turns_on(desk, "second").unwrap();
    assert_eq!(library.has(desk), Some(("second".to_owned(), 2)));

    // The log says what was done and to whom, never with a key or a digest.
    let on = library.logged("staff.second_factor_on");
    assert_eq!(on.len(), 3);
    assert_eq!(library.logged("staff.second_factor_recovered").len(), 2);
    for line in on
        .iter()
        .chain(&library.logged("staff.second_factor_codes"))
    {
        assert_eq!(line.matches(char::is_numeric).count(), 1, "{line}");
        assert!(line.contains("staff"), "{line}");
    }
}

#[test]
fn turning_it_off_is_of_the_person_and_removing_it_of_who_keeps_the_accounts() {
    let library = Library::new();
    let (keeper, clerk, desk) = (library.keeper, library.clerk, library.desk);
    library.uses("enabled");
    for staff in [keeper, clerk, desk] {
        library.turns_on(staff, "key").unwrap();
    }
    // Nobody changes the one of another as if it were theirs.
    let denied = Err(SecondFactorError::Denied);
    assert_eq!(
        library.sends(keeper, SecondFactorCommand::TurnOff(desk)),
        denied
    );
    assert_eq!(
        library.sends(desk, SecondFactorCommand::Remove(clerk)),
        denied
    );
    let own = refused(SecondFactorRefusal::Own);
    let remove = |by, staff| library.sends(by, SecondFactorCommand::Remove(staff));
    assert_eq!(remove(clerk, clerk), own);
    library.chooses(ChoiceKey::ProtectSystemAccounts, ChoiceValue::Boolean(true));
    let protected = refused(SecondFactorRefusal::SystemProtected);
    assert_eq!(remove(clerk, keeper), protected);
    remove(clerk, desk).unwrap();
    assert_eq!(remove(clerk, desk), refused(SecondFactorRefusal::NotOn));
    assert_eq!(library.has(desk), None);
    // The server takes it away from anybody.
    library
        .store
        .change_second_factor(None, SecondFactorCommand::Remove(keeper))
        .unwrap();
    assert_eq!(library.has(keeper), None);

    library.uses("enforced");
    let off = SecondFactorCommand::TurnOff(clerk);
    let required = refused(SecondFactorRefusal::Required);
    assert_eq!(library.sends(clerk, off.clone()), required);
    library.uses("enabled");
    library.sends(clerk, off).unwrap();
    assert_eq!(library.has(clerk), None);
}
