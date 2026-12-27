// SPDX-License-Identifier: GPL-3.0-or-later
//! What patrons ask for on the OPAC, and the limits of every request, against Koha
//! (docs/specs/circulation/interlibrary-loan.md, section 6).

use elzevir_app::interlibrary::own::{OwnCommand, OwnRequest, OwnRequests as _};
use elzevir_domain::interlibrary_limits::{AskBar, LimitOf, LimitReached, LimitSpan};

use super::*;

const ORACLE: &str =
    include_str!("../../../elzevir-domain/tests/data/koha-interlibrary-loan-oracle.tsv");

/// The rows of the oracle that say what a limit answers.
const LIMIT_ROWS: usize = 52;

impl Library {
    pub(super) fn run(&self, sql: &str) {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }

    pub(super) fn rule(&self, kind: &str, value: &str) {
        let (branch, category) = if kind.contains("branch") {
            (self.central.0.to_string(), "NULL".to_owned())
        } else {
            (
                "NULL".to_owned(),
                "(SELECT min(id) FROM patron_categories)".to_owned(),
            )
        };
        self.run(&format!(
            "DELETE FROM circulation_rules WHERE kind = '{kind}';
             INSERT INTO circulation_rules (kind, branch_id, category_id, value)
             VALUES ('{kind}', {branch}, {category}, '{value}');"
        ));
    }

    fn own_command(&self, command: OwnCommand) -> Result<RequestId, RequestRefusal> {
        match self.store.write_own(command) {
            Ok(done) => Ok(done),
            Err(RequestError::Refused(refusal)) => Err(refusal),
            Err(failed) => panic!("the store failed: {failed:?}"),
        }
    }

    fn asks(&self, title: &str) -> Result<RequestId, RequestRefusal> {
        let details = RequestDetails {
            note: "A Leitora tem pressa".to_owned(),
            ..details(title, self.central)
        };
        self.own_command(OwnCommand::Ask {
            patron: Some(self.ana),
            kind: RequestKind::Loan,
            details: Box::new(details),
            on: TODAY,
            terms: None,
        })
    }

    fn gives_up(&self, patron: PatronId, request: RequestId) -> Result<RequestId, RequestRefusal> {
        self.own_command(OwnCommand::GiveUp {
            patron: Some(patron),
            request,
            on: TODAY,
            at: Some(arrivals::at(0)),
        })
    }

    fn own(&self, request: RequestId) -> OwnRequest {
        let own = self.store.own_requests(self.ana).unwrap();
        own.into_iter().find(|one| one.id == request).unwrap()
    }

    fn reached(&self) -> Option<LimitReached> {
        let standing = self.store.may_ask(self.ana, TODAY).unwrap();
        standing.unwrap().reached
    }
}

/// The state here of a request with a status of Koha, whether it is over a limit, and
/// whether its cancellation was asked for.
fn state_of(status: &str) -> (RequestState, bool, bool) {
    match status {
        "NEW" => (RequestState::Asked, false, false),
        "REQ" | "GENREQ" => (RequestState::Sent, false, false),
        "REQREV" => (RequestState::Approved, false, false),
        "QUEUED" => (RequestState::Asked, true, false),
        "CANCREQ" => (RequestState::Sent, false, true),
        "CHK" | "RET" => (RequestState::Received, false, false),
        "COMP" => (RequestState::SentBack, false, false),
        other => panic!("no state for {other}"),
    }
}

#[test]
fn the_limits_answer_as_koha() {
    let library = library();
    let mut seen = 0;
    for line in ORACLE.lines().filter(|line| line.starts_with("limit\t")) {
        let [_, scope, method, limit, status, placed, allowed] =
            *line.split('\t').collect::<Vec<_>>()
        else {
            panic!("{line}")
        };
        library.run("DELETE FROM interlibrary_requests; DELETE FROM circulation_rules;");
        if status != "-" {
            let request = library.loan("Um livro");
            let (state, over, given_up) = state_of(status);
            let day = if placed == "this year" {
                "2026-01-01"
            } else {
                "2025-12-31"
            };
            library.run(&format!(
                "UPDATE interlibrary_requests
                 SET state = '{}', over_limit = {over}, asked_on = '{day}',
                     cancel_asked_on = iif({given_up}, '{TODAY}', NULL)
                 WHERE id = {}",
                state.as_str(),
                request.0,
            ));
        }
        let of = if scope == "branch" {
            "branch"
        } else {
            "patron"
        };
        let span = if method == "annual" { "year" } else { "open" };
        library.rule(&format!("interlibrary_{of}_{span}"), limit);
        assert_eq!(library.reached().is_none(), allowed == "yes", "{line}");
        seen += 1;
    }
    assert_eq!(seen, LIMIT_ROWS);
}

#[test]
fn a_patron_asks_and_one_over_the_limit_waits_or_is_refused() {
    let library = library();
    library.rule("interlibrary_patron_open", "1");
    let first = library.asks("O primeiro").unwrap();
    let kept = library.read(first);
    assert_eq!(kept.row.state, RequestState::Asked);
    assert!(kept.row.portal.asked && !kept.row.portal.over_limit);
    assert_eq!(kept.patron_note, "A Leitora tem pressa");
    assert_eq!(kept.details.note, "");

    let second = library.asks("O segundo").unwrap();
    assert!(library.read(second).row.portal.over_limit);
    assert!(library.own(second).over_limit);
    // The exception is made by who approves it, and then it counts as any other.
    assert_eq!(
        library.act(second, Act::Approve),
        Ok(RequestState::Approved)
    );
    assert!(!library.read(second).row.portal.over_limit);

    let over = RequestRefusal::OverLimit(LimitReached {
        of: LimitOf::Patron,
        span: LimitSpan::Open,
        limit: 1,
    });
    library.run(
        "INSERT INTO opac_account_settings (id, over_limit_waits) VALUES (1, 0)
         ON CONFLICT (id) DO UPDATE SET over_limit_waits = 0",
    );
    assert_eq!(library.asks("O terceiro"), Err(over.clone()));

    // The staff is told, and may go on.
    let ask = |past_limit| {
        library.send(RequestCommand::Create {
            asker: Asker::Patron(Some(library.ana)),
            kind: RequestKind::Loan,
            details: details("O terceiro", library.central),
            on: TODAY,
            past_limit,
            terms: None,
        })
    };
    assert_eq!(ask(false), Err(over));
    ask(true).unwrap();
}

#[test]
fn approved_at_once_only_within_the_limit() {
    let library = library();
    library.run(
        "INSERT INTO opac_account_settings (id, approved_at_once) VALUES (1, 1)
         ON CONFLICT (id) DO UPDATE SET approved_at_once = 1",
    );
    library.rule("interlibrary_branch_year", "1");
    let first = library.asks("O primeiro").unwrap();
    assert_eq!(library.read(first).row.state, RequestState::Approved);
    let second = library.asks("O segundo").unwrap();
    assert_eq!(library.read(second).row.state, RequestState::Asked);
}

#[test]
fn who_may_not_ask_is_told_why() {
    let library = library();
    library.rule("interlibrary_requests", "0");
    assert_eq!(
        library.asks("Um livro"),
        Err(RequestRefusal::MayNotAsk(AskBar::Category))
    );
    library.rule("interlibrary_requests", "1");
    // Who is no longer enrolled asks until the library closes it.
    library.run("UPDATE patrons SET expires = '2026-12-25'");
    library.asks("Um livro").unwrap();
    library.run(
        "INSERT INTO circulation_settings (id, expired_patron_may_not) VALUES (1, 'ill_request')
         ON CONFLICT (id) DO UPDATE SET expired_patron_may_not = 'ill_request'",
    );
    let ended = AskBar::Expired(date(2026, 12, 25));
    assert_eq!(
        library.asks("Outro livro"),
        Err(RequestRefusal::MayNotAsk(ended))
    );
    let standing = library.store.may_ask(library.ana, TODAY).unwrap();
    assert_eq!(standing.unwrap().bar, Some(ended));
    // The staff ask for them all the same.
    library.loan("Outro livro");
}

#[test]
fn giving_up_ends_what_no_partner_was_asked_for_and_marks_the_rest() {
    let library = library();
    let first = library.asks("O primeiro").unwrap();
    // One of somebody else is not there.
    assert_eq!(
        library.gives_up(library.bia, first),
        Err(RequestRefusal::Unknown)
    );
    library.gives_up(library.ana, first).unwrap();
    let own = library.own(first);
    assert_eq!(own.state, RequestState::Cancelled);
    assert_eq!(own.given_up_on, Some(TODAY));
    assert!(library.gives_up(library.ana, first).is_err());

    let second = library.asks("O segundo").unwrap();
    library.act(second, Act::Approve).unwrap();
    library.act(second, asking(library.first)).unwrap();
    library.gives_up(library.ana, second).unwrap();
    let kept = library.read(second);
    assert_eq!(kept.row.state, RequestState::Sent);
    assert_eq!(kept.row.portal.given_up_on, Some(TODAY));
    assert!(library.gives_up(library.ana, second).is_err());
    // Cancelled and taken up again, the patron wants it once more.
    let cancel = Act::Cancel {
        reason: why("A pedido"),
    };
    library.act(second, cancel).unwrap();
    library.act(second, Act::Reopen).unwrap();
    assert_eq!(library.read(second).row.portal.given_up_on, None);
}

#[test]
fn the_message_is_changed_exported_and_forgotten() {
    let library = library();
    let request = library.asks("Um livro").unwrap();
    let say = |patron, note: &str| {
        library.own_command(OwnCommand::Say {
            patron: Some(patron),
            request,
            note: note.to_owned(),
            at: Some(arrivals::at(0)),
        })
    };
    assert_eq!(say(library.bia, "Não é meu"), Err(RequestRefusal::Unknown));
    assert_eq!(
        say(library.ana, &"a".repeat(1_001)),
        Err(RequestRefusal::BadText(RequestField::Note))
    );
    say(library.ana, "A Leitora espera").unwrap();
    let export = library.store.export(library.ana).unwrap().unwrap();
    let exported = &export["interlibrary_requests"][0];
    assert_eq!(exported["patron_note"], "A Leitora espera");
    assert!(library.log().contains("A Leitora"));

    library.gives_up(library.ana, request).unwrap();
    assert!(say(library.ana, "Tarde demais").is_err());
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.ana)),
    );
    assert_eq!(library.read(request).patron_note, "");
    let log = library.log();
    assert!(!log.contains("A Leitora"), "{log}");
    assert!(
        !log.contains(&format!("\"patron\":{}", library.ana.0)),
        "{log}"
    );
}
