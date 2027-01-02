// SPDX-License-Identifier: GPL-3.0-or-later
//! Copies of articles from our own shelves: who may ask for one, of what, how many and for
//! how much (docs/specs/circulation/article-copies.md, section 1).

use elzevir_data::RuleKind;
use serde::{Deserialize, Serialize};

use crate::account::rule_money;
use crate::catalog::{BranchId, Money, PolicyId};
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};
use crate::interlibrary::RequestState;
use crate::patron::PatronCategoryId;

/// The rules this module reads.
pub const KINDS: [RuleKind; 3] = [
    RuleKind::ArticleRequests,
    RuleKind::ArticleRequestFee,
    RuleKind::OpenArticleRequestsLimit,
];

/// What a patron may ask for a copy of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MayCopy {
    /// Nothing.
    No,
    /// The title, or one of its Items.
    Either,
    /// The title, and the library chooses the Item.
    Title,
    /// An Item, which has to be chosen.
    Item,
}

impl MayCopy {
    /// What a rule says; `None` when it says nothing.
    ///
    /// Koha: the values of the circulation rule `article_requests`.
    #[must_use]
    pub fn of_rule(value: &str) -> Option<Self> {
        match value.trim() {
            "no" => Some(Self::No),
            "yes" => Some(Self::Either),
            "bib_only" => Some(Self::Title),
            "item_only" => Some(Self::Item),
            _ => None,
        }
    }

    /// Whether an Item with this answer may be chosen.
    ///
    /// Koha: `Koha::Item::can_article_request`.
    #[must_use]
    pub const fn offers_item(self) -> bool {
        matches!(self, Self::Either | Self::Item)
    }
}

/// What may be asked of a title whose Items answer `items`, one by one, and for which the rule
/// of every policy answers `title` (items 2 and 3).
///
/// Koha: `Koha::Biblio::article_request_type` and `Koha::Biblio::can_article_request`.
#[must_use]
pub fn of_title(title: Option<MayCopy>, items: &[Option<MayCopy>]) -> MayCopy {
    let said = |what| items.contains(&Some(what));
    let joined = [MayCopy::Title, MayCopy::Item, MayCopy::Either, MayCopy::No]
        .into_iter()
        .find(|what| said(*what))
        .or(title)
        .unwrap_or(MayCopy::No);
    match joined {
        // There is nothing to choose.
        MayCopy::Item if items.is_empty() => MayCopy::No,
        joined => joined,
    }
}

/// The answer of the rules for an Item under `policy`.
///
/// Koha: `Koha::Item::article_request_type`.
#[must_use]
pub fn rule_says(
    rules: &[CirculationRule],
    (category, branch): (PatronCategoryId, BranchId),
    policy: PolicyId,
) -> Option<MayCopy> {
    let scope = RuleScopeKey {
        category: Some(category),
        branch: Some(branch),
        policy: Some(policy),
    };
    effective_rule(rules, RuleKind::ArticleRequests, &scope)
        .and_then(|rule| MayCopy::of_rule(&rule.value))
}

/// The answer of the rules for a title, which is of no branch and of no policy.
///
/// Koha: `Koha::Biblio::article_request_type_for_bib`.
#[must_use]
pub fn of_record(rules: &[CirculationRule], category: PatronCategoryId) -> Option<MayCopy> {
    let scope = RuleScopeKey {
        category: Some(category),
        ..RuleScopeKey::default()
    };
    effective_rule(rules, RuleKind::ArticleRequests, &scope)
        .and_then(|rule| MayCopy::of_rule(&rule.value))
}

/// What one more copy costs a patron of `category` at `branch`, if anything (item 6).
///
/// Koha: `Koha::Patron::article_request_fee`.
#[must_use]
pub fn fee(
    rules: &[CirculationRule],
    (category, branch): (PatronCategoryId, BranchId),
) -> Option<Money> {
    let scope = RuleScopeKey {
        category: Some(category),
        branch: Some(branch),
        ..RuleScopeKey::default()
    };
    effective_rule(rules, RuleKind::ArticleRequestFee, &scope)
        .and_then(|rule| rule_money(&rule.value))
        .filter(|fee| fee.0 > 0)
}

/// The limit one more copy has no room under, when `counted` count already (item 5). An empty
/// rule allows none.
///
/// Koha: `Koha::Patron::can_request_article`.
#[must_use]
pub fn limit_reached(
    rules: &[CirculationRule],
    (category, branch): (PatronCategoryId, BranchId),
    counted: u32,
) -> Option<u32> {
    let scope = RuleScopeKey {
        category: Some(category),
        branch: Some(branch),
        ..RuleScopeKey::default()
    };
    let rule = effective_rule(rules, RuleKind::OpenArticleRequestsLimit, &scope)?;
    let limit = rule.value.trim().parse().unwrap_or(0);
    (counted >= limit).then_some(limit)
}

/// Whether a request in `state` counts against the limit: the open ones, and those delivered
/// on the day it is asked (item 5).
///
/// Koha: `Koha::ArticleRequests::filter_by_current`, and the completed of the day.
#[must_use]
pub const fn counts(state: RequestState, ended_today: bool) -> bool {
    state.is_open() || (ended_today && matches!(state, RequestState::Delivered))
}

/// How a copy is delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CopyFormat {
    /// On paper.
    Paper,
    /// As a file.
    File,
}

impl CopyFormat {
    /// Both.
    pub const ALL: [Self; 2] = [Self::Paper, Self::File];

    /// Its name where it is stored.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Paper => "paper",
            Self::File => "file",
        }
    }

    /// The number a report has for it.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Paper => 1,
            Self::File => 2,
        }
    }

    /// The format Koha calls `name`.
    #[must_use]
    pub fn of_koha(name: &str) -> Option<Self> {
        match name {
            "PHOTOCOPY" => Some(Self::Paper),
            "SCAN" => Some(Self::File),
            _ => None,
        }
    }

    /// The format stored as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|format| format.as_str() == name)
    }
}

/// The states a copy goes through, in order.
pub const COPY_STATES: [RequestState; 6] = [
    RequestState::Asked,
    RequestState::Approved,
    RequestState::Promised,
    RequestState::Delivered,
    RequestState::Refused,
    RequestState::Cancelled,
];

/// The ways a library makes copies, in the order it offers them
/// (Koha: `ArticleRequestsSupportedFormats`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyFormats([bool; 2]);

impl CopyFormats {
    /// On paper alone, Koha's default.
    pub const PAPER: Self = Self([true, false]);

    /// The ways of the names joined by commas, as the institution row keeps them.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        Self(CopyFormat::ALL.map(|format| text.split(',').any(|name| name == format.as_str())))
    }

    /// Each way.
    pub fn iter(self) -> impl Iterator<Item = CopyFormat> {
        CopyFormat::ALL
            .into_iter()
            .zip(self.0)
            .filter_map(|(format, made)| made.then_some(format))
    }
}

/// A text of a copy that a library may ask to be filled in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CopyField {
    /// The title of the article.
    Title,
    /// Its author.
    Author,
    /// The volume it is in.
    Volume,
    /// The number of the issue.
    Issue,
    /// The date of the issue.
    Date,
    /// The pages.
    Pages,
    /// The chapters.
    Chapters,
}

impl CopyField {
    /// Every one, in the order of the form.
    pub const ALL: [Self; 7] = [
        Self::Title,
        Self::Author,
        Self::Volume,
        Self::Issue,
        Self::Date,
        Self::Pages,
        Self::Chapters,
    ];

    /// Its name where it is stored, which is Koha's.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Author => "author",
            Self::Volume => "volume",
            Self::Issue => "issue",
            Self::Date => "date",
            Self::Pages => "pages",
            Self::Chapters => "chapters",
        }
    }
}

/// The texts a library asks to be filled in (Koha: `ArticleRequestsMandatoryFields`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CopyFields([bool; 7]);

impl CopyFields {
    /// None, Koha's default.
    pub const NONE: Self = Self([false; 7]);

    /// The texts of the names joined by commas, as the institution row keeps them.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        Self(CopyField::ALL.map(|field| text.split(',').any(|name| name == field.as_str())))
    }

    /// Each text.
    pub fn iter(self) -> impl Iterator<Item = CopyField> {
        CopyField::ALL
            .into_iter()
            .zip(self.0)
            .filter_map(|(field, wanted)| wanted.then_some(field))
    }
}

/// For whom the results of a search lead to asking for a copy
/// (Koha: `ArticleRequestsLinkControl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyLink {
    /// Who may ask for one of that title.
    WhoMay,
    /// Everyone, for every title.
    Always,
}

impl CopyLink {
    /// Its name where it is stored.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WhoMay => "calc",
            Self::Always => "always",
        }
    }

    /// The one stored as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::WhoMay, Self::Always]
            .into_iter()
            .find(|link| link.as_str() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHO: (PatronCategoryId, BranchId) = (PatronCategoryId(2), BranchId(1));

    fn rule(kind: RuleKind, policy: Option<i64>, value: &str) -> CirculationRule {
        CirculationRule {
            kind,
            scope: RuleScopeKey {
                policy: policy.map(PolicyId),
                ..RuleScopeKey::default()
            },
            value: value.to_owned(),
        }
    }

    #[test]
    fn the_rule_of_the_policy_comes_before_that_of_every_policy() {
        let rules = [
            rule(RuleKind::ArticleRequests, None, "bib_only"),
            rule(RuleKind::ArticleRequests, Some(3), "yes"),
        ];
        assert_eq!(rule_says(&rules, WHO, PolicyId(3)), Some(MayCopy::Either));
        assert_eq!(rule_says(&rules, WHO, PolicyId(4)), Some(MayCopy::Title));
        assert_eq!(of_record(&rules, WHO.0), Some(MayCopy::Title));
        assert_eq!(of_record(&[], WHO.0), None);
        assert_eq!(MayCopy::of_rule("maybe"), None);
    }

    #[test]
    fn a_fee_of_nothing_is_no_fee() {
        for (value, charged) in [("", None), ("0", None), ("2.50", Some(Money(250)))] {
            let rules = [rule(RuleKind::ArticleRequestFee, None, value)];
            assert_eq!(fee(&rules, WHO), charged, "{value}");
        }
        assert_eq!(fee(&[], WHO), None);
    }

    #[test]
    fn what_a_library_keeps_by_name_is_read_back() {
        let wanted = CopyFields::from_text("pages,title,colour");
        let wanted: Vec<_> = wanted.iter().collect();
        assert_eq!(wanted, [CopyField::Title, CopyField::Pages]);
        assert_eq!(CopyFields::from_text(""), CopyFields::NONE);
        assert_eq!(CopyFormats::from_text("paper"), CopyFormats::PAPER);
        let made: Vec<_> = CopyFormats::from_text("file,paper").iter().collect();
        assert_eq!(made, CopyFormat::ALL);
        for link in [CopyLink::WhoMay, CopyLink::Always] {
            assert_eq!(CopyLink::from_name(link.as_str()), Some(link));
        }
    }

    #[test]
    fn a_format_is_read_back_by_its_name() {
        for format in CopyFormat::ALL {
            assert_eq!(CopyFormat::from_name(format.as_str()), Some(format));
        }
        assert_eq!(CopyFormat::of_koha("SCAN"), Some(CopyFormat::File));
        assert_eq!(CopyFormat::of_koha("FAX"), None);
    }
}
