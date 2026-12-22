// SPDX-License-Identifier: GPL-3.0-or-later
//! Cards and commands of the sections, laid out by one frame for every terminal size.

use crate::{
    LiveState, Messages, Mode, Panel, Section,
    ui::{
        self, Action, Availability, Button, Scene, Variant,
        page::{self, Page, columns, inset, slice, strong},
        theme,
    },
};
use ratatui::{
    Frame,
    crossterm::event::KeyCode,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};

/// Where a card goes when two columns fit; otherwise cards follow one another.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Right,
    Full,
}

pub(crate) enum Body {
    Lines(Vec<Line<'static>>),
    /// Addresses with their Copy and Open buttons, then these lines.
    Addresses(&'static [crate::overview::Endpoint], Vec<Line<'static>>),
}

pub(crate) struct Card {
    pub(crate) title: &'static str,
    pub(crate) side: Side,
    pub(crate) body: Body,
}

impl Card {
    pub(crate) fn new(title: &'static str, side: Side, lines: Vec<Line<'static>>) -> Self {
        Self {
            title,
            side,
            body: Body::Lines(lines),
        }
    }

    fn height(&self, width: u16) -> u16 {
        let (fixed, lines) = match &self.body {
            Body::Lines(lines) => (0, lines),
            Body::Addresses(rows, lines) => {
                (1 + u16::try_from(rows.len()).unwrap_or_default(), lines)
            }
        };
        let text = Paragraph::new(lines.clone())
            .wrap(Wrap { trim: false })
            .line_count(width.saturating_sub(2));
        // The title, the contents and a closing row of air.
        2 + fixed + u16::try_from(text).unwrap_or(u16::MAX / 2)
    }
}

/// One button of the command bar.
pub(crate) struct Command {
    pub(crate) label: &'static str,
    pub(crate) action: Action,
    /// The key shown beside the label while the command is available.
    pub(crate) shortcut: Option<char>,
    pub(crate) variant: Variant,
    pub(crate) state: Availability,
}

impl Command {
    pub(crate) const fn new(
        label: &'static str,
        key: char,
        variant: Variant,
        state: Availability,
    ) -> Self {
        Self {
            label,
            action: Action::Key(KeyCode::Char(key)),
            shortcut: Some(key),
            variant,
            state,
        }
    }

    fn label(&self, m: &Messages, ascii: bool) -> String {
        let label = ui::label(m.get(self.label), ascii);
        match self.shortcut {
            Some(key) if self.state == Availability::Enabled => format!("{label} [{key}]"),
            _ => label,
        }
    }
}

/// What a section shows: its state in one line, cards that scroll and commands that do not.
pub(crate) struct Content {
    pub(crate) heading: (String, Color),
    pub(crate) cards: Vec<Card>,
    pub(crate) commands: Vec<Command>,
}

/// Column where values start in a list of facts.
const VALUE: usize = 24;

fn padded(label: &str) -> String {
    let gap = VALUE.saturating_sub(Line::from(label).width()).max(2);
    format!("{label}{}", " ".repeat(gap))
}

/// A name and its value, aligned with the other facts of the card.
pub(crate) fn fact(m: &Messages, key: &str, value: Option<String>) -> Line<'static> {
    let known = value.is_some();
    Line::from(vec![
        Span::styled(padded(&m.get(key)), Style::new().fg(theme::MUTED)),
        Span::styled(
            value.unwrap_or_else(|| m.get("panel-unknown")),
            Style::new().fg(if known { theme::TEXT } else { theme::MUTED }),
        ),
    ])
}

/// A name and its state, readable without color through the state's own words.
pub(crate) fn state(
    m: &Messages,
    key: &str,
    (state, color): (String, Color),
    ascii: bool,
) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            if ascii { "* " } else { "● " },
            Style::new().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(padded(&m.get(key)), Style::new().fg(theme::TEXT)),
        Span::styled(state, Style::new().fg(color).add_modifier(Modifier::BOLD)),
    ])
}

pub(crate) fn note(m: &Messages, key: &str) -> Line<'static> {
    Line::from(m.get(key)).style(Style::new().fg(theme::MUTED))
}

fn content(panel: &Panel, live: &LiveState, m: &Messages, ascii: bool) -> Option<Content> {
    if let Some(inspection) = &panel.inspection {
        return Some(inspection.content(panel, m));
    }
    match panel.section {
        Section::Dashboard | Section::Backup => None,
        Section::Diagnostics => Some(crate::diagnostic_view::content(panel, m, ascii)),
        Section::Addresses => Some(crate::access_center::content(panel, live, m, ascii)),
        Section::Updates => Some(crate::update_view::content(panel, m)),
        Section::Restart => Some(crate::service_view::content(panel, live, m)),
        Section::Settings => Some(crate::settings_view::content(panel, live, m)),
    }
}

fn demo(panel: &Panel, m: &Messages) -> Content {
    let spinner = ["|", "/", "-", "\\"]
        .get(panel.tick % 4)
        .copied()
        .unwrap_or("|");
    Content {
        heading: (m.get("panel-demo"), theme::WARNING),
        cards: vec![
            Card::new(
                panel.section.key(),
                Side::Left,
                vec![
                    Line::from(m.get(&format!("{}-body", panel.section.key()))),
                    Line::default(),
                    note(m, "panel-no-actions"),
                ],
            ),
            Card::new(
                "panel-context",
                Side::Right,
                vec![
                    Line::from(m.get("panel-institution")),
                    Line::from(m.get("panel-unread")),
                    Line::from(format!("{spinner} {}", m.get("panel-animation"))),
                ],
            ),
        ],
        commands: (panel.section == Section::Dashboard)
            .then_some(Command {
                label: "desk-gallery",
                action: Action::Gallery,
                shortcut: None,
                variant: Variant::Primary,
                state: Availability::Enabled,
            })
            .into_iter()
            .collect(),
    }
}

/// Position of every card in content coordinates, and the total height.
fn place(cards: &[Card], width: u16) -> (Vec<Rect>, u16) {
    let wide = width >= page::WIDE - 6;
    let half = (width.saturating_sub(1)) / 2;
    let (mut left, mut right) = (0u16, 0u16);
    let mut areas = Vec::with_capacity(cards.len());
    for card in cards {
        let area = if !wide || card.side == Side::Full {
            let y = left.max(right);
            Rect::new(0, y, width, card.height(width))
        } else if card.side == Side::Left {
            Rect::new(0, left, half, card.height(half))
        } else {
            Rect::new(half + 1, right, width - half - 1, card.height(half))
        };
        let next = area.bottom().saturating_add(1);
        if !wide || card.side != Side::Right {
            left = next;
        }
        if !wide || card.side != Side::Left {
            right = next;
        }
        areas.push(area);
    }
    // Neighbors on the same row end together.
    if let [first, second, ..] = areas.as_mut_slice()
        && first.y == second.y
        && first.x != second.x
    {
        let height = first.height.max(second.height);
        if cards
            .iter()
            .skip(2)
            .all(|card| card.side == Side::Full || !wide)
        {
            first.height = height;
            second.height = height;
        }
    }
    (areas, left.max(right).saturating_sub(1))
}

/// Draws the section, or answers `false` when it has a workspace of its own.
pub(crate) fn draw(
    frame: &mut Frame,
    panel: &Panel,
    m: &Messages,
    ascii: bool,
    scene: &mut Scene,
) -> bool {
    let content = match &panel.mode {
        Mode::Demo => demo(panel, m),
        Mode::Live(live) => match content(panel, live, m, ascii) {
            Some(content) => content,
            None => return false,
        },
    };
    let area = frame.area();
    let outer = page::margins(area);
    let roomy = u16::from(area.width >= page::WIDE && area.height >= 40);
    page::masthead(frame, panel, m, ascii);
    let heading = slice(outer, 2 + roomy, 1);
    let (title, tint) = &content.heading;
    frame.render_widget(
        Paragraph::new(title.as_str()).style(Style::new().fg(*tint).add_modifier(Modifier::BOLD)),
        heading,
    );
    let bar = if content.commands.is_empty() {
        0
    } else {
        page::bar_height(area)
    };
    let bar = Rect::new(outer.x, area.bottom() - 2 - bar, outer.width, bar);
    let view = Rect::new(
        outer.x,
        heading.bottom() + 1,
        outer.width,
        bar.y.saturating_sub(heading.bottom() + 2),
    );
    let (mut areas, mut total) = place(&content.cards, view.width);
    if total > view.height {
        (areas, total) = place(&content.cards, view.width - 2);
    }
    let limit = total.saturating_sub(view.height);
    scene.scroll_limit = limit;
    scene.page_height = view.height;
    let offset = panel.scroll.min(limit);
    let sample = crate::backup_center::sample(panel);
    let mut sheet = Page {
        frame,
        scene,
        m,
        viewport: view,
        offset,
        ascii,
    };
    for (card, place) in content.cards.into_iter().zip(areas) {
        let r = Rect {
            x: view.x + place.x,
            ..place
        };
        sheet.block(r, card.title);
        let inner = inset(r, 1);
        let text = |top: u16| slice(inner, top, inner.height.saturating_sub(top));
        match card.body {
            Body::Lines(lines) => sheet.paragraph(text(1), lines),
            Body::Addresses(rows, lines) => {
                crate::overview::address_rows(&mut sheet, inner, sample, 1, rows);
                sheet.paragraph(
                    text(2 + u16::try_from(rows.len()).unwrap_or_default()),
                    lines,
                );
            }
        }
    }
    page::scrollbar(frame, view, total, offset);
    let count = u16::try_from(content.commands.len()).unwrap_or(1);
    for (command, slot) in content.commands.iter().zip(columns(bar, count.max(1))) {
        Button::new(command.label(m, ascii), command.action, command.variant)
            .available(command.state)
            .draw(frame, slot, scene);
    }
    page::message_line(frame, scene, panel, m, offset);
    true
}

/// The colors of a known, uncertain or failed state.
pub(crate) const fn tint(ok: Option<bool>) -> Color {
    match ok {
        Some(true) => theme::SUCCESS,
        Some(false) => theme::WARNING,
        None => theme::MUTED,
    }
}

pub(crate) fn emphasis(text: String, color: Color) -> Line<'static> {
    Line::from(text).style(strong(color))
}
