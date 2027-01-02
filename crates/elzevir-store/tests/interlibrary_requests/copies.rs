// SPDX-License-Identifier: GPL-3.0-or-later
//! Copies of articles from our own shelves, with the account of the patron, against Koha
//! (docs/specs/circulation/article-copies.md).

use elzevir_app::accounts::{AccountLineId, PaymentRequest, VoidRequest};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::interlibrary::copies::{
    ArticleCopies as _, CopyAsked, CopyCommand, CopyPage, CopyQuery, CopyRefusal, CopyShow,
    CopyStep,
};

use elzevir_domain::account::PaymentKind;
use elzevir_domain::article_copies::CopyFormat;
use elzevir_domain::catalog::{InstanceId, ItemId, Money};

use super::arrivals::at;
use super::notices::MAIL;
use super::*;

const ORACLE: &str =
    include_str!("../../../elzevir-domain/tests/data/koha-article-copies-oracle.tsv");

/// The book of our shelves, and its one Item.
const BOOK: i64 = 700;

/// What the patron owes and what they were told, as the oracle writes them.
type Standing = (String, String);

impl Library {
    /// A library that makes copies for anybody, each at `fee`, and a book to copy.
    fn that_copies(fee: Option<&str>) -> Self {
        let library = library();
        switch_module(&library.store, Module::ArticleCopies, true).unwrap();
        library.lending();
        library.our_book(BOOK);
        library.run(&format!(
            "INSERT INTO staff_permissions (staff_id, permission) VALUES ({}, 'article_copies');
             INSERT INTO circulation_rules (kind, value) VALUES ('article_requests', 'yes');",
            library.desk.0
        ));
        if let Some(fee) = fee {
            library.run(&format!(
                "INSERT INTO circulation_rules (kind, value) VALUES ('article_request_fee', '{fee}')"
            ));
        }
        library.ana_has(MAIL, "", "email");
        library
    }

    fn article(&self) -> CopyAsked {
        CopyAsked {
            instance: InstanceId(BOOK),
            item: None,
            format: CopyFormat::Paper,
            chapters: String::new(),
            contents_only: false,
            details: details("Um artigo", self.central),
        }
    }

    fn write(
        &self,
        actor: Option<StaffId>,
        command: CopyCommand,
    ) -> Result<RequestId, RequestRefusal> {
        match self.store.write_copy(actor, command) {
            Ok(done) => Ok(done),
            Err(RequestError::Refused(refusal)) => Err(refusal),
            Err(failed) => panic!("the store failed: {failed:?}"),
        }
    }

    /// Ana asks at the desk, for what the form said it costs.
    fn copy_asked(&self, asked: CopyAsked) -> Result<RequestId, RequestRefusal> {
        let offer = self
            .store
            .copy_offer(self.ana, asked.instance, Some(self.central), TODAY)
            .unwrap();
        self.write(
            Some(self.desk),
            CopyCommand::Ask {
                patron: Some(self.ana),
                desk: Some(self.central),
                asked: Box::new(asked),
                fee: offer.and_then(|offer| offer.fee),
                past_limit: false,
                terms: None,
                at: at(0),
            },
        )
    }

    fn page(&self, request: RequestId) -> CopyPage {
        self.store.copy(self.desk, request).unwrap().unwrap()
    }

    fn step(&self, request: RequestId, step: CopyStep) -> Result<RequestState, RequestRefusal> {
        let row_version = self.page(request).row_version;
        self.write(
            Some(self.desk),
            CopyCommand::Take {
                request,
                row_version,
                step,
                at: at(0),
            },
        )?;
        Ok(self.page(request).row.state)
    }

    fn cancel(&self, request: RequestId) -> Result<RequestState, RequestRefusal> {
        let reason = "Não achamos o volume".to_owned();
        self.step(request, CopyStep::Cancel { reason })
    }

    fn copy_paid(&self, kind: PaymentKind, cents: i64) -> AccountLineId {
        let payment = PaymentRequest {
            patron: self.ana,
            kind,
            amount: Money(cents),
            lines: Vec::new(),
            desk: self.central,
            at: at(0),
            method: None,
            send: None,
            register: None,
            terminal: None,
        };
        let command = WriteCommand::Circulation(CirculationCommand::Pay(payment));
        match submit(&self.store, command) {
            WriteOutput::Circulation(CirculationOutput::Paid(paid)) => paid.credit,
            other => panic!("{other:?}"),
        }
    }

    fn standing(&self) -> Standing {
        let db = rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        let owed: i64 = db
            .query_row(
                "SELECT coalesce(sum(outstanding), 0) FROM account_lines WHERE patron_id = ?1",
                [self.ana.0],
                |row| row.get(0),
            )
            .unwrap();
        let sign = if owed < 0 { "-" } else { "" };
        let owed = owed.unsigned_abs();
        let told: Vec<String> = db
            .prepare("SELECT kind || '/' || transport FROM notices ORDER BY id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        (
            format!("{sign}{}.{:02}", owed / 100, owed % 100),
            if told.is_empty() {
                "-".to_owned()
            } else {
                told.join(" ")
            },
        )
    }
}

/// The balance and the letters of one case of the oracle.
fn koha(case: &str) -> Standing {
    let row = ORACLE
        .lines()
        .find(|line| {
            line.split('\t').next() == Some("step")
                && line
                    .split('\t')
                    .nth(1)
                    .is_some_and(|name| name.split(", died:").next() == Some(case))
        })
        .unwrap_or_else(|| panic!("no case {case}"));
    let cells: Vec<&str> = row.split('\t').collect();
    (
        (*cells.get(4).unwrap()).to_owned(),
        (*cells.get(5).unwrap()).to_owned(),
    )
}

#[test]
fn what_a_copy_costs_and_what_is_told_are_those_of_koha() {
    for (fee, case) in [
        (None, "asked, fee without a rule"),
        (Some(""), "asked, fee "),
        (Some("0"), "asked, fee 0"),
        (Some("2.50"), "asked, fee 2.50"),
    ] {
        let library = Library::that_copies(fee);
        library.copy_asked(library.article()).unwrap();
        assert_eq!(library.standing(), koha(case), "{case}");
    }
    let library = Library::that_copies(Some("2.50"));
    let request = library.copy_asked(library.article()).unwrap();
    let files = Vec::new();
    for (step, state, case) in [
        (CopyStep::Approve, RequestState::Approved, "pending"),
        (CopyStep::Make, RequestState::Promised, "processing"),
        (
            CopyStep::Deliver { files },
            RequestState::Delivered,
            "completed",
        ),
    ] {
        assert_eq!(library.step(request, step).unwrap(), state);
        assert_eq!(library.standing(), koha(case), "{case}");
    }
}

/// Cancelling gives back what was charged: the amounts are those of Koha, whose page ends in an
/// error in two of these cases.
#[test]
fn a_copy_that_is_cancelled_leaves_the_balance_koha_leaves() {
    for (case, paid) in [
        ("canceled, nothing paid", None),
        ("canceled, paid whole", Some((PaymentKind::Payment, 250))),
        ("canceled, paid in part", Some((PaymentKind::Payment, 100))),
        ("canceled, forgiven", Some((PaymentKind::Writeoff, 250))),
    ] {
        let library = Library::that_copies(Some("2.50"));
        let request = library.copy_asked(library.article()).unwrap();
        if let Some((kind, cents)) = paid {
            library.copy_paid(kind, cents);
        }
        assert_eq!(library.cancel(request), Ok(RequestState::Cancelled));
        assert_eq!(library.standing(), koha(case), "{case}");
    }
    let library = Library::that_copies(Some("2.50"));
    let request = library.copy_asked(library.article()).unwrap();
    let void = VoidRequest {
        patron: library.ana,
        line: library.copy_paid(PaymentKind::Payment, 250),
        note: None,
        desk: library.central,
        at: at(0),
        register: None,
        no_money_left: false,
    };
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::VoidCredit(void)),
    );
    library.cancel(request).unwrap();
    assert_eq!(library.standing(), koha("canceled, the payment voided"));
}

/// A copy that ended does not change, so nothing is given back twice as in Koha (item 15).
#[test]
fn a_copy_that_ended_takes_no_other_step() {
    let library = Library::that_copies(Some("2.50"));
    let request = library.copy_asked(library.article()).unwrap();
    library.cancel(request).unwrap();
    let before = library.standing();
    for step in [
        CopyStep::Approve,
        CopyStep::Make,
        CopyStep::Cancel {
            reason: "De novo".to_owned(),
        },
    ] {
        assert!(matches!(
            library.step(request, step),
            Err(RequestRefusal::NotNow { .. })
        ));
    }
    assert_eq!(library.standing(), before);
    // And the steps of the requests to other libraries are not for it.
    let of_partner = library.send(RequestCommand::Act {
        request,
        row_version: library.page(request).row_version,
        act: Act::Approve,
        on: TODAY,
        tell: None,
    });
    assert!(of_partner.is_err());
    assert!(library.queue(None, "").rows.is_empty());
}

#[test]
fn what_may_not_be_asked_is_refused_with_its_reason() {
    let library = Library::that_copies(Some("2.50"));
    let refused = |asked: CopyAsked| library.copy_asked(asked).unwrap_err();
    let wrong = |refusal: CopyRefusal| RequestRefusal::from(refusal);
    let as_a_file = CopyAsked {
        format: CopyFormat::File,
        ..library.article()
    };
    assert_eq!(
        refused(as_a_file),
        wrong(CopyRefusal::NotThisWay(CopyFormat::File))
    );
    let another = CopyAsked {
        item: Some(ItemId(BOOK + 1)),
        ..library.article()
    };
    assert_eq!(refused(another), wrong(CopyRefusal::NotThisItem));
    library.run("UPDATE circulation_rules SET value = 'item_only' WHERE kind = 'article_requests'");
    assert_eq!(refused(library.article()), wrong(CopyRefusal::ChooseItem));
    library.run("UPDATE circulation_rules SET value = 'bib_only' WHERE kind = 'article_requests'");
    let chosen = CopyAsked {
        item: Some(ItemId(BOOK)),
        ..library.article()
    };
    assert_eq!(refused(chosen), wrong(CopyRefusal::TitleAlone));
    library.run("DELETE FROM circulation_rules WHERE kind = 'article_requests'");
    assert_eq!(refused(library.article()), wrong(CopyRefusal::NotOfThis));
    assert_eq!(library.standing(), ("0.00".to_owned(), "-".to_owned()));
}

/// Two desks with the same page, a fee that changed after the form, and a patron over the
/// limit (section 7).
#[test]
fn nobody_is_charged_what_they_did_not_read_nor_past_the_limit() {
    let library = Library::that_copies(Some("2.50"));
    let ask = |fee: Option<Money>, past_limit: bool, patron: PatronId| {
        library.write(
            Some(library.desk),
            CopyCommand::Ask {
                patron: Some(patron),
                desk: Some(library.central),
                asked: Box::new(library.article()),
                fee,
                past_limit,
                terms: None,
                at: at(0),
            },
        )
    };
    let now = Some(Money(250));
    assert_eq!(
        ask(Some(Money(100)), false, library.ana),
        Err(CopyRefusal::FeeNow(now).into())
    );
    library.run(
        "INSERT INTO circulation_rules (kind, value) VALUES ('open_article_requests_limit', '1')",
    );
    let first = ask(now, false, library.ana).unwrap();
    assert_eq!(
        ask(now, false, library.ana),
        Err(CopyRefusal::OverLimit(1).into())
    );
    ask(now, true, library.ana).unwrap();
    // On the OPAC the limit is the limit, whatever was sent.
    let on_opac = library.write(
        None,
        CopyCommand::Ask {
            patron: Some(library.ana),
            desk: None,
            asked: Box::new(library.article()),
            fee: now,
            past_limit: true,
            terms: None,
            at: at(0),
        },
    );
    assert_eq!(on_opac, Err(CopyRefusal::OverLimit(1).into()));

    let stale = CopyCommand::Take {
        request: first,
        row_version: library.page(first).row_version,
        step: CopyStep::Approve,
        at: at(0),
    };
    library.write(Some(library.desk), stale.clone()).unwrap();
    assert!(library.write(Some(library.desk), stale).is_err());
    assert_eq!(library.page(first).row.state, RequestState::Approved);
}

/// The addresses of its files go to who asked, who alone gives it up, and both go with them.
#[test]
fn a_file_says_where_it_is_and_goes_with_its_patron() {
    const FILE: &str = "https://files.example.org/leitora.pdf";
    let library = Library::that_copies(Some("2.50"));
    library.run(
        "INSERT INTO opac_account_settings (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
         UPDATE opac_account_settings SET copies_formats = 'file';",
    );
    let as_a_file = CopyAsked {
        format: CopyFormat::File,
        ..library.article()
    };
    let request = library.copy_asked(as_a_file.clone()).unwrap();
    let bad = CopyStep::Deliver {
        files: vec!["leitora.pdf".to_owned()],
    };
    assert_eq!(library.step(request, bad), Err(CopyRefusal::BadFile.into()));
    let files = vec![FILE.to_owned()];
    library.step(request, CopyStep::Deliver { files }).unwrap();
    let own = library.store.own_copies(library.ana).unwrap();
    assert_eq!(own.first().unwrap().row.kept.files, [FILE]);
    assert_eq!(own.first().unwrap().charged, Some((Money(250), Money(250))));
    assert!(library.store.own_copies(library.bia).unwrap().is_empty());

    let open = library.copy_asked(as_a_file).unwrap();
    let gives_up = |patron: PatronId| {
        library.write(
            None,
            CopyCommand::GiveUp {
                patron: Some(patron),
                request: open,
                at: at(0),
            },
        )
    };
    assert!(gives_up(library.bia).is_err());
    gives_up(library.ana).unwrap();
    assert_eq!(library.page(open).row.state, RequestState::Cancelled);

    let export = library.store.export(library.ana).unwrap().unwrap();
    let copies = export["article_copies"].as_array().unwrap();
    assert_eq!(copies.len(), 2);
    assert_eq!(copies[0]["files"], FILE);
    assert!(
        export["interlibrary_requests"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.ana)),
    );
    assert_eq!(library.page(request).row.asker, AskerSeen::Forgotten);
    assert!(library.page(request).row.kept.files.is_empty());
    let named = "SELECT count(*) FROM audit_log WHERE command LIKE '%leitora.pdf%'";
    assert_eq!(library.count(named), 0);
}

#[test]
fn the_queue_has_each_copy_in_its_part_and_nothing_goes_while_it_is_open() {
    let library = Library::that_copies(None);
    let asked = library.copy_asked(library.article()).unwrap();
    let made = library.copy_asked(library.article()).unwrap();
    library.step(made, CopyStep::Make).unwrap();
    let queue = |show: Option<CopyShow>, words: &str, branch: BranchId| {
        let query = CopyQuery {
            asked_by: library.desk,
            show,
            words: words.to_owned(),
            branch: Some(branch),
            offset: 0,
        };
        library.store.copy_queue(&query).unwrap()
    };
    let all = queue(None, "", library.central);
    assert_eq!(all.counts, [1, 0, 1, 0]);
    assert_eq!(all.rows.len(), 2);
    let first = queue(Some(CopyShow::Asked), "artigo", library.central);
    assert_eq!(
        first.rows.iter().map(|row| row.id).collect::<Vec<_>>(),
        [asked]
    );
    assert_eq!(queue(None, "100", library.central).rows.len(), 2);
    assert!(queue(None, "", library.annex).rows.is_empty());

    let off = |module: Module| {
        let kept = library.store.modules().unwrap();
        let kept = kept.iter().find(|state| state.module == module);
        library.store.change_module(
            StaffId(0),
            ModuleCommand::Switch {
                module,
                on: false,
                row_version: kept.unwrap().row_version,
            },
        )
    };
    assert!(matches!(
        off(Module::ArticleCopies),
        Err(ModuleError::Refused(ModuleRefusal::OpenCopies(2)))
    ));
    // Neither needs the other.
    off(Module::InterlibraryLoan).unwrap();
    library.cancel(asked).unwrap();
    library.cancel(made).unwrap();
    off(Module::ArticleCopies).unwrap();
}
