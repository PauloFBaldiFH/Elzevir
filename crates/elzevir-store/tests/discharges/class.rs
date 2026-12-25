// SPDX-License-Identifier: GPL-3.0-or-later
//! The statements of a class (docs/specs/circulation/discharge.md, items 24 to 24d).

use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::commands::StaffCommand;
use elzevir_app::discharge_classes::{
    ClassObstacle, ClassPreview, DischargeClassCommand, SLICE, issue_all, reverse_all,
};
use elzevir_app::patron_batches::{BatchId, PatronBatches};
use elzevir_app::staff::{Permission, StaffId};

use super::*;

const CLERK: StaffId = StaffId(1);

impl Library {
    /// The account the classes are issued and reversed by.
    fn clerk(&self) {
        self.submit(WriteCommand::Staff(StaffCommand::Create {
            login: "atendente".to_owned(),
            password_hash: "hash".to_owned(),
            permissions: Permission::ALL.into_iter().collect(),
        }));
    }

    fn class(&self, kind: DischargeKind, preview: &ClassPreview) -> BatchId {
        issue_all(&self.store, CLERK, kind, preview, (self.branch, &at(12)))
            .unwrap()
            .unwrap()
    }

    fn reverse_class(&self, class: BatchId, reason: &str) -> Result<(), DischargeRefusal> {
        match reverse_all(&self.store, CLERK, class, reason, (self.branch, &at(14))) {
            Ok(()) => Ok(()),
            Err(CirculationDeskError::Refused(CirculationRefusal::Discharge(refusal))) => {
                Err(refusal)
            }
            other => panic!("{other:?}"),
        }
    }

    /// Forty patrons, of whom one has a loan, one owes and one was closed before.
    fn graduates(&self) -> (Vec<String>, Vec<PatronId>) {
        let cards: Vec<String> = (1..=40).map(|number| format!("FICT{number:04}")).collect();
        let patrons: Vec<PatronId> = cards.iter().map(|card| self.person(card)).collect();
        self.sql(&format!(
            "PRAGMA foreign_keys = OFF;
             INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
             VALUES (1, {}, 1, '2026-12-01T10:00:00-03:00[America/Sao_Paulo]',
                     '2026-12-15T23:59:00-03:00[America/Sao_Paulo]', 0)",
            patrons.get(4).unwrap().0
        ));
        self.owes(*patrons.get(9).unwrap(), 350, ManualKind::Charge);
        self.close(*patrons.get(20).unwrap(), 5).unwrap();
        (cards, patrons)
    }
}

/// The acceptance of the item: 37 of 40, and 3 with the reason.
#[test]
fn a_class_of_forty_gives_thirty_seven_and_says_why_not_the_other_three() {
    let library = library();
    library.clerk();
    let (mut cards, patrons) = library.graduates();
    library.holds(patrons[0], &[None, None]);
    // One in the middle asked before; the class answers it.
    let asked = library.ask(patrons[1], DischargeKind::OnDate, 10).unwrap();
    cards.push("NINGUEM".to_owned());
    cards.push(cards[0].clone());
    let preview = library.store.class_preview(CLERK, &cards).unwrap();
    assert_eq!((preview.can.len(), preview.holds), (37, 2));
    assert_eq!(preview.not_found, ["NINGUEM"]);
    let reasons = [
        (
            patrons[4],
            ClassObstacle::Stopped(vec![DischargeObstacle::Loans(1)]),
        ),
        (
            patrons[9],
            ClassObstacle::Stopped(vec![DischargeObstacle::Debt(Money(350))]),
        ),
        (patrons[20], ClassObstacle::Closed),
    ];
    let why = |left: &[(elzevir_app::discharge_classes::ClassPatron, ClassObstacle)]| {
        left.iter()
            .map(|(patron, reason)| (patron.patron, reason.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(why(&preview.cannot), reasons);

    let class = library.class(DischargeKind::Closing, &preview);
    let page = library.store.class(class, 1).unwrap().unwrap();
    assert_eq!(
        (page.class.asked, page.class.issued, page.class.finished),
        (40, 37, true)
    );
    assert_eq!((page.total, page.standing), (37, 37));
    assert_eq!(page.class.author.as_deref(), Some("atendente"));
    assert_eq!(why(&page.left_out), reasons);
    assert_eq!(library.count("SELECT count(*) FROM holds"), 0);
    assert_eq!(library.issued(patrons[1])[0].id, asked);
    assert_eq!(
        library.count("SELECT count(DISTINCT code) FROM patron_discharges"),
        38
    );
    // The History of who has the statement, and not of who was left out.
    let logged = |patron: PatronId| {
        library.count(&format!(
            "SELECT count(*) FROM audit_log l JOIN audit_entities e ON e.audit_seq = l.seq
             WHERE l.kind = 'circ.issue_discharge_class' AND e.entity_kind = {}
               AND e.entity_id = {}",
            AuditEntity::Patron.number(),
            patron.0
        ))
    };
    assert_eq!((logged(patrons[0]), logged(patrons[4])), (1, 0));
    // A class is not one of the changes of the other page, which reads its own.
    assert_eq!(library.store.batches(1).unwrap(), (Vec::new(), 0));
    assert_eq!(library.store.batch(class, 1).unwrap(), None);
    assert!(library.store.changes_of(patrons[4]).unwrap().is_empty());
    assert_eq!(library.store.classes(1).unwrap().1, 1);
}

/// Item 24b: a loan made between the preview and the writing leaves out only that patron.
#[test]
fn who_borrows_meanwhile_is_left_out_and_the_others_go_on() {
    let library = library();
    library.clerk();
    let (ana, rui) = (library.person("FICT0001"), library.person("FICT0002"));
    let cards = ["FICT0001".to_owned(), "FICT0002".to_owned()];
    let preview = library.store.class_preview(CLERK, &cards).unwrap();
    library.owes(ana, 100, ManualKind::Charge);
    let class = library.class(DischargeKind::OnDate, &preview);
    let page = library.store.class(class, 1).unwrap().unwrap();
    assert_eq!((page.class.asked, page.class.issued), (2, 1));
    assert_eq!(page.left_out[0].0.patron, ana);
    assert!(library.issued(ana).is_empty());
    assert_eq!(library.issued(rui)[0].kind, DischargeKind::OnDate);
    assert!(library.held(rui, 12).is_empty());
}

/// Item 24d: what stands is reversed with one reason, over more than one slice.
#[test]
fn a_class_is_reversed_whole_and_once() {
    let library = library();
    library.clerk();
    let cards: Vec<String> = (0..=SLICE).map(|number| format!("F{number:04}")).collect();
    let patrons: Vec<PatronId> = cards.iter().map(|card| library.person(card)).collect();
    let preview = library.store.class_preview(CLERK, &cards).unwrap();
    let class = library.class(DischargeKind::Closing, &preview);
    let alone = library.issued(patrons[0])[0].id;
    library.reverse(patrons[0], alone, (13, "Voltou")).unwrap();
    assert_eq!(
        library.reverse_class(class, "  "),
        Err(DischargeRefusal::ReasonRequired)
    );
    library.reverse_class(class, "Turma errada").unwrap();
    let page = library.store.class(class, 2).unwrap().unwrap();
    assert_eq!((page.total, page.standing), (SLICE + 1, 0));
    assert!(page.class.reversed.is_some());
    let why = |patron| library.issued(patron)[0].reversed.clone().unwrap().reason;
    assert_eq!(why(patrons[0]).as_deref(), Some("Voltou"));
    assert_eq!(why(patrons[SLICE]).as_deref(), Some("Turma errada"));
    assert_eq!(library.count("SELECT count(*) FROM patron_restrictions"), 0);
    assert_eq!(
        library.count("SELECT count(*) FROM patrons WHERE expires = '2099-12-31'"),
        51
    );
    assert_eq!(
        library.reverse_class(class, "De novo"),
        Err(DischargeRefusal::ClassReversed)
    );
    assert_eq!(
        library.reverse_class(BatchId(99), "Nada"),
        Err(DischargeRefusal::UnknownClass)
    );
}

#[test]
fn a_class_is_refused_where_none_is_issued_and_after_it_ended() {
    let library = library();
    library.clerk();
    let ana = library.person("FICT0001");
    let preview = library
        .store
        .class_preview(CLERK, &["FICT0001".to_owned()])
        .unwrap();
    let class = library.class(DischargeKind::OnDate, &preview);
    let issue = |patrons| {
        let command = DischargeClassCommand::Issue {
            class,
            patrons,
            last: true,
            desk: library.branch,
            at: at(12),
        };
        match library
            .store
            .circulate(CLERK, CirculationCommand::DischargeClass(command))
        {
            Err(CirculationDeskError::Refused(CirculationRefusal::Discharge(refusal))) => refusal,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(issue(vec![ana]), DischargeRefusal::ClassEnded);
    assert_eq!(issue(Vec::new()), DischargeRefusal::ClassSize);
    assert_eq!(issue(vec![ana; SLICE + 1]), DischargeRefusal::ClassSize);
    library.sql("UPDATE circulation_settings SET use_discharge = 0");
    let refused = issue_all(
        &library.store,
        CLERK,
        DischargeKind::OnDate,
        &preview,
        (library.branch, &at(12)),
    );
    assert!(matches!(
        refused,
        Err(CirculationDeskError::Refused(
            CirculationRefusal::Discharge(DischargeRefusal::NotOffered)
        ))
    ));
    assert_eq!(library.store.classes(1).unwrap().1, 1);
}
