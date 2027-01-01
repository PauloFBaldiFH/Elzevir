// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's acquisitions letters as the library's notice texts through the real store
//! (docs/specs/migration/koha-cutover.md, item 9d).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, RuleBook};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, LetterLeftOut, plan};
use elzevir_app::koha_verify::{Cause, Unexplained, notice_texts};
use elzevir_domain::notice_text::{NoticeText, NoticeTextKind};
use elzevir_domain::suggestion::SuggestionDecision;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;

/// Koha's `letter` with fictitious texts: three that translate, and one row for each reason
/// a letter stays behind. The circulation row and the other row of the holds are not read
/// at all.
const LETTERS: &str = "\
CREATE TABLE `letter` (`id` int(11) NOT NULL AUTO_INCREMENT, `module` varchar(20) NOT NULL DEFAULT '', `code` varchar(20) NOT NULL DEFAULT '', `branchcode` varchar(10) NOT NULL DEFAULT '', `name` varchar(100) NOT NULL DEFAULT '', `is_html` tinyint(1) DEFAULT 0, `title` mediumtext NOT NULL, `content` mediumtext DEFAULT NULL, `message_transport_type` varchar(20) NOT NULL DEFAULT 'email', `lang` varchar(25) NOT NULL DEFAULT 'default', `updated_on` timestamp NOT NULL DEFAULT current_timestamp(), `style` mediumtext DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `letter` VALUES \
(1,'suggestions','ACCEPTED','','Aceita',0,'Sugestão aceita: [% suggestion.title %]','Olá [% borrower.firstname %] [% borrower.surname %],\\n\\n[% suggestion.title %] será comprado.\\n\\n[% branch.branchname %]','email','default','2026-01-02 10:00:00',NULL),\
(2,'orderacquisition','ACQORDER','','Pedido',0,'Pedido <<aqbasket.basketname>>','Prezados de <<aqbooksellers.name>>,\\n<order>Título: <<biblio.title>></order>\\nObrigado.','email','default','2026-01-02 10:00:00',NULL),\
(3,'claimacquisition','ACQCLAIM','','Reclamação',1,'Atraso','<p><<aqbooksellers.name>></p>','email','default','2026-01-02 10:00:00',NULL),\
(4,'suggestions','TO_PROCESS','','A tratar',0,'Sugestão','Uma sugestão espera.','email','default','2026-01-02 10:00:00',NULL),\
(5,'suggestions','REJECTED','B1','Recusada',0,'Recusada','Recusada.','email','default','2026-01-02 10:00:00',NULL),\
(6,'suggestions','ORDERED','','Pedida',0,'Pedida','Pedida.','sms','default','2026-01-02 10:00:00',NULL),\
(7,'suggestions','AVAILABLE','','Disponível',0,'Chegou','Fax [% branch.branchfax %].','email','default','2026-01-02 10:00:00',NULL),\
(8,'circulation','ODUE','','Atraso',0,'Atraso','Devolva.','email','default','2026-01-02 10:00:00',NULL),\
(9,'reserves','HOLD_CANCELLATION','','Reserva cancelada',0,'Reserva cancelada na <<branches.branchname>>','<<borrowers.firstname>> <<borrowers.surname>>,\\n[% biblio.title %]: [% hold.cancellation_reason %]','email','default','2026-01-02 10:00:00',NULL),\
(10,'reserves','HOLD','','Reserva',0,'Reserva','Venha buscar.','email','default','2026-01-02 10:00:00',NULL);
";

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");

const ACCEPTED: NoticeTextKind = NoticeTextKind::Suggestion(SuggestionDecision::Accepted);

fn the_plan() -> KohaPlan {
    let dump = format!("{PATRONS}\n{LETTERS}");
    plan(
        dump.as_bytes(),
        date(2026, 12, 18),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
}

fn text(subject: &str, body: &str) -> NoticeText {
    NoticeText {
        subject: subject.to_owned(),
        body: body.to_owned(),
    }
}

fn switch(store: &ElzevirStore, plan: &KohaPlan) -> (Vec<NoticeTextKind>, Vec<NoticeTextKind>) {
    let texts = plan
        .letters_plan()
        .texts
        .into_iter()
        .map(|(_, kind, text)| (kind, text))
        .collect();
    let answer = store
        .submit(WriteCommand::Circulation(
            CirculationCommand::MigrateKohaNoticeTexts(texts),
        ))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::Circulation(CirculationOutput::NoticeTextsSwitched { set, kept }) = answer
    else {
        panic!("{answer:?}");
    };
    (set, kept)
}

fn texts(store: &ElzevirStore) -> Vec<(NoticeTextKind, NoticeText)> {
    store.notice_rules().unwrap().texts
}

#[test]
fn the_letters_that_translate_become_texts_and_the_library_s_own_stay() {
    let plan = the_plan();
    let planned = plan.letters_plan();
    let left: Vec<(u64, &str, LetterLeftOut)> = planned
        .left
        .iter()
        .map(|(id, _, code, why)| (*id, code.as_str(), why.clone()))
        .collect();
    assert_eq!(
        left,
        [
            (3, "ACQCLAIM", LetterLeftOut::Html),
            (4, "TO_PROCESS", LetterLeftOut::NoNotice),
            (6, "ORDERED", LetterLeftOut::Transport),
            (
                7,
                "AVAILABLE",
                LetterLeftOut::Markup("[% branch.branchfax %]".to_owned())
            ),
        ]
    );
    // The letter of one branch comes apart; this library has no such branch.
    assert_eq!(planned.of_branches.len(), 1);
    assert_eq!(planned.of_branches[0].branch, "B1");
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    // The library wrote its own order text before the switch: it stays.
    let own = text("Nosso pedido {basket}", "Para {vendor}:\n{lines}");
    store
        .submit(WriteCommand::Circulation(
            CirculationCommand::SetNoticeText {
                kind: NoticeTextKind::Order,
                branch: None,
                language: None,
                text: Some(own.clone()),
                read: None,
            },
        ))
        .unwrap()
        .wait()
        .unwrap();

    assert_eq!(
        switch(&store, &plan),
        (
            vec![ACCEPTED, NoticeTextKind::HoldCancelled],
            vec![NoticeTextKind::Order]
        )
    );
    let accepted = text(
        "Sugestão aceita: {title}",
        "Olá {name},\n\n{title} será comprado.\n\n{library}",
    );
    // The library's letter comes, so the notice of a cancelled hold goes from the switch on
    // (holds.md, item 24).
    let cancelled = text(
        "Reserva cancelada na {library}",
        "{name},\n{title}: {reason}",
    );
    let mut expected = vec![
        (ACCEPTED, accepted),
        (NoticeTextKind::Order, own),
        (NoticeTextKind::HoldCancelled, cancelled),
    ];
    expected.sort_by_key(|(kind, _)| *kind);
    assert_eq!(texts(&store), expected);
    // koha-verification.md, item 31: the order's text is the library's own, the rest are
    // explained by why they stayed behind.
    let check = notice_texts(&plan, &store.koha_footprint().unwrap());
    assert_eq!((check.in_dump, check.arrived), (8, 2));
    assert!(check.unexplained.is_empty(), "{check:?}");
    assert_eq!(check.explained[&Cause::NoticeKept], ["2"]);
    assert_eq!(check.left_out(), 6);

    // Again: every text is the library's now, and nothing changes.
    assert_eq!(
        switch(&store, &plan),
        (
            vec![],
            vec![
                ACCEPTED,
                NoticeTextKind::Order,
                NoticeTextKind::HoldCancelled
            ]
        )
    );
    assert_eq!(texts(&store), expected);
}

#[test]
fn an_order_letter_brings_its_lines_block_when_the_library_has_no_text() {
    let plan = the_plan();
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    assert_eq!(
        switch(&store, &plan),
        (
            vec![
                ACCEPTED,
                NoticeTextKind::Order,
                NoticeTextKind::HoldCancelled
            ],
            vec![]
        )
    );
    assert!(texts(&store).contains(&(
        NoticeTextKind::Order,
        text(
            "Pedido {basket}",
            "Prezados de {vendor},\n{lines}\nObrigado."
        ),
    )));
    let check = notice_texts(&plan, &store.koha_footprint().unwrap());
    assert_eq!((check.in_dump, check.arrived), (8, 3));
    assert!(check.unexplained.is_empty(), "{check:?}");

    // A text the switch should have written and did not is a difference; library text
    // for a notice whose row came is not extra.
    store
        .submit(WriteCommand::Circulation(
            CirculationCommand::SetNoticeText {
                kind: NoticeTextKind::Order,
                branch: None,
                language: None,
                text: None,
                read: None,
            },
        ))
        .unwrap()
        .wait()
        .unwrap();
    let rejected = NoticeTextKind::Suggestion(SuggestionDecision::Rejected);
    for kind in [rejected, NoticeTextKind::OrderClaim] {
        store
            .submit(WriteCommand::Circulation(
                CirculationCommand::SetNoticeText {
                    kind,
                    branch: None,
                    language: None,
                    text: Some(text("Escrito depois", "Pelo pessoal.")),
                    read: None,
                },
            ))
            .unwrap()
            .wait()
            .unwrap();
    }
    let check = notice_texts(&plan, &store.koha_footprint().unwrap());
    // Koha's rows name REJECTED (for one branch) and ACQCLAIM (as HTML), so neither text
    // is extra.
    assert_eq!(check.unexplained, [("2".to_owned(), Unexplained::Missing)]);
}
