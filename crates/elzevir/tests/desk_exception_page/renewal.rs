// SPDX-License-Identifier: GPL-3.0-or-later
//! An overdue loan at the desk, with `OverduesBlockRenewing` saved as `blockitem`: the line
//! says who can renew it anyway, the form appears only for an account with the permission,
//! the server refuses a forged one, and the renewal shows in the patron's History with its
//! reason (docs/specs/circulation/desk-exceptions.md, items 16 and 17; W1-8c).

use elzevir_app::circulation_settings::OptionName;

use super::*;

/// The library of [`library`], with an account that may open exceptions, two renewals
/// allowed, 0001 lent on 2026-11-01 for 7 days (overdue ever since), and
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
            chosen_due: None,
            at: "2026-11-01T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
        })),
    );
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::OverduesBlockRenewing),
            value: ChoiceValue::Option(OptionName("blockitem")),
            row_version: 1,
            reason: Some("board decision".to_owned()),
        }),
    );
    store.shutdown().unwrap();
    patron
}

#[test]
fn the_desk_renews_an_overdue_loan_only_through_an_exception() {
    let data = tempfile::tempdir().unwrap();
    let patron = late(data.path());
    let (server, address) = start(data.path());

    // Without the permission: the line says who can renew it, and no button does.
    let at_desk = desk(address, patron, "cir");
    let refused = at_desk("renew%3A0001", "");
    assert!(
        refused.contains(
            "Next: return the overdue loans first, or ask someone with the Desk exceptions \
             permission to renew it."
        ),
        "{refused}"
    );
    assert!(
        !refused.contains("value=\"renew-except:0001\""),
        "{refused}"
    );
    // A forged exception is refused by the server, and nothing is renewed.
    let forged = at_desk("renew-except%3A0001", "&exception_note=forged");
    assert!(
        forged.contains("This account does not have the Desk exceptions permission"),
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
