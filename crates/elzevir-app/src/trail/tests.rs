// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_domain::catalog::{BatchId, BranchId};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use jiff::civil::date;

use super::*;
use crate::loans::ReturnDate;
use crate::patrons::PatronUpdate;

fn fields() -> PatronFields {
    PatronFields {
        cardnumber: "000123".to_owned(),
        surname: "Silva".to_owned(),
        first_name: Some("Ana".to_owned()),
        preferred_name: None,
        second_email: None,
        external_id: None,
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
        own_device: false,
        command: serde_json::to_string(command).unwrap(),
    }
}

fn update(fields: PatronFields) -> WriteCommand {
    WriteCommand::Patrons(PatronCommand::Update(Box::new(PatronUpdate {
        sensitive: SensitiveFields::default(),
        patron: PatronId(5),
        row_version: 1,
        category_notices: false,
        checked_on: None,
        erase: Vec::new(),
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
    changed.external_id = Some("MAT-7".to_owned());
    let what = describe(&entry(2, &update(changed)), Some(&added));
    assert_eq!(
        what,
        What::Changed(vec![
            PartChange {
                part: Part::Patron(PatronPart::IdNumber),
                values: None
            },
            PartChange {
                part: Part::Patron(PatronPart::ExternalId),
                values: Some((String::new(), "MAT-7".to_owned()))
            },
            PartChange {
                part: Part::Patron(PatronPart::Email),
                values: Some((String::new(), "ana@example.org".to_owned()))
            },
            PartChange {
                part: Part::Patron(PatronPart::Branch),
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
        exception: None,
        desk: None,
        at: "2026-03-05T10:00:00[America/Sao_Paulo]".parse().unwrap(),
        by_patron: None,
        as_shown: None,
        self_check: false,
        at_desk: false,
        through_api: false,
        chosen_due: None,
    }));
    let logged = entry(3, &renew);
    assert_eq!(
        describe(&logged, None),
        What::Done {
            kind: "circ.renew".to_owned(),
            barcode: Some("0042".to_owned()),
            patron: None,
            exception: None,
            chosen_due: None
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

#[test]
fn a_check_in_says_the_return_date_and_who_gave_it_when_it_is_another() {
    let at: jiff::Zoned = "2026-12-21T10:00:40[America/Sao_Paulo]".parse().unwrap();
    let described = |returned: Option<ReturnDate>| {
        let command =
            WriteCommand::Circulation(CirculationCommand::Checkin(crate::loans::CheckinRequest {
                barcode: "0042".to_owned(),
                desk: BranchId(1),
                at: at.clone(),
                returned,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            }));
        describe(&entry(3, &command), None)
    };
    let plain = What::Done {
        kind: "circ.checkin".to_owned(),
        barcode: Some("0042".to_owned()),
        patron: None,
        exception: None,
        chosen_due: None,
    };
    let on: jiff::Zoned = "2026-12-18T23:59:00[America/Sao_Paulo]".parse().unwrap();
    for date in [
        ReturnDate::ReturnBox(on.clone()),
        ReturnDate::Terminal(on.clone()),
        ReturnDate::Given(on),
    ] {
        assert_eq!(
            described(Some(date.clone())),
            What::Returned {
                barcode: "0042".to_owned(),
                date
            }
        );
    }
    // A terminal sends its clock's time with every check-in.
    let same_minute = "2026-12-21T10:00:05[America/Sao_Paulo]".parse().unwrap();
    assert_eq!(described(Some(ReturnDate::Terminal(same_minute))), plain);
    assert_eq!(described(None), plain);
}

/// An ended loan whose patron left the log (docs/specs/circulation/lgpd.md, item 36) still
/// says the Item and the desk exception.
#[test]
fn a_loan_whose_patron_left_the_log_still_names_the_item_and_the_exception() {
    let logged = TrailEntry {
        seq: 1,
        kind: "circ.checkout".to_owned(),
        at: None,
        actor: None,
        own_device: false,
        command: r#"{"Circulation":{"Checkout":{"patron":null,"barcode":"0042","desk":1,
            "exception":{"reason":null,"note":"Leitor autorizado"},
            "chosen_due":"2026-12-24","on_site":false}}}"#
            .to_owned(),
    };
    let What::Done {
        barcode,
        patron,
        exception,
        chosen_due,
        ..
    } = describe(&logged, None)
    else {
        panic!("not a line of a loan");
    };
    assert_eq!(chosen_due, Some(date(2026, 12, 24)));
    assert_eq!((barcode.as_deref(), patron), (Some("0042"), None));
    assert_eq!(exception.unwrap().note, "Leitor autorizado");
}

/// The branch of a line is the desk the command holds, and nothing stands in for it.
#[test]
fn the_desk_is_the_one_the_command_holds() {
    let at: jiff::Zoned = "2026-12-21T10:00:00[America/Sao_Paulo]".parse().unwrap();
    let desk = |command: CirculationCommand| entry(1, &WriteCommand::Circulation(command)).desk();
    let renewed = |desk: Option<BranchId>| {
        CirculationCommand::Renew(crate::loans::RenewRequest {
            barcode: "0042".to_owned(),
            override_limit: false,
            exception: None,
            desk,
            at: at.clone(),
            by_patron: None,
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
            chosen_due: None,
        })
    };
    assert_eq!(desk(renewed(Some(BranchId(3)))), Some(BranchId(3)));
    assert_eq!(desk(renewed(None)), None);
    let sent = CirculationCommand::Transfer(crate::transfers::TransferRequest {
        barcode: "0042".to_owned(),
        from: BranchId(3),
        to: BranchId(4),
        ignore_hold: false,
        at: at.clone(),
    });
    assert_eq!(desk(sent), Some(BranchId(3)));
    let back = CirculationCommand::Checkin(crate::loans::CheckinRequest {
        barcode: "0042".to_owned(),
        desk: BranchId(5),
        at: at.clone(),
        returned: None,
        at_desk: false,
        parts_checked: false,
        fill_hold: false,
        branch_desk: None,
    });
    assert_eq!(desk(back), Some(BranchId(5)));
    let paid = CirculationCommand::Pay(crate::accounts::PaymentRequest {
        patron: PatronId(5),
        kind: elzevir_domain::account::PaymentKind::Payment,
        amount: elzevir_domain::catalog::Money(100),
        lines: Vec::new(),
        desk: BranchId(6),
        at: at.clone(),
        send: None,
        method: None,
        register: None,
        terminal: None,
    });
    assert_eq!(desk(paid), Some(BranchId(6)));
    let voided = CirculationCommand::VoidCredit(crate::accounts::VoidRequest {
        patron: PatronId(5),
        line: AccountLineId(9),
        note: None,
        desk: BranchId(7),
        at: at.clone(),
        register: None,
        no_money_left: false,
    });
    assert_eq!(desk(voided), Some(BranchId(7)));
    let aside = CirculationCommand::SetHoldAside(crate::holds::HoldAside {
        hold: elzevir_domain::hold::HoldId(3),
        barcode: "0042".to_owned(),
        desk: BranchId(8),
        branch_desk: None,
        at: at.clone(),
    });
    assert_eq!(desk(aside), Some(BranchId(8)));
    assert_eq!(desk(CirculationCommand::ExpireHolds { at }), None);
    // The loan ended and the log let its patron go: the desk stays.
    let ended = TrailEntry {
        command: r#"{"Circulation":{"Checkout":{"patron":null,"barcode":"0042","desk":2}}}"#
            .to_owned(),
        ..entry(1, &update(fields()))
    };
    assert_eq!(ended.desk(), Some(BranchId(2)));
    // The branch of a patron's record is not where it was changed.
    assert_eq!(entry(1, &update(fields())).desk(), None);
    let unread = TrailEntry {
        command: "not json".to_owned(),
        ..entry(1, &update(fields()))
    };
    assert_eq!(unread.desk(), None);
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
            own_device: false,
            command: command.to_owned(),
        };
        assert_eq!(
            describe(&logged, None),
            What::Done {
                kind: kind.to_owned(),
                barcode: None,
                patron: None,
                exception: None,
                chosen_due: None
            }
        );
    }
}

fn vendor(name: &str, active: bool) -> elzevir_domain::acquisitions::vendor::Vendor {
    elzevir_domain::acquisitions::vendor::Vendor {
        name: name.to_owned(),
        active,
        notes: String::new(),
        contacts: Vec::new(),
        purchasing: elzevir_domain::acquisitions::purchasing::Purchasing::default(),
    }
}

fn server(name: &str) -> crate::source_servers::ServerEntry {
    use crate::source_servers as s;
    s::ServerEntry {
        name: name.to_owned(),
        records: s::ServerRecords::Bibliographic,
        access: s::ServerAccess::Z3950(s::Z3950Access {
            host: "z.example.org".to_owned(),
            port: 210,
            databases: vec!["livros".to_owned()],
            syntax: s::RecordSyntax::Usmarc,
            charset: s::RecordCharset::Auto,
            query: s::QuerySettings::default(),
        }),
        timeout_seconds: 10,
        country: None,
        state: s::ServerState::InUse,
        login: s::ServerLogin::default(),
        own_network: false,
    }
}

/// The History of the versions before the attributes existed is still read.
#[test]
fn a_server_written_before_the_attributes_has_none() {
    use crate::source_servers::ServerCommand;
    let added = WriteCommand::SourceServers(ServerCommand::Add(Box::new(server("Exemplo"))));
    let now = serde_json::to_string(&added).unwrap();
    let query = r#","query":{"every":[],"fields":{}}"#;
    assert!(now.contains(query), "{now}");
    let before = now.replace(query, "");
    assert_eq!(
        serde_json::from_str::<WriteCommand>(&before).unwrap(),
        added
    );
}

#[test]
fn a_batch_of_call_numbers_is_named_by_its_number() {
    use crate::call_batches::CallBatchCommand;
    let (batch, at) = (BatchId(12), jiff::Timestamp::UNIX_EPOCH);
    let line = |command: CallBatchCommand| {
        let command = crate::catalog::CatalogCommand::CallNumbers(Box::new(command));
        describe(&entry(1, &WriteCommand::Catalog(command)), None)
    };
    let told = |kind: &str, undone| What::Batch {
        kind: kind.to_owned(),
        number: 12,
        undone,
    };
    let apply = CallBatchCommand::Apply {
        batch,
        rules: String::new(),
        numbers: Vec::new(),
        last: true,
        at,
    };
    assert_eq!(line(apply), told("catalog.apply_call_batch", false));
    let undo = CallBatchCommand::Undo { batch, at };
    assert_eq!(line(undo), told("catalog.undo_call_batch", true));
}

#[test]
fn a_change_of_a_server_says_what_it_was_and_became() {
    use crate::source_servers::{ServerCommand, ServerId, ServerState};
    let command = |command| WriteCommand::SourceServers(command);
    let added = command(ServerCommand::Add(Box::new(server("Exemplo"))));
    let mut changed = server("Exemplo");
    changed.timeout_seconds = 25;
    // The state has its own command, so an edit never says it changed.
    changed.state = ServerState::Listed;
    let edited = command(ServerCommand::Edit {
        id: ServerId(7),
        row_version: 2,
        entry: Box::new(changed),
    });
    assert_eq!(
        describe(&entry(3, &edited), Some(&entry(1, &added))),
        What::Changed(vec![PartChange {
            part: Part::Server(ServerPart::TimeLimit),
            values: Some(("10".to_owned(), "25".to_owned())),
        }])
    );
    assert_eq!(describe(&entry(3, &edited), None), What::ChangedWhole);
    let mut asked = server("Exemplo");
    if let crate::source_servers::ServerAccess::Z3950(access) = &mut asked.access {
        access.query = crate::source_servers::QuerySettings::read("4=1", []).unwrap();
    }
    let asked = command(ServerCommand::Edit {
        id: ServerId(7),
        row_version: 3,
        entry: Box::new(asked),
    });
    assert_eq!(
        describe(&entry(4, &asked), Some(&entry(1, &added))),
        What::Changed(vec![PartChange {
            part: Part::Server(ServerPart::Attributes),
            values: None,
        }])
    );
    let mut inside = server("Exemplo");
    inside.own_network = true;
    let inside = command(ServerCommand::Edit {
        id: ServerId(7),
        row_version: 3,
        entry: Box::new(inside),
    });
    assert_eq!(
        describe(&entry(4, &inside), Some(&entry(1, &added))),
        What::Changed(vec![PartChange {
            part: Part::Server(ServerPart::OwnNetwork),
            values: Some(("false".to_owned(), "true".to_owned())),
        }])
    );
    let hidden = command(ServerCommand::SetState {
        id: ServerId(7),
        row_version: 1,
        state: ServerState::Hidden,
    });
    assert_eq!(
        describe(&entry(2, &hidden), None),
        What::Done {
            kind: "sources.set_server_state.hidden".to_owned(),
            barcode: None,
            patron: None,
            exception: None,
            chosen_due: None,
        }
    );
}

fn vendor_edit(vendor: elzevir_domain::acquisitions::vendor::Vendor) -> WriteCommand {
    WriteCommand::Vendors(crate::vendors::VendorCommand::Edit {
        id: crate::vendors::VendorId(4),
        row_version: 1,
        vendor,
    })
}

#[test]
fn a_vendor_edit_says_which_parts_changed_against_the_record_before_it() {
    let added = WriteCommand::Vendors(crate::vendors::VendorCommand::Add(vendor("Livraria", true)));
    let mut changed = vendor("Livraria Central", false);
    changed
        .contacts
        .push(elzevir_domain::acquisitions::vendor::Contact {
            name: "Rita".to_owned(),
            ..Default::default()
        });
    let edited = vendor_edit(changed);
    assert_eq!(
        describe(&entry(2, &edited), Some(&entry(1, &added))),
        What::Changed(vec![
            PartChange {
                part: Part::Vendor(VendorPart::Name),
                values: Some(("Livraria".to_owned(), "Livraria Central".to_owned())),
            },
            PartChange {
                part: Part::Vendor(VendorPart::Active),
                values: Some(("on".to_owned(), "off".to_owned())),
            },
            PartChange {
                part: Part::Vendor(VendorPart::Contacts),
                values: None,
            },
        ])
    );
    // Without the record before it, the line says only that the record changed.
    assert_eq!(describe(&entry(2, &edited), None), What::ChangedWhole);
    assert_eq!(record_kinds(AuditEntity::Vendor), VENDOR_RECORD_KINDS);
}

#[test]
fn an_authority_edit_names_the_heading_it_got_and_the_one_an_earlier_edit_left() {
    let rename = |heading: &str| {
        WriteCommand::Catalog(crate::catalog::CatalogCommand::UpdateAgent(Box::new(
            crate::catalog::AgentUpdate {
                agent: elzevir_domain::catalog::AgentId(8),
                row_version: 1,
                changes: vec![crate::catalog::AgentChange::Heading(heading.to_owned())],
                works: None,
            },
        )))
    };
    let first = entry(1, &rename("Assis, Machado"));
    let second = entry(2, &rename("Assis, Machado de, 1839-1908"));
    assert_eq!(
        describe(&second, Some(&first)),
        What::Authority(AuthorityEdited {
            was: Some("Assis, Machado".to_owned()),
            became: Some("Assis, Machado de, 1839-1908".to_owned()),
            ..AuthorityEdited::default()
        })
    );
    assert_eq!(
        describe(&first, None),
        What::Authority(AuthorityEdited {
            was: None,
            became: Some("Assis, Machado".to_owned()),
            ..AuthorityEdited::default()
        })
    );
    // Search-only terms alone are not a rename, and the next edit still finds no heading.
    let terms = entry(
        3,
        &WriteCommand::Catalog(crate::catalog::CatalogCommand::UpdateAgent(Box::new(
            crate::catalog::AgentUpdate {
                agent: elzevir_domain::catalog::AgentId(8),
                row_version: 2,
                changes: vec![crate::catalog::AgentChange::SearchTerms(vec![
                    "Machadinho".to_owned(),
                ])],
                works: None,
            },
        ))),
    );
    assert_eq!(
        describe(&terms, Some(&second)),
        What::Authority(AuthorityEdited {
            terms: Some(vec!["Machadinho".to_owned()]),
            ..AuthorityEdited::default()
        })
    );
    assert_eq!(
        describe(&second, Some(&terms)),
        What::Authority(AuthorityEdited {
            was: None,
            became: Some("Assis, Machado de, 1839-1908".to_owned()),
            ..AuthorityEdited::default()
        })
    );
}

/// docs/specs/catalog/history.md, section 7, item 4.
#[test]
fn what_changes_a_debt_says_how_much_and_why() {
    use elzevir_domain::account::{ManualKind, Reduction, RefundTo};
    use elzevir_domain::catalog::Money;

    use crate::accounts::{ManualEntry, ReduceCharge, SendId, VoidRequest};

    let at: jiff::Zoned = "2026-03-05T10:00:00[America/Sao_Paulo]".parse().unwrap();
    let send = || SendId::try_from("a".repeat(64)).unwrap();
    let reduce = |reduction| {
        CirculationCommand::ReduceCharge(ReduceCharge {
            patron: PatronId(5),
            line: AccountLineId(9),
            reduction,
            amount: Money(1250),
            reason: "Livro devolvido".to_owned(),
            desk: BranchId(2),
            at: at.clone(),
            send: send(),
            method: None,
            register: None,
        })
    };
    let manual = |kind| {
        CirculationCommand::PostManual(ManualEntry {
            patron: PatronId(5),
            kind,
            amount: Money(1250),
            reason: "Livro devolvido".to_owned(),
            barcode: None,
            desk: BranchId(2),
            at: at.clone(),
            send: send(),
        })
    };
    for command in [
        reduce(Reduction::Discount),
        reduce(Reduction::Refund(RefundTo::Patron)),
        manual(ManualKind::Charge),
        manual(ManualKind::Credit),
    ] {
        let logged = entry(1, &WriteCommand::Circulation(command));
        assert_eq!(
            describe(&logged, None),
            What::Charged {
                amount: Money(1250),
                reason: "Livro devolvido".to_owned()
            },
            "{}",
            logged.kind
        );
        assert_eq!(logged.desk(), Some(BranchId(2)), "{}", logged.kind);
    }
    let void = WriteCommand::Circulation(CirculationCommand::VoidCredit(VoidRequest {
        patron: PatronId(5),
        line: AccountLineId(9),
        note: Some("Pago duas vezes".to_owned()),
        desk: BranchId(2),
        at,
        register: None,
        no_money_left: true,
    }));
    assert_eq!(
        describe(&entry(2, &void), None),
        What::Voided {
            line: AccountLineId(9),
            no_money_left: true,
            note: "Pago duas vezes".to_owned()
        }
    );
}

/// docs/specs/catalog/history.md, section 10, item 4.
#[test]
fn a_save_of_a_profile_says_each_permission_given_and_taken_away() {
    use std::collections::BTreeSet;

    use crate::commands::StaffCommand;
    use crate::staff::Permission;
    use crate::staff_profiles::{ProfileCommand, ProfileId, ProfileName};

    let save = |seq, name: &str, permissions: &[Permission], second_factor| {
        entry(
            seq,
            &WriteCommand::Staff(StaffCommand::Profile(ProfileCommand::Save {
                profile: Some(ProfileId(3)),
                name: ProfileName::new(name).unwrap(),
                permissions: permissions.iter().copied().collect(),
                read: None,
                second_factor,
            })),
        )
    };
    let first = save(
        1,
        "Balcão",
        &[Permission::OperateDesk, Permission::Cataloguing],
        Some(false),
    );
    assert_eq!(
        describe(&first, None),
        What::ProfileSaved {
            permissions: BTreeSet::from([Permission::OperateDesk, Permission::Cataloguing])
        }
    );
    let second = save(
        2,
        "Atendimento",
        &[Permission::OperateDesk, Permission::System],
        Some(true),
    );
    let What::Changed(changes) = describe(&second, Some(&first)) else {
        panic!("a second save says what changed");
    };
    let said = |part, from: &str, to: &str| {
        changes.contains(&PartChange {
            part: Part::Profile(part),
            values: Some((from.to_owned(), to.to_owned())),
        })
    };
    assert_eq!(changes.len(), 4, "{changes:?}");
    assert!(said(ProfilePart::Name, "Balcão", "Atendimento"));
    assert!(said(
        ProfilePart::Permission(Permission::Cataloguing),
        "on",
        "off"
    ));
    assert!(said(
        ProfilePart::Permission(Permission::System),
        "off",
        "on"
    ));
    assert!(said(ProfilePart::SecondFactor, "off", "on"));
}
