// SPDX-License-Identifier: GPL-3.0-or-later
//! What the public searched for and did not find
//! (docs/specs/opac/searches-without-result.md, items 12 to 17): the list, the terms marked
//! as noise and the authority a term leads to.

use askama::Template;

use crate::I18n;

/// One term of the list.
pub struct MissedTermView {
    /// The words.
    pub term: String,
    /// How many searches.
    pub searches: u64,
    /// On how many days.
    pub days: u64,
    /// The last of them.
    pub last: String,
    /// What the same search finds now, in words.
    pub now: String,
    /// Where the same search opens in the OPAC, when it finds something now.
    pub found: Option<String>,
    /// The form of a purchase suggestion, for who works them.
    pub suggest: Option<String>,
    /// The page that leads the term to an authority, for who catalogs.
    pub authority: Option<String>,
    /// Whether the focus starts on its first action.
    pub focused: bool,
}

/// One period the list may show.
pub struct MissedPeriodView {
    /// Its address.
    pub href: String,
    /// Its name.
    pub text: String,
    /// Whether it is shown.
    pub current: bool,
}

/// `GET /equipe/portal/buscas-sem-resultado`.
#[derive(Template)]
#[template(path = "staff_missed_searches.html")]
pub struct MissedSearchesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The periods.
    pub periods: Vec<MissedPeriodView>,
    /// The days of the period shown.
    pub days: u16,
    /// The page shown, from 1.
    pub page: usize,
    /// How many terms there are, in words.
    pub total: String,
    /// For how long they are kept.
    pub kept: MissedKeptView,
    /// The page's terms.
    pub rows: Vec<MissedTermView>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
    /// What the last action did.
    pub notice: Option<String>,
    /// The term just marked as noise, which may be counted again.
    pub marked: Option<String>,
}

impl MissedSearchesPage<'_> {
    /// An action's name for a screen reader, which says of which term.
    fn of(&self, key: &str, term: &str) -> String {
        self.t.get_with(key, "term", term)
    }
}

/// A term marked as noise.
pub struct NoiseTermView {
    /// The words.
    pub term: String,
    /// The day of the mark.
    pub marked: String,
}

/// `GET /equipe/portal/buscas-sem-resultado/ruido`.
#[derive(Template)]
#[template(path = "staff_missed_noise.html")]
pub struct MissedNoisePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What a mark does, and for how long.
    pub intro: String,
    /// How many terms are marked, in words.
    pub total: String,
    /// The terms.
    pub rows: Vec<NoiseTermView>,
    /// What the last action did.
    pub notice: Option<String>,
}

impl MissedNoisePage<'_> {
    fn again_label(&self, term: &str) -> String {
        self.t.get_with("missed-count-again-of", "term", term)
    }
}

/// For how long the counts are kept.
pub struct MissedKeptView {
    /// The period, in words.
    pub text: String,
    /// The address of the choice, for whoever may change it.
    pub choice: Option<String>,
}

/// An authority a term may lead to.
pub struct MissedAuthorityView {
    /// The number of the authority.
    pub id: i64,
    /// Its heading.
    pub heading: String,
    /// How many Works name it, in words.
    pub works: String,
}

/// The authorities of one class that were found.
pub struct MissedAuthorityGroup {
    /// `agente` or `assunto`, as the form sends it.
    pub class: &'static str,
    /// The class and how many were found, in words.
    pub heading: String,
    /// The first ones.
    pub rows: Vec<MissedAuthorityView>,
}

/// `GET /equipe/portal/buscas-sem-resultado/autoridade`.
#[derive(Template)]
#[template(path = "staff_missed_authority.html")]
pub struct MissedAuthorityPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The words the public searched.
    pub term: String,
    /// The start of the heading typed.
    pub query: String,
    /// What was found, by class.
    pub groups: Vec<MissedAuthorityGroup>,
    /// Why the term was not added.
    pub refused: Option<String>,
}

impl MissedAuthorityPage<'_> {
    /// The button's name for a screen reader, which says of which authority.
    fn choose_label(&self, heading: &str) -> String {
        self.t
            .get_with("missed-authority-choose-of", "heading", heading)
    }
}
