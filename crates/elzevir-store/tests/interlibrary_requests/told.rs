// SPDX-License-Identifier: GPL-3.0-or-later
//! What the partners can be told by their systems, by where the request is
//! (docs/specs/circulation/interlibrary-loan.md, section 17).

use elzevir_app::interlibrary::partner_answers::{News, NotKept, PartnerSays, Said};
use elzevir_app::interlibrary::partner_told::{ToTell, Told, to_tell, told_with};

use super::answers::says;
use super::*;

/// The time asked, and what is told.
fn each(all: &[ToTell]) -> Vec<(i64, Told)> {
    all.iter().map(|one| (one.position, one.what)).collect()
}

impl Library {
    fn can(&self, request: RequestId) -> Vec<(i64, Told)> {
        each(&to_tell(&self.read(request)))
    }

    fn with(&self, request: RequestId, step: Step) -> Vec<(i64, Told)> {
        each(&told_with(&self.read(request), step))
    }

    fn told(
        &self,
        request: RequestId,
        (position, partner): (i64, PartnerId),
        what: Told,
    ) -> Result<RequestId, RequestRefusal> {
        self.send(RequestCommand::TellPartner {
            request,
            position,
            partner,
            what,
            on: TODAY,
        })
    }

    fn cancelled(&self, request: RequestId) {
        let reason = "Não precisa mais".to_owned();
        self.act(request, Act::Cancel { reason }).unwrap();
    }
}

#[test]
fn a_book_is_followed_from_the_question_to_the_way_back() {
    let library = library();
    library.lending();
    let request = library.loan("O livro que vai e volta");
    // One asked by hand has no system to be told by.
    library.act(request, asking(library.second)).unwrap();
    library.asked(request, library.first, "1-a");
    assert_eq!(library.can(request), [(2, Told::WhereIsIt)]);
    library
        .told(request, (2, library.first), Told::WhereIsIt)
        .unwrap();
    assert_eq!(library.can(request), [(2, Told::WhereIsIt)], "asked again");

    let will = PartnerSays {
        reference: "K-7".to_owned(),
        ..says("1-a", "10:00", News::WillSend)
    };
    library.hears(will).unwrap();
    assert_eq!(library.with(request, Step::Receive), [(2, Told::Arrived)]);
    library
        .act(request, library.arrival("PIB-T1", None))
        .unwrap();
    let kept = to_tell(&library.read(request));
    let one = kept.first().unwrap();
    assert_eq!(
        (one.number.as_str(), one.reference.as_str()),
        ("1-a", "K-7")
    );
    assert_eq!(one.what, Told::Arrived);
    library
        .told(request, (2, library.first), Told::Arrived)
        .unwrap();
    assert!(library.can(request).is_empty(), "told once");
    assert_eq!(library.with(request, Step::SendBack), [(2, Told::SentBack)]);
    assert!(library.with(request, Step::Cancel).is_empty());

    library.act(request, Act::SendBack).unwrap();
    library
        .told(request, (2, library.first), Told::SentBack)
        .unwrap();
    assert!(library.can(request).is_empty());
    let read = library.read(request);
    let said: Vec<_> = read.messages.iter().map(|one| one.said).collect();
    assert_eq!(
        said,
        [
            Said::Us(Told::SentBack),
            Said::Us(Told::Arrived),
            Said::Partner(News::WillSend),
            Said::Us(Told::WhereIsIt),
        ]
    );
    // What the staff said is no news to them.
    assert!(
        read.messages
            .iter()
            .all(|one| one.seen == matches!(one.said, Said::Us(_)))
    );
}

#[test]
fn those_left_out_are_told_that_it_is_no_longer_needed() {
    let library = library();
    let request = library.loan("O livro pedido a duas");
    library.asked(request, library.first, "1-a");
    library.asked(request, library.second, "1-b");
    library.hears(says("1-a", "10:00", News::WillSend)).unwrap();
    assert_eq!(
        library.can(request),
        [(1, Told::WhereIsIt), (2, Told::NoLonger)]
    );
    let both = [(1, Told::Arrived), (2, Told::NoLonger)];
    assert_eq!(library.with(request, Step::Receive), both);
    library
        .told(request, (2, library.second), Told::NoLonger)
        .unwrap();
    assert_eq!(library.can(request), [(1, Told::WhereIsIt)]);

    // One that does not agree goes on with it; one that cannot is told nothing.
    library
        .hears(says("1-b", "11:00", News::CancelRefused))
        .unwrap();
    assert_eq!(library.can(request), [(1, Told::WhereIsIt)]);
    library.hears(says("1-a", "12:00", News::Cannot)).unwrap();
    assert_eq!(library.state(request), RequestState::Sent);
    assert_eq!(library.can(request), [(2, Told::WhereIsIt)]);
}

#[test]
fn one_given_up_is_told_and_one_taken_up_again_is_another_time() {
    let library = library();
    library.lending();
    let request = library.loan("O livro de que desistiram");
    library.asked(request, library.first, "1-a");
    assert_eq!(library.with(request, Step::Cancel), [(1, Told::NoLonger)]);
    library.cancelled(request);
    assert_eq!(library.can(request), [(1, Told::NoLonger)]);
    library
        .told(request, (1, library.first), Told::NoLonger)
        .unwrap();
    assert!(library.can(request).is_empty());

    library.act(request, Act::Reopen).unwrap();
    library.asked(request, library.first, "1-b");
    assert_eq!(library.can(request), [(2, Told::WhereIsIt)]);
    // With the book here, only a person knows whether it goes back.
    library
        .act(request, library.arrival("PIB-T2", None))
        .unwrap();
    assert!(library.with(request, Step::Cancel).is_empty());
    library.cancelled(request);
    assert_eq!(library.can(request), [(2, Told::SentBack)]);
    // One that said that it ended there is told nothing.
    library
        .hears(says("1-b", "10:00", News::Completed))
        .unwrap();
    assert!(library.can(request).is_empty());
}

#[test]
fn only_one_asked_by_its_system_is_kept_as_told() {
    let library = library();
    let request = library.loan("O livro pedido por telefone");
    library.act(request, asking(library.first)).unwrap();
    library.asked(request, library.second, "1-b");
    let before = library.logged();
    for (position, partner) in [(1, library.first), (2, library.first), (3, library.second)] {
        let refused = library.told(request, (position, partner), Told::WhereIsIt);
        assert_eq!(refused, Err(RequestRefusal::NotAsked));
    }
    assert_eq!(library.logged(), before);
    assert!(library.read(request).messages.is_empty());
    assert_eq!(
        library.hears(says("9-z", "10:00", News::Lent)),
        Err(NotKept::Unknown)
    );
}
