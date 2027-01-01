// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's patron form in the store: the fields it requires, in every entry of a
//! patron (docs/specs/circulation/patron-form.md, items 3 to 8).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, OptionSet,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_details::DetailsCommand;
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patron_sheet::{
    ExpiryUpdate, LineOutcome, LineRefusal, Matchpoint, SheetImport, SheetOptions, read,
};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronField, PatronFields, PatronOutput,
    PatronRefusal, PatronUpdate, ReadingHistory,
};
use elzevir_app::self_registration::{RegistrationRequest, SelfRegistration};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::mobile_number::NumberDefaults;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::{Timestamp, ToSpan as _, Zoned};

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    category: PatronCategoryId,
}

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let names = vec![NamedCode {
        table: CodeTable::Branch,
        code: "CTR".to_owned(),
        name: "Central".to_owned(),
    }];
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(names)),
    )
    .unwrap();
    let branch = store.codes().unwrap().branches.first().unwrap().id;
    let change = CategoryChange::Create {
        name: "Adulto".to_owned(),
        enrolment: Enrolment::Months(12),
    };
    let done = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(change)),
    );
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = done else {
        panic!("no category: {done:?}");
    };
    Library {
        dir,
        store,
        branch,
        category,
    }
}

impl Library {
    fn choose(&self, choice: ChoiceKey, names: &[&str]) {
        let set = OptionSet::of(names.iter().copied()).unwrap();
        let command = CirculationSettingsCommand::MigrateKoha {
            values: vec![(Choice(choice), ChoiceValue::OptionSet(set))],
        };
        submit(&self.store, WriteCommand::CirculationSettings(command)).unwrap();
    }

    /// The length of the card numbers, as the two choices.
    fn card_length(&self, shortest: u32, longest: u32) {
        let command = CirculationSettingsCommand::MigrateKoha {
            values: [
                (ChoiceKey::CardnumberShortest, shortest),
                (ChoiceKey::CardnumberLongest, longest),
            ]
            .map(|(key, length)| (Choice(key), ChoiceValue::WholeNumber(length)))
            .to_vec(),
        };
        submit(&self.store, WriteCommand::CirculationSettings(command)).unwrap();
    }

    fn patron(&self, command: PatronCommand) -> Result<PatronOutput, PatronRefusal> {
        match submit(&self.store, WriteCommand::Patrons(command)) {
            Ok(WriteOutput::Patrons(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Err(refusal),
            other => panic!("unexpected answer {other:?}"),
        }
    }

    fn fields(&self, cardnumber: &str) -> PatronFields {
        PatronFields {
            cardnumber: cardnumber.to_owned(),
            surname: "Souza".to_owned(),
            first_name: Some("Bia".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: Some("bia@example.org".to_owned()),
            phone: None,
            mobile_number: None,
            address: None,
            branch: self.branch,
            category: self.category,
            enrolled: date(2026, 12, 21),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }
    }

    fn add(&self, fields: PatronFields) -> Result<PatronId, PatronRefusal> {
        match self.patron(PatronCommand::Add(Box::new(fields)))? {
            PatronOutput::Added(patron) => Ok(patron),
            other => panic!("not added: {other:?}"),
        }
    }

    fn person(&self) -> SelfRegistration {
        SelfRegistration {
            surname: "Lima".to_owned(),
            first_name: "Ana".to_owned(),
            preferred_name: None,
            date_of_birth: None,
            email: None,
            phone: None,
            address: None,
            branch: self.branch,
            category: self.category,
            enrolled: date(2026, 12, 21),
            password_hash: "$argon2id$synthetic".to_owned(),
            accepted_policy: None,
        }
    }

    fn patrons(&self) -> i64 {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .query_row("SELECT count(*) FROM patrons", [], |row| row.get(0))
            .unwrap()
    }

    fn import(&self, sheet: &str, overwrite: bool) -> Vec<(u64, LineOutcome)> {
        let read = read(
            sheet.as_bytes(),
            &BTreeMap::new(),
            &NumberDefaults::default(),
        )
        .unwrap();
        let options = SheetOptions {
            matchpoint: Matchpoint::Cardnumber,
            overwrite,
            overwrite_passwords: false,
            preserve: Vec::new(),
            preserve_fields: false,
            expiry: ExpiryUpdate::Kept,
        };
        let import = SheetImport {
            options,
            lines: read.lines,
            refused: read.refused,
            at: "2026-12-21T10:00:00-03:00[America/Sao_Paulo]"
                .parse::<Zoned>()
                .unwrap(),
            confirm: true,
        };
        match self.patron(PatronCommand::ImportSheet(Box::new(import))) {
            Ok(PatronOutput::SheetImported(report)) => report.lines,
            other => panic!("not a sheet: {other:?}"),
        }
    }
}

const REQUIRED: ChoiceKey = ChoiceKey::PatronRequiredFields;
const HIDDEN: ChoiceKey = ChoiceKey::PatronHiddenFields;

fn missing<T>(field: PatronField) -> Result<T, PatronRefusal> {
    Err(PatronRefusal::RequiredField(field))
}

/// Items 1 to 4: a new library requires no other field; one marked required is refused by
/// the server when empty or blank, on a new patron and on an edit, and nothing is written.
#[test]
fn a_required_field_is_refused_when_empty() {
    let library = library();
    let bare = |cardnumber: &str| PatronFields {
        first_name: None,
        email: None,
        ..library.fields(cardnumber)
    };
    let before = library.add(bare("1")).unwrap();

    library.choose(REQUIRED, &["email", "phone"]);
    assert_eq!(library.add(bare("2")), missing(PatronField::Email));
    let blank = PatronFields {
        email: Some("bia@example.org".to_owned()),
        phone: Some("  ".to_owned()),
        ..bare("2")
    };
    assert_eq!(library.add(blank.clone()), missing(PatronField::Phone));
    assert_eq!(library.patrons(), 1);
    let whole = PatronFields {
        phone: Some("3333-4444".to_owned()),
        ..blank
    };
    library.add(whole).unwrap();

    // The patron on file is untouched; the next edit asks for the fields.
    let row_version = library.store.patron(before).unwrap().unwrap().row_version;
    let edit = PatronUpdate {
        sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
        patron: before,
        row_version,
        category_notices: false,
        checked_on: None,
        erase: Vec::new(),
        fields: bare("1"),
    };
    assert_eq!(
        library.patron(PatronCommand::Update(Box::new(edit))),
        missing(PatronField::Email)
    );
}

/// Item 4: a field left out of the form is never required.
#[test]
fn a_field_left_out_is_not_required() {
    let library = library();
    library.choose(REQUIRED, &["cpf", "address"]);
    assert_eq!(
        library.add(library.fields("1")),
        missing(PatronField::Cpf),
        "in the order of the form"
    );
    library.choose(HIDDEN, &["cpf", "address"]);
    library.add(library.fields("1")).unwrap();
}

/// Item 6: the portal asks its own fields, so one only the desk asks stops nobody there.
#[test]
fn a_person_who_registers_fills_in_what_the_portal_asks() {
    let library = library();
    library.choose(REQUIRED, &["cpf", "phone", "staff_note"]);
    let register = |person| library.patron(PatronCommand::SelfRegister(Box::new(person)));
    assert_eq!(register(library.person()), missing(PatronField::Phone));
    let keep = RegistrationRequest::Keep {
        key_hash: "synthetic".to_owned(),
        registration: Box::new(library.person()),
        at: Timestamp::UNIX_EPOCH,
    };
    assert_eq!(
        library.patron(PatronCommand::RegistrationRequest(keep)),
        missing(PatronField::Phone)
    );
    assert_eq!(library.patrons(), 0);
    let person = SelfRegistration {
        phone: Some("3333-4444".to_owned()),
        ..library.person()
    };
    assert!(matches!(
        register(person),
        Ok(PatronOutput::SelfRegistered(_))
    ));
}

/// Item 7: a patron may not empty a required field, and one that was already empty does
/// not stop another change.
#[test]
fn a_patron_does_not_empty_a_required_field() {
    let library = library();
    let patron = library.add(library.fields("1")).unwrap();
    library.choose(REQUIRED, &["email", "phone"]);
    let ask = |field: &str, text: Option<&str>| {
        library.patron(PatronCommand::Details(DetailsCommand::Ask {
            patron,
            changes: [(field.to_owned(), text.map(str::to_owned))].into(),
            at: Timestamp::UNIX_EPOCH,
            approve: true,
        }))
    };
    assert_eq!(ask("email", None), missing(PatronField::Email));
    assert!(ask("email", Some("nova@example.org")).is_ok());
}

/// Item 8: a line of the spreadsheet that would leave a required field empty is refused,
/// new patron or not, and the others go on.
#[test]
fn a_line_without_a_required_field_is_refused() {
    let library = library();
    let without = PatronFields {
        email: None,
        ..library.fields("1")
    };
    library.add(without).unwrap();
    library.choose(REQUIRED, &["email"]);
    let refused = LineOutcome::Refused(LineRefusal::Required(PatronField::Email));
    let lines = library.import(
        "cardnumber,surname,branchcode,categorycode,email\n\
         1,Souza,Central,Adulto,\n\
         2,Lima,Central,Adulto,\n\
         3,Melo,Central,Adulto,melo@example.org\n",
        true,
    );
    assert_eq!(
        lines,
        [
            (2, refused.clone()),
            (3, refused.clone()),
            (4, LineOutcome::Imported)
        ]
    );
    let LineOutcome::Refused(why) = refused else {
        panic!("a refusal");
    };
    assert_eq!(why.key(), ("missing_criticals", "email"));
}

/// patrons.md, items 54 to 56: a card number of another length is refused where it is
/// typed, a patron on file keeps theirs, and the numbers the system gives are filled.
#[test]
fn a_card_number_has_the_length_of_the_library() {
    let library = library();
    let old = library.add(library.fields("12")).unwrap();
    library.card_length(8, 10);
    let refused = Err(PatronRefusal::CardnumberLength);
    for typed in ["1234567", "12345678901", "  1234567  "] {
        assert_eq!(library.add(library.fields(typed)), refused, "{typed}");
    }
    library.add(library.fields("12345678")).unwrap();

    let edit = |cardnumber: &str, surname: &str| {
        let row_version = library.store.patron(old).unwrap().unwrap().row_version;
        let fields = PatronFields {
            surname: surname.to_owned(),
            ..library.fields(cardnumber)
        };
        library.patron(PatronCommand::Update(Box::new(PatronUpdate {
            sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
            patron: old,
            row_version,
            category_notices: false,
            checked_on: None,
            erase: Vec::new(),
            fields,
        })))
    };
    assert!(edit("12", "Souza Lima").is_ok());
    assert_eq!(
        edit("123", "Souza").map(|_| ()),
        Err(PatronRefusal::CardnumberLength)
    );

    let replace = |cardnumber: Option<&str>| {
        library.patron(PatronCommand::Enrolment(EnrolmentCommand::ReplaceCard {
            patron: old,
            cardnumber: cardnumber.map(str::to_owned),
            today: date(2026, 12, 21),
        }))
    };
    assert_eq!(
        replace(Some("123")).map(|_| ()),
        Err(PatronRefusal::CardnumberLength)
    );
    // The next number after 12345678, then one that needs the zeros.
    library.card_length(10, 0);
    assert!(replace(None).is_ok());
    let card = |patron| {
        let patron = library.store.patron(patron).unwrap().unwrap();
        patron.fields.cardnumber
    };
    assert_eq!(card(old), "0012345679");
    let registered = library.patron(PatronCommand::SelfRegister(Box::new(library.person())));
    let Ok(PatronOutput::SelfRegistered(registered)) = registered else {
        panic!("not registered: {registered:?}");
    };
    assert_eq!(registered.cardnumber, "0012345680");

    // The spreadsheet: a new patron with a short number, and one on file with theirs.
    let lines = library.import(
        "cardnumber,surname,branchcode,categorycode\n\
         77,Melo,Central,Adulto\n\
         12345678,Reis,Central,Adulto\n",
        true,
    );
    assert_eq!(
        lines,
        [
            (2, LineOutcome::Refused(LineRefusal::Cardnumber)),
            (3, LineOutcome::Overwritten)
        ]
    );
}

/// patrons.md, items 64 to 66: who is past the age limit on the day of the enrolment is
/// refused at the desk and on the portal, each with its limit, and a patron on file is
/// checked again only when the date of birth changes.
#[test]
fn an_age_limit_refuses_a_registration() {
    let library = library();
    let limits = |desk: u32, portal: u32| {
        let values = [
            (ChoiceKey::PatronAgeRestriction, desk),
            (ChoiceKey::PatronSelfRegistrationAgeRestriction, portal),
        ]
        .map(|(key, years)| (Choice(key), ChoiceValue::WholeNumber(years)))
        .to_vec();
        let command = CirculationSettingsCommand::MigrateKoha { values };
        submit(&library.store, WriteCommand::CirculationSettings(command)).unwrap();
    };
    let day = library.fields("1").enrolled;
    let years_ago = |years: i32| day.checked_sub(years.years()).unwrap();
    let born = |cardnumber: &str, born| PatronFields {
        date_of_birth: born,
        ..library.fields(cardnumber)
    };
    let grown = library.add(born("1", Some(years_ago(40)))).unwrap();

    limits(17, 0);
    let refused = Err(PatronRefusal::AboveAgeLimit);
    assert_eq!(library.add(born("2", Some(years_ago(18)))), refused);
    let tomorrow = years_ago(18).tomorrow().unwrap();
    library.add(born("2", Some(tomorrow))).unwrap();
    library.add(born("3", None)).unwrap();

    // On file: another field is saved, another date of birth is checked.
    let edit = |surname: &str, date_of_birth| {
        let row_version = library.store.patron(grown).unwrap().unwrap().row_version;
        library.patron(PatronCommand::Update(Box::new(PatronUpdate {
            sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
            patron: grown,
            row_version,
            category_notices: false,
            checked_on: None,
            erase: Vec::new(),
            fields: PatronFields {
                surname: surname.to_owned(),
                ..born("1", date_of_birth)
            },
        })))
    };
    assert!(edit("Souza Lima", Some(years_ago(40))).is_ok());
    assert_eq!(
        edit("Souza", Some(years_ago(39))).map(|_| ()),
        Err(PatronRefusal::AboveAgeLimit)
    );
    assert!(edit("Souza", Some(years_ago(10))).is_ok());

    // The portal follows the desk's limit until it has one of its own.
    let register = |years: i32| {
        let person = SelfRegistration {
            surname: format!("Lima {years}"),
            date_of_birth: Some(
                library
                    .person()
                    .enrolled
                    .checked_sub(years.years())
                    .unwrap(),
            ),
            ..library.person()
        };
        library
            .patron(PatronCommand::SelfRegister(Box::new(person)))
            .map(|_| ())
    };
    assert_eq!(register(18), Err(PatronRefusal::AbovePortalAgeLimit));
    assert_eq!(register(17), Ok(()));
    limits(17, 12);
    assert_eq!(register(13), Err(PatronRefusal::AbovePortalAgeLimit));
    limits(12, 70);
    assert_eq!(register(69), Ok(()));
    // Zero in both: no limit.
    limits(0, 0);
    assert_eq!(register(90), Ok(()));

    // The patron's own request to change the date.
    limits(17, 0);
    let ask = |born: &str, approve: bool| {
        let changes = BTreeMap::from([("date_of_birth".to_owned(), Some(born.to_owned()))]);
        library
            .patron(PatronCommand::Details(DetailsCommand::Ask {
                patron: grown,
                changes,
                at: Timestamp::UNIX_EPOCH,
                approve,
            }))
            .map(|_| ())
    };
    let old = years_ago(30).to_string();
    assert_eq!(ask(&old, false), Err(PatronRefusal::AbovePortalAgeLimit));
    assert_eq!(ask(&old, true), Err(PatronRefusal::AbovePortalAgeLimit));
    assert_eq!(ask(&years_ago(11).to_string(), true), Ok(()));
}

/// The migration that adds the choices to a library that already has its row keeps the row.
#[test]
fn the_migration_adds_the_choices_to_the_row() {
    let library = library();
    library.choose(REQUIRED, &[]);
    let Library { dir, store, .. } = library;
    drop(store);
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch(
            "UPDATE circulation_settings SET membership_expiry_days_notice = 30;
             ALTER TABLE circulation_settings DROP COLUMN patron_required_fields;
             ALTER TABLE circulation_settings DROP COLUMN patron_hidden_fields;
             ALTER TABLE circulation_settings DROP COLUMN notify_borrower_departure;
             ALTER TABLE circulation_settings DROP COLUMN cardnumber_shortest;
             ALTER TABLE circulation_settings DROP COLUMN cardnumber_longest;
             ALTER TABLE circulation_settings DROP COLUMN dependent_prefill_fields;
             ALTER TABLE circulation_settings DROP COLUMN update_expiry_date_on_category_change;
             ALTER TABLE circulation_settings
                 DROP COLUMN update_messaging_prefs_on_category_change;
             ALTER TABLE circulation_settings DROP COLUMN patron_age_restriction;
             ALTER TABLE circulation_settings
                 DROP COLUMN patron_self_registration_age_restriction;
             PRAGMA user_version = 251;",
        )
        .unwrap();
    drop(connection);
    drop(open(&dir));
    // The later choices of the group come back too, empty: Koha's defaults.
    let row: (i64, Option<String>, Option<String>, Option<i64>) =
        rusqlite::Connection::open(dir.path().join("elzevir.db"))
            .unwrap()
            .query_row(
                "SELECT membership_expiry_days_notice, patron_required_fields,
                        coalesce(patron_hidden_fields, dependent_prefill_fields),
                        coalesce(notify_borrower_departure, cardnumber_shortest,
                                 cardnumber_longest, patron_age_restriction,
                                 patron_self_registration_age_restriction)
                   FROM circulation_settings",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
    assert_eq!(row, (30, None, None, None));
}
