// SPDX-License-Identifier: GPL-3.0-or-later
//! The ages of a patron category (docs/specs/circulation/category-ages.md).

use askama::Template;

use crate::I18n;

/// The ages of a category, as typed or as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryAgesForm {
    /// The least age.
    pub from: String,
    /// The greatest age.
    pub to: String,
}

/// `/equipe/leitores/categorias/{id}/idades` (items 1 to 3).
#[derive(Template)]
#[template(path = "staff_category_ages.html")]
pub struct StaffCategoryAges<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's anti-forgery token.
    pub csrf: &'a str,
    /// The category.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// The mark of the rule as read, which the form sends back.
    pub read: String,
    /// The fields.
    pub form: CategoryAgesForm,
    /// The greatest age a field takes.
    pub max_age: u32,
    /// The categories that may come next: number, name with the ages, and whether it is the
    /// one chosen.
    pub others: Vec<(i64, String, bool)>,
    /// Whether it was just saved.
    pub saved: bool,
    /// Fluent key of the refusal.
    pub refused: Option<&'static str>,
}

/// The line of the record of a patron whose age is not one of the category's (item 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsideAgesLine {
    /// The age, the category and its ages.
    pub text: String,
    /// Whether this operator may edit the record.
    pub edit: bool,
}
