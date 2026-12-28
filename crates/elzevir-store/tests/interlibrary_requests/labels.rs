// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own names for where a request is
//! (docs/specs/circulation/interlibrary-loan.md, section 12).

use elzevir_app::interlibrary::own::{OwnCommand, OwnRequests as _};
use elzevir_domain::interlibrary_labels::{Label, labels};

use super::*;

const ORACLE: &str =
    include_str!("../../../elzevir-domain/tests/data/koha-interlibrary-labels-oracle.tsv");

const LIST: &str = "At the binder | Being prepared\nWaits for the head";

impl Library {
    fn names_are(&self, list: &str) {
        self.sql(&format!(
            "INSERT INTO opac_account_settings (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
             UPDATE opac_account_settings SET status_names = '{list}';"
        ));
    }

    fn call(&self, request: RequestId, name: &str) -> Result<RequestId, RequestRefusal> {
        self.send(RequestCommand::Name {
            request,
            row_version: self.read(request).row_version,
            name: name.to_owned(),
        })
    }

    fn name_of(&self, request: RequestId) -> String {
        self.read(request).row.label.name
    }

    /// What Ana reads of her requests.
    fn ana_reads(&self) -> Vec<String> {
        let own = self.store.own_requests(self.ana).unwrap();
        own.into_iter().map(|one| one.label).collect()
    }
}

/// A request to the first partner with the first name.
fn named(library: &Library) -> RequestId {
    library.names_are(LIST);
    let request = library.loan("Um livro");
    let ask = Act::Ask {
        partner: library.first,
        reference: String::new(),
        by_mail: false,
        system_number: String::new(),
    };
    library.act(request, ask).unwrap();
    library.call(request, " At the binder ").unwrap();
    assert_eq!(library.name_of(request), "At the binder");
    request
}

#[test]
fn a_name_leaves_when_it_leaves_in_koha() {
    let mut seen = 0;
    for line in ORACLE.lines().filter(|line| line.starts_with("after\t")) {
        let [_, _, done, stays] = *line.split('\t').collect::<Vec<_>>() else {
            panic!("{line}")
        };
        seen += 1;
        let library = library();
        let request = named(&library);
        let again = Act::Ask {
            partner: library.second,
            reference: String::new(),
            by_mail: false,
            system_number: String::new(),
        };
        let expected = match done {
            "another status, saved again" => {
                let promised = Act::PartnerAccepts {
                    reference: String::new(),
                    partner: None,
                };
                library.act(request, promised).unwrap();
                "no"
            }
            // Koha changes it and does not save that: here a step always takes it off.
            "another status" => {
                let why = "Too late".to_owned();
                library.act(request, Act::Cancel { reason: why }).unwrap();
                assert_eq!(stays, "yes");
                assert_eq!(library.name_of(request), "");
                continue;
            }
            "the same status, saved again" => {
                assert_eq!(library.act(request, again), Ok(RequestState::Sent));
                "no"
            }
            "the patron gives up" => {
                let command = OwnCommand::GiveUp {
                    patron: Some(library.ana),
                    request,
                    on: TODAY,
                    at: None,
                };
                library.store.write_own(command).unwrap();
                "no"
            }
            "a note is written" => {
                let command = RequestCommand::Comment {
                    request,
                    text: "nota".to_owned(),
                    on: TODAY,
                };
                library.send(command).unwrap();
                "yes"
            }
            "the name is taken off" => {
                library.call(request, "").unwrap();
                "no"
            }
            // Here it stays as it was said, until the next step (item 97).
            "the name leaves the list" => {
                library.names_are("");
                assert_eq!(library.name_of(request), "At the binder");
                assert_eq!(library.read(request).names, Vec::<String>::new());
                continue;
            }
            other => panic!("{other} was not expected"),
        };
        assert_eq!(expected, stays, "{line}");
        assert_eq!(
            !library.name_of(request).is_empty(),
            stays == "yes",
            "{line}"
        );
    }
    assert_eq!(seen, 8);
}

#[test]
fn the_staff_and_the_patron_read_what_they_read_in_koha() {
    let mut seen = 0;
    for line in ORACLE.lines().filter(|line| line.starts_with("read\t")) {
        let [_, name, public, staff, patron] = *line.split('\t').collect::<Vec<_>>() else {
            panic!("{line}")
        };
        // One without a name is its code: the switch writes it so (item 100).
        let written = Label {
            name: name.replace('-', "the code"),
            public: public.trim_matches('-').to_owned(),
        };
        let read = labels(&written.line()).pop().unwrap();
        assert_eq!(read.name, staff, "{line}");
        // The code is not for the patron (item 98).
        assert_eq!(read.public, patron.replace("the code", ""), "{line}");
        seen += 1;
    }
    assert_eq!(seen, 4);
}

#[test]
fn a_name_is_one_of_the_library_and_is_found_in_the_queue() {
    let library = library();
    let request = named(&library);
    let other = library.loan("Outro livro");
    assert_eq!(library.found("at the BINDER"), [request]);
    assert_eq!(library.ana_reads(), ["", "Being prepared"]);
    assert_eq!(
        library.call(other, "Lost"),
        Err(RequestRefusal::UnknownName("Lost".to_owned()))
    );
    library.call(other, "Waits for the head").unwrap();
    assert_eq!(library.ana_reads(), ["", "Being prepared"]);
    let stale = library.send(RequestCommand::Name {
        request,
        row_version: 1,
        name: String::new(),
    });
    assert_eq!(stale, Err(RequestRefusal::Stale));
    // It may be named once it ended, too.
    let reason = "Não serve mais".to_owned();
    library.act(other, Act::Cancel { reason }).unwrap();
    library.call(other, "At the binder").unwrap();
    assert_eq!(library.name_of(other), "At the binder");
}
