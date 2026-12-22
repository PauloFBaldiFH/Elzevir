// SPDX-License-Identifier: GPL-3.0-or-later
//! Pure rendering; terminal I/O is confined to the runtime.

use crate::{
    Messages, Mode, Panel, Section,
    ui::{self, Action, Scene, theme},
};
use ratatui::{
    Frame,
    layout::{Constraint, Margin, Rect},
    style::Style,
    symbols::border,
    text::Line,
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap},
};

/// Where the section palette opens.
pub(crate) fn palette_area(area: Rect) -> Rect {
    area.centered(Constraint::Max(48), Constraint::Max(9))
}

pub(crate) fn block(title: String, ascii: bool) -> Block<'static> {
    let border = if ascii {
        border::Set {
            top_left: "+",
            top_right: "+",
            bottom_left: "+",
            bottom_right: "+",
            vertical_left: "|",
            vertical_right: "|",
            horizontal_top: "-",
            horizontal_bottom: "-",
        }
    } else {
        border::ROUNDED
    };
    Block::default()
        .borders(Borders::ALL)
        .border_set(border)
        .style(theme::surface())
        .border_style(Style::new().fg(theme::BORDER))
        .title_style(Style::new().fg(theme::TEXT))
        .title(title)
}

fn palette(
    frame: &mut Frame,
    selected: Section,
    messages: &Messages,
    area: Rect,
    ascii: bool,
    scene: &mut Scene,
) {
    let inner = area.inner(Margin::new(1, 1));
    let items = (0..).zip(Section::ALL).map(|(index, section)| {
        let hover = index < inner.height
            && scene.add(
                Rect::new(inner.x, inner.y + index, inner.width, 1),
                Action::Section(section),
            );
        let style = if hover {
            theme::surface().add_modifier(ratatui::style::Modifier::UNDERLINED)
        } else {
            theme::surface()
        };
        ListItem::new(format!(
            "{}  {}  {}",
            index + 1,
            section.shortcut(),
            messages.get(section.key())
        ))
        .style(style)
    });
    let mut selection = ListState::default()
        .with_selected(Section::ALL.iter().position(|section| *section == selected));
    let border = block(messages.get("panel-menu"), ascii)
        .title_bottom(Line::from(messages.get("panel-palette-help")).centered());
    let list = List::new(items)
        .block(border)
        .highlight_symbol(if ascii { "> " } else { "▌ " })
        .highlight_style(theme::selected());
    frame.render_stateful_widget(list, area, &mut selection);
}

/// Draws a frame without reading external state or executing operations.
pub fn draw(frame: &mut Frame, panel: &Panel, messages: &Messages, ascii: bool) {
    interactive(frame, panel, messages, ascii, &mut Scene::default());
}

pub(crate) fn too_small(width: u16, height: u16) -> bool {
    width < 80 || height < 18
}

pub(crate) fn interactive(
    frame: &mut Frame,
    panel: &Panel,
    messages: &Messages,
    ascii: bool,
    scene: &mut Scene,
) {
    scene.clear();
    let area = frame.area();
    ui::fill(frame, area, theme::muted());
    if too_small(area.width, area.height) {
        frame.render_widget(
            Paragraph::new(messages.get(if panel.form.is_some() {
                "panel-small-form"
            } else {
                "panel-small"
            }))
            .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }
    if scene.gallery && matches!(panel.mode, Mode::Demo) {
        crate::overview::gallery(frame, messages, scene);
        return;
    }
    let tabs = ui::page::slice(area, 1, 1);
    draw_tabs(frame, tabs, panel, messages, scene);
    if panel.section == Section::Dashboard && matches!(panel.mode, Mode::Live(_)) {
        crate::overview::draw(frame, panel, messages, ascii, scene);
    } else if !crate::sections::draw(frame, panel, messages, ascii, scene) {
        crate::backup_center::draw(frame, panel, messages, ascii, scene);
    }
    if panel.form.is_some() {
        scene.clear();
        ui::dim(frame);
        crate::operation_view::form(frame, panel, messages, ascii, scene);
    } else if panel.palette {
        scene.clear();
        ui::dim(frame);
        let popup = palette_area(area);
        frame.render_widget(Clear, popup);
        palette(frame, panel.palette_cursor, messages, popup, ascii, scene);
    }
}

fn draw_tabs(frame: &mut Frame, tabs: Rect, panel: &Panel, messages: &Messages, scene: &mut Scene) {
    let buttons = Section::ALL
        .into_iter()
        .enumerate()
        .map(|(index, section)| {
            let label = messages.get(section.key());
            let label = if tabs.width < 100 {
                label
            } else {
                format!("{} {label}", index + 1)
            };
            (label, Action::Section(section), panel.section == section)
        });
    scene.buttons(frame, tabs, buttons);
}

#[cfg(test)]
mod tests {
    use super::{Rect, block, theme};
    use ratatui::{buffer::Buffer, widgets::Widget};

    #[test]
    fn panel_titles_use_text_color_even_on_a_muted_frame() {
        let area = Rect::new(0, 0, 20, 3);
        for ascii in [true, false] {
            let mut buffer = Buffer::empty(area);
            block("Sections".to_owned(), ascii).render(area, &mut buffer);
            assert_eq!(buffer[(0, 0)].fg, theme::BORDER);
            assert_eq!(buffer[(1, 0)].symbol(), "S");
            assert_eq!(buffer[(1, 0)].fg, theme::TEXT);
            assert_eq!(buffer[(1, 0)].bg, theme::SURFACE);
        }
    }
}
