// SPDX-License-Identifier: GPL-3.0-or-later
//! The connections with vendors and the messages that came from them, through the real store
//! (docs/specs/acquisitions/edifact.md, items 23 to 34). Every file is invented.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::fmt::Write as _;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::edi::{
    Alone, ConnectionDetails, Edi, EdiCommand, EdiConnectionId, EdiError, EdiKind, EdiMessageId,
    EdiOutput, EdiRefusal, GivenBy, OrdersBy, OwnCode, ReceivedFile, Standing, WhyLeftOut,
    own_codes_mark,
};
use elzevir_app::modules::{ModuleCommand, ModuleError, ModuleRefusal, ModuleSettings};
use elzevir_app::staff::StaffId;
use elzevir_app::vendors::{
    VendorChangeRefusal, VendorCommand, VendorId, VendorOutput, Vendors, VendorsError,
};
use elzevir_data::module::Module;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_domain::catalog::BranchId;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

const STAFF: StaffId = StaffId(1);
const SELLER: &str = "7890000000017";

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

/// A library with two vendors, the module on and the account of the tests.
fn library(dir: &tempfile::TempDir) -> (ElzevirStore, VendorId, VendorId) {
    let path = dir.path().join("elzevir.db");
    let open = || ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let store = open();
    for (code, name) in [("B1", "Central"), ("B2", "Norte")] {
        let branch = NamedCode {
            table: CodeTable::Branch,
            code: code.to_owned(),
            name: name.to_owned(),
        };
        let command = CatalogCommand::NameCodes(vec![branch]);
        submit(&store, WriteCommand::Catalog(command)).unwrap();
    }
    let vendor = |name: &str| {
        let command = VendorCommand::Add(Vendor {
            name: name.to_owned(),
            active: true,
            notes: String::new(),
            contacts: Vec::new(),
            purchasing: Purchasing::default(),
        });
        match submit(&store, WriteCommand::Vendors(command)).unwrap() {
            WriteOutput::Vendors(VendorOutput::Saved { id, .. }) => id,
            other => panic!("{other:?}"),
        }
    };
    let vendors = (vendor("Livraria Fictícia"), vendor("Outra Livraria"));
    store.shutdown().unwrap();
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'x'), (2, 'bia', 'x');
             INSERT INTO staff_permissions (staff_id, permission)
                 VALUES (1, 'staff_interface'), (2, 'staff_interface'), (2, 'edi_messages'),
                        (1, 'edi_connections'), (1, 'edi_messages'), (1, 'vendors'), (1, 'system');
             INSERT INTO module_settings (module, is_on, row_version) VALUES ('edi', 1, 1);",
        )
        .unwrap();
    (open(), vendors.0, vendors.1)
}

fn details(vendor: VendorId, code: &str) -> ConnectionDetails {
    ConnectionDetails {
        description: format!("Conexão {code}"),
        vendor,
        code: code.to_owned(),
        given_by: GivenBy::Ean,
        kinds: vec![EdiKind::Response],
        on: true,
        orders: OrdersBy::default(),
        delivery_fund: None,
        alone: Alone::default(),
    }
}

fn connect(store: &ElzevirStore, details: ConnectionDetails) -> Result<EdiConnectionId, EdiError> {
    match store.change_edi(STAFF, EdiCommand::Connect(details))? {
        EdiOutput::Connection(id) => Ok(id),
        other => panic!("{other:?}"),
    }
}

/// A file of `sender` with a message of each kind and number, in the interchange `number`.
fn file(sender: &str, number: &str, messages: &[(&str, &str)]) -> Vec<u8> {
    let mut text = format!("UNB+UNOC:3+{sender}:14+7890000000024:14+270105:1849+{number}'");
    for (kind, reference) in messages {
        write!(
            text,
            "UNH+{reference}+{kind}:D:96A:UN:EAN005'BGM+231+DOC{reference}+4'LIN+1+5'QTY+21:1'\
             UNS+S'CNT+2:1'UNT+7+{reference}'"
        )
        .unwrap();
    }
    write!(text, "UNZ+{}+{number}'", messages.len()).unwrap();
    text.into_bytes()
}

fn receive(store: &ElzevirStore, name: &str, bytes: Vec<u8>) -> Result<EdiOutput, EdiError> {
    let file = ReceivedFile::read(name, bytes)?;
    store.change_edi(STAFF, EdiCommand::Receive(file))
}

fn refusal<T: std::fmt::Debug>(result: Result<T, EdiError>) -> EdiRefusal {
    match result {
        Err(EdiError::Refused(refusal)) => refusal,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_message_is_kept_once_whatever_the_name_of_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let (store, vendor, _) = library(&dir);
    connect(&store, details(vendor, SELLER)).unwrap();
    let bytes = file(
        SELLER,
        "R1",
        &[("ORDRSP", "M1"), ("INVOIC", "M2"), ("ORDERS", "M3")],
    );
    let EdiOutput::Received { kept, left } = receive(&store, "one.edi", bytes.clone()).unwrap()
    else {
        panic!("received");
    };
    assert_eq!(kept, [EdiMessageId(1)]);
    let why: Vec<_> = left.iter().map(|one| (&*one.number, &one.why)).collect();
    assert_eq!(
        why,
        [
            ("DOCM2", &WhyLeftOut::NotFromIt(EdiKind::Invoice)),
            ("DOCM3", &WhyLeftOut::OtherKind("ORDERS".to_owned())),
        ]
    );
    let page = store.messages("waiting", 0).unwrap();
    assert_eq!(page.total, 1);
    let day = page.rows.first().unwrap().received_on;

    // The same again, under another name.
    let again = refusal(receive(
        &store,
        "two.edi",
        file(SELLER, "R1", &[("ORDRSP", "M1")]),
    ));
    let EdiRefusal::NothingToKeep(left) = again else {
        panic!("{again:?}");
    };
    assert_eq!(left.first().unwrap().why, WhyLeftOut::CameBefore(day));
    // The same number in another interchange is another message.
    assert!(receive(&store, "two.edi", file(SELLER, "R2", &[("ORDRSP", "M1")])).is_ok());

    let (message, seen) = store.message(EdiMessageId(1)).unwrap().unwrap();
    assert_eq!(
        (&*message.number, &*message.file_name),
        ("DOCM1", "one.edi")
    );
    assert_eq!(seen.lines.len(), 1);
    assert_eq!(
        store.file_of(EdiMessageId(1)).unwrap(),
        Some(("one.edi".to_owned(), bytes))
    );
    assert_eq!(store.message(EdiMessageId(9)).unwrap(), None);
}

#[test]
fn a_file_with_nothing_to_keep_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (store, vendor, _) = library(&dir);
    let response = || file(SELLER, "R1", &[("ORDRSP", "M1")]);
    let why = |store: &ElzevirStore| match refusal(receive(store, "r.edi", response())) {
        EdiRefusal::NothingToKeep(left) => left.into_iter().next().unwrap().why,
        other => panic!("{other:?}"),
    };
    assert_eq!(why(&store), WhyLeftOut::UnknownSender(SELLER.to_owned()));
    let connection = connect(
        &store,
        ConnectionDetails {
            on: false,
            ..details(vendor, SELLER)
        },
    )
    .unwrap();
    assert!(matches!(why(&store), WhyLeftOut::ConnectionOff(_)));
    store.shutdown().unwrap();
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let files: i64 = db
        .query_row("SELECT count(*) FROM edi_files", [], |row| row.get(0))
        .unwrap();
    assert_eq!((files, connection), (0, EdiConnectionId(1)));
}

#[test]
fn a_code_is_of_one_connection_and_one_with_messages_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (store, vendor, other) = library(&dir);
    let first = connect(&store, details(vendor, "LIV")).unwrap();
    assert_eq!(
        refusal(connect(&store, details(other, "liv"))),
        EdiRefusal::CodeTaken("Conexão LIV".to_owned())
    );
    assert_eq!(
        refusal(connect(&store, details(VendorId(99), "X"))),
        EdiRefusal::UnknownVendor
    );
    let change = |row_version| {
        store.change_edi(
            STAFF,
            EdiCommand::Change {
                connection: first,
                row_version,
                details: details(vendor, "LIV"),
            },
        )
    };
    change(1).unwrap();
    assert_eq!(refusal(change(1)), EdiRefusal::Stale);

    receive(&store, "r.edi", file("LIV", "R1", &[("ORDRSP", "M1")])).unwrap();
    let remove = |connection, row_version| {
        store.change_edi(
            STAFF,
            EdiCommand::Remove {
                connection,
                row_version,
            },
        )
    };
    assert_eq!(refusal(remove(first, 2)), EdiRefusal::HasMessages(1));
    let gone = Vendors::change(
        &store,
        STAFF,
        VendorCommand::Delete {
            id: vendor,
            row_version: 1,
        },
    );
    assert_eq!(
        gone.unwrap_err(),
        VendorsError::Refused(VendorChangeRefusal::HasEdi { count: 1 })
    );
    let second = connect(&store, details(other, "OUT")).unwrap();
    remove(second, 1).unwrap();
    assert_eq!(refusal(remove(second, 1)), EdiRefusal::UnknownConnection);
    assert_eq!(store.connections().unwrap().len(), 1);
}

#[test]
fn the_codes_of_the_library_are_saved_as_one_list() {
    let dir = tempfile::tempdir().unwrap();
    let (store, ..) = library(&dir);
    let own = |branch: Option<i64>, code: &str| OwnCode {
        branch: branch.map(BranchId),
        code: code.to_owned(),
        given_by: "14".to_owned(),
    };
    let save = |codes: Vec<OwnCode>, read: &[OwnCode]| {
        let read = own_codes_mark(read);
        store.change_edi(STAFF, EdiCommand::SetOwnCodes { codes, read })
    };
    let codes = vec![own(None, "LIB"), own(Some(2), "NORTE")];
    save(codes.clone(), &[]).unwrap();
    assert_eq!(store.own_codes().unwrap(), codes);
    assert_eq!(refusal(save(Vec::new(), &[])), EdiRefusal::Stale);
    assert_eq!(
        refusal(save(vec![own(Some(77), "X")], &codes)),
        EdiRefusal::UnknownBranch
    );
    // What was refused changed nothing.
    assert_eq!(store.own_codes().unwrap(), codes);
    save(vec![own(None, "norte")], &codes).unwrap();
    assert_eq!(store.own_codes().unwrap(), [own(None, "norte")]);
}

#[test]
fn a_message_waits_until_somebody_says_what_was_done_and_holds_the_module() {
    let dir = tempfile::tempdir().unwrap();
    let (store, vendor, _) = library(&dir);
    connect(&store, details(vendor, SELLER)).unwrap();
    receive(&store, "r.edi", file(SELLER, "R1", &[("ORDRSP", "M1")])).unwrap();
    let off = || {
        let command = ModuleCommand::Switch {
            module: Module::Edi,
            on: false,
            row_version: 1,
        };
        store.change_module(STAFF, command)
    };
    assert_eq!(
        off(),
        Err(ModuleError::Refused(ModuleRefusal::WaitingMessages(1)))
    );
    let stand = |row_version, standing| {
        let message = EdiMessageId(1);
        let command = EdiCommand::Stand {
            message,
            row_version,
            standing,
        };
        store.change_edi(STAFF, command)
    };
    let aside = Standing::SetAside("digitada à mão".to_owned());
    stand(1, aside.clone()).unwrap();
    assert_eq!(refusal(stand(1, Standing::Done)), EdiRefusal::Stale);
    let page = store.messages("set_aside", 0).unwrap();
    assert_eq!(page.rows.first().unwrap().standing, aside);
    stand(2, Standing::Waiting).unwrap();
    assert_eq!(refusal(stand(3, Standing::Waiting)), EdiRefusal::StandsSo);
    stand(3, Standing::Done).unwrap();
    assert_eq!(store.messages("waiting", 0).unwrap().total, 0);
    off().unwrap();
}

#[test]
fn who_has_no_permission_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (store, vendor, _) = library(&dir);
    // Who reads the messages does not keep the connections.
    let reader = StaffId(2);
    let command = EdiCommand::Connect(details(vendor, SELLER));
    assert_eq!(store.change_edi(reader, command), Err(EdiError::Denied));
    assert!(store.connections().unwrap().is_empty());
}
