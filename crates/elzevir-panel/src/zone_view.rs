// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's time zone, chosen by place and by the time on the wall.
use crate::{
    Form, Messages, Mode, Operation, Panel,
    ui::{Action, Button, Scene, Variant, page::enabled, theme},
};
use jiff::{Timestamp, tz::TimeZone};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent},
    layout::{Constraint, Layout, Margin, Rect},
    style::{Modifier, Style},
    widgets::{Clear, Paragraph, Wrap},
};
use std::sync::LazyLock;

/// Zones whose places the interface names, because the city of the zone does not tell a person
/// in another state that it is theirs: the zone, the message with the places it covers, and the
/// words that also find it, already without accents.
const PLACES: [(&str, &str, &str); 16] = [
    (
        "America/Sao_Paulo",
        "zone-sao-paulo",
        "brasilia distrito federal goias minas gerais espirito santo rio de janeiro parana santa catarina rio grande do sul",
    ),
    ("America/Bahia", "zone-bahia", "salvador"),
    (
        "America/Fortaleza",
        "zone-fortaleza",
        "ceara maranhao paraiba piaui rio grande do norte joao pessoa natal sao luis teresina",
    ),
    ("America/Recife", "zone-recife", "pernambuco"),
    ("America/Maceio", "zone-maceio", "alagoas sergipe aracaju"),
    ("America/Belem", "zone-belem", "para amapa macapa"),
    ("America/Araguaina", "zone-araguaina", "tocantins palmas"),
    ("America/Manaus", "zone-manaus", "amazonas"),
    ("America/Cuiaba", "zone-cuiaba", "mato grosso"),
    (
        "America/Campo_Grande",
        "zone-campo-grande",
        "mato grosso do sul",
    ),
    ("America/Porto_Velho", "zone-porto-velho", "rondonia"),
    ("America/Boa_Vista", "zone-boa-vista", "roraima"),
    ("America/Rio_Branco", "zone-rio-branco", "acre"),
    ("America/Santarem", "zone-santarem", "para oeste"),
    ("America/Eirunepe", "zone-eirunepe", "amazonas oeste"),
    ("America/Noronha", "zone-noronha", "fernando de noronha"),
];

/// Regions of the zones a person knows by a city; the other names are old aliases.
const REGIONS: [&str; 10] = [
    "Africa",
    "America",
    "Antarctica",
    "Arctic",
    "Asia",
    "Atlantic",
    "Australia",
    "Europe",
    "Indian",
    "Pacific",
];

/// Every zone offered: first those with named places, then the rest by name.
static ZONES: LazyLock<Vec<String>> = LazyLock::new(|| {
    let mut others = jiff::tz::db()
        .available()
        .map(|name| name.as_str().to_owned())
        .filter(|name| {
            name.split_once('/')
                .is_some_and(|(region, _)| REGIONS.contains(&region))
                && !PLACES.iter().any(|(zone, ..)| zone == name)
        })
        .collect::<Vec<_>>();
    others.sort();
    let named = PLACES.iter().map(|(zone, ..)| (*zone).to_owned());
    named
        .filter(|name| TimeZone::get(name).is_ok())
        .chain(others)
        .collect()
});

/// What a person types and what a zone is called, compared without accents, case or `_`.
fn plain(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'ê' | 'è' | 'ë' => 'e',
            'í' | 'î' | 'ì' | 'ï' => 'i',
            'ó' | 'ô' | 'õ' | 'ò' | 'ö' => 'o',
            'ú' | 'û' | 'ù' | 'ü' => 'u',
            'ç' => 'c',
            '_' => ' ',
            other => other,
        })
        .collect()
}

/// The zones that `typed` finds, in the order of [`ZONES`].
fn found(typed: &str) -> Vec<&'static str> {
    let typed = plain(typed.trim());
    ZONES
        .iter()
        .map(String::as_str)
        .filter(|zone| {
            plain(zone).contains(&typed)
                || PLACES
                    .iter()
                    .any(|(name, _, words)| name == zone && words.contains(&typed))
        })
        .collect()
}

/// The zone that `typed` names exactly, spelled as the time zone database does.
fn named(typed: &str) -> Option<String> {
    let zone = TimeZone::get(typed.trim()).ok()?;
    zone.iana_name().map(str::to_owned)
}

/// The form that chooses the zone, empty so that every place can be sought at once.
pub(crate) fn operation(panel: &Panel) -> Option<Operation> {
    (panel.inspection.is_none() && matches!(panel.mode, Mode::Live(_))).then(|| {
        Operation::TimeZone {
            name: String::new(),
        }
    })
}

/// A library nobody gave a zone, on a computer whose clock follows none, as rented servers do.
pub(crate) fn unset(panel: &Panel) -> bool {
    let Mode::Live(live) = &panel.mode else {
        return false;
    };
    let library = &live.institution;
    !library.zone_chosen
        && library.time_zone.as_ref().is_some_and(|zone| {
            zone.iana_name().is_none_or(|name| {
                matches!(
                    name.strip_prefix("Etc/").unwrap_or(name),
                    "UTC" | "UCT" | "GMT" | "Universal" | "Zulu"
                )
            })
        })
}

/// The hour it is now in the library, with the name of its zone when it has one of a place.
pub(crate) fn clock(panel: &Panel, m: &Messages) -> Option<String> {
    let Mode::Live(live) = &panel.mode else {
        return None;
    };
    let zone = live.institution.time_zone.as_ref()?;
    let now = hour(zone, Timestamp::now());
    if unset(panel) {
        return Some(m.values("zone-computer", &[("value", now)]));
    }
    let name = zone.iana_name().map(crate::dashboard::text)?;
    Some(format!("{name} · {now}"))
}

fn hour(zone: &TimeZone, now: Timestamp) -> String {
    now.to_zoned(zone.clone()).strftime("%H:%M").to_string()
}

/// `Enter` saves a zone that is chosen; before that it takes the first place found.
/// Returns false for the keys that only edit the text.
pub(crate) fn key(panel: &mut Panel, key: &KeyEvent) -> bool {
    let Some(form) = panel.form.as_mut().filter(|form| is_zone(form)) else {
        return false;
    };
    form.notice = None;
    if key.code != KeyCode::Enter {
        return false;
    }
    let typed = form.values.first().cloned().unwrap_or_default();
    if named(&typed).is_none()
        && !typed.trim().is_empty()
        && let Some(first) = found(&typed).first()
    {
        form.choose(0, first);
    } else {
        panel.submit_form();
    }
    true
}

fn is_zone(form: &Form) -> bool {
    matches!(form.operation, Operation::TimeZone { .. })
}

/// Holds a text that names no zone. Nothing is sent when it returns true.
pub(crate) fn review(panel: &mut Panel) -> bool {
    let Some(form) = panel.form.as_mut().filter(|form| is_zone(form)) else {
        return false;
    };
    if let Some(name) = form.values.first().and_then(|typed| named(typed)) {
        form.values = vec![name];
        return false;
    }
    form.field = 0;
    form.notice = Some("zone-pick");
    true
}

/// Draws the window of the choice in the place of the usual form. Returns false for other forms.
pub(crate) fn draw(
    frame: &mut Frame,
    panel: &Panel,
    m: &Messages,
    ascii: bool,
    scene: &mut Scene,
) -> bool {
    draw_at(frame, panel, m, ascii, scene, Timestamp::now())
}

fn draw_at(
    frame: &mut Frame,
    panel: &Panel,
    m: &Messages,
    ascii: bool,
    scene: &mut Scene,
    now: Timestamp,
) -> bool {
    let Some(form) = panel.form.as_ref().filter(|form| is_zone(form)) else {
        return false;
    };
    let screen = frame.area();
    let (width, height) = (screen.width.min(76), screen.height.min(28));
    let popup = Rect::new(
        screen.x + (screen.width - width) / 2,
        screen.y + (screen.height - height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, popup);
    let title = m.get(form.operation.key());
    let block = crate::view::block(format!(" {title} "), ascii)
        .title_style(Style::new().fg(theme::TEXT).add_modifier(Modifier::BOLD));
    let inner = block.inner(popup).inner(Margin::new(1, 0));
    frame.render_widget(block, popup);
    let help = Paragraph::new(m.get("zone-help")).wrap(Wrap { trim: true });
    let rows = u16::try_from(help.line_count(inner.width)).unwrap_or(2);
    let [help_area, field, list, notice, buttons] = Layout::vertical([
        Constraint::Length(rows),
        Constraint::Length(2),
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(inner);
    frame.render_widget(help.style(Style::new().fg(theme::TEXT)), help_area);
    crate::operation_view::fields(frame, form, field, m, scene);
    let typed = form.values.first().map_or("", String::as_str);
    let chosen = named(typed);
    let matches = found(typed);
    let capacity = usize::from(list.height);
    for (zone, y) in matches.iter().copied().take(capacity).zip(list.y..) {
        place(
            frame,
            Rect {
                y,
                height: 1,
                ..list
            },
            (zone, chosen.as_deref() == Some(zone), now),
            m,
            scene,
        );
    }
    let (said, color) = if let Some(key) = form.notice {
        (m.get(key), theme::WARNING)
    } else if chosen.is_some() {
        (m.get("zone-chosen"), theme::MUTED)
    } else if matches.is_empty() {
        (m.get("zone-none"), theme::WARNING)
    } else if let Some(more) = matches.len().checked_sub(capacity).filter(|n| *n > 0) {
        (
            m.values("zone-more", &[("count", more.to_string())]),
            theme::MUTED,
        )
    } else {
        (m.get("zone-choose"), theme::MUTED)
    };
    frame.render_widget(Paragraph::new(said).style(Style::new().fg(color)), notice);
    let [save, cancel] = Layout::horizontal([Constraint::Fill(1); 2])
        .spacing(1)
        .areas(buttons);
    Button::new(m.get("op-save"), Action::Submit, Variant::Primary)
        .available(enabled(chosen.is_some()))
        .draw(frame, save, scene);
    Button::new(
        m.get("desk-cancel"),
        Action::Key(KeyCode::Esc),
        Variant::Secondary,
    )
    .draw(frame, cancel, scene);
    true
}

/// One place: the hour there comes first, because it is what a person can check.
fn place(
    frame: &mut Frame,
    area: Rect,
    (zone, chosen, now): (&'static str, bool, Timestamp),
    m: &Messages,
    scene: &mut Scene,
) {
    let time = TimeZone::get(zone).map_or_else(|_| String::new(), |tz| hour(&tz, now));
    let mark = if chosen { "(*)" } else { "( )" };
    let covers = PLACES
        .iter()
        .find(|(name, ..)| *name == zone)
        .map_or_else(String::new, |(_, key, _)| m.get(key));
    // A focused button starts with a mark of two columns.
    let width = usize::from(area.width.saturating_sub(2));
    let label = format!("{mark} {time}  {zone:<22} {covers}");
    let variant = if chosen {
        Variant::Secondary
    } else {
        Variant::Quiet
    };
    Button::new(format!("{label:<width$}"), Action::Choose(0, zone), variant)
        .draw(frame, area, scene);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Institution, ObservationRequest, Section};
    use ratatui::{
        Terminal,
        backend::TestBackend,
        crossterm::event::{Event, KeyModifiers},
    };

    const SIZES: [(u16, u16); 4] = [(80, 18), (80, 24), (120, 40), (200, 60)];

    fn panel(zone: &str, chosen: bool) -> Panel {
        Panel::live(Institution {
            name: Some("Biblioteca Horizonte".into()),
            time_zone: Some(TimeZone::get(zone).unwrap()),
            zone_chosen: chosen,
            ..Institution::default()
        })
    }

    fn opened() -> Panel {
        let mut panel = panel("UTC", false);
        panel.section = Section::Settings;
        press(&mut panel, KeyCode::Char('z'));
        assert!(panel.form.as_ref().is_some_and(is_zone));
        panel
    }

    fn press(panel: &mut Panel, code: KeyCode) {
        panel.handle(&Event::Key(KeyEvent::new(code, KeyModifiers::NONE)), 80, 24);
    }

    fn write(panel: &mut Panel, text: &str) {
        for c in text.chars() {
            press(panel, KeyCode::Char(c));
        }
    }

    fn value(panel: &Panel) -> &str {
        panel.form.as_ref().unwrap().values.first().unwrap()
    }

    fn screen(panel: &Panel, lang: &str, (width, height): (u16, u16), scene: &mut Scene) -> String {
        let m = Messages::new(lang).unwrap();
        let now = "2026-12-22T17:32:00Z".parse().unwrap();
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|f| assert!(draw_at(f, panel, &m, false, scene, now)))
            .unwrap();
        scene.reconcile();
        let buffer = terminal.backend().buffer();
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
                    + "\n"
            })
            .collect()
    }

    #[test]
    fn a_place_is_found_by_state_by_city_and_without_accents() {
        for (typed, zone) in [
            ("minas", "America/Sao_Paulo"),
            ("Brasília", "America/Sao_Paulo"),
            ("sao paulo", "America/Sao_Paulo"),
            ("Ceará", "America/Fortaleza"),
            ("bahia", "America/Bahia"),
            ("mato grosso do sul", "America/Campo_Grande"),
            ("lisbon", "Europe/Lisbon"),
            (" PORTO ", "America/Porto_Velho"),
        ] {
            assert_eq!(found(typed).first(), Some(&zone), "{typed}");
        }
        assert!(found("nowhere at all").is_empty());
        // Nothing typed offers everything, the named places first, each only once.
        let all = found("");
        assert_eq!(all.first(), Some(&"America/Sao_Paulo"));
        assert!(all.len() > 300, "{}", all.len());
        let mut once = all.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), all.len());
        assert!(PLACES.iter().all(|(zone, ..)| all.contains(zone)));
    }

    #[test]
    fn every_place_says_the_hour_there_and_nothing_is_cut() {
        for lang in ["en", "pt-BR"] {
            for size in SIZES {
                let shown = screen(&opened(), lang, size, &mut Scene::default());
                assert!(shown.contains("( ) 14:32  America/Sao_Paulo"), "{shown}");
                assert!(
                    shown.contains("DF, ES, GO, MG, PR, RJ, RS, SC, SP"),
                    "{shown}"
                );
                assert!(shown.contains("America/Bahia"), "{shown}");
                let more = shown
                    .lines()
                    .any(|l| l.contains("more. Type") || l.contains("Há mais"));
                assert!(more, "the list never ends in silence\n{shown}");
            }
        }
        let shown = screen(&opened(), "pt-BR", (80, 24), &mut Scene::default());
        assert!(shown.contains("- Salvar"), "nothing chosen yet\n{shown}");
        // How many are left out depends on the time zone database of the computer.
        let listed = shown.lines().filter(|line| line.contains("( ) ")).count();
        let left = format!("Há mais {}.", found("").len() - listed);
        assert!(shown.contains(&left), "{left}\n{shown}");
        let blank = format!("{:width$}", "Há mais N.", width = left.chars().count());
        insta::assert_snapshot!("zone_pt-BR", shown.replace(&left, &blank));
    }

    #[test]
    fn enter_takes_the_first_place_found_and_only_then_saves() {
        let mut panel = opened();
        write(&mut panel, "bahia");
        press(&mut panel, KeyCode::Enter);
        assert_eq!(value(&panel), "America/Bahia");
        assert!(panel.diagnostics.requested.is_none());
        let shown = screen(&panel, "en", (80, 18), &mut Scene::default());
        assert!(shown.contains("(*) 14:32  America/Bahia"), "{shown}");
        press(&mut panel, KeyCode::Enter);
        assert!(panel.form.is_none());
        assert!(matches!(
            &panel.diagnostics.requested,
            Some(ObservationRequest::Operate(Operation::TimeZone { name })) if name == "America/Bahia"
        ));
    }

    #[test]
    fn what_names_no_place_is_never_sent() {
        for typed in ["", "nowhere at all"] {
            let mut panel = opened();
            write(&mut panel, typed);
            press(&mut panel, KeyCode::Enter);
            panel.submit_form();
            assert!(panel.form.is_some() && panel.diagnostics.requested.is_none());
            let shown = screen(&panel, "en", (80, 18), &mut Scene::default());
            assert!(
                shown.contains("Choose a place from the list first"),
                "{shown}"
            );
        }
        let mut panel = opened();
        press(&mut panel, KeyCode::Esc);
        assert!(panel.form.is_none() && panel.diagnostics.requested.is_none());
    }

    #[test]
    fn a_place_is_chosen_with_the_mouse_or_with_the_keyboard() {
        for size in SIZES {
            let panel = opened();
            let mut scene = Scene::default();
            let shown = screen(&panel, "en", size, &mut scene);
            let chosen = Action::Choose(0, "America/Bahia");
            let (y, line) = (0..)
                .zip(shown.lines())
                .find(|(_, line)| line.contains("America/Bahia"))
                .unwrap();
            let before = line.split("America").next().unwrap().chars().count();
            let at = (u16::try_from(before).unwrap(), y).into();
            scene.press(at);
            assert_eq!(scene.release(at), Some(chosen));
            assert!((0..9).any(|_| scene.focus_next(true) == Some(chosen)));
        }
    }

    #[test]
    fn only_a_computer_without_a_zone_asks_for_one() {
        for zone in ["UTC", "Etc/UTC"] {
            assert!(unset(&panel(zone, false)), "{zone}");
            assert!(!unset(&panel(zone, true)), "{zone} chosen on purpose");
        }
        assert!(!unset(&panel("America/Bahia", false)));
        let m = Messages::new("en").unwrap();
        let shown = clock(&panel("UTC", false), &m).unwrap();
        assert!(shown.ends_with("by the computer's clock"), "{shown}");
        assert!(
            clock(&panel("America/Bahia", false), &m)
                .is_some_and(|s| s.starts_with("America/Bahia · "))
        );
    }
}
