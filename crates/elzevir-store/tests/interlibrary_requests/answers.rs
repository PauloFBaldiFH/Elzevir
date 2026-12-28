// SPDX-License-Identifier: GPL-3.0-or-later
//! What the partners say by their systems, as the store takes it
//! (docs/specs/circulation/interlibrary-loan.md, section 16).

use elzevir_app::interlibrary::partner_answers::{
    MAX_MESSAGES, News, NotKept, PartnerAnswers as _, PartnerSays, Said, WhyNot,
};

use super::*;

/// The answer to the one asked by `number`, written at `sent`.
pub(super) fn says(number: &str, sent: &str, news: News) -> PartnerSays {
    PartnerSays {
        number: number.to_owned(),
        reference: String::new(),
        sent: sent.to_owned(),
        news,
        why: None,
        note: String::new(),
        due: None,
        expected: None,
        label: String::new(),
    }
}

impl Library {
    pub(super) fn asked(&self, request: RequestId, partner: PartnerId, number: &str) {
        let ask = Act::Ask {
            partner,
            reference: String::new(),
            by_mail: false,
            system_number: number.to_owned(),
        };
        self.act(request, ask).unwrap();
    }

    pub(super) fn hears(&self, says: PartnerSays) -> Result<Option<Step>, NotKept> {
        let at = TODAY.at(10, 0, 0, 0).in_tz("America/Bahia").unwrap();
        let reason = "Não tem o livro".to_owned();
        self.store.take(says, reason, at).unwrap()
    }

    pub(super) fn state(&self, request: RequestId) -> RequestState {
        self.read(request).row.state
    }

    pub(super) fn logged(&self) -> i64 {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .query_row("SELECT count(*) FROM audit_log", [], |row| row.get(0))
            .unwrap()
    }
}

#[test]
fn an_answer_is_the_step_the_staff_would_take_and_brings_what_it_says() {
    let library = library();
    let request = library.loan("O livro que falta");
    library.asked(request, library.first, "1-a");
    let has = PartnerSays {
        reference: "K-7".to_owned(),
        ..says("1-a", "10:00", News::HasRequest)
    };
    assert_eq!(library.hears(has), Ok(None));
    assert_eq!(library.state(request), RequestState::Sent);
    assert_eq!(library.read(request).reference, "K-7");

    let lent = PartnerSays {
        due: Some(date(2027, 1, 20)),
        label: "FICTICIO-1".to_owned(),
        note: "Cuidado com a capa".to_owned(),
        ..says("1-a", "11:00", News::Lent)
    };
    assert_eq!(library.hears(lent), Ok(Some(Step::PartnerAccepts)));
    let kept = library.read(request);
    assert_eq!(kept.row.state, RequestState::Promised);
    assert_eq!(kept.asks[0].answer, Some((TODAY, true)));
    let last = &kept.messages[0];
    assert_eq!(
        (last.said, last.partner.as_str()),
        (Said::Partner(News::Lent), "Primeira")
    );
    assert_eq!(last.due, Some(date(2027, 1, 20)));
    assert_eq!(last.label, "FICTICIO-1");

    // It wants it back: a person decides what to do about it.
    let back = says("1-a", "12:00", News::WantsBack);
    assert_eq!(library.hears(back), Ok(None));
    assert_eq!(library.state(request), RequestState::Promised);

    // The book it promised cannot come after all.
    let no = PartnerSays {
        why: Some(WhyNot::NotHeld),
        ..says("1-a", "13:00", News::Cannot)
    };
    assert_eq!(library.hears(no), Ok(Some(Step::PartnerRefuses)));
    let kept = library.read(request);
    assert_eq!(kept.row.state, RequestState::Approved);
    assert_eq!(kept.asks[0].reason, "Não tem o livro");
    assert_eq!(kept.messages[0].why, Some(WhyNot::NotHeld));
    assert_eq!(kept.messages.len(), 4);
}

#[test]
fn a_wrong_number_writes_nothing_and_one_sent_again_is_not_repeated() {
    let library = library();
    let request = library.loan("O livro que falta");
    // One asked by hand has no number, and no message is of it.
    library.act(request, asking(library.second)).unwrap();
    library.asked(request, library.first, "1-a");
    let before = library.logged();
    for wrong in ["", "1", "1-b", "1-A"] {
        let wrong = says(wrong, "10:00", News::WillSend);
        assert_eq!(library.hears(wrong), Err(NotKept::Unknown));
    }
    assert_eq!(library.logged(), before);
    let yes = || says("1-a", "10:00", News::WillSend);
    assert_eq!(library.hears(yes()), Ok(Some(Step::PartnerAccepts)));
    assert_eq!(library.hears(yes()), Err(NotKept::Again));
    assert_eq!(library.logged(), before + 1);
    assert_eq!(library.read(request).messages.len(), 1);
}

#[test]
fn an_answer_of_a_partner_does_not_undo_that_of_another_or_of_the_staff() {
    let library = library();
    let request = library.loan("O livro que falta");
    library.asked(request, library.first, "1-a");
    library.asked(request, library.second, "1-b");
    let first = says("1-a", "10:00", News::WillSend);
    assert_eq!(library.hears(first), Ok(Some(Step::PartnerAccepts)));
    // The other would send it too: it is kept for a person to read.
    let second = says("1-b", "10:00", News::WillSend);
    assert_eq!(library.hears(second), Ok(None));
    assert_eq!(
        library.read(request).row.partner.as_deref(),
        Some("Primeira")
    );
    let second = says("1-b", "11:00", News::Cannot);
    assert_eq!(library.hears(second), Ok(Some(Step::PartnerRefuses)));
    assert_eq!(library.state(request), RequestState::Promised);
    // It refused already.
    let again = says("1-b", "12:00", News::Cannot);
    assert_eq!(library.hears(again), Ok(None));

    let reason = why("O leitor desistiu");
    library.act(request, Act::Cancel { reason }).unwrap();
    let late = says("1-a", "13:00", News::Cannot);
    assert_eq!(library.hears(late), Ok(None));
    assert_eq!(library.state(request), RequestState::Cancelled);
}

#[test]
fn news_wait_until_somebody_of_the_branch_says_they_saw_them() {
    let library = library();
    let (request, other) = (library.loan("O livro que falta"), library.loan("Outro"));
    library.asked(request, library.first, "1-a");
    library.asked(other, library.first, "2-a");
    let news = || {
        let query = QueueQuery {
            asked_by: library.desk,
            next: None,
            words: String::new(),
            branch: None,
            batch: None,
            news: true,
            offset: 0,
        };
        let queue = library.store.queue(&query).unwrap();
        let rows: Vec<_> = queue.rows.iter().map(|row| (row.id, row.news)).collect();
        (queue.total(None), rows)
    };
    assert_eq!(news(), (0, Vec::new()));
    let yes = |at| says("1-a", at, News::HasRequest);
    library.hears(yes("10:00")).unwrap();
    assert_eq!(news(), (1, vec![(request, true)]));
    let last = library.read(request).messages[0].id;
    // One that arrived after the page was open is not seen.
    library.hears(yes("11:00")).unwrap();
    library
        .send(RequestCommand::SeeNews { request, last })
        .unwrap();
    let kept = library.read(request).messages;
    assert_eq!((kept[0].seen, kept[1].seen), (false, true));
    let last = kept[0].id;
    library
        .send(RequestCommand::SeeNews { request, last })
        .unwrap();
    assert_eq!(news(), (0, Vec::new()));
}

#[test]
fn a_request_keeps_only_so_many() {
    let library = library();
    let request = library.loan("O livro que falta");
    library.asked(request, library.first, "1-a");
    rusqlite::Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?2)
             INSERT INTO interlibrary_messages
                 (request_id, position, partner_id, arrived_on, sent, news, note, label)
             SELECT ?1, 1, ?3, '2026-12-26', '', 'other', '', '' FROM n",
            [request.0, i64::from(MAX_MESSAGES), library.first.0],
        )
        .unwrap();
    let one = says("1-a", "10:00", News::WillSend);
    assert_eq!(library.hears(one), Err(NotKept::Full));
    assert_eq!(library.state(request), RequestState::Sent);
}

#[test]
fn the_note_of_a_partner_goes_with_the_patron_who_asked() {
    let library = library();
    let request = library.loan("O livro que falta");
    library.asked(request, library.first, "1-a");
    let noted = PartnerSays {
        note: "Para a Leitora 100".to_owned(),
        ..says("1-a", "10:00", News::HasRequest)
    };
    library.hears(noted).unwrap();
    assert!(library.log().contains("Para a Leitora 100"));
    assert!(library.store.awaits_answers().is_ok_and(|awaits| !awaits));
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.ana)),
    );
    let messages = library.read(request).messages;
    assert_eq!((messages.len(), messages[0].note.as_str()), (1, ""));
    assert!(!library.log().contains("Leitora 100"));
    // Nobody is left to receive it, so an answer moves nothing.
    let yes = says("1-a", "11:00", News::WillSend);
    assert_eq!(library.hears(yes), Ok(None));
    assert_eq!(library.state(request), RequestState::Sent);
}
