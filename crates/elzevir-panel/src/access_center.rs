// SPDX-License-Identifier: GPL-3.0-or-later
//! Local listeners and explicit HTTP observations, including on compact SSH terminals.
use crate::{
    Messages, Mode, Panel, ServerStatus,
    backup_center::{Controls, key, row, sample},
    dashboard::row as value,
    ui::{self, Scene, Variant},
};
use ratatui::{Frame, widgets::Paragraph};

pub(crate) fn draw(f: &mut Frame, panel: &Panel, m: &Messages, scene: &mut Scene, ascii: bool) {
    let area = f.area();
    ui::header(f, row(area, 0, 1), panel, m, ascii);
    crate::view::draw_tabs(f, row(area, 1, 1), panel, m, scene);
    let Mode::Live(live) = &panel.mode else {
        return;
    };
    let observed = sample(panel);
    let bound = observed.and_then(|s| match &s.status {
        ServerStatus::Running(d) | ServerStatus::Degraded(d) => d.listen,
        _ => None,
    });
    let bind = [
        value(
            m,
            "home-bind",
            live.institution.configured_listen.map(|s| s.to_string()),
        ),
        value(m, "home-observed", bound.map(|s| s.to_string())),
    ];
    f.render_widget(Paragraph::new(bind.to_vec()), row(area, 3, 2));
    crate::overview::address_table(f, scene, m, row(area, 6, 2), observed, ascii);
    let book = observed.map(|s| &s.addresses);
    let checks = vec![
        value(
            m,
            "panel-access-catalog-test",
            book.map(|b| crate::address_view::check(m, b.catalog_test)),
        ),
        value(
            m,
            "panel-access-staff-test",
            book.map(|b| crate::address_view::check(m, b.staff_test)),
        ),
        value(
            m,
            "panel-access-tested-at",
            book.and_then(|b| b.tested_at.clone()),
        ),
        m.get("panel-access-local-scope").into(),
    ];
    f.render_widget(Paragraph::new(checks), row(area, 9, 4));
    let mut ui = Controls { f, scene, m };
    ui.buttons(
        row(area, 14, 2),
        &[(
            "desk-test-local",
            key('v'),
            Variant::Primary,
            observed.is_some() && !panel.diagnostics.pending,
        )],
    );
    if panel.diagnostics.pending {
        f.render_widget(
            Paragraph::new(m.get("panel-access-pending")),
            row(area, 16, 1),
        );
    }
}
