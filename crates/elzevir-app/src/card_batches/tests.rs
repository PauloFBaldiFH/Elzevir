// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::BTreeSet;

use elzevir_domain::patron::PatronId;

use super::{
    CardBatchCommand, CardBatchId, CardBatchRefusal, CardBatchSummary, CardEntryId, CardList,
    CardListRefusal, Direction, MAX_ENTRIES, MAX_LINES, offered, within_limit,
};
use crate::label_batches::{duplicates, moved};

fn patrons(count: usize) -> Vec<PatronId> {
    (0..i64::try_from(count).unwrap()).map(PatronId).collect()
}

#[test]
fn a_batch_holds_at_most_a_thousand_entries() {
    assert_eq!(MAX_ENTRIES, 1_000);
    assert_eq!(within_limit(999, &patrons(1)).unwrap().len(), 1);
    assert_eq!(
        within_limit(990, &patrons(11)),
        Err(CardBatchRefusal::TooMany {
            has: 990,
            adding: 11
        })
    );
    let create = CardBatchCommand::Create {
        description: None,
        patrons: patrons(1_001),
    };
    assert_eq!(
        create.checked(),
        Err(CardBatchRefusal::TooMany {
            has: 0,
            adding: 1_001
        })
    );
}

#[test]
fn descriptions_are_trimmed_and_limited() {
    let described = |text: &str| {
        CardBatchCommand::Describe {
            batch: CardBatchId(4),
            description: Some(text.to_owned()),
        }
        .checked()
    };
    assert_eq!(
        described("  New class  "),
        Ok(CardBatchCommand::Describe {
            batch: CardBatchId(4),
            description: Some("New class".to_owned()),
        })
    );
    assert_eq!(
        described("   "),
        Ok(CardBatchCommand::Describe {
            batch: CardBatchId(4),
            description: None,
        })
    );
    assert_eq!(
        described(&"é".repeat(501)),
        Err(CardBatchRefusal::DescriptionTooLong)
    );
    assert!(described(&"é".repeat(500)).is_ok());
}

#[test]
fn adding_removing_or_moving_nothing_is_refused() {
    let batch = CardBatchId(1);
    for command in [
        CardBatchCommand::Add {
            batch,
            patrons: Vec::new(),
        },
        CardBatchCommand::Remove {
            batch,
            entries: Vec::new(),
        },
        CardBatchCommand::Move {
            batch,
            entries: Vec::new(),
            direction: Direction::Up,
        },
    ] {
        assert_eq!(command.checked(), Err(CardBatchRefusal::NothingChosen));
    }
    assert!(
        CardBatchCommand::Create {
            description: None,
            patrons: Vec::new()
        }
        .checked()
        .is_ok()
    );
}

#[test]
fn the_label_batch_rules_serve_card_entries() {
    let batch = [
        (CardEntryId(1), PatronId(7)),
        (CardEntryId(2), PatronId(8)),
        (CardEntryId(3), PatronId(7)),
    ];
    assert_eq!(duplicates(&batch), [CardEntryId(3)]);
    let order = [CardEntryId(1), CardEntryId(2), CardEntryId(3)];
    let chosen: BTreeSet<CardEntryId> = [CardEntryId(3)].into_iter().collect();
    assert_eq!(
        moved(&order, &chosen, Direction::Up),
        [CardEntryId(1), CardEntryId(3), CardEntryId(2)]
    );
}

#[test]
fn the_short_list_offers_the_recently_changed_first() {
    let batch = |id: i64, changed_at: &str| CardBatchSummary {
        id: CardBatchId(id),
        description: None,
        entries: 0,
        changed_at: changed_at.to_owned(),
        changed_by: None,
    };
    let mut batches: Vec<CardBatchSummary> = (1..=12)
        .map(|id| batch(id, &format!("2026-12-{:02}T10:00:00Z", 13 - id)))
        .collect();
    batches.push(batch(13, "2026-12-30T10:00:00Z"));
    let ids: Vec<i64> = offered(batches).iter().map(|batch| batch.id.0).collect();
    assert_eq!(ids, [13, 1, 2, 3, 4, 5, 6, 7, 8, 9, 12, 11, 10]);
}

#[test]
fn a_pasted_list_keeps_each_card_number_once_in_order() {
    let list = CardList::read("  FIC-2\tFIC-1\nFIC-2\r\n fic-1 FIC-2 ").unwrap();
    assert_eq!(
        list.numbers,
        ["FIC-2", "FIC-1", "fic-1"],
        "case counts, as stored"
    );
    assert_eq!(list.repeated, 2);
    assert_eq!(CardList::read(" \n\t"), Err(CardListRefusal::Empty));
    let many = "1 ".repeat(MAX_LINES + 1);
    assert_eq!(
        CardList::read(&many),
        Err(CardListRefusal::TooManyLines(MAX_LINES + 1))
    );
    assert_eq!(
        CardList::read(&"1 ".repeat(MAX_LINES)).unwrap().repeated,
        MAX_LINES - 1
    );
}

fn card_data() -> super::PatronCardData {
    super::PatronCardData {
        given_name: Some("Lia".to_owned()),
        surname: "Fictícia".to_owned(),
        card_number: "FIC-5".to_owned(),
        category: "Leitores".to_owned(),
        home_branch: "Central".to_owned(),
        enrolled: jiff::civil::date(2026, 2, 2),
        expires: Some(jiff::civil::date(2027, 3, 12)),
        fields: vec![(
            4,
            vec![
                super::PrintedValue::Text("Turma A".to_owned()),
                super::PrintedValue::Date(jiff::civil::date(2026, 12, 1)),
            ],
        )],
    }
}

#[test]
fn a_patron_s_card_values_are_written_in_the_design_s_language() {
    use elzevir_domain::card_design::{CardLanguage, CardPart};
    let data = card_data();
    let portuguese = data.values(CardLanguage::PortugueseBrazil);
    assert_eq!(
        portuguese.value(&CardPart::FullName).unwrap(),
        "Lia Fictícia"
    );
    assert_eq!(portuguese.value(&CardPart::GivenName).unwrap(), "Lia");
    assert_eq!(
        portuguese.value(&CardPart::EnrolledOn).unwrap(),
        "02/02/2026"
    );
    assert_eq!(
        portuguese.value(&CardPart::ExpiresOn).unwrap(),
        "12/03/2027"
    );
    assert_eq!(
        portuguese.value(&CardPart::AdditionalField(4)).unwrap(),
        "Turma A, 01/12/2026"
    );
    let english = data.values(CardLanguage::English);
    assert_eq!(english.value(&CardPart::ExpiresOn).unwrap(), "3/12/2027");
    assert_eq!(english.value(&CardPart::AdditionalField(5)), None);

    let no_given = super::PatronCardData {
        given_name: None,
        expires: None,
        ..card_data()
    };
    let values = no_given.values(CardLanguage::English);
    assert_eq!(values.value(&CardPart::FullName).unwrap(), "Fictícia");
    assert_eq!(values.value(&CardPart::GivenName), None);
    assert_eq!(values.value(&CardPart::ExpiresOn), None);
    assert_eq!(no_given.order_key().given_name, "");
}

#[test]
fn a_print_is_recorded_only_with_cards_and_within_the_limit() {
    use crate::print_settings::CardDesignId;
    let print = |cards| CardBatchCommand::Print {
        batch: None,
        cards,
        design: CardDesignId(1),
    };
    assert_eq!(print(0).checked(), Err(CardBatchRefusal::NothingChosen));
    assert_eq!(print(1_000).checked(), Ok(print(1_000)));
    assert_eq!(
        print(1_001).checked(),
        Err(CardBatchRefusal::TooManyCards(1_001))
    );
    assert_eq!(print(3).kind(), "cards.print");
}
