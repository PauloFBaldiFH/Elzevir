// SPDX-License-Identifier: GPL-3.0-or-later
//! The methods payments are received in (docs/specs/circulation/account.md, items 50 to 53;
//! evolution roadmap item W2-13).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore,
};
use elzevir_app::patron_payment_methods::{
    PaymentMethod, PaymentMethodChange, PaymentMethodId, PaymentMethodRefusal,
};
use elzevir_domain::policy::Source;

use super::*;

fn change(library: &Library, change: PaymentMethodChange) -> Result<(), PaymentMethodRefusal> {
    let command = CirculationCommand::ChangePaymentMethod(change);
    match submit(&library.store, WriteCommand::Circulation(command)) {
        Ok(WriteOutput::Circulation(CirculationOutput::PaymentMethodChanged)) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::PaymentMethod(refusal),
        ))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

pub(super) fn add(library: &Library, name: &str) -> Result<(), PaymentMethodRefusal> {
    change(
        library,
        PaymentMethodChange::Add {
            name: name.to_owned(),
        },
    )
}

fn rename(library: &Library, id: PaymentMethodId, name: &str) -> Result<(), PaymentMethodRefusal> {
    change(
        library,
        PaymentMethodChange::Rename {
            id,
            name: name.to_owned(),
        },
    )
}

/// The names of the register, in the order it is read.
fn names(library: &Library) -> Vec<String> {
    let methods = library.store.payment_methods().unwrap();
    methods.into_iter().map(|method| method.name).collect()
}

pub(super) fn named(library: &Library, name: &str) -> PaymentMethodId {
    let methods = library.store.payment_methods().unwrap();
    let found = |method: &PaymentMethod| method.name == name;
    methods.iter().find(|method| found(method)).unwrap().id
}

/// A payment, or a settlement, of 0.50 in a method.
pub(super) fn received(
    library: &Library,
    kind: PaymentKind,
    method: Option<PaymentMethodId>,
) -> Result<Paid, PayRefusal> {
    let at: Zoned = "2026-12-22T10:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap();
    let request = PaymentRequest {
        patron: library.patron,
        kind,
        amount: Money(50),
        lines: Vec::new(),
        desk: library.central,
        at,
        method,
        send: None,
        register: None,
        terminal: None,
    };
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::Pay(request)),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::Paid(done))) => Ok(done),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Pay(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// The method the account shows on a line.
fn shown(library: &Library, line: AccountLineId) -> Option<String> {
    let account = library.store.account(library.patron).unwrap();
    let line = account.into_iter().find(|found| found.id == line).unwrap();
    line.method
}

#[test]
fn the_register_keeps_one_name_each_and_refuses_what_it_does_not_have() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    // Elzevir ships none.
    assert!(names(&library).is_empty());
    for name in ["Pix", " Dinheiro ", "cartão"] {
        add(&library, name).unwrap();
    }
    assert_eq!(names(&library), ["cartão", "Dinheiro", "Pix"]);
    assert_eq!(add(&library, "PIX"), Err(PaymentMethodRefusal::Taken));
    assert_eq!(add(&library, "  "), Err(PaymentMethodRefusal::BadName));

    let pix = named(&library, "Pix");
    assert_eq!(
        rename(&library, pix, "dinheiro"),
        Err(PaymentMethodRefusal::Taken)
    );
    // Its own name in another case is not taken by another.
    rename(&library, pix, "PIX").unwrap();
    let gone = PaymentMethodId(99);
    assert_eq!(
        rename(&library, gone, "Cheque"),
        Err(PaymentMethodRefusal::Unknown)
    );
    change(&library, PaymentMethodChange::Remove { id: pix }).unwrap();
    assert_eq!(
        change(&library, PaymentMethodChange::Remove { id: pix }),
        Err(PaymentMethodRefusal::Unknown)
    );
    assert_eq!(names(&library), ["cartão", "Dinheiro"]);
}

#[test]
fn a_payment_keeps_the_name_its_method_had() {
    let dir = tempfile::tempdir().unwrap();
    let library = checkout_payments::owing_two(&dir);
    add(&library, "Pix").unwrap();
    let pix = named(&library, "Pix");

    let plain = received(&library, PaymentKind::Payment, None).unwrap();
    let paid = received(&library, PaymentKind::Payment, Some(pix)).unwrap();
    assert_eq!(shown(&library, plain.credit), None);
    assert_eq!(shown(&library, paid.credit).as_deref(), Some("Pix"));

    rename(&library, pix, "Transferência").unwrap();
    let other = received(&library, PaymentKind::Payment, Some(pix)).unwrap();
    change(&library, PaymentMethodChange::Remove { id: pix }).unwrap();
    assert_eq!(shown(&library, paid.credit).as_deref(), Some("Pix"));
    assert_eq!(
        shown(&library, other.credit).as_deref(),
        Some("Transferência")
    );
}

#[test]
fn a_removed_method_and_a_settlement_with_one_record_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let library = checkout_payments::owing_two(&dir);
    add(&library, "Pix").unwrap();
    let pix = named(&library, "Pix");
    for kind in [
        PaymentKind::Writeoff,
        PaymentKind::Replacement,
        PaymentKind::Compensation,
    ] {
        assert!(matches!(
            received(&library, kind, Some(pix)),
            Err(PayRefusal::NothingReceived)
        ));
    }
    change(&library, PaymentMethodChange::Remove { id: pix }).unwrap();
    assert!(matches!(
        received(&library, PaymentKind::Payment, Some(pix)),
        Err(PayRefusal::UnknownMethod)
    ));
    assert_eq!(library.store.owed(library.patron).unwrap(), Money(200));
    assert_eq!(checkout_payments::credits(&library), 0);
}

/// The library's choice to require the method, saved.
fn require(library: &Library, on: bool) {
    let command = CirculationSettingsCommand::Save {
        choice: Choice(ChoiceKey::RequirePaymentMethod),
        value: ChoiceValue::Boolean(on),
        row_version: library.store.circulation_row().unwrap().row_version,
        reason: Some("prestação de contas".to_owned()),
    };
    submit(&library.store, WriteCommand::CirculationSettings(command)).unwrap();
}

#[test]
fn a_required_method_is_asked_of_payments_alone() {
    let dir = tempfile::tempdir().unwrap();
    let library = checkout_payments::owing_two(&dir);
    require(&library, true);
    // With the register empty, no payment is received, and the refusal says why.
    let refused = |none| PayRefusal::MethodRequired {
        origin: Source::Institution {
            row_version: library.store.circulation_row().unwrap().row_version,
        },
        none_to_state: none,
    };
    assert_eq!(
        received(&library, PaymentKind::Payment, None),
        Err(refused(true))
    );
    add(&library, "Pix").unwrap();
    assert_eq!(
        received(&library, PaymentKind::Payment, None),
        Err(refused(false))
    );
    assert_eq!(checkout_payments::credits(&library), 0);
    for kind in [
        PaymentKind::Writeoff,
        PaymentKind::Replacement,
        PaymentKind::Compensation,
    ] {
        received(&library, kind, None).unwrap();
    }
    let pix = named(&library, "Pix");
    received(&library, PaymentKind::Payment, Some(pix)).unwrap();
}

/// `tools/koha-parity/payment_method.pl`: when Koha takes a payment with and without a type.
/// Koha also keeps a type on a write-off, and, while none is required, one its list no longer
/// has. Its screens offer neither, and here both are refused (account.md, item 51), so the
/// replay leaves those five cases out.
#[test]
fn a_payment_needs_its_method_when_koha_says_so() {
    let recorded = include_str!("../data/koha-payment-method-oracle.tsv");
    let mut compared = 0;
    for line in recorded.lines().filter(|line| !line.starts_with('#')) {
        let [required, kind, given, answer] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let on = required == "1";
        let kind = match kind {
            "PAYMENT" => PaymentKind::Payment,
            "WRITEOFF" => PaymentKind::Writeoff,
            other => panic!("{other}"),
        };
        let only_koha = if kind == PaymentKind::Payment {
            !on && given == "not listed"
        } else {
            given != "none"
        };
        if only_koha {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let library = checkout_payments::owing_two(&dir);
        add(&library, "Pix").unwrap();
        require(&library, on);
        let method = match given {
            "none" => None,
            "listed" => Some(named(&library, "Pix")),
            "not listed" => Some(PaymentMethodId(99)),
            other => panic!("{other}"),
        };
        let here = match received(&library, kind, method) {
            Ok(paid) if shown(&library, paid.credit).is_some() => "kept listed",
            Ok(_) => "kept none",
            Err(PayRefusal::MethodRequired { .. }) => {
                "Koha::Exceptions::Account::PaymentTypeRequired"
            }
            Err(PayRefusal::UnknownMethod) => "Koha::Exceptions::Account::InvalidPaymentType",
            other => panic!("{other:?}"),
        };
        assert_eq!(here, answer, "{line}");
        compared += 1;
    }
    assert_eq!(compared, 7);
}
