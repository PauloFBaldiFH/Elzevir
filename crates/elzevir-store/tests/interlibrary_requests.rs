// SPDX-License-Identifier: GPL-3.0-or-later
//! The requests between libraries through the real store
//! (docs/specs/circulation/interlibrary-loan.md, section 3). Every library and person is
//! fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::interlibrary::partners::{
    PartnerCommand, PartnerDetails, PartnerError, PartnerId, PartnerRefusal, Partners as _,
};
use elzevir_app::interlibrary::requests::{
    Act, Asker, AskerSeen, Next, Queue, QueueQuery, Request, RequestCommand, RequestDetails,
    RequestError, RequestField, RequestId, RequestRefusal, Requests as _, WorkAsked,
};
use elzevir_app::modules::{ModuleCommand, ModuleError, ModuleRefusal, ModuleSettings as _};
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk as _, PatronFields, PatronOutput, ReadingHistory,
    Retention,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileCommand, Reach, StaffProfiles as _};
use elzevir_app::trail::TrailReader as _;
use elzevir_data::module::Module;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::interlibrary::{RequestKind, RequestState, Step};
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};

#[path = "interlibrary_requests/answers.rs"]
mod answers;
#[path = "interlibrary_requests/arrivals.rs"]
mod arrivals;
#[path = "interlibrary_requests/batches.rs"]
mod batches;
#[path = "interlibrary_requests/copies.rs"]
mod copies;
#[path = "interlibrary_requests/costs.rs"]
mod costs;
#[path = "interlibrary_requests/koha_item.rs"]
mod koha_item;
#[path = "interlibrary_requests/labels.rs"]
mod labels;
#[path = "interlibrary_requests/notices.rs"]
mod notices;
#[path = "interlibrary_requests/own.rs"]
mod own;
#[path = "interlibrary_requests/partner_mail.rs"]
mod partner_mail;
#[path = "interlibrary_requests/partner_system.rs"]
mod partner_system;
#[path = "interlibrary_requests/sendings.rs"]
mod sendings;
#[path = "interlibrary_requests/told.rs"]
mod told;

const TODAY: Date = date(2026, 12, 26);

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    desk: StaffId,
    central: BranchId,
    annex: BranchId,
    /// Card 100, of the central branch.
    ana: PatronId,
    /// Card 200, of the annex.
    bia: PatronId,
    /// Lends books and sends copies.
    first: PartnerId,
    /// Lends books only.
    second: PartnerId,
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn asking(partner: PartnerId) -> Act {
    Act::Ask {
        partner,
        reference: String::new(),
        by_mail: false,
        system_number: String::new(),
    }
}

fn branch(store: &ElzevirStore, name: &str) -> BranchId {
    let command = CatalogCommand::CreateBranch {
        name: name.to_owned(),
    };
    match submit(store, WriteCommand::Catalog(command)) {
        WriteOutput::Catalog(CatalogOutput::Branch(id)) => id,
        other => panic!("expected a branch, got {other:?}"),
    }
}

fn patron(store: &ElzevirStore, card: &str, branch: BranchId, category: i64) -> PatronId {
    let fields = PatronFields {
        cardnumber: card.to_owned(),
        surname: "Ávila".to_owned(),
        first_name: Some(format!("Leitora {card}")),
        preferred_name: None,
        cpf: None,
        external_id: None,
        date_of_birth: None,
        email: None,
        second_email: None,
        phone: None,
        mobile_number: None,
        address: None,
        branch,
        category: elzevir_domain::patron::PatronCategoryId(category),
        enrolled: date(2026, 1, 31),
        expires: None,
        staff_note: None,
        reading_history: ReadingHistory::Kept,
        extra: Vec::new(),
    };
    let command = WriteCommand::Patrons(PatronCommand::Add(Box::new(fields)));
    match submit(store, command) {
        WriteOutput::Patrons(PatronOutput::Added(patron)) => patron,
        other => panic!("expected a patron, got {other:?}"),
    }
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let created = submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "balcao".to_owned(),
            password_hash: String::new(),
            permissions: [
                Permission::StaffInterface,
                Permission::InterlibraryPartners,
                Permission::InterlibraryRequests,
            ]
            .into(),
        }),
    );
    let WriteOutput::StaffCreated(desk) = created else {
        panic!("expected an account, got {created:?}")
    };
    let created = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    );
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = created else {
        panic!("expected a category, got {created:?}")
    };
    let (central, annex) = (branch(&store, "Central"), branch(&store, "Anexo"));
    let (ana, bia) = (
        patron(&store, "100", central, category.0),
        patron(&store, "200", annex, category.0),
    );
    switch(&store, true).unwrap();
    let partner = |name: &str, sends_copies| {
        let details = PartnerDetails {
            name: name.to_owned(),
            lends_books: true,
            sends_copies,
            in_use: true,
            ..PartnerDetails::default()
        };
        store
            .change_partner(desk, PartnerCommand::Add(details))
            .unwrap()
    };
    let (first, second) = (partner("Primeira", true), partner("Segunda", false));
    Library {
        dir,
        store,
        desk,
        central,
        annex,
        ana,
        bia,
        first,
        second,
    }
}

fn switch(store: &ElzevirStore, on: bool) -> Result<(), ModuleError> {
    switch_module(store, Module::InterlibraryLoan, on)
}

fn switch_module(store: &ElzevirStore, module: Module, on: bool) -> Result<(), ModuleError> {
    let kept = store.modules().unwrap();
    let kept = kept.iter().find(|state| state.module == module);
    let command = ModuleCommand::Switch {
        module,
        on,
        row_version: kept.unwrap().row_version,
    };
    store.change_module(StaffId(0), command)
}

fn details(title: &str, branch: BranchId) -> RequestDetails {
    RequestDetails {
        work: WorkAsked {
            title: title.to_owned(),
            author: "Fictícia, Autora".to_owned(),
            ..WorkAsked::default()
        },
        branch,
        needed_by: None,
        note: String::new(),
    }
}

impl Library {
    fn send(&self, command: RequestCommand) -> Result<RequestId, RequestRefusal> {
        match self.store.write_request(self.desk, command) {
            Ok(done) => Ok(done),
            Err(RequestError::Refused(refusal)) => Err(refusal),
            Err(failed) => panic!("the store failed: {failed:?}"),
        }
    }

    fn create(
        &self,
        asker: Asker,
        kind: RequestKind,
        details: RequestDetails,
    ) -> Result<RequestId, RequestRefusal> {
        self.send(RequestCommand::Create {
            asker,
            kind,
            details,
            on: TODAY,
            past_limit: false,
            terms: None,
        })
    }

    /// A loan asked for Ana, at the central branch.
    fn loan(&self, title: &str) -> RequestId {
        let asker = Asker::Patron(Some(self.ana));
        self.create(asker, RequestKind::Loan, details(title, self.central))
            .unwrap()
    }

    fn read(&self, request: RequestId) -> Request {
        self.store.request(self.desk, request).unwrap().unwrap()
    }

    /// Takes a step at the version of now.
    fn act(&self, request: RequestId, act: Act) -> Result<RequestState, RequestRefusal> {
        self.act_on(request, act, TODAY)
    }

    fn act_on(
        &self,
        request: RequestId,
        act: Act,
        on: Date,
    ) -> Result<RequestState, RequestRefusal> {
        self.send(RequestCommand::Act {
            request,
            row_version: self.read(request).row_version,
            act,
            on,
            tell: None,
        })?;
        Ok(self.read(request).row.state)
    }

    fn queue(&self, next: Option<Next>, words: &str) -> Queue {
        let query = QueueQuery {
            asked_by: self.desk,
            next,
            words: words.to_owned(),
            branch: None,
            batch: None,
            news: false,
            offset: 0,
        };
        self.store.queue(&query).unwrap()
    }

    fn found(&self, words: &str) -> Vec<RequestId> {
        self.queue(None, words)
            .rows
            .iter()
            .map(|row| row.id)
            .collect()
    }

    /// Every logged command, as it is stored.
    fn log(&self) -> String {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .query_row(
                "SELECT group_concat(command) FROM audit_log WHERE kind LIKE 'interlibrary.%'",
                [],
                |row| row.get(0),
            )
            .unwrap()
    }
}

fn why(text: &str) -> String {
    text.to_owned()
}

#[test]
fn a_second_partner_is_asked_when_the_first_cannot() {
    let library = library();
    let request = library.loan("O livro que falta");
    let kept = library.read(request);
    assert_eq!(kept.row.state, RequestState::Approved);
    let AskerSeen::Patron { id, card, .. } = &kept.row.asker else {
        panic!("{:?}", kept.row.asker)
    };
    assert_eq!((*id, card.as_str()), (library.ana, "100"));

    let ask = Act::Ask {
        partner: library.first,
        reference: "P-1".to_owned(),
        by_mail: false,
        system_number: String::new(),
    };
    assert_eq!(library.act(request, ask), Ok(RequestState::Sent));
    assert_eq!(library.read(request).reference, "P-1");
    let no = Act::PartnerRefuses {
        partner: None,
        reason: why("Só para consulta"),
    };
    assert_eq!(library.act(request, no), Ok(RequestState::Approved));
    let kept = library.read(request);
    assert_eq!((kept.row.partner, kept.reference.as_str()), (None, ""));
    library.act(request, asking(library.second)).unwrap();
    let yes = Act::PartnerAccepts {
        reference: "S-9".to_owned(),
        partner: None,
    };
    assert_eq!(library.act(request, yes), Ok(RequestState::Promised));

    let kept = library.read(request);
    assert_eq!(kept.row.partner.as_deref(), Some("Segunda"));
    assert_eq!(kept.reference, "S-9");
    let asks: Vec<_> = kept
        .asks
        .iter()
        .map(|ask| (ask.partner.as_str(), ask.answer, ask.reason.as_str()))
        .collect();
    assert_eq!(
        asks,
        [
            ("Primeira", Some((TODAY, false)), "Só para consulta"),
            ("Segunda", Some((TODAY, true)), "")
        ]
    );
    // The history says each step and touches no patron.
    let trail = &library.store;
    let of = |entity, id| trail.trail(entity, id, 0, 50).unwrap().total;
    assert_eq!(of(AuditEntity::InterlibraryRequest, request.0), 5);
    let before = of(AuditEntity::Patron, library.ana.0);
    assert_eq!(before, 1, "only the enrolment");
}

#[test]
fn a_step_out_of_place_or_over_an_older_version_is_refused() {
    let library = library();
    let request = library.loan("Um livro");
    let refused = |act: Act, state| {
        let step = act.step();
        assert_eq!(
            library.act(request, act),
            Err(RequestRefusal::NotNow { step, state })
        );
    };
    refused(Act::Approve, RequestState::Approved);
    refused(Act::Deliver, RequestState::Approved);
    let stale = library.send(RequestCommand::Act {
        request,
        row_version: 9,
        act: Act::Cancel {
            reason: why("Desistiu"),
        },
        on: TODAY,
        tell: None,
    });
    assert_eq!(stale, Err(RequestRefusal::Stale));
    let silent = Act::Cancel { reason: why("  ") };
    assert_eq!(
        library.act(request, silent),
        Err(RequestRefusal::Missing(RequestField::Reason))
    );
    let cancel = Act::Cancel {
        reason: why("Desistiu"),
    };
    assert_eq!(library.act(request, cancel), Ok(RequestState::Cancelled));
    let kept = library.read(request);
    assert_eq!(
        (kept.reason.as_str(), kept.finished_on),
        ("Desistiu", Some(TODAY))
    );
    let change = library.send(RequestCommand::Change {
        request,
        row_version: kept.row_version,
        details: details("Outro", library.central),
    });
    assert_eq!(change, Err(RequestRefusal::Ended(RequestState::Cancelled)));
    // Taken up again, it says neither why nor when it had ended.
    assert_eq!(
        library.act(request, Act::Reopen),
        Ok(RequestState::Approved)
    );
    let kept = library.read(request);
    assert_eq!((kept.reason.as_str(), kept.finished_on), ("", None));
    assert_eq!(
        library.send(RequestCommand::Comment {
            request: RequestId(99),
            text: why("oi"),
            on: TODAY
        }),
        Err(RequestRefusal::Unknown)
    );
}

#[test]
fn a_copy_is_delivered_both_ways_and_a_partner_that_asks_is_answered() {
    let library = library();
    let asker = Asker::Patron(Some(library.ana));
    let copy = library
        .create(
            asker,
            RequestKind::Copy,
            details("Um artigo", library.central),
        )
        .unwrap();
    assert_eq!(
        library.act(copy, asking(library.second)),
        Err(RequestRefusal::PartnerDoesNot {
            name: "Segunda".to_owned(),
            kind: RequestKind::Copy
        })
    );
    library.act(copy, asking(library.first)).unwrap();
    // What arrives without an answer is an answer.
    assert_eq!(library.act(copy, Act::Deliver), Ok(RequestState::Delivered));
    assert_eq!(
        library.read(copy).asks.first().unwrap().answer,
        Some((TODAY, true))
    );

    let asker = Asker::Partner(library.second);
    let theirs = library
        .create(
            asker,
            RequestKind::Copy,
            details("Nosso artigo", library.annex),
        )
        .unwrap();
    let kept = library.read(theirs);
    assert_eq!(kept.row.state, RequestState::Asked);
    assert!(matches!(kept.row.asker, AskerSeen::Partner { id, .. } if id == library.second));
    let ask = library.act(theirs, asking(library.first));
    assert!(matches!(
        ask,
        Err(RequestRefusal::NotNow {
            step: Step::Ask,
            ..
        })
    ));
    library.act(theirs, Act::Approve).unwrap();
    assert_eq!(library.queue(Some(Next::Supply), "").rows.len(), 1);
    assert_eq!(
        library.act(theirs, Act::Deliver),
        Ok(RequestState::Delivered)
    );
}

#[test]
fn what_is_asked_wrongly_is_refused_and_writes_nothing() {
    let library = library();
    let ana = Asker::Patron(Some(library.ana));
    let loan = |asker, details| library.create(asker, RequestKind::Loan, details);
    let at = |title: &str| details(title, library.central);
    assert_eq!(
        loan(ana, at(" ")),
        Err(RequestRefusal::Missing(RequestField::Title))
    );
    assert_eq!(
        loan(ana, details("Um livro", BranchId(99))),
        Err(RequestRefusal::UnknownBranch)
    );
    for nobody in [None, Some(PatronId(99))] {
        assert_eq!(
            loan(Asker::Patron(nobody), at("Um livro")),
            Err(RequestRefusal::UnknownPatron)
        );
    }
    assert_eq!(
        loan(Asker::Partner(PartnerId(99)), at("Um livro")),
        Err(RequestRefusal::UnknownPartner)
    );
    let yesterday = date(2026, 12, 25);
    let late = RequestDetails {
        needed_by: Some(yesterday),
        ..at("Um livro")
    };
    assert_eq!(loan(ana, late), Err(RequestRefusal::PastDay(yesterday)));
    assert_eq!(library.queue(None, "").total(None), 0);
}

#[test]
fn the_queue_starts_at_the_nearest_day_and_is_found_by_words_number_and_card() {
    let library = library();
    let first = library.loan("Sem pressa");
    let needed = |title: &str, day| {
        let details = RequestDetails {
            needed_by: Some(day),
            ..details(title, library.annex)
        };
        let asker = Asker::Patron(Some(library.bia));
        library.create(asker, RequestKind::Loan, details).unwrap()
    };
    let later = needed("História da Província", date(2027, 3, 1));
    let soon = needed("Química", date(2027, 1, 5));
    assert_eq!(library.found(""), [soon, later, first]);
    assert_eq!(library.found("provincia historia"), [later]);
    assert_eq!(library.found("200"), [soon, later]);
    assert_eq!(library.found(&first.0.to_string()), [first]);
    assert_eq!(library.found("nada disto"), []);

    library.act(soon, asking(library.first)).unwrap();
    let queue = library.queue(Some(Next::Answer), "");
    assert_eq!(queue.counts, [0, 2, 1, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(queue.rows.len(), 1);
    let query = QueueQuery {
        asked_by: library.desk,
        next: None,
        words: String::new(),
        branch: Some(library.central),
        batch: None,
        news: false,
        offset: 0,
    };
    let rows = library.store.queue(&query).unwrap().rows;
    assert_eq!(rows.iter().map(|row| row.id).collect::<Vec<_>>(), [first]);
}

#[test]
fn a_partner_with_requests_stays_and_the_module_waits_for_the_open_ones() {
    let library = library();
    let request = library.loan("Um livro");
    library.act(request, asking(library.first)).unwrap();
    let no = Act::PartnerRefuses {
        partner: None,
        reason: why("Não tem"),
    };
    library.act(request, no).unwrap();
    // The request names it no more, but it was asked.
    let delete = PartnerCommand::Delete {
        partner: library.first,
        row_version: 1,
    };
    assert_eq!(
        library.store.change_partner(library.desk, delete),
        Err(PartnerError::Refused(PartnerRefusal::HasRequests(1)))
    );
    let out = PartnerCommand::Change {
        partner: library.second,
        row_version: 1,
        details: PartnerDetails {
            name: "Segunda".to_owned(),
            lends_books: true,
            ..PartnerDetails::default()
        },
    };
    library.store.change_partner(library.desk, out).unwrap();
    assert_eq!(
        library.act(request, asking(library.second)),
        Err(RequestRefusal::PartnerOutOfUse("Segunda".to_owned()))
    );
    assert_eq!(
        switch(&library.store, false),
        Err(ModuleError::Refused(ModuleRefusal::OpenRequests(1)))
    );
    let cancel = Act::Cancel {
        reason: why("Ninguém tem"),
    };
    library.act(request, cancel).unwrap();
    assert_eq!(switch(&library.store, false), Ok(()));
}

#[test]
fn an_account_of_one_branch_sees_only_its_requests_when_branches_are_apart() {
    let library = library();
    let here = library.loan("Da central");
    let asker = Asker::Patron(Some(library.bia));
    let there = library
        .create(asker, RequestKind::Loan, details("Do anexo", library.annex))
        .unwrap();
    // Asked at the central branch for a patron of the annex.
    let mixed = library
        .create(
            asker,
            RequestKind::Loan,
            details("Retira aqui", library.central),
        )
        .unwrap();
    let reach = ProfileCommand::SetReach {
        staff: library.desk,
        reach: Reach::Only([library.central].into()),
    };
    // Nobody changes their own reach.
    let WriteOutput::StaffCreated(manager) = submit(
        &library.store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "gestora".to_owned(),
            password_hash: String::new(),
            permissions: [Permission::StaffInterface, Permission::StaffAccounts].into(),
        }),
    ) else {
        panic!("no account")
    };
    library.store.change(manager, reach).unwrap();
    // The library did not keep its branches apart: every request is there, and a patron of
    // another branch has no name.
    assert_eq!(library.found(""), [here, there, mixed]);
    assert_eq!(library.read(there).row.asker, AskerSeen::Elsewhere);
    assert_eq!(library.found("200"), []);
    assert_eq!(library.store.patron_of_card(library.desk, "200"), Ok(None));
    assert_eq!(
        library.create(asker, RequestKind::Loan, details("Outro", library.central)),
        Err(RequestRefusal::UnknownPatron)
    );

    rusqlite::Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(APART)
        .unwrap();
    assert_eq!(library.found(""), [here, mixed]);
    assert_eq!(library.store.request(library.desk, there), Ok(None));
    let comment = RequestCommand::Comment {
        request: there,
        text: why("oi"),
        on: TODAY,
    };
    assert_eq!(library.send(comment), Err(RequestRefusal::OtherBranch));
}

/// The library keeps its branches apart.
const APART: &str = "UPDATE staff_settings SET branches_kept_apart = 1";

fn noted(library: &Library, title: &str) -> RequestId {
    let details = RequestDetails {
        note: "Ligar para a Leitora".to_owned(),
        ..details(title, library.central)
    };
    let asker = Asker::Patron(Some(library.ana));
    let request = library.create(asker, RequestKind::Loan, details).unwrap();
    let comment = RequestCommand::Comment {
        request,
        text: why("A Leitora passou aqui"),
        on: TODAY,
    };
    library.send(comment).unwrap();
    request
}

#[test]
fn anonymizing_takes_the_patron_off_every_request_and_off_the_log() {
    let library = library();
    let request = noted(&library, "Um livro");
    let kept = library.read(request);
    let comment = kept.comments.first().unwrap();
    assert_eq!(comment.by.as_deref(), Some("balcao"));
    let export = library.store.export(library.ana).unwrap().unwrap();
    let exported = &export["interlibrary_requests"][0];
    assert_eq!(exported["title"], "Um livro");
    assert_eq!(exported["comments"], "2026-12-26: A Leitora passou aqui");
    assert!(library.log().contains("Leitora"));

    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.ana)),
    );
    let kept = library.read(request);
    assert_eq!(kept.row.asker, AskerSeen::Forgotten);
    assert_eq!((kept.details.note.as_str(), kept.comments), ("", vec![]));
    let log = library.log();
    assert!(!log.contains("Leitora"), "{log}");
    assert!(log.contains("{\"Patron\":null}"), "{log}");
    // Only giving it up is left.
    assert_eq!(
        library.act(request, asking(library.first)),
        Err(RequestRefusal::NoPatron)
    );
    let cancel = Act::Cancel {
        reason: why("Sem leitor"),
    };
    assert_eq!(library.act(request, cancel), Ok(RequestState::Cancelled));
}

#[test]
fn a_finished_request_loses_its_patron_with_the_reading_history() {
    let library = library();
    let (old, open) = (noted(&library, "Antigo"), noted(&library, "Aberto"));
    let cancel = Act::Cancel {
        reason: why("Não veio"),
    };
    library.act(old, cancel).unwrap();
    let run = |today, reading_history_days| {
        let command = PatronCommand::ApplyRetention {
            today,
            retention: Retention {
                reading_history_days,
                ..Retention::default()
            },
        };
        submit(&library.store, WriteCommand::Patrons(command));
    };
    let forgotten = |request| library.read(request).row.asker == AskerSeen::Forgotten;
    run(date(2027, 1, 20), Some(30));
    assert!(!forgotten(old));
    run(date(2027, 2, 20), Some(30));
    assert!(forgotten(old) && !forgotten(open));
}

#[test]
fn a_merge_keeps_the_requests() {
    let library = library();
    let request = library.loan("Um livro");
    let command = EnrolmentCommand::Merge {
        keeper: library.bia,
        cardnumber: "100".to_owned(),
        today: TODAY,
    };
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Enrolment(command)),
    );
    let AskerSeen::Patron { id, .. } = library.read(request).row.asker else {
        panic!("no patron")
    };
    assert_eq!(id, library.bia);
}
