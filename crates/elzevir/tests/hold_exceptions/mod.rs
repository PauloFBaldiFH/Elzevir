// SPDX-License-Identifier: GPL-3.0-or-later
//! A hold the rules refuse, placed by the staff through a desk exception
//! (docs/specs/circulation/desk-exceptions.md, item 37).

use super::hold_last_day::taking_holds;
use super::*;

/// No holds by the rules, a desk exception allowed, an account that may open one (`exc`)
/// and one that may not (`bal`).
fn lets_an_exception_through(data: &Path) {
    use elzevir_app::circulation_settings::{
        Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
    };
    let store = open(data);
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("reservesallowed".to_owned(), Some("0".to_owned()))],
        })),
    );
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
            values: vec![(
                Choice(ChoiceKey::AllowHoldPolicyOverride),
                ChoiceValue::Boolean(true),
            )],
        }),
    );
    let desk = [
        Permission::StaffInterface,
        Permission::OperateDesk,
        Permission::Holds,
    ];
    for (login, more) in [("exc", Some(Permission::DeskException)), ("bal", None)] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: desk.into_iter().chain(more).collect(),
            }),
        );
    }
    store.shutdown().unwrap();
}

/// Who may open an exception gets the form with what was asked; the others read whom to
/// ask, and the History keeps the reason.
#[test]
fn a_refused_hold_is_placed_with_a_reason() {
    let data = tempfile::tempdir().unwrap();
    let ana = taking_holds(data.path());
    lets_an_exception_through(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    let record = format!("/equipe/leitores/{ana}");
    let ask = |who: &str, op: &str, more: &str| {
        let cookie = sign_in(address, who);
        let page = request(address, "GET", &record, &cookie, "");
        let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
        let form = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
        let body = format!(
            "csrf={token}&desk={desk}&barcode=0001&level=record&pickup={desk}&note=Volume+2{more}&op={op}"
        );
        request(address, "POST", &format!("{record}/reservas"), &form, &body)
    };
    let refused = ask("bal", "place", "");
    assert_status(&refused, 422);
    assert!(
        refused.contains("Next: ask someone with the Desk exceptions permission to open one")
            && refused.contains("name=\"authorizer_password\""),
        "{refused}"
    );
    // Without who authorizes it, the exception gets no further.
    let refused = ask("bal", "place-except", "&exception_note=Teacher");
    assert_status(&refused, 422);
    assert!(
        refused.contains("Nothing was done: the username and the password of who authorizes")
            && refused.contains("name=\"barcode\" value=\"0001\"")
            && refused.contains(">Teacher</textarea>"),
        "{refused}"
    );

    let offered = ask("exc", "place", "");
    assert_status(&offered, 422);
    assert!(
        offered.contains("Next: give the reason in the hold section, below")
            && offered.contains("value=\"place-except\"")
            && offered.contains("name=\"barcode\" value=\"0001\"")
            && offered.contains("name=\"note\" value=\"Volume 2\""),
        "{offered}"
    );
    // Without a reason the form stays.
    let empty = ask("exc", "place-except", "");
    assert_status(&empty, 422);
    assert!(empty.contains("value=\"place-except\""), "{empty}");

    let placed = ask("exc", "place-except", "&exception_note=Teacher");
    assert_status(&placed, 200);
    assert!(
        placed.contains("Note: Volume 2</span>") && !placed.contains("value=\"place-except\""),
        "{placed}"
    );
    let exc = sign_in(address, "exc");
    let history = request(address, "GET", &format!("{record}/historico"), &exc, "");
    assert!(
        history.contains("through a desk exception: Teacher"),
        "{history}"
    );
}
