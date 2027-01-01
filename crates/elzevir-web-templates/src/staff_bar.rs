// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff header: scoped search, the "New" menu and the theme switch (interface §22).

use askama::Template;

use crate::I18n;

/// What the AI button of the bar opens.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum AiButton {
    /// The help kept on this server.
    #[default]
    LocalHelp,
    /// The conversation with the assistant, with the screen it may go with: its route in
    /// the registry, which has nothing of what is open, and its name.
    Conversation(Option<(&'static str, String)>),
}

/// The staff header, drawn into every staff screen (interface §22 item 15).
#[derive(Template)]
#[template(path = "staff_bar.html")]
pub struct StaffBar<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Signed-in login.
    pub login: &'a str,
    /// Anti-forgery token for the sign-out form.
    pub csrf: &'a str,
    /// The kind of screen this is, as the registry names it; empty when it is none of its
    /// screens. On an `operation` the focus starts in the first text field.
    pub kind: &'a str,
    /// The search scopes this operator may use, in registry order.
    pub scopes: Vec<BarScope>,
    /// What the "New" menu creates in the hub of the current screen, listed first
    /// (interface §22 item 4).
    pub new_here: Vec<BarLink>,
    /// What else it may create, in registry order; the menu is left out when both are empty.
    pub new_entries: Vec<BarLink>,
    /// The hubs this operator may open, for the menu, which lists them and not their
    /// screens (interface §22 item 18).
    pub modules: Vec<BarLink>,
    /// The screens the account pinned, for the menu, above the hubs
    /// (docs/specs/interface/personal-navigation.md, item 5).
    pub pins: Vec<BarPin>,
    /// The pages where the account changes its navigation and its preferences, each with
    /// the key of its name, where accounts keep them.
    pub customize: Option<[(&'static str, &'static str); 2]>,
    /// The search the bar holds on the catalog; empty elsewhere.
    pub search: BarSearch,
    /// Whether the page's initial focus is the bar's field, because the page has no field
    /// of its own (docs/specs/catalog/barcode-scan.md, item 16).
    pub focused: bool,
    /// Whether this operator keeps the library's lists, and so gets the Lists button.
    pub lists: bool,
    /// What the AI button opens.
    pub ai_button: AiButton,
    /// The way back to the service in progress, when the session has one: the same address
    /// whoever the patron is (interface §24.4, item 5).
    pub service: Option<&'static str>,
    /// Where the menu of the last patrons opened is read from, when the library keeps them
    /// and the account sees patrons (docs/specs/circulation/lgpd.md, item 67).
    pub last_patrons: Option<&'static str>,
    /// The keyboard help: the keys this operator may use, scopes first (§22 item 6).
    pub keys: Vec<BarKey>,
    /// The keys of the screen the header is drawn on, under the header's own (§13).
    pub screen_keys: Vec<BarKey>,
    /// The institution's branches, the session's active one marked (§22 item 2); empty
    /// when there are none. With more than one, the header offers to change it.
    pub branches: Vec<BarBranch>,
    /// The desks to choose from at the active branch, this computer's marked; empty with
    /// fewer than two (docs/specs/circulation/branch-desks.md, item 6).
    pub desks: Vec<BarBranch>,
    /// Whether a change of branch is recorded, and so offered.
    pub branch_changes: bool,
    /// The address of the screen the header is drawn on, where a change of branch goes
    /// back to.
    pub back: String,
    /// The return date the Check-in scope works with; absent without that scope or without
    /// a branch to return at.
    pub returns: Option<ReturnWhen>,
    /// The most codes a list pasted into the field may have
    /// (docs/specs/catalog/barcode-scan.md, items 22 and 27).
    pub code_limit: usize,
    /// The date of the computer, while it is in doubt: what is wrong, and where to confirm
    /// it, for who may (docs/specs/operations/clock.md, item 6).
    pub clock: Option<(String, Option<&'static str>)>,
}

/// How a check-in desk dates its readings (docs/specs/circulation/check-in.md, item 22).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnMode {
    /// At the reading.
    Now,
    /// On the return box's day.
    ReturnBox,
    /// On a date the operator gave.
    Given,
}

impl ReturnMode {
    /// The mode for a form's value.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "agora" => Some(Self::Now),
            "caixa" => Some(Self::ReturnBox),
            "data" => Some(Self::Given),
            _ => None,
        }
    }
}

/// The control that chooses the return date, in the desk's form and in the header's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnWhen {
    /// The mode in force.
    pub mode: ReturnMode,
    /// The return box's day as shown; `None` when the calendar has no open day behind it,
    /// and the mode is not offered.
    pub box_date: Option<String>,
    /// The day the page was drawn, `2026-12-21`: a mode ends with it, and no later date
    /// may be given.
    pub today: String,
    /// The date given, `2026-12-18`.
    pub date: String,
    /// The time given, `14:30`, when there is one.
    pub time: String,
}

impl ReturnWhen {
    /// Whether `key` is the mode in force.
    #[must_use]
    pub fn is(&self, key: &str) -> bool {
        ReturnMode::from_key(key) == Some(self.mode)
    }

    /// The mode in force, as further parameters of the header's address, so the header of
    /// a page starts with the page's own mode.
    #[must_use]
    pub fn address(&self) -> String {
        let day = &self.today;
        match self.mode {
            ReturnMode::Now => String::new(),
            ReturnMode::ReturnBox => format!("&devolvido=caixa&devolvido_dia={day}"),
            ReturnMode::Given => format!(
                "&devolvido=data&devolvido_dia={day}&devolvido_data={}&devolvido_hora={}",
                self.date,
                self.time.replace(':', "%3A")
            ),
        }
    }
}

/// A branch in the header (docs/specs/operations/staff-profiles.md, items 50 to 55).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarBranch {
    /// Branch id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether the session is at it.
    pub selected: bool,
}

/// The way back at the start of a staff screen (interaction patterns, keyboard grammar,
/// rule 6): its hub, then the screen above it.
#[derive(Template)]
#[template(path = "staff_screen_trail.html")]
pub struct ScreenTrail<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The screens above this one, the hub first.
    pub steps: Vec<TrailStep>,
}

/// One screen of a [`ScreenTrail`].
pub struct TrailStep {
    /// Its address.
    pub href: String,
    /// The Fluent key of its name.
    pub label_key: &'static str,
}

/// One line of the header's result strip: what one reading did where the operator is
/// (interface §22 item 2; docs/specs/catalog/barcode-scan.md, item 20). It never names the
/// patron: the strip shows on every staff screen, the catalog's included.
#[derive(Template)]
#[template(path = "staff_bar_line.html")]
pub struct StaffBarLine<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token for the line's own action.
    pub csrf: &'a str,
    /// The reading and what it did.
    pub line: ReadingLine,
    /// Where to look the Item up, when the reading found nothing to do.
    pub look_up: Option<String>,
    /// The control for a new day, when the reading was refused because the return date mode
    /// ended at midnight; the script puts it in place of the page's.
    pub returns: Option<ReturnWhen>,
}

/// What one reading did, said in one line: the Item, what the operation found, and what to
/// do next (docs/specs/circulation/check-in.md, items 28 to 32). The header's result strip
/// and the check-in desk draw the same one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReadingLine {
    /// The code as read.
    pub code: String,
    /// The Item's title, when an Item has the code.
    pub title: Option<String>,
    /// What happened, the first one saying whether the operation was done.
    pub notices: Vec<crate::Notice>,
    /// What to do with the Item.
    pub next: Option<String>,
    /// The button that sets a returned Item aside for the hold it answers.
    pub aside: Option<crate::AsideForm>,
    /// The button that says that every part of the Item is there.
    pub parts: Option<crate::PartsForm>,
    /// The page where the pieces of a kit are counted (docs/specs/circulation/kits.md, item 8).
    pub count: Option<String>,
    /// The button that sends a returned Item to its branch.
    pub send: Option<crate::SendForm>,
    /// The slip to print, once the Item is set aside (docs/specs/circulation/holds.md,
    /// item 50).
    pub slip: Option<String>,
    /// The reading's moment, when the library has the slip printed at once: the script
    /// prints it once for each moment, not again when the page is loaded again (holds.md,
    /// item 50a).
    pub print_slip: Option<String>,
}

impl ReadingLine {
    /// The line of a code with these notices only.
    #[must_use]
    pub fn of(code: &str, notices: Vec<crate::Notice>) -> Self {
        Self {
            code: code.to_owned(),
            notices,
            ..Self::default()
        }
    }

    /// Whether the reading was refused: its first notice says so. What was done and still
    /// asks for attention (a fine, a hold) is not a refusal.
    #[must_use]
    pub fn refused(&self) -> bool {
        self.notices.first().is_some_and(|notice| notice.refused)
    }
}

/// A hub page, drawn from the registry of staff screens (interface §22 item 19).
#[derive(Template)]
#[template(path = "staff_hub.html")]
pub struct StaffHub<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The Fluent key of the hub's name.
    pub name_key: &'static str,
    /// The hub's domain tone (§22 item 8).
    pub tone: &'static str,
    /// The sections that have a screen for this operator, in the fixed order.
    pub sections: Vec<HubSection>,
    /// Administration's page, linked under "Records and policy" on the other hubs' pages.
    pub administration: Option<&'static str>,
    /// The other hubs this operator may use.
    pub others: Vec<HubLink>,
}

/// The system map: the hubs with every screen this operator may open, drawn from the
/// registry, and the filter that is the "Go to" scope's search (interface §22 item 18).
#[derive(Template)]
#[template(path = "staff_map.html")]
pub struct StaffMap<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The filter as typed; empty for the whole map.
    pub query: String,
    /// The hubs with at least one screen left by the filter, in the order of item 18, each
    /// as a section whose heading links to the hub's page.
    pub hubs: Vec<MapHub>,
    /// The line that states how many screens the map shows, or that the filter found none:
    /// a list states its total (interaction patterns).
    pub status: String,
}

/// One hub of the system map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapHub {
    /// The hub's name.
    pub name: String,
    /// The hub's page.
    pub href: &'static str,
    /// The hub's domain tone (§22 item 8).
    pub tone: &'static str,
    /// Its screens this operator may open, in registry order.
    pub links: Vec<HubLink>,
}

/// One section of a hub page. "Pending" (`hub-pending`) comes after "Do now", and only
/// with a line of work: none is drawn for a count of zero or when counting failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubSection {
    /// The Fluent key of its heading.
    pub heading_key: &'static str,
    /// Its screens, in registry order.
    pub links: Vec<HubLink>,
}

/// One link of a hub page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubLink {
    /// Where it leads; `None` for a line that leads nowhere, such as a recent patron
    /// (§22 item 19).
    pub href: Option<String>,
    /// The screen's or the hub's name, or a "Pending" line with its count, which never
    /// names a patron.
    pub text: String,
    /// The scope letter that leads to the screen, as `Alt+D`.
    pub keys: Option<String>,
}

/// On the catalog, the bar as row 1 of the advanced search
/// (docs/specs/catalog/advanced-search.md, items 12 and 14).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BarSearch {
    /// Row 1's text.
    pub query: String,
    /// Row 1's field as the bar names it ("in Title"), when it is not "any".
    pub field: Option<String>,
    /// The rest of the search as hidden fields, so a search from the bar keeps it.
    pub kept: Vec<(String, String)>,
}

impl StaffBar<'_> {
    /// The strip's count, with `{done}` and `{refused}` where the script writes the numbers.
    #[must_use]
    pub fn strip_count(&self) -> String {
        self.t.get_texts(
            "bar-strip-count",
            &[("done", "{done}"), ("refused", "{refused}")],
        )
    }

    /// What the camera says of a reading, with `{code}` for the code
    /// (docs/specs/interface/camera.md, item 6).
    #[must_use]
    pub fn camera_read(&self) -> String {
        self.t.get_with("camera-read", "code", "{code}")
    }

    /// The line for a reading the server did not answer, with `{code}` for the code.
    #[must_use]
    pub fn strip_failed(&self) -> String {
        self.t.get_with("bar-strip-failed", "code", "{code}")
    }

    /// The line for a reading made after the session ended, with `{code}` for the code.
    #[must_use]
    pub fn strip_ended(&self) -> String {
        self.t.get_with("bar-strip-ended", "code", "{code}")
    }

    /// The line for a pasted list with too many codes, with `{count}` for how many.
    #[must_use]
    pub fn strip_over(&self) -> String {
        self.t.get_texts(
            "bar-strip-over",
            &[
                ("count", "{count}"),
                ("limit", &self.code_limit.to_string()),
            ],
        )
    }

    /// The branch the session is at.
    #[must_use]
    pub fn active_branch(&self) -> Option<&BarBranch> {
        self.branches.iter().find(|branch| branch.selected)
    }

    /// Whether the header offers to change the active branch: there is another one to go
    /// to and the change can be recorded.
    #[must_use]
    pub fn changes_branch(&self) -> bool {
        self.branch_changes && self.branches.len() > 1
    }

    /// The desk this computer is at.
    #[must_use]
    pub fn desk(&self) -> Option<&BarBranch> {
        self.desks.iter().find(|desk| desk.selected)
    }

    /// The scope the page starts with.
    #[must_use]
    pub fn selected(&self) -> Option<&BarScope> {
        self.scopes.iter().find(|scope| scope.selected)
    }

    /// Whether the Catalog scope is selected, which enables the advanced search button
    /// (docs/specs/catalog/advanced-search.md, item 13).
    #[must_use]
    pub fn catalog_selected(&self) -> bool {
        // The Repository scope is the catalog listing with a deposit filter
        // (docs/specs/repository/deposit.md, stage 5, item 15).
        self.selected()
            .is_some_and(|scope| scope.key == "acervo" || scope.key == "repositorios")
    }

    /// The hint key of the selected scope, for the search box placeholder.
    #[must_use]
    pub fn hint_key(&self) -> &'static str {
        self.selected().map_or("bar-query", |scope| scope.hint_key)
    }

    /// Up to two letters of the login for the avatar, upper case.
    #[must_use]
    pub fn initials(&self) -> String {
        self.login
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(2)
            .flat_map(char::to_uppercase)
            .collect()
    }
}

/// One search scope of the header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarScope {
    /// The value sent as `escopo`.
    pub key: &'static str,
    /// Message key of the name.
    pub label_key: &'static str,
    /// Message key of what to type.
    pub hint_key: &'static str,
    /// Icon symbol in the sprite.
    pub icon: &'static str,
    /// Domain tone (`circulation`, `catalog`, `patrons` or `admin`).
    pub tone: &'static str,
    /// The letter used with Alt, lower case.
    pub shortcut: Option<char>,
    /// Whether it is the scope the page starts with.
    pub selected: bool,
    /// Whether it searches or acts on an Item.
    pub kind: ScopeKind,
}

/// One line of the keyboard help.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarKey {
    /// The keys, as `Alt+U`, `/` or `?`.
    pub keys: String,
    /// Message key of what they do.
    pub label_key: &'static str,
}

/// One entry of the "New" menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarLink {
    /// Message key of the name.
    pub label_key: &'static str,
    /// Icon symbol in the sprite.
    pub icon: &'static str,
    /// Domain tone.
    pub tone: &'static str,
    /// Where it goes.
    pub href: &'static str,
}

/// A screen the account pinned (docs/specs/interface/personal-navigation.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarPin {
    /// The screen.
    pub link: BarLink,
    /// The letter that opens it with `Alt`, lower case.
    pub letter: Option<char>,
}

impl BarPin {
    /// The keys that open it, as the interface writes them.
    #[must_use]
    pub fn keys(&self) -> Option<String> {
        self.letter
            .map(|letter| format!("Alt+{}", letter.to_ascii_uppercase()))
    }
}

/// What a scope does, which decides its tone and the divider before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeKind {
    /// It searches (patrons, catalog, authorities, repositories).
    Search,
    /// It acts on an Item (checkin, renewal), drawn in the circulation tone.
    Operation,
    /// The first operation after the searches, with a divider before it.
    FirstOperation,
}

impl ScopeKind {
    /// Whether it acts on an Item.
    #[must_use]
    pub fn is_operation(self) -> bool {
        self != Self::Search
    }

    /// Whether a divider goes before it.
    #[must_use]
    pub fn divider_before(self) -> bool {
        self == Self::FirstOperation
    }
}
