// SPDX-License-Identifier: GPL-3.0-or-later
//! The Cards block: up to six information cards, each written on the page (an icon, a
//! title, a short Markdown text and a link) or a branch's contact, read from the branch
//! registry when the page is drawn (docs/specs/interface/page-builder.md, items 12, 28
//! and 29).

use elzevir_domain::catalog::BranchId;

use crate::page_document::{
    BlockFieldError, DocumentProblem, ShortField, TypedBlock, TypedButton, short_text,
};
use crate::page_hero::PageButton;
use crate::page_links::PageIcon;

/// Most cards of a Cards block (spec, item 28).
pub const MAX_CARDS: usize = 6;

/// Most characters of a card's Markdown text (spec, item 28).
pub const MAX_CARD_TEXT: usize = 2_000;

/// A checked Cards block (spec, item 28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cards {
    /// Its heading, 0 to 120 characters; empty for none.
    pub heading: String,
    /// 1 to [`MAX_CARDS`] cards.
    pub cards: Vec<Card>,
}

/// One card of a Cards block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Card {
    /// A card written on the page.
    Written(WrittenCard),
    /// A branch's contact, drawn from the branch registry when the page is drawn, so a
    /// change there shows everywhere.
    Branch(BranchId),
}

/// A card written on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenCard {
    /// Its icon, if any.
    pub icon: Option<PageIcon>,
    /// Its title, 1 to 80 characters.
    pub title: String,
    /// Its Markdown text, 0 to [`MAX_CARD_TEXT`] characters; empty for none.
    pub text: String,
    /// Its link, if any.
    pub link: Option<PageButton>,
}

impl Cards {
    /// The Cards block typed in `block`. A card slot left wholly empty is no card; a card
    /// whose link label, page and address are all empty has no link.
    ///
    /// # Errors
    /// The card, counted from 1 among the slots, if the problem is in one, and the problem.
    pub fn typed(block: &TypedBlock) -> Result<Self, (Option<usize>, DocumentProblem)> {
        let whole = |problem| (None, problem);
        let heading = short_text(&block.heading, ShortField::Title, false)
            .map_err(|error| whole(DocumentProblem::Block(error)))?;
        let mut cards = Vec::new();
        for (index, typed) in block.buttons.iter().enumerate() {
            if typed.is_empty() {
                continue;
            }
            let card = |problem| (Some(index + 1), problem);
            if cards.len() == MAX_CARDS {
                return Err(card(DocumentProblem::Block(BlockFieldError::TooManyCards)));
            }
            cards.push(Card::typed(typed).map_err(card)?);
        }
        if cards.is_empty() {
            return Err(whole(DocumentProblem::Block(BlockFieldError::NoCards)));
        }
        Ok(Self { heading, cards })
    }

    /// Characters of Markdown its cards hold, counted against the document's limit.
    #[must_use]
    pub fn markdown_chars(&self) -> usize {
        self.cards
            .iter()
            .map(|card| match card {
                Card::Written(card) => card.text.chars().count(),
                Card::Branch(_) => 0,
            })
            .sum()
    }

    /// The branches its contact cards show, in order.
    pub fn branches(&self) -> impl Iterator<Item = BranchId> + '_ {
        self.cards.iter().filter_map(|card| match card {
            Card::Branch(branch) => Some(*branch),
            Card::Written(_) => None,
        })
    }
}

impl Card {
    /// The card typed in a slot.
    ///
    /// # Errors
    /// What is wrong with it.
    fn typed(typed: &TypedButton) -> Result<Self, DocumentProblem> {
        let branch = typed.branch.trim();
        if branch.is_empty() {
            return WrittenCard::typed(typed).map(Self::Written);
        }
        let id = branch
            .parse::<i64>()
            .ok()
            .filter(|id| *id > 0)
            .ok_or(DocumentProblem::UnknownChoice)?;
        // A contact card takes everything from the branch: what was written in the slot
        // would be lost, so it is refused rather than dropped.
        let written = !typed.title.trim().is_empty()
            || !typed.body.trim().is_empty()
            || !typed.icon.is_empty()
            || typed.has_link();
        if written {
            return Err(DocumentProblem::Block(BlockFieldError::BranchCardWritten));
        }
        Ok(Self::Branch(BranchId(id)))
    }
}

impl WrittenCard {
    /// The written card typed in a slot.
    ///
    /// # Errors
    /// What is wrong with it.
    fn typed(typed: &TypedButton) -> Result<Self, DocumentProblem> {
        let title = short_text(&typed.title, ShortField::CardTitle, true)
            .map_err(DocumentProblem::Block)?;
        let text = typed.body.trim();
        if text.chars().count() > MAX_CARD_TEXT {
            return Err(DocumentProblem::Block(BlockFieldError::CardTextTooLong));
        }
        let link = if typed.has_link() {
            Some(PageButton::typed(typed, ShortField::Label)?)
        } else {
            None
        };
        Ok(Self {
            icon: PageIcon::typed(&typed.icon)?,
            title,
            text: text.to_owned(),
            link,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page_document::{BlockType, PageDocument, ShortProblem};

    fn card(title: &str, body: &str) -> TypedButton {
        TypedButton {
            title: title.to_owned(),
            body: body.to_owned(),
            kind: "page".to_owned(),
            ..TypedButton::default()
        }
    }

    fn cards(slots: Vec<TypedButton>) -> TypedBlock {
        TypedBlock {
            buttons: slots,
            ..TypedBlock::empty(BlockType::Cards)
        }
    }

    #[test]
    fn cards_keep_their_text_and_link_and_round_trip() {
        let mut first = card(
            "Horário",
            "- Segunda a sexta: 8h às 20h\n- Sábado: 9h às 13h",
        );
        first.icon = "clock".to_owned();
        let mut second = card("Clube de leitura", "");
        second.label = "Saiba mais".to_owned();
        second.kind = "news".to_owned();
        second.new_tab = true;
        let mut typed = cards(vec![first, TypedButton::default(), second]);
        typed.heading = "Visite-nos".to_owned();
        let document = PageDocument::typed(&[typed]).unwrap();
        let json = document.to_json();
        assert_eq!(
            json,
            r#"{"v":1,"blocks":[{"type":"cards","heading":"Visite-nos","cards":[{"kind":"written","icon":"clock","title":"Horário","text":"- Segunda a sexta: 8h às 20h\n- Sábado: 9h às 13h"},{"kind":"written","title":"Clube de leitura","link":{"label":"Saiba mais","to":{"kind":"news"},"new_tab":true}}]}]}"#
        );
        assert_eq!(PageDocument::from_json(&json).unwrap(), document);
        for odd in [
            r#"{"v":1,"blocks":[{"type":"cards","cards":[{"kind":"written","title":"a","color":"red"}]}]}"#,
            r#"{"v":1,"blocks":[{"type":"cards","cards":[]}]}"#,
            r#"{"v":1,"blocks":[{"type":"cards","cards":[{"kind":"drawn","title":"a"}]}]}"#,
            r#"{"v":1,"blocks":[{"type":"cards","cards":[{"kind":"written","title":""}]}]}"#,
            r#"{"v":1,"blocks":[{"type":"cards","cards":[{"title":"a"}]}]}"#,
        ] {
            assert!(PageDocument::from_json(odd).is_err(), "{odd}");
        }
    }

    #[test]
    fn cards_name_the_card_they_refuse() {
        let six = vec![card("Um", ""); MAX_CARDS];
        assert!(Cards::typed(&cards(six.clone())).is_ok());
        let mut seven = six;
        seven.push(card("Sete", ""));
        assert_eq!(
            Cards::typed(&cards(seven)).unwrap_err(),
            (
                Some(7),
                DocumentProblem::Block(BlockFieldError::TooManyCards)
            )
        );
        assert_eq!(
            Cards::typed(&cards(vec![TypedButton::default()])).unwrap_err(),
            (None, DocumentProblem::Block(BlockFieldError::NoCards))
        );
        assert_eq!(
            Cards::typed(&cards(vec![card("", "Só o texto")])).unwrap_err(),
            (
                Some(1),
                DocumentProblem::Block(BlockFieldError::Short(
                    ShortField::CardTitle,
                    ShortProblem::Empty
                ))
            )
        );
        assert_eq!(
            Cards::typed(&cards(vec![card(&"a".repeat(81), "")]))
                .unwrap_err()
                .1,
            DocumentProblem::Block(BlockFieldError::Short(
                ShortField::CardTitle,
                ShortProblem::TooLong
            ))
        );
        assert!(Cards::typed(&cards(vec![card("Ok", &"x".repeat(MAX_CARD_TEXT))])).is_ok());
        assert_eq!(
            Cards::typed(&cards(vec![card("Ok", &"x".repeat(MAX_CARD_TEXT + 1))]))
                .unwrap_err()
                .1,
            DocumentProblem::Block(BlockFieldError::CardTextTooLong)
        );
        let mut nameless_link = card("Ok", "");
        nameless_link.kind = "outside".to_owned();
        nameless_link.text = "https://biblioteca.example/".to_owned();
        assert_eq!(
            Cards::typed(&cards(vec![nameless_link])).unwrap_err().1,
            DocumentProblem::Block(BlockFieldError::Short(
                ShortField::Label,
                ShortProblem::Empty
            ))
        );
        let mut odd_icon = card("Ok", "");
        odd_icon.icon = "rocket".to_owned();
        assert_eq!(
            Cards::typed(&cards(vec![odd_icon])).unwrap_err(),
            (Some(1), DocumentProblem::UnknownChoice)
        );
    }

    #[test]
    fn card_texts_count_against_the_document() {
        let block = Cards::typed(&cards(vec![card("Um", "abc"), card("Dois", "de")])).unwrap();
        assert_eq!(block.markdown_chars(), 5);
    }

    #[test]
    fn a_branch_card_keeps_only_its_branch() {
        let branch = TypedButton {
            branch: "3".to_owned(),
            kind: "page".to_owned(),
            ..TypedButton::default()
        };
        let typed = cards(vec![branch.clone(), card("Horário", "")]);
        let document = PageDocument::typed(&[typed]).unwrap();
        let json = document.to_json();
        assert_eq!(
            json,
            r#"{"v":1,"blocks":[{"type":"cards","cards":[{"kind":"branch","branch":3},{"kind":"written","title":"Horário"}]}]}"#
        );
        assert_eq!(PageDocument::from_json(&json).unwrap(), document);
        assert_eq!(document.branches(), vec![(1, BranchId(3))]);
        assert!(
            PageDocument::from_json(
                r#"{"v":1,"blocks":[{"type":"cards","cards":[{"kind":"branch","branch":3,"title":"a"}]}]}"#
            )
            .is_err()
        );
        let mut written = branch.clone();
        written.title = "Contato".to_owned();
        assert_eq!(
            Cards::typed(&cards(vec![written])).unwrap_err(),
            (
                Some(1),
                DocumentProblem::Block(BlockFieldError::BranchCardWritten)
            )
        );
        for odd in ["abc", "0", "-2"] {
            let mut odd_branch = branch.clone();
            odd_branch.branch = odd.to_owned();
            assert_eq!(
                Cards::typed(&cards(vec![odd_branch])).unwrap_err(),
                (Some(1), DocumentProblem::UnknownChoice),
                "{odd}"
            );
        }
    }
}
