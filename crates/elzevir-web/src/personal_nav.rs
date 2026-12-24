// SPDX-License-Identifier: GPL-3.0-or-later
//! What each staff account puts first in its navigation: the screens it pins, their
//! letters and the order of its hubs (docs/specs/interface/personal-navigation.md). It
//! changes what is shown to that account, and never what the account may do: every pinned
//! screen passes its own access test again each time it is drawn.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::staff_navigation::{
    MAX_PINS, Navigation, NavigationError, NavigationProblem, NavigationSaved, Pin,
    StoredNavigation,
};
use elzevir_web_templates::{BarLink, BarPin, HubPlace, I18n, PinGroup, PinRow, StaffNavigation};

use crate::generated::staff_screens::{HUBS, MODULES, PERSONAL_SHORTCUTS, SCREENS};
use crate::screens::Screen;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/navegacao";

/// Whether accounts keep their own navigation here.
pub(crate) fn offered(state: &AppState, _: &ActiveSession) -> bool {
    state.staff_navigations.is_some()
}

/// The part of an account's choices that applies now.
#[derive(Default)]
pub(crate) struct Personal {
    /// The pinned screens the account may open, in its order.
    pub(crate) pins: Vec<BarPin>,
    /// The hubs' keys in its order; empty for the standard order.
    hubs: Vec<String>,
}

impl Personal {
    /// The place of a hub among the modules. A hub the account never placed comes after
    /// the ones it did, in the standard order.
    pub(crate) fn place(&self, hub: &str) -> usize {
        self.hubs
            .iter()
            .position(|placed| placed == hub)
            .unwrap_or(usize::MAX)
    }
}

/// The account's choices for drawing a page: a failed reading shows the standard
/// navigation, since every screen works without them.
pub(crate) async fn of(state: &AppState, session: &ActiveSession) -> Personal {
    let Some(stored) = stored(state, session).await else {
        return Personal::default();
    };
    Personal {
        pins: pins_shown(&stored.navigation, |screen| {
            (screen.allowed)(state, session)
        }),
        hubs: stored.navigation.hubs().to_vec(),
    }
}

/// What is stored for the account; `None` without the port or when it cannot be read.
async fn stored(state: &AppState, session: &ActiveSession) -> Option<StoredNavigation> {
    let navigations = Arc::clone(state.staff_navigations.as_ref()?);
    let staff = session.identity.id;
    tokio::task::spawn_blocking(move || navigations.navigation(staff))
        .await
        .ok()?
        .ok()
}

/// The screen at `route`, when it is one an account may put first and `allowed` lets it.
pub(crate) fn pinnable(route: &str, allowed: impl Fn(&Screen) -> bool) -> Option<&'static Screen> {
    SCREENS
        .iter()
        .find(|screen| screen.route == route && crate::system_map::shown(screen) && allowed(screen))
}

/// The pinned screens that lead somewhere: a screen that left the registry or that the
/// account may not open is left out, and so is a letter that is no longer free (item 6).
fn pins_shown(navigation: &Navigation, allowed: impl Fn(&Screen) -> bool) -> Vec<BarPin> {
    navigation
        .pins()
        .iter()
        .filter_map(|pin| {
            pinnable(&pin.screen, &allowed).map(|screen| {
                let hub = MODULES.iter().find(|module| module.hub == screen.hub);
                BarPin {
                    link: BarLink {
                        label_key: screen.name_key,
                        icon: hub.map_or("bar-menu", |hub| hub.icon),
                        tone: hub.map_or("admin", |hub| hub.tone),
                        href: screen.route,
                    },
                    letter: pin
                        .letter
                        .filter(|letter| PERSONAL_SHORTCUTS.contains(letter)),
                }
            })
        })
        .collect()
}

/// `GET /equipe/navegacao`: the account's choices, to change.
pub(crate) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !offered(&state, &session) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(stored) = stored(&state, &session).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let saved = pairs.iter().any(|(name, _)| name == "salvo");
    let t = &state.inner.i18n;
    let mut form = drawn(&state, &session, &stored);
    form.notice = saved.then(|| t.get("nav-saved"));
    render(&form)
}

/// `POST /equipe/navegacao`: stores the account's choices, or clears them (`padrao`).
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let field = |name: &str| {
        pairs
            .iter()
            .find(|(key, _)| key == name)
            .map_or("", |(_, value)| value.as_str())
    };
    if !tokens_match(&session.csrf, field("csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(navigations) = state.staff_navigations.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(replaces) = field("revisao").parse::<i64>() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(typed) = Typed::of(&pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let t = &state.inner.i18n;
    let navigation = if field("padrao").is_empty() {
        match typed.navigation(|screen| (screen.allowed)(&state, &session)) {
            Ok(navigation) => navigation,
            Err(refusal) => {
                return refused(
                    &state,
                    &session,
                    (&typed, replaces),
                    refusal.said(t),
                    StatusCode::UNPROCESSABLE_ENTITY,
                );
            }
        }
    } else {
        Navigation::default()
    };
    let saved = NavigationSaved {
        staff: session.identity.id,
        replaces,
        navigation,
    };
    match tokio::task::spawn_blocking(move || navigations.save_navigation(saved)).await {
        Ok(Ok(())) => Redirect::to("/equipe/navegacao?salvo=1").into_response(),
        Ok(Err(NavigationError::Changed)) => {
            let Some(now) = stored(&state, &session).await else {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            };
            // What was typed stays, over the newer revision, so saving again is a choice.
            refused(
                &state,
                &session,
                (&typed, now.revision),
                t.get("nav-changed"),
                StatusCode::CONFLICT,
            )
        }
        Ok(Err(NavigationError::Storage(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The form as sent, before it is known to make sense.
struct Typed {
    /// Screen and letter of each line, blank lines included.
    lines: Vec<(String, Option<char>)>,
    /// The hubs the form listed, in the order their numbers give.
    hubs: Vec<&'static str>,
}

/// Why a form as sent is not a navigation.
#[derive(Debug, PartialEq, Eq)]
enum Refused {
    /// The choices do not fit together.
    Problem(NavigationProblem),
    /// A screen the account may not pin, or that does not exist.
    Screen(String),
    /// A letter that is not offered.
    Letter(char),
    /// A letter on a line without a screen.
    LetterAlone(char),
}

impl Typed {
    /// Reads the form; `None` when a field is not what the page's form sends.
    fn of(pairs: &[(String, String)]) -> Option<Self> {
        let all = |name: &'static str| {
            pairs
                .iter()
                .filter(move |(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        let mut letters = all("letra").map(|value| {
            let mut letters = value.chars();
            match (letters.next(), letters.next()) {
                (letter, None) => Some(letter),
                _ => None,
            }
        });
        let mut lines = Vec::new();
        for screen in all("tela") {
            let letter = letters.next().unwrap_or(Some(None))?;
            lines.push((screen.to_owned(), letter));
        }
        let mut hubs: Vec<(usize, &'static str)> = Vec::new();
        for hub in HUBS {
            let name = format!("ordem-{}", hub.key);
            if let Some((_, place)) = pairs.iter().find(|(key, _)| *key == name) {
                hubs.push((place.parse().ok()?, hub.key));
            }
        }
        // Hubs with the same number keep the standard order (item 4).
        hubs.sort_by_key(|(place, _)| *place);
        Some(Self {
            lines,
            hubs: hubs.into_iter().map(|(_, hub)| hub).collect(),
        })
    }

    /// The choices, checked against the registry and each other.
    fn navigation(&self, allowed: impl Fn(&Screen) -> bool) -> Result<Navigation, Refused> {
        let mut pins = Vec::new();
        for (route, letter) in &self.lines {
            if let Some(letter) = *letter {
                if route.is_empty() {
                    return Err(Refused::LetterAlone(letter));
                }
                if !PERSONAL_SHORTCUTS.contains(&letter) {
                    return Err(Refused::Letter(letter));
                }
            }
            if route.is_empty() {
                continue;
            }
            if pinnable(route, &allowed).is_none() {
                return Err(Refused::Screen(route.clone()));
            }
            pins.push(Pin {
                screen: route.clone(),
                letter: *letter,
            });
        }
        // The standard order is no choice: a hub added later then falls in its place.
        let standard = HUBS
            .iter()
            .map(|hub| hub.key)
            .filter(|key| self.hubs.contains(key));
        let hubs = if standard.eq(self.hubs.iter().copied()) {
            Vec::new()
        } else {
            self.hubs.iter().map(|hub| (*hub).to_owned()).collect()
        };
        Navigation::new(pins, hubs).map_err(Refused::Problem)
    }
}

impl Refused {
    /// The refusal in words: the fact, the value and what to do.
    fn said(&self, t: &I18n) -> String {
        let letter = |key: &str, letter: char| {
            t.get_with(key, "letter", &letter.to_ascii_uppercase().to_string())
        };
        match self {
            Self::Problem(NavigationProblem::TooMany(count)) => t.get_numbers(
                "nav-too-many",
                &[
                    ("count", u64::try_from(*count).unwrap_or(u64::MAX)),
                    ("limit", u64::try_from(MAX_PINS).unwrap_or(u64::MAX)),
                ],
            ),
            Self::Problem(NavigationProblem::ScreenTwice(route)) => {
                t.get_with("nav-screen-twice", "screen", &name_of(t, route))
            }
            Self::Problem(NavigationProblem::LetterTwice(twice)) => {
                letter("nav-letter-twice", *twice)
            }
            Self::Problem(NavigationProblem::HubTwice(hub)) => {
                t.get_with("nav-screen-twice", "screen", hub)
            }
            Self::Screen(route) => t.get_with("nav-screen-unknown", "screen", &name_of(t, route)),
            Self::Letter(unknown) => letter("nav-letter-unknown", *unknown),
            Self::LetterAlone(alone) => letter("nav-letter-alone", *alone),
        }
    }
}

/// A screen's name, or its address when no screen has it.
pub(crate) fn name_of(t: &I18n, route: &str) -> String {
    SCREENS
        .iter()
        .find(|screen| screen.route == route)
        .map_or_else(|| route.to_owned(), |screen| t.get(screen.name_key))
}

/// The page with what was typed, what is wrong with it, and the revision a new try
/// replaces.
fn refused(
    state: &AppState,
    session: &ActiveSession,
    (typed, revision): (&Typed, i64),
    message: String,
    status: StatusCode,
) -> Response {
    let mut form = blank(state, session, revision);
    form.rows = rows(
        typed
            .lines
            .iter()
            .map(|(screen, letter)| (screen.as_str(), *letter)),
    );
    form.hubs = places(state, session, |hub| {
        typed
            .hubs
            .iter()
            .position(|placed| *placed == hub)
            .unwrap_or(usize::MAX)
    });
    form.refused = Some(message);
    let mut response = render(&form);
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    response
}

/// The page with what is stored.
fn drawn<'a>(
    state: &'a AppState,
    session: &'a ActiveSession,
    stored: &StoredNavigation,
) -> StaffNavigation<'a> {
    let pins = pins_shown(&stored.navigation, |screen| {
        (screen.allowed)(state, session)
    });
    let left_out = stored.navigation.pins().len().saturating_sub(pins.len());
    let personal = Personal {
        pins,
        hubs: stored.navigation.hubs().to_vec(),
    };
    let mut form = blank(state, session, stored.revision);
    form.rows = rows(personal.pins.iter().map(|pin| (pin.link.href, pin.letter)));
    form.hubs = places(state, session, |hub| personal.place(hub));
    form.left_out = (left_out > 0).then(|| {
        state.inner.i18n.get_numbers(
            "nav-left-out",
            &[("count", u64::try_from(left_out).unwrap_or(u64::MAX))],
        )
    });
    form
}

/// The screens the account may pin, by hub, in the registry's order.
pub(crate) fn screens_by_hub(state: &AppState, session: &ActiveSession) -> Vec<PinGroup> {
    let t = &state.inner.i18n;
    std::iter::once(("home", "staff-home-title"))
        .chain(HUBS.iter().map(|hub| (hub.key, hub.name_key)))
        .map(|(key, name_key)| PinGroup {
            name: t.get(name_key),
            screens: SCREENS
                .iter()
                .filter(|screen| {
                    screen.hub == key
                        && crate::system_map::shown(screen)
                        && (screen.allowed)(state, session)
                })
                .map(|screen| (screen.route, t.get(screen.name_key)))
                .collect(),
        })
        .filter(|group| !group.screens.is_empty())
        .collect()
}

/// The page with its lists and no choices.
fn blank<'a>(
    state: &'a AppState,
    session: &'a ActiveSession,
    revision: i64,
) -> StaffNavigation<'a> {
    let t = &state.inner.i18n;
    StaffNavigation {
        t,
        csrf: &session.csrf,
        revision,
        notice: None,
        refused: None,
        left_out: None,
        rows: Vec::new(),
        groups: screens_by_hub(state, session),
        letters: PERSONAL_SHORTCUTS.to_vec(),
        hubs: Vec::new(),
    }
}

/// The lines of the form: the ones given, then blank ones up to the most that fit.
fn rows<'a>(given: impl Iterator<Item = (&'a str, Option<char>)>) -> Vec<PinRow> {
    given
        .chain(std::iter::repeat(("", None)))
        .take(MAX_PINS)
        .zip(1..)
        .map(|((screen, letter), number)| PinRow {
            number,
            screen: screen.to_owned(),
            letter,
        })
        .collect()
}

/// The hubs the account opens, in the order `place` gives them, numbered from 1.
fn places(
    state: &AppState,
    session: &ActiveSession,
    place: impl Fn(&str) -> usize,
) -> Vec<HubPlace> {
    let mut hubs: Vec<_> = MODULES
        .iter()
        .filter(|module| (module.allowed)(state, session))
        .collect();
    hubs.sort_by_key(|module| place(module.hub));
    hubs.iter()
        .zip(1..)
        .map(|(module, place)| HubPlace {
            key: module.hub,
            name: state.inner.i18n.get(module.label_key),
            place,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP_ONLY: &str = "/equipe/circulacao/devolucao";

    fn typed(pairs: &[(&str, &str)]) -> Option<Typed> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        Typed::of(&pairs)
    }

    #[test]
    fn a_form_pins_its_filled_lines_in_order() {
        let form = typed(&[
            ("tela", "/equipe/leitores"),
            ("letra", ""),
            ("tela", ""),
            ("letra", ""),
            ("tela", MAP_ONLY),
            ("letra", "g"),
        ])
        .unwrap();
        let navigation = form.navigation(|_| true).unwrap();
        let pins: Vec<_> = navigation
            .pins()
            .iter()
            .map(|pin| (pin.screen.as_str(), pin.letter))
            .collect();
        assert_eq!(pins, [("/equipe/leitores", None), (MAP_ONLY, Some('g'))]);
        assert!(navigation.hubs().is_empty());
    }

    #[test]
    fn a_form_with_what_is_not_offered_is_refused() {
        let line = |screen: &str, letter: &str| {
            typed(&[("tela", screen), ("letra", letter)])
                .unwrap()
                .navigation(|screen| screen.route != "/equipe/leitores")
                .unwrap_err()
        };
        // A letter of the interface, a letter without a screen, a screen of another
        // account's permissions, one that needs a record, and one that does not exist.
        assert_eq!(line(MAP_ONLY, "u"), Refused::Letter('u'));
        assert_eq!(line("", "g"), Refused::LetterAlone('g'));
        for screen in ["/equipe/leitores", "/equipe/mural/{id}", "/equipe/nada"] {
            assert_eq!(line(screen, ""), Refused::Screen(screen.to_owned()));
        }
        assert!(typed(&[("tela", MAP_ONLY), ("letra", "gj")]).is_none());
        assert!(typed(&[("ordem-serials", "first")]).is_none());
    }

    #[test]
    fn hubs_follow_their_numbers_and_the_standard_order_is_no_choice() {
        let order = |pairs: &[(&str, &str)]| {
            typed(pairs)
                .unwrap()
                .navigation(|_| true)
                .unwrap()
                .hubs()
                .to_vec()
        };
        assert_eq!(
            order(&[
                ("ordem-circulation", "2"),
                ("ordem-patrons", "2"),
                ("ordem-serials", "1")
            ]),
            ["serials", "circulation", "patrons"]
        );
        assert!(order(&[("ordem-circulation", "1"), ("ordem-patrons", "1")]).is_empty());
    }

    #[test]
    fn a_pin_that_leads_nowhere_is_left_out() {
        let pin = |screen: &str, letter| Pin {
            screen: screen.to_owned(),
            letter,
        };
        let navigation = Navigation::new(
            vec![
                pin("/equipe/leitores", Some('g')),
                pin("/equipe/gone", Some('j')),
                pin(MAP_ONLY, Some('u')),
            ],
            Vec::new(),
        )
        .unwrap();
        let shown = pins_shown(&navigation, |screen| screen.route != "/equipe/leitores");
        let shown: Vec<_> = shown
            .iter()
            .map(|pin| (pin.link.href, pin.letter))
            .collect();
        // The letter a later version took stops working; the screen stays.
        assert_eq!(shown, [(MAP_ONLY, None)]);
    }
}
