// SPDX-License-Identifier: GPL-3.0-or-later
//! What is told of a request, to the patron and to the library, against what Koha queues
//! (docs/specs/circulation/interlibrary-loan.md, section 7).

use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::interlibrary::own::{OwnCommand, OwnRequests as _};
use elzevir_app::notice_center::ResendRefusal;
use elzevir_app::notices::{
    NoticeAbout, NoticeFailure, NoticeId, NoticeOutcome, NoticeQueue as _, PendingNotice,
    RequestAbout,
};
use elzevir_app::registries::RegistryChange;
use elzevir_domain::interlibrary_notices::{Reach, RequestNotice};

use super::arrivals::at;
use super::*;

const ORACLE: &str =
    include_str!("../../../elzevir-domain/tests/data/koha-interlibrary-notices-oracle.tsv");

/// The rows of the oracle for the messages to the patron.
const PATRON_ROWS: usize = 24;

/// Those to the library.
const STAFF_ROWS: usize = 64;

pub(super) const MAIL: &str = "leitora@example.org";
const PHONE: &str = "5511900000000";

impl Library {
    pub(super) fn sql(&self, sql: &str) {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }

    /// Ana's addresses, and by which ways she wants the message.
    pub(super) fn ana_has(&self, email: &str, phone: &str, wants: &str) {
        let ana = self.ana.0;
        self.sql(&format!(
            "UPDATE patrons SET email = nullif('{email}', ''), mobile_number = nullif('{phone}', '')
             WHERE id = {ana};
             DELETE FROM due_notice_preferences WHERE patron_id = {ana} AND kind = 'REQUEST';"
        ));
        let (by_mail, by_phone) = (wants.contains("email"), wants.contains("sms"));
        if by_mail || by_phone {
            self.sql(&format!(
                "INSERT INTO due_notice_preferences (patron_id, kind, digest, email, sms)
                 VALUES ({ana}, 'REQUEST', 0, {by_mail}, {by_phone})"
            ));
        }
    }

    /// What the library asks to be told of, and where.
    pub(super) fn library_wants(&self, mails: &str, general: &str, of_branch: &str) {
        self.sql(&format!(
            "INSERT INTO opac_account_settings (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
             UPDATE opac_account_settings
             SET request_mails = '{mails}', request_mail_address = nullif('{general}', '');
             UPDATE branches SET email = nullif('{of_branch}', '') WHERE id = {};",
            self.central.0
        ));
    }

    /// The address of the central branch only for requests (item 99).
    pub(super) fn branch_has(&self, email: &str) {
        let command = WriteCommand::Catalog(CatalogCommand::ChangeRegistry(
            RegistryChange::RequestsMail {
                branch: self.central,
                email: Some(email.to_owned()).filter(|email| !email.is_empty()),
            },
        ));
        submit(&self.store, command);
    }

    fn waiting(&self) -> Vec<PendingNotice> {
        let mut all = self.store.pending_emails(50).unwrap();
        all.extend(self.store.pending_mobiles(50).unwrap());
        all
    }

    fn abouts(&self) -> Vec<RequestAbout> {
        self.waiting()
            .into_iter()
            .map(|notice| match notice.about {
                NoticeAbout::Request(about) => about,
                other => panic!("{other:?}"),
            })
            .collect()
    }

    /// Takes a step and tells the patron.
    fn act_and_tell(&self, request: RequestId, act: Act) {
        self.send(RequestCommand::Act {
            request,
            row_version: self.read(request).row_version,
            act,
            on: TODAY,
            tell: Some(at(0)),
        })
        .unwrap();
    }

    fn writes_to_ana(&self, request: RequestId, text: &str) -> Result<RequestId, RequestRefusal> {
        self.send(RequestCommand::Tell {
            request,
            text: text.to_owned(),
            at: at(0),
        })
    }

    fn says(&self, request: RequestId, note: &str) {
        let command = OwnCommand::Say {
            patron: Some(self.ana),
            request,
            note: note.to_owned(),
            at: Some(at(0)),
        };
        assert!(self.store.write_own(command).is_ok());
    }

    fn gave_up(&self, request: RequestId) {
        let command = OwnCommand::GiveUp {
            patron: Some(self.ana),
            request,
            on: TODAY,
            at: Some(at(0)),
        };
        assert!(self.store.write_own(command).is_ok());
    }

    fn marks(&self, notice: NoticeId, outcome: NoticeOutcome) {
        let command = CirculationCommand::MarkNotice {
            notice,
            outcome,
            at: at(0),
        };
        submit(&self.store, WriteCommand::Circulation(command));
    }

    fn sends_again(&self, notice: NoticeId) -> Result<(), String> {
        let command = CirculationCommand::ResendNotice { notice };
        let receipt = self.store.submit(WriteCommand::Circulation(command));
        receipt
            .unwrap()
            .wait()
            .map(drop)
            .map_err(|error| error.to_string())
    }
}

/// The step here that sends each of Koha's letters to the patron.
fn send_letter(library: &Library, letter: &str, request: RequestId) {
    match letter {
        "ILL_PICKUP_READY" => {
            library.act(request, asking(library.first)).unwrap();
            let arrival = library.arrival(&format!("ILL-{}", request.0), None);
            library.act_and_tell(request, arrival);
        }
        "ILL_REQUEST_UNAVAIL" => {
            let reason = why("Ninguém tem");
            library.act_and_tell(request, Act::Cancel { reason });
        }
        // Koha says nothing; here it is refused, and says why.
        "ILL_REQUEST_UPDATE" => drop(library.writes_to_ana(request, "Vem na terça")),
        other => panic!("{other}"),
    }
}

#[test]
fn the_patron_is_told_by_the_ways_koha_uses() {
    let library = library();
    library.lending();
    let mut seen = 0;
    for line in ORACLE.lines().filter(|line| line.starts_with("patron\t")) {
        let [_, letter, wanted, email, queued, from] = *line.split('\t').collect::<Vec<_>>() else {
            panic!("{line}")
        };
        library.sql("DELETE FROM notice_requests; DELETE FROM notices;");
        let has_mail = email == "e-mail";
        library.ana_has(if has_mail { MAIL } else { "" }, PHONE, wanted);
        let request = library.loan("Um livro");
        send_letter(&library, letter, request);
        let mut ways: Vec<_> = library
            .waiting()
            .into_iter()
            .map(|notice| {
                assert_eq!(
                    (notice.library.as_str(), from),
                    ("Central", "of the request")
                );
                match notice.to.as_deref() {
                    Some(MAIL) => "email",
                    Some(_) => "sms",
                    None => panic!("no address"),
                }
            })
            .collect();
        ways.sort_unstable();
        // Koha queues a message without an address, which then fails to go.
        let koha: Vec<_> = queued
            .split(',')
            .filter(|way| *way != "none" && (has_mail || *way != "email"))
            .collect();
        assert_eq!(ways, koha, "{line}");
        seen += 1;
    }
    assert_eq!(seen, PATRON_ROWS);
}

#[test]
fn the_library_is_told_where_koha_tells_it() {
    let library = library();
    let mut seen = 0;
    for line in ORACLE.lines().filter(|line| line.starts_with("staff\t")) {
        let [_, asked, letter, of_requests, general, of_branch, to] =
            *line.split('\t').collect::<Vec<_>>()
        else {
            panic!("{line}")
        };
        library.sql("DELETE FROM notice_requests; DELETE FROM notices;");
        let empty = |text: &str| text.trim_matches('-').to_owned();
        let asked = asked.replace("none", "").replace('|', ",");
        library.library_wants(&asked, &empty(general), &empty(of_branch));
        library.branch_has(&empty(of_requests));
        let request = library.loan("Um livro");
        if letter == "ILL_REQUEST_CANCEL" {
            library.gave_up(request);
        } else {
            library.says(request, "Pode ser a edição antiga");
        }
        let went = library.waiting().pop().and_then(|notice| notice.to);
        assert_eq!(went.as_deref().unwrap_or("nobody"), to, "{line}");
        seen += 1;
    }
    assert_eq!(seen, STAFF_ROWS);
}

#[test]
fn each_message_says_what_came_of_the_request() {
    let library = library();
    library.lending();
    library.ana_has(MAIL, "", "email");
    let request = library.loan("Um livro");
    // A step nobody is told of, and one that tells.
    library.act(request, asking(library.first)).unwrap();
    assert!(library.waiting().is_empty());
    library.writes_to_ana(request, " Vem na terça ").unwrap();
    let about = |notice, said: &str| RequestAbout {
        notice,
        number: request.0,
        title: "Um livro".to_owned(),
        author: "Fictícia, Autora".to_owned(),
        said: said.to_owned(),
        card: "100".to_owned(),
    };
    assert_eq!(
        library.abouts(),
        [about(RequestNotice::News, "Vem na terça")]
    );
    let comments = library.read(request).comments;
    assert_eq!(comments.len(), 1);
    assert!(
        comments
            .iter()
            .all(|one| one.told && one.text == "Vem na terça")
    );

    library.act_and_tell(
        request,
        Act::Cancel {
            reason: why("Ninguém tem"),
        },
    );
    let abouts = library.abouts();
    assert_eq!(
        abouts.last(),
        Some(&about(RequestNotice::Unavailable, "Ninguém tem"))
    );
}

#[test]
fn news_that_would_reach_nobody_is_refused_and_keeps_nothing() {
    let library = library();
    let request = library.loan("Um livro");
    let refused = |why| {
        assert_eq!(library.read(request).reach, Some(why));
        assert_eq!(
            library.writes_to_ana(request, "Vem na terça"),
            Err(RequestRefusal::NotReached(why))
        );
        assert!(library.read(request).comments.is_empty());
        assert_eq!(library.count("SELECT count(*) FROM notices"), 0);
    };
    library.ana_has("", "", "email,sms");
    refused(Reach::NoAddress);
    library.ana_has(MAIL, PHONE, "");
    refused(Reach::Unwanted);
    // A step goes on all the same.
    library.act_and_tell(
        request,
        Act::Cancel {
            reason: why("Ninguém tem"),
        },
    );
    assert_eq!(library.count("SELECT count(*) FROM notices"), 0);

    library.ana_has("", PHONE, "email,sms");
    assert_eq!(library.read(request).reach, Some(Reach::Reached));
    for (text, refusal) in [
        (
            "  ".to_owned(),
            RequestRefusal::Missing(RequestField::Comment),
        ),
        (
            "a".repeat(1_001),
            RequestRefusal::BadText(RequestField::Comment),
        ),
    ] {
        assert_eq!(library.writes_to_ana(request, &text), Err(refusal));
    }
}

#[test]
fn a_request_without_a_patron_tells_nobody() {
    let library = library();
    let partner = Asker::Partner(library.first);
    let request = library
        .create(
            partner,
            RequestKind::Loan,
            details("Um livro", library.central),
        )
        .unwrap();
    assert_eq!(library.read(request).reach, None);
    assert_eq!(
        library.writes_to_ana(request, "Vem na terça"),
        Err(RequestRefusal::NoPatron)
    );
    assert!(library.read(request).comments.is_empty());
}

#[test]
fn the_message_to_the_library_says_the_last_thing_once() {
    let library = library();
    library.library_wants("ILL_REQUEST_MODIFIED", "", "central@example.org");
    let request = library.loan("Um livro");
    library.says(request, "Primeiro");
    library.says(request, "Segundo");
    let said = |library: &Library| -> Vec<String> {
        library.abouts().into_iter().map(|one| one.said).collect()
    };
    assert_eq!(said(&library), ["Segundo"]);
    let first = library.waiting().pop().unwrap().id;
    library.marks(first, NoticeOutcome::Sent);
    // The same words change nothing, and tell nothing.
    library.says(request, "Segundo");
    assert!(library.waiting().is_empty());
    library.says(request, "Terceiro");
    assert_eq!(said(&library), ["Terceiro"]);
}

#[test]
fn a_message_sent_forgets_and_one_that_failed_goes_again() {
    let library = library();
    library.library_wants("ILL_REQUEST_CANCEL", "", "antigo@example.org");
    let request = library.loan("Um livro");
    library.gave_up(request);
    let told = library.waiting().pop().unwrap().id;
    let failed = NoticeOutcome::NotDelivered(NoticeFailure::NotTaken);
    library.marks(told, failed);
    // To the address of the day it goes again.
    library.library_wants("ILL_REQUEST_CANCEL", "", "novo@example.org");
    library.sends_again(told).unwrap();
    let again = library.waiting();
    let to: Vec<_> = again.iter().filter_map(|one| one.to.as_deref()).collect();
    assert_eq!(to, ["novo@example.org"]);
    library.marks(told, NoticeOutcome::Sent);
    assert_eq!(library.count("SELECT count(*) FROM notice_requests"), 0);
    let refusal = library.sends_again(told).unwrap_err();
    assert!(refusal.ends_with(&ResendRefusal::Forgotten.to_string()));
}

#[test]
fn what_was_told_is_exported_and_forgotten_with_the_patron() {
    let library = library();
    library.ana_has(MAIL, "", "email");
    let request = library.loan("Um livro");
    library
        .writes_to_ana(request, "Vem para a Leitora")
        .unwrap();
    let export = library.store.export(library.ana).unwrap().unwrap();
    assert_eq!(export["notice_requests"][0]["said"], "Vem para a Leitora");
    assert!(library.log().contains("Vem para a Leitora"));
    library
        .act(
            request,
            Act::Cancel {
                reason: why("Ninguém tem"),
            },
        )
        .unwrap();
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.ana)),
    );
    assert_eq!(library.count("SELECT count(*) FROM notice_requests"), 0);
    assert!(!library.log().contains("Vem para a Leitora"));
    assert_eq!(library.read(request).reach, None);
}
