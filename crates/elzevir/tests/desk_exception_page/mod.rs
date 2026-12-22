// SPDX-License-Identifier: GPL-3.0-or-later
//! A debt over the limit at the desk, with `AllowFineOverride` on: the line says who can
//! open the exception, the form appears only for an account with the permission, the
//! server refuses a forged one, and the exception shows in the patron's History
//! (docs/specs/circulation/desk-exceptions.md, items 9 to 14; W1-8c).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;

use super::*;

/// The library of [`library`], with an account that may open exceptions, a fine of 3.00 a
/// day, the patron owing 6.00 after a late return, and `AllowFineOverride` saved on.
fn owing(data: &Path) -> i64 {
    let patron = library(data);
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "exc".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::OperateDesk,
                Permission::EditPatrons,
                Permission::DeskException,
            ]
            .into_iter()
            .collect(),
        }),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: [("fine", "3.00"), ("chargeperiod", "1")]
                .iter()
                .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
                .collect(),
        })),
    );
    let central: BranchId = store.codes().unwrap().branches.first().unwrap().id;
    let at = |day: &str| {
        format!("{day}T10:00:00-03:00[America/Sao_Paulo]")
            .parse()
            .unwrap()
    };
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron: PatronId(patron),
            barcode: "0002".to_owned(),
            desk: central,
            on_site: false,
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            chosen_due: None,
            at: at("2026-11-01"),
        })),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode: "0002".to_owned(),
            desk: central,
            at: at("2026-11-10"),
            returned: None,
            at_desk: false,
        })),
    );
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::AllowFineOverride),
            value: ChoiceValue::Boolean(true),
            row_version: 1,
            reason: Some("board decision".to_owned()),
        }),
    );
    store.shutdown().unwrap();
    patron
}

#[test]
fn the_desk_opens_an_exception_only_with_the_permission() {
    let data = tempfile::tempdir().unwrap();
    let patron = owing(data.path());
    let (server, address) = start(data.path());

    // Without the permission: the line says who can let it through, and no button does.
    let at_desk = desk(address, patron, "cir");
    let refused = at_desk("lend", "0001");
    assert!(refused.starts_with("HTTP/1.0 422 "), "{refused}");
    assert!(
        refused.contains(
            "Next: receive a payment first, or ask someone with the Desk exceptions \
             permission to open an exception."
        ),
        "{refused}"
    );
    assert!(!refused.contains("value=\"confirm:0001\""), "{refused}");
    assert!(!refused.contains("value=\"except:0001\""), "{refused}");
    // A forged exception is refused by the server, and nothing is lent.
    let forged = at_desk("except%3A0001", "&exception_note=forged");
    assert!(
        forged.contains("This account does not have the Desk exceptions permission"),
        "{forged}"
    );
    let forged_confirm = at_desk("confirm%3A0001", "");
    assert!(
        forged_confirm.contains("This checkout needs a desk exception with its reason"),
        "{forged_confirm}"
    );

    // With the permission: the form, its text field first while the register is empty.
    let at_desk = desk(address, patron, "exc");
    let asked = at_desk("lend", "0001");
    assert!(
        asked.contains("Next: open a desk exception with its reason to lend anyway"),
        "{asked}"
    );
    assert!(asked.contains("value=\"except:0001\""), "{asked}");
    assert!(
        asked.contains(r#"name="exception_note" maxlength="500" rows="2" autofocus"#),
        "{asked}"
    );
    assert!(
        !asked.contains(r#"autocomplete="off" autofocus data-scan"#),
        "{asked}"
    );
    let empty = at_desk("except%3A0001", "&exception_note=+");
    assert!(
        empty.contains("Write the reason for the exception."),
        "{empty}"
    );
    // The form stays, so the reason can be written without reading the barcode again.
    assert!(empty.contains("value=\"except:0001\""), "{empty}");
    let lent = at_desk("except%3A0001", "&exception_note=Coursework");
    assert!(lent.contains("Lent until"), "{lent}");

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

mod renewal;
