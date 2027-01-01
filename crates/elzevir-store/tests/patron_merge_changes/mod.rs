// SPDX-License-Identifier: GPL-3.0-or-later
//! What of a merged record does not come as it was: the history of a patron who keeps none,
//! two holds that ask for the same thing, and the guarantor links
//! (docs/specs/circulation/patrons.md, items 33a to 33c).

use elzevir_domain::guarantor::{GuaranteeLimits, GuaranteeRule, Guarantor};

use super::*;

impl Library {
    fn keeps_history(&self, patron: PatronId) {
        submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::SetReadingHistory {
                patron,
                reading_history: ReadingHistory::Kept,
            }),
        );
    }

    /// One returned loan and one ended hold that name `patron`.
    fn has_history(&self, patron: PatronId) {
        let db = self.database();
        db.execute(
            "INSERT INTO returned_loans (item_id, patron_id, branch_id, issued_at, due, on_site,
                 returned_at, return_branch_id)
             SELECT max(id), ?1, ?2, ?3, ?3, 0, ?3, ?2 FROM items",
            params![patron.0, self.central.0, AT],
        )
        .unwrap();
        db.execute(
            "INSERT INTO ended_holds (patron_id, instance_id, pickup_id, placed_on, ended_at, outcome)
             VALUES (?1, ?2, ?3, '2026-12-01', ?4, 'FILLED')",
            params![patron.0, self.instance.0, self.central.0, AT],
        )
        .unwrap();
    }

    fn named_history(&self, patron: PatronId) -> (i64, i64) {
        (
            self.count(
                "SELECT count(*) FROM returned_loans WHERE patron_id = ?1",
                patron,
            ),
            self.count(
                "SELECT count(*) FROM ended_holds WHERE patron_id = ?1",
                patron,
            ),
        )
    }

    /// A hold of `patron` in place `priority`; `item` for one on that Item only.
    fn holds(&self, patron: PatronId, priority: i64, item: Option<i64>) -> i64 {
        let db = self.database();
        db.execute(
            "INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on,
                 created_at, item_id, item_level)
             VALUES (?1, ?2, ?3, ?4, '2026-12-01', ?5, ?6, ?6 IS NOT NULL)",
            params![
                patron.0,
                self.instance.0,
                self.central.0,
                priority,
                AT,
                item
            ],
        )
        .unwrap();
        db.last_insert_rowid()
    }

    /// The hold waits on the shelf for its patron.
    fn set_aside(&self, hold: i64) {
        self.database()
            .execute(
                "UPDATE holds SET found = 'W', priority = 0, waiting_since = '2026-12-04',
                     item_id = (SELECT max(id) FROM items) WHERE id = ?1",
                [hold],
            )
            .unwrap();
    }

    /// Each open hold: its number, its patron and its place.
    fn queue(&self) -> Vec<(i64, i64, i64)> {
        self.database()
            .prepare("SELECT id, patron_id, priority FROM holds ORDER BY priority, id")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn rule(&self, name: &str, value: &str) {
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey::default(),
                values: [(name.to_owned(), Some(value.to_owned()))].into(),
            })),
        );
    }

    /// The category has guarantors, and its patrons may be guarantors.
    fn has_guarantors(&self) {
        submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(
                CategoryChange::SetGuarantee {
                    category: self.adults,
                    rule: GuaranteeRule::Allowed,
                    may_guarantee: true,
                    limits: GuaranteeLimits::default(),
                },
            )),
        );
    }

    fn answers_for(&self, guarantee: PatronId, guarantors: Vec<Guarantor>) {
        submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::SetGuarantors {
                patron: guarantee,
                guarantors,
                read: None,
            }),
        );
    }

    /// Every link: who has the guarantor, and the guarantor or the name of the outsider.
    fn links(&self) -> Vec<(i64, Option<i64>, Option<String>)> {
        self.database()
            .prepare(
                "SELECT guarantee_id, guarantor_id, name FROM patron_guarantors
                 ORDER BY guarantee_id, guarantor_id IS NULL, guarantor_id",
            )
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn surname(&self, patron: PatronId, surname: &str) {
        self.database()
            .execute(
                "UPDATE patrons SET surname = ?2 WHERE id = ?1",
                params![patron.0, surname],
            )
            .unwrap();
    }
}

fn patron(patron: PatronId) -> Guarantor {
    Guarantor::Patron {
        patron,
        relationship: String::new(),
    }
}

/// The four pairs of who keeps a history and who does not: what the kept record chose holds.
#[test]
fn the_history_follows_the_choice_of_the_record_kept() {
    for (keeper_keeps, merged_keeps) in [(false, false), (false, true), (true, false), (true, true)]
    {
        let library = Library::open();
        let keeper = library.patron("100", None);
        let merged = library.patron("200", None);
        library.lend(keeper, "X1");
        for (patron, keeps) in [(keeper, keeper_keeps), (merged, merged_keeps)] {
            if keeps {
                library.keeps_history(patron);
            }
        }
        library.has_history(merged);
        let done = library.merge(keeper, "200").unwrap();
        let (named, unnamed) = if keeper_keeps { (1, 0) } else { (0, 1) };
        assert_eq!(library.named_history(keeper), (named, named));
        assert_eq!(
            (done.changed.unnamed_loans, done.changed.unnamed_holds),
            (unnamed, unnamed),
            "kept: {keeper_keeps}, merged: {merged_keeps}"
        );
        // The rows stay for the statistics.
        assert_eq!(
            library.count("SELECT count(*) FROM returned_loans WHERE ?1 > 0", keeper),
            1
        );
    }
}

#[test]
fn of_two_holds_on_the_same_title_the_better_place_stays() {
    // The duplicate in front, then the record kept in front.
    for (first, last) in [("200", "100"), ("100", "200")] {
        let library = Library::open();
        let cards = [library.patron("100", None), library.patron("200", None)];
        let of = |card: &str| if card == "100" { cards[0] } else { cards[1] };
        let other = library.patron("300", None);
        library.lend(other, "X1");
        let better = library.holds(of(first), 1, None);
        let middle = library.holds(other, 2, None);
        library.holds(of(last), 3, None);
        let after = library.patron("400", None);
        let behind = library.holds(after, 4, None);
        let done = library.merge(cards[0], "200").unwrap();
        assert_eq!(done.changed.ended_holds, ["Dom Casmurro"]);
        assert_eq!(
            library.queue(),
            [
                (better, cards[0].0, 1),
                (middle, other.0, 2),
                (behind, after.0, 3)
            ]
        );
        let ended = library.count(
            "SELECT count(*) FROM ended_holds WHERE outcome = 'CANCELLED' AND ?1 > 0",
            cards[0],
        );
        assert_eq!(ended, 1);
    }
}

#[test]
fn a_hold_set_aside_stays_and_two_set_aside_both_stay() {
    let library = Library::open();
    let keeper = library.patron("100", None);
    let merged = library.patron("200", None);
    library.lend(library.patron("300", None), "X1");
    let queued = library.holds(keeper, 1, None);
    let aside = library.holds(merged, 2, None);
    library.set_aside(aside);
    let done = library.merge(keeper, "200").unwrap();
    assert_eq!(library.queue(), [(aside, keeper.0, 0)]);
    assert_eq!(done.changed.ended_holds.len(), 1);

    let third = library.patron("500", None);
    let also = library.holds(third, 1, None);
    library.set_aside(also);
    let done = library.merge(keeper, "500").unwrap();
    assert_eq!(library.queue(), [(aside, keeper.0, 0), (also, keeper.0, 0)]);
    assert_eq!(done.changed, MergeChanges::default());
    assert!(queued < aside);
}

#[test]
fn holds_that_ask_for_different_things_and_those_the_rule_allows_stay() {
    // On the title and on one Item of it.
    let library = Library::open();
    let keeper = library.patron("100", None);
    let merged = library.patron("200", None);
    library.lend(library.patron("300", None), "X1");
    library.holds(keeper, 1, None);
    library.holds(merged, 2, Some(1));
    assert_eq!(
        library.merge(keeper, "200").unwrap().changed,
        MergeChanges::default()
    );
    assert_eq!(library.queue().len(), 2);

    // The library lets one patron hold a title twice.
    let library = Library::open();
    library.rule("holds_per_record", "2");
    let keeper = library.patron("100", None);
    let merged = library.patron("200", None);
    library.lend(library.patron("300", None), "X1");
    library.holds(keeper, 1, None);
    library.holds(merged, 2, None);
    // Never two on the same Item, whatever the rule.
    library.holds(keeper, 3, Some(1));
    library.holds(merged, 4, Some(1));
    let done = library.merge(keeper, "200").unwrap();
    assert_eq!(done.changed.ended_holds.len(), 1);
    assert_eq!(library.queue().len(), 3);
}

#[test]
fn the_child_of_the_record_that_goes_keeps_a_guarantor() {
    let library = Library::open();
    library.has_guarantors();
    let keeper = library.patron("100", None);
    let merged = library.patron("200", None);
    let child = library.patron("300", None);
    let both = library.patron("400", None);
    library.answers_for(child, vec![patron(merged)]);
    // A child of both records ends with one link.
    library.answers_for(both, vec![patron(merged), patron(keeper)]);
    let done = library.merge(keeper, "200").unwrap();
    assert_eq!(done.changed, MergeChanges::default());
    assert_eq!(
        library.links(),
        [
            (child.0, Some(keeper.0), None),
            (both.0, Some(keeper.0), None)
        ]
    );
}

#[test]
fn the_guarantors_of_the_record_that_goes_come_too() {
    let library = Library::open();
    library.has_guarantors();
    let keeper = library.patron("100", None);
    let merged = library.patron("200", None);
    let mother = library.patron("300", None);
    let outside = |name: &str| Guarantor::Outside {
        name: name.to_owned(),
        relationship: String::new(),
    };
    library.answers_for(keeper, vec![outside("Bia Modelo")]);
    library.answers_for(merged, vec![patron(mother), outside("Caio Modelo")]);
    let done = library.merge(keeper, "200").unwrap();
    // One person outside the library at most: the one of the record kept stays.
    assert_eq!(done.changed.guarantors_left.names, ["Caio Modelo"]);
    assert_eq!(
        library.links(),
        [
            (keeper.0, Some(mother.0), None),
            (keeper.0, None, Some("Bia Modelo".to_owned()))
        ]
    );
}

#[test]
fn a_link_the_rules_do_not_let_move_is_told_by_name() {
    let library = Library::open();
    library.has_guarantors();
    let keeper = library.patron("100", None);
    let merged = library.patron("200", None);
    let child = library.patron("300", None);
    let mother = library.patron("400", None);
    library.surname(child, "Filha");
    library.surname(mother, "Mãe");
    // Who has a guarantor may not be one, and the other way round.
    library.answers_for(keeper, vec![patron(mother)]);
    library.answers_for(child, vec![patron(merged)]);
    let done = library.merge(keeper, "200").unwrap();
    assert_eq!(done.changed.guarantees_left.names, ["Ana Filha"]);
    assert_eq!(library.links(), [(keeper.0, Some(mother.0), None)]);

    let library = Library::open();
    library.has_guarantors();
    let keeper = library.patron("100", None);
    let merged = library.patron("200", None);
    let child = library.patron("300", None);
    let mother = library.patron("400", None);
    library.surname(mother, "Mãe");
    library.answers_for(child, vec![patron(keeper)]);
    library.answers_for(merged, vec![patron(mother)]);
    let done = library.merge(keeper, "200").unwrap();
    assert_eq!(done.changed.guarantors_left.names, ["Ana Mãe"]);
    assert_eq!(library.links(), [(child.0, Some(keeper.0), None)]);
}
