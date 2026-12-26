// SPDX-License-Identifier: GPL-3.0-or-later
//! What a checkout would give (docs/specs/circulation/loan-simulator.md).

use askama::Template;

use crate::{Choice, I18n, Notice, RuleRow};

/// The simulator, on its own or for one patron.
#[derive(Template)]
#[template(path = "staff_loan_simulator.html")]
pub struct StaffLoanSimulator<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The page's address, which its form asks again.
    pub action: String,
    /// The page to go back to, and its name.
    pub back: (String, String),
    /// The patron, when the simulation is of one.
    pub patron: Option<String>,
    /// The patron categories; empty when the simulation is of a patron.
    pub categories: Vec<Choice>,
    /// The circulation policies.
    pub policies: Vec<Choice>,
    /// The branches of the desk.
    pub branches: Vec<Choice>,
    /// The Item's barcode, as typed.
    pub barcode: String,
    /// The day of the checkout, as the field holds it.
    pub day: String,
    /// Why nothing was simulated.
    pub refused: Option<String>,
    /// What the simulation found.
    pub answer: Option<SimulatorAnswer>,
}

/// What a simulation found, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimulatorAnswer {
    /// The case: the branch whose rules apply, the category and the policy.
    pub case: String,
    /// Whether the checkout would lend.
    pub verdict: String,
    /// The reasons it would refuse or ask, as the desk tells them.
    pub reasons: Vec<Notice>,
    /// When it would be due.
    pub due: String,
    /// When it would be due if the branch never closed, where that differs.
    pub closed: Option<String>,
    /// The rules that apply, each with its source.
    pub rules: Vec<RuleRow>,
}
