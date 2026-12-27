// SPDX-License-Identifier: GPL-3.0-or-later
//! An overdue loan at the desk, with `OverduesBlockRenewing` saved as `blockitem`: the line
//! says who can renew it anyway, the form appears only for an account with the permission,
//! the server refuses a forged one, and the renewal shows in the patron's History with its
//! reason (docs/specs/circulation/desk-exceptions.md, items 16 and 17; W1-8c).

use elzevir_app::circulation_settings::OptionName;

use super::*;

/// The library of [`library`], with two renewals allowed, 0001 lent on 2026-11-01 for 7 days (overdue ever since), and
/// `OverduesBlockRenewing` saved as `blockitem`.
fn late(data: &Path) -> i64 {
    let patron = library(data);
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: [("renewalsallowed", "2"), ("renewalperiod", "7")]
                .iter()
                .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
                .collect(),
        })),
    );
    let central: BranchId = store.codes().unwrap().branches.first().unwrap().id;
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron: PatronId(patron),
            barcode: "0001".to_owned(),
            desk: central,
            on_site: false,
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            automatic_renewal: false,
            at: "2026-11-01T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
        })),
    );
    store.shutdown().unwrap();
    save(
        data,
        1,
        ChoiceKey::OverduesBlockRenewing,
        ChoiceValue::Option(OptionName("blockitem")),
    );
    patron
}

/// Saves a choice of the library, whose row is at `row_version`.
fn save(data: &Path, row_version: i64, key: ChoiceKey, value: ChoiceValue) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(key),
            value,
            row_version,
            reason: Some("board decision".to_owned()),
        }),
    );
    store.shutdown().unwrap();
}

/// With no renewal left, the desk offers an exception only once the library lets one pass
/// the count, and the account without the permission reads whom to ask (items 44 and 46).
#[test]
fn the_desk_offers_an_exception_only_for_a_row_the_library_opened() {
    let data = tempfile::tempdir().unwrap();
    let patron = late(data.path());
    save(
        data.path(),
        2,
        ChoiceKey::OverduesBlockRenewing,
        ChoiceValue::Option(OptionName("allow")),
    );
    let (server, address) = start(data.path());
    let at_desk = desk(address, patron, "exc");
    for _ in 0..2 {
        let renewed = at_desk("renew%3A0001", "");
        assert!(renewed.contains("Renewed until"), "{renewed}");
    }
    let closed = at_desk("renew%3A0001", "");
    assert!(closed.contains("the item and lend it again"), "{closed}");
    assert!(!closed.contains("renew-except"), "{closed}");
    assert!(!closed.contains("renews it anyway"), "{closed}");
    drop(server);

    save(
        data.path(),
        3,
        ChoiceKey::AllowRenewalLimitOverride,
        ChoiceValue::Boolean(true),
    );
    let (server, address) = start(data.path());
    let asked = desk(address, patron, "cir")("renew%3A0001", "");
    assert!(
        asked.contains("Someone with the Desk exceptions permission can renew it anyway."),
        "{asked}"
    );
    let at_desk = desk(address, patron, "exc");
    let open = at_desk("renew%3A0001", "");
    assert!(
        open.contains("A desk exception with its reason renews it anyway."),
        "{open}"
    );
    assert!(open.contains("value=\"renew-except:0001\""), "{open}");
    let renewed = at_desk("renew-except%3A0001", "&exception_note=Coursework");
    assert!(renewed.contains("Renewed until"), "{renewed}");
    drop(server);
}

#[test]
fn the_desk_renews_an_overdue_loan_only_through_an_exception() {
    let data = tempfile::tempdir().unwrap();
    let patron = late(data.path());
    let (server, address) = start(data.path());

    // Without the permission: the line says who can renew it, and the form asks for them.
    let at_desk = desk(address, patron, "cir");
    let refused = at_desk("renew%3A0001", "");
    assert!(
        refused.contains(
            "Next: return the overdue loans first, or ask someone with the Desk exceptions \
             permission to renew it."
        ),
        "{refused}"
    );
    assert!(refused.contains("name=\"authorizer_login\""), "{refused}");
    // An exception that nobody authorized is refused, and nothing is renewed.
    let forged = at_desk("renew-except%3A0001", "&exception_note=forged");
    assert!(
        forged.contains("Nothing was done: the username and the password of who authorizes"),
        "{forged}"
    );
    assert!(!forged.contains("Renewed until"), "{forged}");

    // With the permission: the form, with its own button.
    let at_desk = desk(address, patron, "exc");
    let asked = at_desk("renew%3A0001", "");
    assert!(
        asked.contains(
            "Next: return the overdue loans first, or open a desk exception with its reason \
             to renew anyway."
        ),
        "{asked}"
    );
    assert!(asked.contains("value=\"renew-except:0001\""), "{asked}");
    assert!(asked.contains("Open the exception and renew"), "{asked}");
    let empty = at_desk("renew-except%3A0001", "&exception_note=+");
    assert!(
        empty.contains("Write the reason for the exception."),
        "{empty}"
    );
    let renewed = at_desk("renew-except%3A0001", "&exception_note=Coursework");
    assert!(renewed.contains("Renewed until"), "{renewed}");

    // The patron's History names the exception with its reason.
    let cookie = sign_in(address, "exc");
    let history = request(
        address,
        "GET",
        &format!("/equipe/leitores/{patron}/historico"),
        &cookie,
        "",
    );
    assert!(
        history.contains("through a desk exception: Coursework."),
        "{history}"
    );
    drop(server);
}

/// Someone with the permission authorizes the renewal at the operator's screen (item 39).
#[test]
fn an_overdue_loan_is_renewed_by_who_authorizes_it_there() {
    let data = tempfile::tempdir().unwrap();
    let patron = late(data.path());
    let (server, address) = start(data.path());
    let renewed = desk(address, patron, "cir")(
        "renew-except%3A0001",
        "&exception_note=Exam+week&authorizer_login=exc&authorizer_password=synthetic-password",
    );
    assert!(renewed.contains("Renewed until"), "{renewed}");
    drop(server);
}

/// The day in "Return by another date" is when the loan renewed by exception ends, and the
/// field is empty again after it (item 46b).
#[test]
fn an_exception_renews_until_the_day_in_the_field() {
    let data = tempfile::tempdir().unwrap();
    let patron = late(data.path());
    let store = ElzevirStore::open(
        &data.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "both".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::OperateDesk,
                Permission::DeskException,
                Permission::ChooseDueDate,
            ]
            .into(),
        }),
    );
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let hint = "To renew until a day you choose";
    let without = desk(address, patron, "exc")("renew%3A0001", "");
    assert!(!without.contains(hint), "{without}");
    let at_desk = desk(address, patron, "both");
    let asked = at_desk("renew%3A0001", "&due=2099-06-30");
    assert!(asked.contains(hint), "{asked}");
    assert!(
        asked.contains("name=\"due\" value=\"2099-06-30\""),
        "{asked}"
    );
    let renewed = at_desk(
        "renew-except%3A0001",
        "&exception_note=Coursework&due=2099-06-30",
    );
    assert!(renewed.contains("Renewed until 2099-06-30"), "{renewed}");
    assert!(renewed.contains("name=\"due\" value=\"\""), "{renewed}");
    drop(server);
}
