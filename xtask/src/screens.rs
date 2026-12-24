// SPDX-License-Identifier: GPL-3.0-or-later
//! The registry of staff screens, `data/elzevir/staff-screens.json` (interface §22, item 5;
//! evolution roadmap item W1-5a): read and validated here, generated into `elzevir-web` by
//! `codegen` and compared with the router by `check-entries`.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde_json::Value;

/// The committed registry.
pub(crate) const JSON: &str = "data/elzevir/staff-screens.json";

/// Where `codegen` writes the registry for the web crate.
pub(crate) const OUT_DIR: &str = "crates/elzevir-web/src/generated";

/// The home hubs of §22 item 18, and the staff home itself.
const HUBS: [&str; 11] = [
    "home",
    "circulation",
    "patrons",
    "catalog",
    "authorities",
    "repository",
    "serials",
    "acquisitions",
    "reports",
    "portal",
    "administration",
];

/// What a screen is, which decides where a hub page shows it (Pass 3, document 30, §5): an
/// operation, a worklist, one record, a register of shared records, a policy, a print, or a
/// hub's own page. Support routes (a fragment, a file, a field check) are listed apart, under
/// `support`, each with the screen it serves.
const KINDS: [&str; 7] = [
    "operation",
    "worklist",
    "record",
    "register",
    "policy",
    "print",
    "hub",
];

/// The domain tones of §22 item 8.
const TONES: [&str; 4] = ["circulation", "patrons", "catalog", "admin"];

/// Letters an entry may not take with `Alt`. `n`, `k`, `l`, `i` and `z` belong to fixed
/// controls of the header and the record screens (§22 item 6, §24.1); `e`, `f`, `v`, `s`,
/// `b`, `t` and `h` open a browser's own menus (Firefox's menu bar on Linux and Windows),
/// and `h` and `m` wait for the browser and screen reader check of W1-5c (§22 item 18).
pub(crate) const RESERVED_SHORTCUTS: [char; 13] = [
    'n', 'k', 'l', 'i', 'z', 'e', 'f', 'v', 's', 'b', 't', 'h', 'm',
];

/// One staff screen.
pub(crate) struct Screen {
    pub(crate) route: String,
    pub(crate) hub: String,
    pub(crate) kind: String,
    pub(crate) access: String,
    pub(crate) name: String,
    /// The screen that sends to it what it needs, such as the selection to print, for a
    /// screen that answers nothing useful alone; its hub page lists that screen instead.
    pub(crate) from: Option<String>,
    /// Search words beside its name, for "Go to" and the system map (§22 item 18): the
    /// words a person types for the work, in both languages, lower case.
    pub(crate) words: Vec<String>,
    /// Whether its answers may show a patron's name, card number or ID number
    /// (docs/specs/circulation/lgpd.md, items 19 and 28).
    pub(crate) patron_data: bool,
}

/// One hub of §22 item 18 and the screen that is its page (item 19).
pub(crate) struct Hub {
    pub(crate) key: String,
    pub(crate) route: String,
    pub(crate) name: String,
    /// The icon with which the home and the menu show the hub.
    pub(crate) icon: String,
    pub(crate) tone: String,
    /// The search scope the bar starts with on the hub's screens; `None` when the hub has
    /// no search of its own (§22 item 7).
    pub(crate) scope: Option<String>,
    /// The access test of the hub's page, which decides whom the hub is shown to.
    pub(crate) access: String,
}

/// An entry of one of the header's lists and where it leads: every entry has a screen
/// (§22 item 13).
pub(crate) struct Entry {
    /// The screen's route and the query appended to it.
    pub(crate) screen: (String, Option<String>),
    pub(crate) access: String,
    pub(crate) label: String,
    pub(crate) icon: String,
    pub(crate) tone: String,
    /// The hub whose work it is: its screen's, unless the entry names another.
    pub(crate) hub: String,
}

/// A search scope of the bar.
pub(crate) struct Scope {
    pub(crate) key: String,
    pub(crate) entry: Entry,
    pub(crate) parameter: String,
    pub(crate) hint: String,
    /// The letter with `Alt`; `None` for "Go to", whose `Alt+M` waits for the browser and
    /// screen reader check (§22 item 18).
    pub(crate) shortcut: Option<char>,
    pub(crate) operation: bool,
    /// The only hub on whose screens the bar offers it; `None` for a scope of every screen.
    pub(crate) only_in: Option<String>,
}

/// A route that is not a screen of its own: a fragment, a dialog, a file or a field check
/// that one screen asks for. It takes the home and the access of the screen it serves.
pub(crate) struct Support {
    pub(crate) route: String,
    /// Whether its answers may show a patron's name, card number or ID number; a support
    /// route says so itself, whatever the screen it serves.
    pub(crate) patron_data: bool,
}

/// A key of the header itself, beside the scopes' letters: `/`, `?`, `F6` or `Alt` with a
/// reserved letter (§22 item 6). The keyboard help lists it for staff whose access test
/// passes.
pub(crate) struct Key {
    pub(crate) keys: String,
    pub(crate) label: String,
    pub(crate) access: String,
}

/// A key of one screen, which the keyboard help lists only on that screen, under the
/// header's keys: the catalog's arrows and letters (interface §13), the zoom (§24.1). It is
/// any key but the header's own: never `/` or `?`, and `Alt` only with a reserved letter
/// that no header key takes, so one key keeps one meaning (interaction patterns §2).
pub(crate) struct ScreenKey {
    pub(crate) screen: String,
    pub(crate) keys: String,
    pub(crate) label: String,
    pub(crate) access: String,
}

/// A line of a hub page's "Pending" section (§22 item 19): a work list and the count of a
/// domain's reading port that gives its size. Hub and access come from the list's screen.
pub(crate) struct Pending {
    pub(crate) screen: usize,
    pub(crate) text: String,
    pub(crate) count: String,
}

/// The whole registry.
pub(crate) struct Registry {
    pub(crate) screens: Vec<Screen>,
    pub(crate) support: Vec<Support>,
    pub(crate) scopes: Vec<Scope>,
    pub(crate) new: Vec<Entry>,
    pub(crate) keys: Vec<Key>,
    pub(crate) hubs: Vec<Hub>,
    pub(crate) screen_keys: Vec<ScreenKey>,
    pub(crate) pending: Vec<Pending>,
    /// The letters an account may give, with `Alt`, to a screen it pins
    /// (docs/specs/interface/personal-navigation.md, item 3).
    pub(crate) personal_shortcuts: Vec<char>,
}

impl Registry {
    /// Every list entry, scopes included, with the list it belongs to.
    pub(crate) fn entries(&self) -> impl Iterator<Item = (&'static str, &Entry)> {
        self.scopes
            .iter()
            .map(|scope| ("scope", &scope.entry))
            .chain(self.new.iter().map(|entry| ("new", entry)))
    }

    /// Every Fluent key the registry names.
    pub(crate) fn fluent_keys(&self) -> BTreeSet<&str> {
        self.screens
            .iter()
            .map(|screen| screen.name.as_str())
            .chain(self.entries().map(|(_, entry)| entry.label.as_str()))
            .chain(self.scopes.iter().map(|scope| scope.hint.as_str()))
            .chain(self.keys.iter().map(|key| key.label.as_str()))
            .chain(self.hubs.iter().map(|hub| hub.name.as_str()))
            .chain(self.screen_keys.iter().map(|key| key.label.as_str()))
            .chain(self.pending.iter().map(|line| line.text.as_str()))
            .collect()
    }
}

fn text<'a>(value: &'a Value, name: &str, at: &str) -> Result<&'a str, String> {
    value
        .get(name)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| format!("{JSON}: {at}: `{name}` is missing or empty"))
}

fn one_of(value: &Value, name: &str, at: &str, allowed: &[&str]) -> Result<String, String> {
    let found = text(value, name, at)?;
    if allowed.contains(&found) {
        Ok(found.to_owned())
    } else {
        Err(format!(
            "{JSON}: {at}: `{name}` is {found:?}, expected one of {allowed:?}"
        ))
    }
}

/// A function path from the web crate's root, such as `staff_bar::circulates`.
fn access_path(value: &Value, at: &str) -> Result<String, String> {
    let path = text(value, "access", at)?;
    let valid = path.split("::").all(|part| {
        part.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            && part
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    });
    if valid {
        Ok(path.to_owned())
    } else {
        Err(format!(
            "{JSON}: {at}: `access` {path:?} is not a function path"
        ))
    }
}

fn array<'a>(json: &'a Value, name: &str) -> Result<&'a Vec<Value>, String> {
    json.get(name)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{JSON}: `{name}` is missing"))
}

fn staff_route(value: &Value, at: &str) -> Result<String, String> {
    let route = text(value, "route", at)?;
    if (route == "/equipe" || route.starts_with("/equipe/")) && !route.contains('?') {
        Ok(route.to_owned())
    } else {
        Err(format!(
            "{JSON}: {at}: route {route:?} is not a staff address without a query"
        ))
    }
}

fn screen(value: &Value, index: usize) -> Result<Screen, String> {
    let at = format!("screens[{index}]");
    let route = staff_route(value, &at)?;
    let hub = one_of(value, "hub", &at, &HUBS)?;
    let kind = one_of(value, "kind", &at, &KINDS)?;
    Ok(Screen {
        route,
        hub,
        kind,
        access: access_path(value, &at)?,
        name: text(value, "name", &at)?.to_owned(),
        from: value
            .get("from")
            .map(|_| text(value, "from", &at).map(str::to_owned))
            .transpose()?,
        words: words(value, &at)?,
        patron_data: patron_data(value, &at)?,
    })
}

/// The mark "shows patron data" (lgpd.md, item 28): `true` when present, absent otherwise.
fn patron_data(value: &Value, at: &str) -> Result<bool, String> {
    match value.get("patron_data") {
        None => Ok(false),
        Some(Value::Bool(true)) => Ok(true),
        Some(_) => Err(format!("{JSON}: {at}: `patron_data` is `true` or left out")),
    }
}

/// A screen's search words: an optional list of lower-case words, each once.
fn words(value: &Value, at: &str) -> Result<Vec<String>, String> {
    let Some(list) = value.get("words") else {
        return Ok(Vec::new());
    };
    let list = list
        .as_array()
        .ok_or_else(|| format!("{JSON}: {at}: `words` is a list"))?;
    let mut seen = BTreeSet::new();
    list.iter()
        .map(|word| {
            let word = word
                .as_str()
                .filter(|word| {
                    !word.is_empty() && !word.chars().any(|c| c.is_uppercase() || c.is_whitespace())
                })
                .ok_or_else(|| format!("{JSON}: {at}: a search word is one lower-case word"))?;
            if !seen.insert(word) {
                return Err(format!(
                    "{JSON}: {at}: the search word {word:?} is listed twice"
                ));
            }
            Ok(word.to_owned())
        })
        .collect()
}

fn supporting(value: &Value, index: usize, screens: &[Screen]) -> Result<Support, String> {
    let at = format!("support[{index}]");
    let route = staff_route(value, &at)?;
    let serves = text(value, "serves", &at)?;
    if !screens.iter().any(|screen| screen.route == serves) {
        return Err(format!(
            "{JSON}: {at}: it serves {serves:?}, which is not a screen"
        ));
    }
    Ok(Support {
        route,
        patron_data: patron_data(value, &at)?,
    })
}

/// A list entry, which takes its access from its screen unless it names its own.
fn entry(value: &Value, at: &str, screens: &[Screen]) -> Result<Entry, String> {
    let label = text(value, "label", at)?.to_owned();
    let icon = text(value, "icon", at)?.to_owned();
    let tone = one_of(value, "tone", at, &TONES)?;
    let own_access = value
        .get("access")
        .map(|_| access_path(value, at))
        .transpose()?;
    let Some(Value::String(route)) = value.get("screen") else {
        // The placeholders of the rule of 2026-11-20 are gone since W1-7: what is planned
        // stays in the roadmap (§22 item 13).
        return Err(format!(
            "{JSON}: {at}: an entry needs a screen (§22 item 13)"
        ));
    };
    let target = screens
        .iter()
        .find(|screen| &screen.route == route)
        .ok_or_else(|| format!("{JSON}: {at}: no screen has the route {route:?}"))?;
    let query = value
        .get("query")
        .map(|query| {
            query
                .as_str()
                .filter(|query| !query.is_empty() && !query.contains(['?', '#']))
                .map(str::to_owned)
                .ok_or_else(|| format!("{JSON}: {at}: odd `query`"))
        })
        .transpose()?;
    let access = own_access.unwrap_or_else(|| target.access.clone());
    let hub = if value.get("hub").is_some() {
        one_of(value, "hub", at, &HUBS)?
    } else {
        target.hub.clone()
    };
    let screen = (route.clone(), query);
    Ok(Entry {
        screen,
        access,
        label,
        icon,
        tone,
        hub,
    })
}

fn scope(value: &Value, index: usize, screens: &[Screen]) -> Result<Scope, String> {
    let at = format!("scopes[{index}]");
    let entry = entry(value, &at, screens)?;
    let shortcut = if value.get("shortcut").is_some() {
        let shortcut = text(value, "shortcut", &at)?;
        let mut letters = shortcut.chars();
        let (Some(shortcut), None) = (letters.next(), letters.next()) else {
            return Err(format!("{JSON}: {at}: a shortcut is one letter"));
        };
        if !shortcut.is_ascii_lowercase() {
            return Err(format!("{JSON}: {at}: a shortcut is one lowercase letter"));
        }
        Some(shortcut)
    } else {
        None
    };
    let parameter = text(value, "parameter", &at)?.to_owned();
    let only_in = value.get("hub").map(|_| entry.hub.clone());
    if only_in.is_some() && shortcut.is_some() {
        // A letter that works on some screens only would be announced without effect on the
        // others (§22 item 6).
        return Err(format!(
            "{JSON}: {at}: a scope of one hub takes no shortcut"
        ));
    }
    Ok(Scope {
        key: text(value, "key", &at)?.to_owned(),
        entry,
        parameter,
        hint: text(value, "hint", &at)?.to_owned(),
        shortcut,
        operation: value
            .get("operation")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        only_in,
    })
}

/// Each hub starts the bar in a search scope the bar offers there, and a scope of one hub is
/// that hub's. An operation is chosen by a screen or by the operator: a hub never starts in
/// one, or a stray reading would act (§22 item 7).
fn scopes_of_hubs(hubs: &[Hub], scopes: &[Scope]) -> Result<(), String> {
    for hub in hubs {
        let Some(key) = &hub.scope else { continue };
        let fits = scopes.iter().any(|scope| {
            &scope.key == key
                && !scope.operation
                && scope.only_in.as_ref().is_none_or(|only| only == &hub.key)
        });
        if !fits {
            return Err(format!(
                "{JSON}: the hub {:?} starts in {key:?}, which is not a search scope of its screens",
                hub.key
            ));
        }
    }
    for scope in scopes {
        let Some(only) = &scope.only_in else { continue };
        if !hubs
            .iter()
            .any(|hub| &hub.key == only && hub.scope.as_ref() == Some(&scope.key))
        {
            return Err(format!(
                "{JSON}: the scope {:?} belongs to the hub {only:?}, which does not start in it",
                scope.key
            ));
        }
    }
    Ok(())
}

/// A key of the header, checked: `/`, `?`, `F6` (the Check-in scope's), or `Alt+` and an upper-case reserved letter,
/// which no scope may take.
fn key(value: &Value, index: usize) -> Result<Key, String> {
    let at = format!("keys[{index}]");
    let keys = text(value, "keys", &at)?;
    let valid = match keys.strip_prefix("Alt+") {
        Some(letter) => {
            let mut letters = letter.chars();
            matches!((letters.next(), letters.next()), (Some(letter), None)
                if letter.is_ascii_uppercase()
                    && RESERVED_SHORTCUTS.contains(&letter.to_ascii_lowercase()))
        }
        None => ["/", "?", "F6"].contains(&keys),
    };
    if !valid {
        return Err(format!(
            "{JSON}: {at}: {keys:?} is not `/`, `?`, `F6` or Alt with a reserved letter"
        ));
    }
    Ok(Key {
        keys: keys.to_owned(),
        label: text(value, "label", &at)?.to_owned(),
        access: access_path(value, &at)?,
    })
}

/// The hubs of §22 item 18, each once and in that order, each with one page: the screen of
/// kind `hub` of its own hub (item 19).
/// A registry without the list (the unit tests' small ones) has no hub pages.
fn hubs(json: &Value, screens: &[Screen]) -> Result<Vec<Hub>, String> {
    if json.get("hubs").is_none() {
        return Ok(Vec::new());
    }
    let hubs = array(json, "hubs")?
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let at = format!("hubs[{index}]");
            Ok(Hub {
                key: one_of(value, "key", &at, &HUBS[1..])?,
                route: staff_route(value, &at)?,
                name: text(value, "name", &at)?.to_owned(),
                icon: text(value, "icon", &at)?.to_owned(),
                tone: one_of(value, "tone", &at, &TONES)?,
                scope: value
                    .get("scope")
                    .map(|_| text(value, "scope", &at).map(str::to_owned))
                    .transpose()?,
                access: String::new(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let keys: Vec<&str> = hubs.iter().map(|hub| hub.key.as_str()).collect();
    if keys != HUBS[1..] {
        return Err(format!(
            "{JSON}: `hubs` lists {keys:?}; it must list {:?}, in that order",
            &HUBS[1..]
        ));
    }
    let mut hubs = hubs;
    for hub in &mut hubs {
        let pages: Vec<&Screen> = screens
            .iter()
            .filter(|screen| screen.hub == hub.key && screen.kind == "hub")
            .collect();
        match pages[..] {
            [page] if page.route == hub.route => hub.access.clone_from(&page.access),
            _ => {
                let routes: Vec<&str> = pages.iter().map(|page| page.route.as_str()).collect();
                return Err(format!(
                    "{JSON}: the hub {:?} has the pages {routes:?}; it needs exactly its own, {:?}",
                    hub.key, hub.route
                ));
            }
        }
    }
    Ok(hubs)
}

/// A key of one screen, checked against the screens and the header's keys.
fn screen_key(
    value: &Value,
    index: usize,
    screens: &[Screen],
    header: &[Key],
) -> Result<ScreenKey, String> {
    let at = format!("screen_keys[{index}]");
    let screen = text(value, "screen", &at)?;
    if !screens.iter().any(|declared| declared.route == screen) {
        return Err(format!("{JSON}: {at}: no screen has the route {screen:?}"));
    }
    let keys = text(value, "keys", &at)?;
    let alt_letter = keys.strip_prefix("Alt+").and_then(|letter| {
        let mut letters = letter.chars();
        match (letters.next(), letters.next()) {
            (Some(letter), None) if letter.is_ascii_alphabetic() => Some(letter),
            _ => None,
        }
    });
    let header_key = keys == "/"
        || keys == "?"
        || header.iter().any(|key| key.keys == keys)
        || alt_letter
            .is_some_and(|letter| !RESERVED_SHORTCUTS.contains(&letter.to_ascii_lowercase()));
    if header_key {
        return Err(format!(
            "{JSON}: {at}: {keys:?} belongs to the header, or to a scope, on every screen"
        ));
    }
    Ok(ScreenKey {
        screen: screen.to_owned(),
        keys: keys.to_owned(),
        label: text(value, "label", &at)?.to_owned(),
        access: access_path(value, &at)?,
    })
}

/// The "Pending" lines: each on a work list that its hub page lists, each count once.
/// A registry without the list (the unit tests' small ones) has none.
fn pending(json: &Value, screens: &[Screen]) -> Result<Vec<Pending>, String> {
    let lines = json
        .get("pending")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, Clone::clone)
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let at = format!("pending[{index}]");
            let route = text(value, "screen", &at)?;
            let screen = screens
                .iter()
                .position(|screen| {
                    screen.route == route
                        && screen.kind == "worklist"
                        && screen.from.is_none()
                        && !route.contains('{')
                })
                .ok_or_else(|| {
                    format!("{JSON}: {at}: {route:?} is not a work list its hub page lists")
                })?;
            let count = text(value, "count", &at)?;
            let mut letters = count.chars();
            if !letters
                .next()
                .is_some_and(|first| first.is_ascii_uppercase())
                || !letters.all(|letter| letter.is_ascii_alphanumeric())
            {
                return Err(format!(
                    "{JSON}: {at}: the count {count:?} is not a variant name"
                ));
            }
            Ok(Pending {
                screen,
                text: text(value, "text", &at)?.to_owned(),
                count: count.to_owned(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut counts = BTreeSet::new();
    for line in &lines {
        if !counts.insert(line.count.as_str()) {
            return Err(format!("{JSON}: two pending lines show {}", line.count));
        }
    }
    Ok(lines)
}

/// The letters left to each account: single lower-case letters, each once, none of them the
/// interface's own, so that a personal shortcut never competes with one of its keys.
/// A registry without the list (the unit tests' small ones) has none.
fn personal_shortcuts(json: &Value, scopes: &[Scope]) -> Result<Vec<char>, String> {
    let Some(list) = json.get("personal_shortcuts") else {
        return Ok(Vec::new());
    };
    let text = list
        .as_str()
        .filter(|text| text.chars().all(|letter| letter.is_ascii_lowercase()))
        .ok_or_else(|| {
            format!("{JSON}: `personal_shortcuts` is the lower-case letters, together")
        })?;
    let mut letters = BTreeSet::new();
    for letter in text.chars() {
        let taken = RESERVED_SHORTCUTS.contains(&letter)
            || scopes.iter().any(|scope| scope.shortcut == Some(letter));
        if taken || !letters.insert(letter) {
            return Err(format!(
                "{JSON}: `personal_shortcuts` offers {letter:?}, which the interface takes or the list repeats"
            ));
        }
    }
    Ok(text.chars().collect())
}

/// No route declared twice, and every screen reached `from` another one reached directly.
fn routes_once_and_reached(screens: &[Screen], support: &[Support]) -> Result<(), String> {
    for screen in screens {
        if let Some(from) = &screen.from
            && !screens
                .iter()
                .any(|other| &other.route == from && other.from.is_none())
        {
            return Err(format!(
                "{JSON}: {:?} is reached from {from:?}, which is not a screen reached directly",
                screen.route
            ));
        }
    }
    let mut routes = BTreeSet::new();
    let declared = screens
        .iter()
        .map(|screen| &screen.route)
        .chain(support.iter().map(|support| &support.route));
    for route in declared {
        if !routes.insert(route.as_str()) {
            return Err(format!("{JSON}: the route {route:?} is declared twice"));
        }
    }
    Ok(())
}

/// Reads and validates the registry: every field present and of a known value, no route or
/// scope twice, no shortcut twice or reserved, every list entry on a declared screen.
pub(crate) fn read(json: &Value) -> Result<Registry, String> {
    let screens = array(json, "screens")?
        .iter()
        .enumerate()
        .map(|(index, value)| screen(value, index))
        .collect::<Result<Vec<_>, _>>()?;
    let support = json
        .get("support")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, Clone::clone)
        .iter()
        .enumerate()
        .map(|(index, value)| supporting(value, index, &screens))
        .collect::<Result<Vec<_>, _>>()?;
    routes_once_and_reached(&screens, &support)?;
    let scopes = array(json, "scopes")?
        .iter()
        .enumerate()
        .map(|(index, value)| scope(value, index, &screens))
        .collect::<Result<Vec<_>, _>>()?;
    let mut keys = BTreeSet::new();
    let mut shortcuts = BTreeSet::new();
    for scope in &scopes {
        if !keys.insert(scope.key.as_str()) {
            return Err(format!(
                "{JSON}: the scope {:?} is declared twice",
                scope.key
            ));
        }
        let Some(shortcut) = scope.shortcut else {
            continue;
        };
        if RESERVED_SHORTCUTS.contains(&shortcut) {
            return Err(format!(
                "{JSON}: the scope {:?} takes the reserved shortcut Alt+{}",
                scope.key,
                shortcut.to_ascii_uppercase()
            ));
        }
        if !shortcuts.insert(shortcut) {
            return Err(format!(
                "{JSON}: two entries take the shortcut Alt+{}",
                shortcut.to_ascii_uppercase()
            ));
        }
    }
    let keys = json
        .get("keys")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, Clone::clone)
        .iter()
        .enumerate()
        .map(|(index, value)| key(value, index))
        .collect::<Result<Vec<_>, _>>()?;
    let mut taken = BTreeSet::new();
    for key in &keys {
        if !taken.insert(key.keys.as_str()) {
            return Err(format!("{JSON}: two header keys take {}", key.keys));
        }
    }
    let screen_keys = json
        .get("screen_keys")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, Clone::clone)
        .iter()
        .enumerate()
        .map(|(index, value)| screen_key(value, index, &screens, &keys))
        .collect::<Result<Vec<_>, _>>()?;
    let mut taken = BTreeSet::new();
    for key in &screen_keys {
        if !taken.insert((key.screen.as_str(), key.keys.as_str())) {
            return Err(format!(
                "{JSON}: two keys of {} take {}",
                key.screen, key.keys
            ));
        }
    }
    let list = |name: &str| {
        array(json, name)?
            .iter()
            .enumerate()
            .map(|(index, value)| entry(value, &format!("{name}[{index}]"), &screens))
            .collect::<Result<Vec<_>, _>>()
    };
    let new = list("new")?;
    let hubs = hubs(json, &screens)?;
    scopes_of_hubs(&hubs, &scopes)?;
    Ok(Registry {
        personal_shortcuts: personal_shortcuts(json, &scopes)?,
        hubs,
        pending: pending(json, &screens)?,
        support,
        new,
        screens,
        scopes,
        keys,
        screen_keys,
    })
}

/// The generated files: the module index and `staff_screens.rs`. The lists are slices, not
/// arrays: a written length would be wrong whenever two branches that each add a screen
/// merge without a conflict.
pub(crate) fn generate(registry: &Registry, header: &str) -> Result<Vec<(String, String)>, String> {
    let error = |e: std::fmt::Error| e.to_string();
    let mut index = header.to_owned();
    index.push_str(
        "//! Code generated from the repository's data files.\n\n\
         pub(crate) mod staff_screens;\n",
    );
    let mut out = header.to_owned();
    write!(
        out,
        "//! The registry of staff screens (interface §22, item 5), from `{JSON}`.\n\n\
         use crate::screens::{{Count, HubEntry, KeyEntry, LinkEntry, PendingEntry, ScopeEntry, Screen, ScreenKeyEntry}};\n\n\
         /// Every declared staff screen, in registry order.\n\
         pub(crate) static SCREENS: &[Screen] = &[\n"
    )
    .map_err(error)?;
    for screen in &registry.screens {
        writeln!(
            out,
            "    Screen {{ route: {:?}, name_key: {:?}, hub: {:?}, kind: {:?}, from: {:?}, words: &{:?}, allowed: crate::{} }},",
            screen.route, screen.name, screen.hub, screen.kind, screen.from, screen.words, screen.access
        )
        .map_err(error)?;
    }
    write!(
        out,
        "];\n\n/// The search scopes, in the order of the home-v11 draft.\n\
         pub(crate) const SCOPES: &[ScopeEntry] = &[\n"
    )
    .map_err(error)?;
    for scope in &registry.scopes {
        let target = format!("({:?}, {:?})", scope.entry.screen.0, scope.parameter);
        writeln!(
            out,
            "    ScopeEntry {{ key: {:?}, label_key: {:?}, hint_key: {:?}, icon: {:?}, tone: {:?}, \
             shortcut: {:?}, target: {target}, operation: {}, only_in: {:?}, allowed: crate::{} }},",
            scope.key,
            scope.entry.label,
            scope.hint,
            scope.entry.icon,
            scope.entry.tone,
            scope.shortcut,
            scope.operation,
            scope.only_in,
            scope.entry.access
        )
        .map_err(error)?;
    }
    out.push_str("];\n");
    write!(
        out,
        "\n/// The \"New\" menu, in the draft's order.\n\
         pub(crate) const NEW_ENTRIES: &[LinkEntry] = &[\n"
    )
    .map_err(error)?;
    for entry in &registry.new {
        let href = match &entry.screen {
            (route, Some(query)) => format!("{:?}", format!("{route}?{query}")),
            (route, None) => format!("{route:?}"),
        };
        writeln!(
            out,
            "    LinkEntry {{ label_key: {:?}, icon: {:?}, tone: {:?}, href: {href}, hub: {:?}, allowed: crate::{} }},",
            entry.label, entry.icon, entry.tone, entry.hub, entry.access
        )
        .map_err(error)?;
    }
    out.push_str("];\n");
    write_modules(&mut out, &registry.hubs).map_err(error)?;
    write_keys(&mut out, &registry.keys).map_err(error)?;
    write_hubs(&mut out, &registry.hubs).map_err(error)?;
    write_screen_keys(&mut out, &registry.screen_keys).map_err(error)?;
    write_pending(&mut out, registry).map_err(error)?;
    write_patron_data(&mut out, registry).map_err(error)?;
    write!(
        out,
        "\n/// The letters an account may give to a screen it pins\n\
         /// (docs/specs/interface/personal-navigation.md, item 3).\n\
         pub(crate) const PERSONAL_SHORTCUTS: [char; {}] = {:?};\n",
        registry.personal_shortcuts.len(),
        registry.personal_shortcuts
    )
    .map_err(error)?;
    Ok(vec![
        ("mod.rs".to_owned(), index),
        ("staff_screens.rs".to_owned(), out),
    ])
}

/// Writes `PATRON_DATA_ROUTES`, the screens and support routes marked as showing patron
/// data (docs/specs/circulation/lgpd.md, item 28), in registry order.
fn write_patron_data(out: &mut String, registry: &Registry) -> std::fmt::Result {
    let routes: Vec<&String> = registry
        .screens
        .iter()
        .filter(|screen| screen.patron_data)
        .map(|screen| &screen.route)
        .chain(
            registry
                .support
                .iter()
                .filter(|support| support.patron_data)
                .map(|support| &support.route),
        )
        .collect();
    write!(
        out,
        "\n/// The staff routes whose answers may show a patron's name, card number or ID\n\
         /// number (lgpd.md, item 28): screens, then support routes.\n\
         pub(crate) const PATRON_DATA_ROUTES: &[&str] = &{routes:?};\n"
    )
}

/// Writes `MODULES`, the hubs as the home and the menu show them (§22 item 18): each leads
/// to its page and is shown to whoever may open that page, which is whoever may use one of
/// the hub's screens.
fn write_modules(out: &mut String, hubs: &[Hub]) -> std::fmt::Result {
    write!(
        out,
        "\n/// The ten hubs of the home and the menu, in the order of §22 item 18.\n\
         pub(crate) const MODULES: &[LinkEntry] = &[\n"
    )?;
    for hub in hubs {
        writeln!(
            out,
            "    LinkEntry {{ label_key: {:?}, icon: {:?}, tone: {:?}, href: {:?}, hub: {:?}, allowed: crate::{} }},",
            hub.name, hub.icon, hub.tone, hub.route, hub.key, hub.access
        )?;
    }
    out.push_str("];\n");
    Ok(())
}

/// Writes `HUBS`, the hubs and their pages, in the order of §22 item 18.
fn write_hubs(out: &mut String, hubs: &[Hub]) -> std::fmt::Result {
    write!(
        out,
        "\n/// The hubs and their pages, in the order of §22 item 18.\n\
         pub(crate) const HUBS: &[HubEntry] = &[\n"
    )?;
    for hub in hubs {
        writeln!(
            out,
            "    HubEntry {{ key: {:?}, route: {:?}, name_key: {:?}, tone: {:?}, scope: {:?} }},",
            hub.key, hub.route, hub.name, hub.tone, hub.scope
        )?;
    }
    out.push_str("];\n");
    Ok(())
}

/// Writes `PENDING`, the lines of the hubs' "Pending" sections, in registry order.
fn write_pending(out: &mut String, registry: &Registry) -> std::fmt::Result {
    write!(
        out,
        "\n/// The lines of the hub pages' \"Pending\" sections (§22 item 19).\n\
         pub(crate) const PENDING: &[PendingEntry] = &[\n"
    )?;
    for line in &registry.pending {
        let Some(screen) = registry.screens.get(line.screen) else {
            return Err(std::fmt::Error);
        };
        writeln!(
            out,
            "    PendingEntry {{ route: {:?}, text_key: {:?}, hub: {:?}, count: Count::{}, allowed: crate::{} }},",
            screen.route, line.text, screen.hub, line.count, screen.access
        )?;
    }
    out.push_str("];\n");
    Ok(())
}

/// Writes `KEYS`, the header's own keys, for the keyboard help.
fn write_keys(out: &mut String, keys: &[Key]) -> std::fmt::Result {
    write!(
        out,
        "\n/// The header's own keys, for the keyboard help (§22 item 6).\n\
         pub(crate) const KEYS: &[KeyEntry] = &[\n"
    )?;
    for key in keys {
        writeln!(
            out,
            "    KeyEntry {{ keys: {:?}, label_key: {:?}, allowed: crate::{} }},",
            key.keys, key.label, key.access
        )?;
    }
    out.push_str("];\n");
    Ok(())
}

/// Writes `SCREEN_KEYS`, the keys of single screens, for the keyboard help.
fn write_screen_keys(out: &mut String, keys: &[ScreenKey]) -> std::fmt::Result {
    write!(
        out,
        "\n/// The keys of single screens, for the keyboard help of each (§13, §22 item 6).\n\
         pub(crate) const SCREEN_KEYS: &[ScreenKeyEntry] = &[\n"
    )?;
    for key in keys {
        writeln!(
            out,
            "    ScreenKeyEntry {{ screen: {:?}, keys: {:?}, label_key: {:?}, allowed: crate::{} }},",
            key.screen, key.keys, key.label, key.access
        )?;
    }
    out.push_str("];\n");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry(scopes: &str, new: &str) -> Result<Registry, String> {
        let json = format!(
            r#"{{
              "screens": [
                {{ "route": "/equipe/a", "hub": "catalog", "kind": "worklist", "access": "staff_bar::any_staff", "name": "a" }}
              ],
              "scopes": [{scopes}],
              "new": [{new}]
            }}"#
        );
        read(&serde_json::from_str(&json).unwrap())
    }

    const SCOPE: &str = r#"{ "key": "a", "screen": "/equipe/a", "parameter": "q", "label": "a", "hint": "h", "icon": "i", "tone": "catalog", "shortcut": "u" }"#;

    #[test]
    fn a_valid_registry_is_read() {
        let read = registry(SCOPE, "").unwrap();
        assert_eq!(read.scopes.len(), 1);
        assert_eq!(read.scopes[0].entry.access, "staff_bar::any_staff");
    }

    #[test]
    fn a_personal_shortcut_is_a_letter_the_interface_leaves_free() {
        let with = |letters: &str| {
            let json = format!(
                r#"{{ "screens": [{{ "route": "/equipe/a", "hub": "catalog", "kind": "worklist", "access": "staff_bar::any_staff", "name": "a" }}],
                     "scopes": [{SCOPE}], "new": [], "personal_shortcuts": "{letters}" }}"#
            );
            read(&serde_json::from_str(&json).unwrap()).map(|read| read.personal_shortcuts)
        };
        assert_eq!(with("gj"), Ok(vec!['g', 'j']));
        // `u` is the scope's, `n` a key of the header, `gg` a letter twice, `G` no letter.
        for refused in ["gu", "gn", "gg", "G"] {
            assert!(with(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_support_route_serves_a_declared_screen_and_is_declared_once() {
        let with = |support: &str| {
            let json = format!(
                r#"{{ "screens": [{{ "route": "/equipe/a", "hub": "catalog", "kind": "worklist", "access": "staff_bar::any_staff", "name": "a" }}],
                     "support": [{support}], "scopes": [], "new": [] }}"#
            );
            read(&serde_json::from_str(&json).unwrap())
        };
        assert_eq!(
            with(r#"{ "route": "/equipe/a/campos", "serves": "/equipe/a" }"#)
                .err()
                .map(|_| ()),
            None
        );
        let stray = with(r#"{ "route": "/equipe/a/campos", "serves": "/equipe/b" }"#);
        assert!(stray.err().unwrap().contains("which is not a screen"));
        let twice = with(r#"{ "route": "/equipe/a", "serves": "/equipe/a" }"#);
        assert!(twice.err().unwrap().contains("declared twice"));
    }

    #[test]
    fn every_hub_is_listed_once_in_order_with_one_page_of_its_own() {
        let screen = |route: &str, hub: &str, kind: &str| {
            format!(
                r#"{{ "route": "{route}", "hub": "{hub}", "kind": "{kind}", "access": "staff_bar::any_staff", "name": "n" }}"#
            )
        };
        let page = |key: &str| format!("/equipe/modulo/{key}");
        let hub = |key: &str| {
            format!(
                r#"{{ "key": "{key}", "route": "{}", "name": "hub-{key}", "icon": "i", "tone": "admin" }}"#,
                page(key)
            )
        };
        let with = |screens: &[String], hubs: &[String]| {
            let json = format!(
                r#"{{ "screens": [{}], "scopes": [], "new": [], "hubs": [{}] }}"#,
                screens.join(","),
                hubs.join(",")
            );
            read(&serde_json::from_str(&json).unwrap()).map(|registry| registry.hubs.len())
        };
        let keys = &HUBS[1..];
        let pages: Vec<String> = keys
            .iter()
            .map(|key| screen(&page(key), key, "hub"))
            .collect();
        let listed: Vec<String> = keys.iter().map(|key| hub(key)).collect();
        assert_eq!(with(&pages, &listed), Ok(10));
        // One missing, out of order, a page of another hub, and a second page.
        assert!(with(&pages, &listed[1..]).is_err());
        let mut swapped = listed.clone();
        swapped.swap(0, 1);
        assert!(with(&pages, &swapped).is_err());
        let mut elsewhere = pages.clone();
        elsewhere[0] = screen(&page(keys[0]), keys[1], "hub");
        assert!(with(&elsewhere, &listed).is_err());
        let mut second = pages.clone();
        second.push(screen("/equipe/outra", keys[0], "hub"));
        assert!(
            with(&second, &listed)
                .err()
                .unwrap()
                .contains("exactly its own")
        );
    }

    /// The committed registry with one change, which the rules on hubs and scopes refuse
    /// (§22 item 7).
    #[test]
    fn a_hub_starts_in_a_search_scope_of_its_own_screens() {
        let committed = include_str!("../../data/elzevir/staff-screens.json");
        let with = |from: &str, to: &str| {
            assert_eq!(committed.matches(from).count(), 1, "{from}");
            read(&serde_json::from_str(&committed.replace(from, to)).unwrap())
                .err()
                .unwrap_or_default()
        };
        assert!(read(&serde_json::from_str(committed).unwrap()).is_ok());
        let serials = r#""tone": "catalog", "scope": "assinaturas" }"#;
        // An operation, a scope that does not exist, one of another hub, and none.
        for scope in ["devolucao", "nada", "pedidos"] {
            let to = serials.replace("assinaturas", scope);
            assert!(
                with(serials, &to).contains("is not a search scope of its screens"),
                "{scope}"
            );
        }
        assert!(
            with(serials, r#""tone": "catalog" }"#).contains("does not start in it"),
            "none"
        );
        let own = r#""key": "assinaturas", "hub": "serials","#;
        assert!(
            with(own, &format!(r#"{own} "shortcut": "w","#)).contains("takes no shortcut"),
            "shortcut"
        );
    }

    #[test]
    fn a_screen_is_reached_from_a_screen_reached_directly() {
        let with = |from: &str| {
            let json = format!(
                r#"{{ "screens": [
                     {{ "route": "/equipe/a", "hub": "catalog", "kind": "worklist", "access": "staff_bar::any_staff", "name": "a" }},
                     {{ "route": "/equipe/a/imprimir", "hub": "catalog", "kind": "print", "access": "staff_bar::any_staff", "name": "p", "from": "{from}" }}
                   ], "scopes": [], "new": [] }}"#
            );
            read(&serde_json::from_str(&json).unwrap()).map(|registry| registry.screens.len())
        };
        assert_eq!(with("/equipe/a"), Ok(2));
        assert!(with("/equipe/b").is_err());
        assert!(with("/equipe/a/imprimir").is_err());
    }

    #[test]
    fn a_pending_line_is_on_a_work_list_its_hub_page_lists_and_each_count_once() {
        let with = |lines: &str| {
            let json = format!(
                r#"{{ "screens": [
                     {{ "route": "/equipe/a", "hub": "catalog", "kind": "worklist", "access": "staff_bar::any_staff", "name": "a" }},
                     {{ "route": "/equipe/b", "hub": "catalog", "kind": "operation", "access": "staff_bar::any_staff", "name": "b" }},
                     {{ "route": "/equipe/a/{{id}}", "hub": "catalog", "kind": "worklist", "access": "staff_bar::any_staff", "name": "c" }}
                   ], "scopes": [], "new": [], "pending": [{lines}] }}"#
            );
            read(&serde_json::from_str(&json).unwrap()).map(|registry| registry.pending.len())
        };
        let line = |screen: &str, count: &str| {
            format!(r#"{{ "screen": "{screen}", "text": "t", "count": "{count}" }}"#)
        };
        assert_eq!(with(&line("/equipe/a", "HoldsToPull")), Ok(1));
        // Not a work list, one with a parameter, or no screen at all.
        assert!(with(&line("/equipe/b", "HoldsToPull")).is_err());
        assert!(with(&line("/equipe/a/{id}", "HoldsToPull")).is_err());
        assert!(with(&line("/equipe/z", "HoldsToPull")).is_err());
        // A count that is not a variant name, or one taken twice.
        assert!(with(&line("/equipe/a", "holds_to_pull")).is_err());
        let twice = [
            line("/equipe/a", "HoldsToPull"),
            line("/equipe/a", "HoldsToPull"),
        ];
        assert!(with(&twice.join(",")).is_err());
    }

    #[test]
    fn a_header_key_is_slash_question_mark_or_a_reserved_letter_and_taken_once() {
        let with = |keys: &str| {
            let json = format!(r#"{{ "screens": [], "scopes": [], "new": [], "keys": [{keys}] }}"#);
            read(&serde_json::from_str(&json).unwrap()).map(|registry| registry.keys.len())
        };
        let key = |keys: &str| {
            format!(r#"{{ "keys": "{keys}", "label": "l", "access": "staff_bar::any_staff" }}"#)
        };
        assert_eq!(
            with(&[key("/"), key("?"), key("F6"), key("Alt+K")].join(",")),
            Ok(4)
        );
        // A letter a scope may take, a lower-case letter, another key or the same key twice.
        for refused in [
            key("Alt+U"),
            key("Alt+k"),
            key("Ctrl+K"),
            key("F7"),
            key("Alt+KL"),
            [key("Alt+K"), key("Alt+K")].join(","),
        ] {
            assert!(with(&refused).is_err(), "{refused}");
        }
        assert!(with(r#"{ "keys": "/", "label": "", "access": "staff_bar::any_staff" }"#).is_err());
    }

    #[test]
    fn a_screen_key_belongs_to_a_declared_screen_and_never_to_the_header() {
        let with = |keys: &str| {
            let json = format!(
                r#"{{ "screens": [{{ "route": "/equipe/a", "hub": "catalog", "kind": "worklist", "access": "staff_bar::any_staff", "name": "a" }}],
                     "scopes": [], "new": [],
                     "keys": [{{ "keys": "Alt+K", "label": "l", "access": "staff_bar::any_staff" }}],
                     "screen_keys": [{keys}] }}"#
            );
            read(&serde_json::from_str(&json).unwrap()).map(|registry| registry.screen_keys.len())
        };
        let key = |screen: &str, keys: &str| {
            format!(
                r#"{{ "screen": "{screen}", "keys": "{keys}", "label": "l", "access": "staff_bar::any_staff" }}"#
            )
        };
        let a = |keys: &str| key("/equipe/a", keys);
        assert_eq!(
            with(&[a("M"), a("F2 / E"), a("Alt+Z"), a("Ctrl+D")].join(",")),
            Ok(4)
        );
        // Another screen, the header's own keys, a scope's letter, or the same key twice.
        for refused in [
            key("/equipe/b", "M"),
            a("/"),
            a("?"),
            a("Alt+K"),
            a("Alt+U"),
            [a("M"), a("M")].join(","),
        ] {
            assert!(with(&refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn entries_without_a_screen_or_with_a_taken_shortcut_are_refused() {
        let orphan = r#"{ "screen": "/equipe/b", "label": "b", "icon": "i", "tone": "admin" }"#;
        assert!(
            registry("", orphan)
                .err()
                .unwrap()
                .contains("no screen has the route")
        );
        // Since W1-7 no placeholder is accepted, whatever roadmap item it names.
        let promise = r#"{ "screen": null, "access": "staff_bar::any_staff", "label": "b", "icon": "i", "tone": "admin" }"#;
        for planned in ["", r#", "planned": "W1-7""#] {
            let entry =
                promise.replace(r#""screen": null"#, &format!(r#""screen": null{planned}"#));
            assert!(
                registry("", &entry)
                    .err()
                    .unwrap()
                    .contains("needs a screen"),
                "{entry}"
            );
        }
        let silent = SCOPE.replace(r#""parameter": "q", "#, "");
        assert!(registry(&silent, "").err().unwrap().contains("`parameter`"));
        let twice = format!(
            "{SCOPE}, {}",
            SCOPE.replace(r#""key": "a""#, r#""key": "b""#)
        );
        assert!(registry(&twice, "").err().unwrap().contains("Alt+U"));
        let browser = SCOPE.replace(r#""shortcut": "u""#, r#""shortcut": "f""#);
        assert!(registry(&browser, "").err().unwrap().contains("reserved"));
        let tone = SCOPE.replace(r#""tone": "catalog""#, r#""tone": "green""#);
        assert!(registry(&tone, "").err().unwrap().contains("`tone`"));
    }
}
