// SPDX-License-Identifier: GPL-3.0-or-later
//! Partners asked by e-mail, one or several at once, against whom Koha asks
//! (docs/specs/circulation/interlibrary-loan.md, section 8).

use std::cell::RefCell;

use elzevir_app::interlibrary::partner_mail::{
    AskMail, AskMessage, AskedByMail, NotMailed, PartnerMail, ask_by_mail,
};
use elzevir_app::notices::MailNowError;
use elzevir_app::serial_claims::Recipient;
use elzevir_domain::notice_text::NoticeText;

use super::*;

const ORACLE: &str =
    include_str!("../../../elzevir-domain/tests/data/koha-interlibrary-partner-mail-oracle.tsv");

/// The rows with no address of the branch only for requests, which is not here yet, and no
/// partner without an e-mail, which cannot be chosen (item 74).
const ASK_ROWS: usize = 24;

const FIRST_MAIL: &str = "parceira-a@example.org";
const SECOND_MAIL: &str = "parceira-b@example.org";

/// A mail server that keeps what it is given, and takes nothing for one address.
#[derive(Default)]
struct Post {
    down_for: &'static str,
    went: std::sync::Mutex<Vec<AskMessage>>,
}

impl AskMail for Post {
    fn send_ask(&self, message: &AskMessage) -> Result<(), MailNowError> {
        if message.to.email == self.down_for {
            return Err(MailNowError("refused".to_owned()));
        }
        self.went.lock().unwrap().push(message.clone());
        Ok(())
    }
}

impl Library {
    /// The two partners supply loans, and have an e-mail.
    fn with_mails(self) -> Self {
        self.sql(&format!(
            "UPDATE partner_libraries SET email = '{FIRST_MAIL}' WHERE id = {};
             UPDATE partner_libraries SET email = '{SECOND_MAIL}' WHERE id = {}",
            self.first.0, self.second.0
        ));
        self
    }

    fn mail(&self, request: RequestId) -> PartnerMail {
        self.store
            .partner_mail(self.desk, request)
            .unwrap()
            .unwrap()
    }

    /// Asks `partners` as the page does: all of them, or none when one cannot be.
    fn mails(
        &self,
        request: RequestId,
        partners: &[PartnerId],
        post: &Post,
    ) -> Result<AskedByMail, RequestRefusal> {
        let mail = self.mail(request);
        let messages: Vec<_> = mail
            .chosen(partners)?
            .into_iter()
            .map(|one| {
                let to = Recipient {
                    name: one.name.clone(),
                    email: one.email.clone(),
                };
                let text = NoticeText {
                    subject: "s".to_owned(),
                    body: "b".to_owned(),
                };
                let reply_to = mail.reply_to.clone();
                (one.id, AskMessage { to, reply_to, text })
            })
            .collect();
        let who = (self.desk, request, TODAY);
        Ok(ask_by_mail((&self.store, post), who, &messages))
    }
}

fn given(cell: &str) -> &str {
    if cell == "-" { "" } else { cell }
}

fn accepts(partner: Option<PartnerId>) -> Act {
    Act::PartnerAccepts {
        reference: String::new(),
        partner,
    }
}

fn cannot(partner: Option<PartnerId>) -> Act {
    Act::PartnerRefuses {
        partner,
        reason: why("Emprestado"),
    }
}

#[test]
fn the_partners_koha_asks_are_asked_and_answer_at_the_same_address() {
    let library = library().with_mails();
    let mut rows = 0;
    for line in ORACLE.lines().filter(|line| line.starts_with("ask\t")) {
        let cells: Vec<&str> = line.split('\t').collect();
        let [
            _,
            partners,
            branch,
            admin,
            only,
            general,
            to,
            _,
            reply,
            state,
            error,
        ] = cells.as_slice()
        else {
            panic!("{line}")
        };
        if *only != "-" || partners.contains('N') {
            continue;
        }
        rows += 1;
        library.library_wants("", given(general), given(branch));
        let chosen: &[PartnerId] = match *partners {
            "nobody" => &[],
            "A" => &[library.first],
            "A,B" => &[library.first, library.second],
            other => panic!("{other}"),
        };
        let request = library.loan("Livro pedido");
        let post = Post::default();
        let done = library.mails(request, chosen, &post);
        if *error == "NoTargetEmail" {
            assert_eq!(done, Err(RequestRefusal::NobodyChosen), "{line}");
            assert_eq!(library.read(request).row.state, RequestState::Approved);
            continue;
        }
        let done = done.unwrap();
        assert_eq!(done.asked.len(), chosen.len(), "{line}");
        assert_eq!(library.read(request).row.state, RequestState::Sent);
        if *error == "NoLibraryEmail" {
            // The library's sender is always there (item 74).
            continue;
        }
        assert_eq!(*state, "GENREQ");
        let went = post.went.into_inner().unwrap();
        let addresses: Vec<&str> = went.iter().map(|one| one.to.email.as_str()).collect();
        assert_eq!(addresses.join(","), *to, "{line}");
        for one in &went {
            // With nothing of the branch's, the reply address of the notices is that of who
            // keeps the system.
            assert_eq!(one.reply_to.as_deref().unwrap_or(admin), *reply, "{line}");
        }
    }
    assert_eq!(rows, ASK_ROWS);
}

#[test]
fn what_went_is_kept_and_what_did_not_is_named() {
    let library = library().with_mails();
    let request = library.loan("O livro que falta");
    let (first, second) = (library.first, library.second);
    let post = Post {
        down_for: SECOND_MAIL,
        ..Post::default()
    };
    let done = library.mails(request, &[second, first], &post).unwrap();
    assert_eq!(
        done,
        AskedByMail {
            asked: vec!["Primeira".to_owned()],
            not_sent: vec!["Segunda".to_owned()],
            ..AskedByMail::default()
        }
    );
    let kept = library.read(request);
    let asked: Vec<_> = (kept.asks.iter())
        .map(|ask| (ask.id, ask.mailed_to.as_str(), ask.answer))
        .collect();
    assert_eq!(asked, [(first, FIRST_MAIL, None)]);
    assert!(library.log().contains("\"by_mail\":true"));

    // The one that waits is not asked again, and one refused stops the other.
    let mail = library.mail(request);
    let why_not: Vec<_> = mail.suppliers.iter().map(|one| one.not_mailed).collect();
    assert_eq!(why_not, [Some(NotMailed::StillWaits), None]);
    let post = Post::default();
    let refused = library.mails(request, &[first, second], &post);
    assert_eq!(refused, Err(RequestRefusal::StillWaits(why("Primeira"))));
    assert!(post.went.into_inner().unwrap().is_empty());

    library.sql("UPDATE partner_libraries SET email = ''");
    let refused = library.mails(request, &[second], &Post::default());
    assert_eq!(refused, Err(RequestRefusal::NoPartnerMail(why("Segunda"))));
    let refused = library.mails(request, &[PartnerId(99)], &Post::default());
    assert_eq!(refused, Err(RequestRefusal::UnknownPartner));
}

#[test]
fn a_request_given_up_while_the_mail_goes_is_not_kept_nor_asked_further() {
    /// Gives the request up as soon as the first message goes.
    struct Meanwhile<'a>(&'a Library, RequestId, RefCell<usize>);
    // The test sends from one thread only.
    struct OneThread<'a>(std::sync::Mutex<Meanwhile<'a>>);
    impl AskMail for OneThread<'_> {
        fn send_ask(&self, _: &AskMessage) -> Result<(), MailNowError> {
            let Meanwhile(library, request, sent) = &*self.0.lock().unwrap();
            *sent.borrow_mut() += 1;
            let reason = why("Desistiu");
            library.act(*request, Act::Cancel { reason }).unwrap();
            Ok(())
        }
    }
    let library = library().with_mails();
    let request = library.loan("O livro que falta");
    let messages = [library.first, library.second].map(|partner| {
        let message = AskMessage {
            to: Recipient {
                name: partner.0.to_string(),
                email: FIRST_MAIL.to_owned(),
            },
            reply_to: None,
            text: NoticeText {
                subject: "s".to_owned(),
                body: "b".to_owned(),
            },
        };
        (partner, message)
    });
    let post = OneThread(std::sync::Mutex::new(Meanwhile(
        &library,
        request,
        RefCell::new(0),
    )));
    let who = (library.desk, request, TODAY);
    let done = ask_by_mail((&library.store, &post), who, &messages);
    assert_eq!(done.not_kept, [library.first.0.to_string()]);
    assert_eq!(done.not_tried, [library.second.0.to_string()]);
    assert_eq!(*post.0.lock().unwrap().2.borrow(), 1);
    assert!(library.read(request).asks.is_empty());
}

#[test]
fn each_answer_is_of_one_of_those_asked() {
    let library = library().with_mails();
    let (first, second) = (library.first, library.second);
    let request = library.loan("O livro que falta");
    library
        .mails(request, &[first, second], &Post::default())
        .unwrap();
    for act in [accepts(None), cannot(None)] {
        assert_eq!(library.act(request, act), Err(RequestRefusal::WhichPartner));
    }
    let refused = library.act(request, accepts(Some(PartnerId(99))));
    assert_eq!(refused, Err(RequestRefusal::NotAsked));

    // One cannot: the other is still awaited. It promises, and the request is with it.
    assert_eq!(
        library.act(request, cannot(Some(second))),
        Ok(RequestState::Sent)
    );
    assert_eq!(
        library.read(request).row.partner.as_deref(),
        Some("Primeira")
    );
    library.act(request, asking(second)).unwrap();
    assert_eq!(
        library.act(request, accepts(Some(first))),
        Ok(RequestState::Promised)
    );
    let kept = library.read(request);
    assert_eq!(kept.row.partner.as_deref(), Some("Primeira"));
    assert!(kept.waits_for(second));

    // What the other says changes nothing; when the first cannot after all, nobody is left.
    assert_eq!(
        library.act(request, cannot(Some(second))),
        Ok(RequestState::Promised)
    );
    assert_eq!(
        library.act(request, cannot(None)),
        Ok(RequestState::Approved)
    );
    assert_eq!(library.read(request).row.partner, None);
}

#[test]
fn a_promise_taken_back_leaves_the_others_that_were_asked() {
    let library = library().with_mails();
    let (first, second) = (library.first, library.second);
    let request = library.loan("O livro que falta");
    library
        .mails(request, &[first, second], &Post::default())
        .unwrap();
    library.act(request, accepts(Some(second))).unwrap();
    assert_eq!(library.act(request, cannot(None)), Ok(RequestState::Sent));
    assert_eq!(
        library.read(request).row.partner.as_deref(),
        Some("Primeira")
    );

    // It ends: nobody is awaited any more, and taken up again both may be asked anew.
    library
        .act(
            request,
            Act::Cancel {
                reason: why("Desistiu"),
            },
        )
        .unwrap();
    let kept = library.read(request);
    assert_eq!(kept.waiting().count(), 0);
    let ended = kept.asks.iter().find(|ask| ask.id == first).unwrap();
    assert_eq!(
        (ended.answer, ended.reason.as_str()),
        (Some((TODAY, false)), "")
    );
    library.act(request, Act::Reopen).unwrap();
    let done = library
        .mails(request, &[first, second], &Post::default())
        .unwrap();
    assert_eq!(done.asked.len(), 2);
}

#[test]
fn the_text_of_the_branch_goes_before_that_of_the_library() {
    let library = library().with_mails();
    let request = library.loan("O livro que falta");
    assert_eq!(library.mail(request).text, None);
    library
        .sql("INSERT INTO notice_texts (kind, subject, body) VALUES ('ILL_PARTNER_REQ', 'a', 'b')");
    let subject = |library: &Library| library.mail(request).text.unwrap().subject;
    assert_eq!(subject(&library), "a");
    library.sql(&format!(
        "INSERT INTO branch_notice_texts (branch_id, language, kind, subject, body)
         VALUES ({}, '', 'ILL_PARTNER_REQ', 'c', 'd')",
        library.central.0
    ));
    assert_eq!(subject(&library), "c");
}
