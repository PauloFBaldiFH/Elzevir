// SPDX-License-Identifier: GPL-3.0-or-later
//! The stations where patrons serve themselves (docs/specs/circulation/self-service.md): their
//! own screens, and those under Administration.

use askama::Template;

use crate::{I18n, TerminalChoice};

/// How much later than the screen's own time a page without its script asks again, in seconds:
/// the visit is over by then.
const LATER: u16 = 31;

/// What the screen asks about the book just read.
pub enum StationAsk {
    /// It is on loan to who is here: renew it, or give it back.
    Yours {
        /// Its barcode.
        barcode: String,
        /// Whether the station takes books back.
        gives_back: bool,
    },
    /// The loan costs this.
    Costs {
        /// Its barcode.
        barcode: String,
        /// How much, in cents.
        cents: i64,
    },
    /// The patron owes more than the limit, and may borrow by confirming it. Only on a device
    /// of their own.
    WithDebt {
        /// Its barcode.
        barcode: String,
        /// What the loan costs besides, in cents.
        cents: Option<i64>,
    },
}

/// What the screen says of what was just done.
pub struct StationAnswer {
    /// In words.
    pub text: String,
    /// The rest of it: why, or where to put the book.
    pub detail: Option<String>,
    /// Whether it was not done.
    pub refused: bool,
    /// Whether it is about a book, whose field then takes the focus.
    pub of_book: bool,
    /// What it asks.
    pub ask: Option<StationAsk>,
}

/// A book of the visit or on loan to the patron.
pub struct StationBook {
    /// Its barcode.
    pub barcode: String,
    /// Its title.
    pub title: String,
    /// Until when.
    pub due: String,
    /// Whether that has passed.
    pub late: bool,
    /// Whether it may be renewed here.
    pub renews: bool,
}

/// What came of several books read in one go.
#[derive(Default)]
pub struct StationBatch {
    /// A line for each.
    pub lines: Vec<StationAnswer>,
    /// The barcodes of those that cost something, which wait for a "yes".
    pub barcodes: Vec<String>,
    /// What each of them costs, in cents and in the same order, with spaces between.
    pub accepted: String,
    /// What they cost together, in words; `None` when none costs.
    pub total: Option<String>,
}

/// A hold of the patron.
pub struct StationHold {
    /// Its title.
    pub title: String,
    /// Where it is picked up.
    pub pickup: String,
    /// Where it stands.
    pub status: String,
    /// Whether it waits for the patron now.
    pub ready: bool,
}

/// The screen of a patron who borrows on a device of their own.
#[derive(Template)]
#[template(path = "opac_own_device.html")]
pub struct OpacOwnDevice<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the forms.
    pub csrf: &'a str,
    /// What was just done.
    pub said: Option<StationAnswer>,
}

/// The screen of a browser that is no station yet, or whose station is off.
#[derive(Template)]
#[template(path = "station_code.html")]
pub struct StationCode<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the form.
    pub csrf: &'a str,
    /// Whether the station is off for a while.
    pub off: bool,
    /// What became of the last code.
    pub said: Option<String>,
}

/// The first screen of a station.
#[derive(Template)]
#[template(path = "station_start.html")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts of the screen, each drawn on its own"
)]
pub struct StationStart<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the forms.
    pub csrf: &'a str,
    /// The name of the station.
    pub name: &'a str,
    /// Whether it lends.
    pub lends: bool,
    /// Whether it takes books back.
    pub takes_back: bool,
    /// Whether the card asks for the password.
    pub asks_password: bool,
    /// After how many seconds what it says clears; `None` when it says nothing.
    pub idle_seconds: Option<u16>,
    /// Whether the field of the book takes the focus.
    pub starts_at_book: bool,
    /// What was just done.
    pub said: Option<StationAnswer>,
}

/// The screen of a visit.
#[derive(Template)]
#[template(path = "station_visit.html")]
pub struct StationVisit<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the forms.
    pub csrf: &'a str,
    /// The name of the station.
    pub name: &'a str,
    /// The first name of the patron.
    pub greeting: &'a str,
    /// After how many seconds without use it clears.
    pub idle_seconds: u16,
    /// What was just done.
    pub said: Option<StationAnswer>,
    /// What came of several books read in one go.
    pub batch: Option<StationBatch>,
    /// Whether the patron may read several books in one go.
    pub several: bool,
    /// What was lent in the visit.
    pub lent: Vec<StationBook>,
    /// The loans, when they show.
    pub loans: Option<Vec<StationBook>>,
    /// The holds, when they show.
    pub holds: Option<Vec<StationHold>>,
    /// Whether the station takes books back.
    pub takes_back: bool,
}

/// The screen after "Finish".
#[derive(Template)]
#[template(path = "station_end.html")]
pub struct StationEnd<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The name of the station.
    pub name: &'a str,
    /// After how many seconds it clears.
    pub idle_seconds: u16,
    /// How many books were lent, in words.
    pub total: String,
    /// When.
    pub day: String,
    /// The books.
    pub lent: Vec<StationBook>,
}

/// A station as the list shows it.
pub struct StationRow {
    /// The address of its page.
    pub url: String,
    /// Its name.
    pub name: String,
    /// Its branch.
    pub branch: String,
    /// What it does.
    pub does: String,
    /// Whether a browser is it.
    pub browser: String,
    /// Whether it waits for one, which somebody has to do.
    pub waits: bool,
    /// When it was last used.
    pub last: Option<String>,
}

/// `GET /equipe/admin/estacoes`.
#[derive(Template)]
#[template(path = "staff_stations.html")]
pub struct StationsPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// How many there are, in words.
    pub total: String,
    /// The stations, by name.
    pub rows: Vec<StationRow>,
    /// What the last command did, and whether it was refused.
    pub notice: Option<(String, bool)>,
}

/// A field of the form of a station.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StationField {
    /// The name.
    Name,
    /// The branch.
    Branch,
    /// What it does.
    Does,
    /// The seconds without use.
    Idle,
}

/// The browser of a station.
pub struct StationBrowser {
    /// Whether there is one, in words.
    pub now: String,
    /// Whether there is one.
    pub authorized: bool,
    /// The code just given.
    pub code: Option<String>,
    /// What to do with it, and for how long it works.
    pub minutes: String,
}

/// `GET /equipe/admin/estacoes/nova` and `GET /equipe/admin/estacoes/{id}`.
#[derive(Template)]
#[template(path = "staff_station.html")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts of the form, each drawn on its own"
)]
pub struct StationPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The title.
    pub heading: String,
    /// Where the form is sent.
    pub action: String,
    /// The version the form edits; `None` for a new station.
    pub row_version: Option<i64>,
    /// The name typed.
    pub name: String,
    /// The branches.
    pub branches: Vec<TerminalChoice>,
    /// Whether it lends.
    pub lends: bool,
    /// Whether it takes books back.
    pub takes_back: bool,
    /// Whether the card alone identifies.
    pub card_alone: bool,
    /// Whether the loans show without being asked for.
    pub shows_loans: bool,
    /// Whether the holds show without being asked for.
    pub shows_holds: bool,
    /// Whether it renews for who owes.
    pub renews_owing: bool,
    /// The categories of patrons, and whether those of each read several books in one go.
    pub several: Vec<TerminalChoice>,
    /// Seconds without use until it clears.
    pub idle_seconds: u16,
    /// The fewest of them.
    pub shortest: u16,
    /// The most of them.
    pub longest: u16,
    /// Whether it is on.
    pub active: bool,
    /// Its browser; `None` for a new station.
    pub browser: Option<StationBrowser>,
    /// Whether the form holds what was not saved.
    pub unsaved: bool,
    /// Why it was refused, and the field to correct.
    pub refused: Option<(String, Option<StationField>)>,
    /// Whether another person changed the station meanwhile.
    pub conflict: bool,
    /// What was just done.
    pub notice: Option<String>,
}

impl StationPage<'_> {
    fn wrong(&self, field: StationField) -> bool {
        matches!(&self.refused, Some((_, Some(wrong))) if *wrong == field)
    }

    fn wrong_name(&self) -> bool {
        self.wrong(StationField::Name)
    }

    fn wrong_branch(&self) -> bool {
        self.wrong(StationField::Branch)
    }

    fn wrong_does(&self) -> bool {
        self.wrong(StationField::Does)
    }

    fn wrong_idle(&self) -> bool {
        self.wrong(StationField::Idle)
    }

    /// Whether the refusal takes the focus itself, for want of a field to correct.
    fn refusal_focused(&self) -> bool {
        matches!(self.refused, Some((_, None)))
    }

    /// Whether the name takes the focus: it is wrong, or the station is new.
    fn starts_at_name(&self) -> bool {
        self.wrong_name() || self.row_version.is_none() && self.refused.is_none()
    }
}
