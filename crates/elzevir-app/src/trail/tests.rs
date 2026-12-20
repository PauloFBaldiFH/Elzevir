// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use jiff::civil::date;

use super::*;
use crate::patrons::PatronUpdate;

fn fields() -> PatronFields {
    PatronFields {
        cardnumber: "000123".to_owned(),
        surname: "Silva".to_owned(),
        first_name: Some("Ana".to_owned()),
        cpf: None,
        date_of_birth: None,
        email: None,
        phone: None,
        mobile_number: None,
        address: None,
        branch: BranchId(1),
        category: PatronCategoryId(1),
        enrolled: date(2026, 1, 31),
        expires: None,
        staff_note: None,
        reading_history: ReadingHistory::NotKept,
        extra: Vec::new(),
    }
}

fn entry(seq: i64, command: &WriteCommand) -> TrailEntry {
    TrailEntry {
        seq,
        kind: command.kind().to_owned(),
        at: None,
        actor: None,
        command: serde_json::to_string(command).unwrap(),
    }
}

fn update(fields: PatronFields) -> WriteCommand {
    WriteCommand::Patrons(PatronCommand::Update(Box::new(PatronUpdate {
        patron: PatronId(5),
        row_version: 1,
        fields,
    })))
}

#[test]
fn a_change_of_the_record_says_each_part_from_what_to_what() {
    let added = entry(
        1,
        &WriteCommand::Patrons(PatronCommand::Add(Box::new(fields()))),
    );
    let mut changed = fields();
    changed.email = Some("ana@example.org".to_owned());
    changed.branch = BranchId(2);
    changed.cpf = Some(elzevir_domain::patron::Cpf::parse("52998224725").unwrap());
    let what = describe(&entry(2, &update(changed)), Some(&added));
    assert_eq!(
        what,
        What::Changed(vec![
            PartChange {
                part: PatronPart::IdNumber,
                values: None
            },
            PartChange {
                part: PatronPart::Email,
                values: Some((String::new(), "ana@example.org".to_owned()))
            },
            PartChange {
                part: PatronPart::Branch,
                values: None
            },
        ])
    );
}

#[test]
fn a_change_with_no_earlier_record_is_a_change_of_the_whole() {
    assert_eq!(
        describe(&entry(2, &update(fields())), None),
        What::ChangedWhole
    );
}

#[test]
fn circulation_names_the_item_and_choices_say_on_or_off() {
    let renew = WriteCommand::Circulation(CirculationCommand::Renew(crate::loans::RenewRequest {
        barcode: "0042".to_owned(),
        override_limit: false,
        at: "2026-03-05T10:00:00[America/Sao_Paulo]".parse().unwrap(),
        by_patron: None,
        base: elzevir_domain::circulation::RenewalBase::DueDate,
    }));
    let logged = entry(3, &renew);
    assert_eq!(
        describe(&logged, None),
        What::Done {
            kind: "circ.renew".to_owned(),
            barcode: Some("0042".to_owned()),
            patron: None
        }
    );
    let kept = WriteCommand::Patrons(PatronCommand::SetAutoRenew {
        patron: PatronId(5),
        on: true,
    });
    assert_eq!(
        describe(&entry(4, &kept), None),
        What::Turned {
            kind: "patrons.set_auto_renew".to_owned(),
            on: true
        }
    );
}

/// A command this build cannot read, or a payload of its own shape, keeps its kind: the
/// screen says its sentence, or "Other change" for a kind it does not know.
#[test]
fn an_unreadable_command_is_described_by_its_kind_alone() {
    for (kind, command) in [
        ("patrons.set_password", r#"{"target":5,"removed":false}"#),
        (
            "circ.from_a_later_version",
            r#"{"Circulation":{"Later":{}}}"#,
        ),
        ("circ.checkout", "not json"),
    ] {
        let logged = TrailEntry {
            seq: 1,
            kind: kind.to_owned(),
            at: None,
            actor: None,
            command: command.to_owned(),
        };
        assert_eq!(
            describe(&logged, None),
            What::Done {
                kind: kind.to_owned(),
                barcode: None,
                patron: None
            }
        );
    }
}
