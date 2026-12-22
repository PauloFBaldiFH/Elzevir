// SPDX-License-Identifier: GPL-3.0-or-later
//! The window that waits while a person allows Elzevir in their Google Drive.
use crate::{
    CloudOperation, Form, Messages, ObservationRequest, Operation, Panel, Section,
    ui::{Action, Button, Scene, Variant, theme},
};
use ratatui::{
    Frame,
    crossterm::event::KeyCode,
    layout::{Constraint, Layout, Margin, Rect},
    style::{Modifier, Style},
    text::Line,
    widgets::{Clear, Paragraph, Wrap},
};

/// What the server says while a link waits, and after an address that was not the one.
const WAITING: [&str; 3] = ["google-waiting", "google-address-wrong", "google-enable"];

fn action(panel: &Panel) -> Option<&CloudOperation> {
    match &panel.form.as_ref()?.operation {
        Operation::Cloud(action) => Some(action),
        _ => None,
    }
}

/// The link of a window that waits for the person at Google.
fn waiting(panel: &Panel) -> Option<&str> {
    match action(panel)? {
        CloudOperation::AnswerGoogle { link, .. } | CloudOperation::EnableGoogle { link } => {
            Some(link)
        }
        _ => None,
    }
}

/// The link on the screen.
pub(crate) fn link(panel: &Panel) -> Option<&str> {
    match action(panel)? {
        CloudOperation::AuthorizeGoogle { .. } => Some(crate::GOOGLE_KEY_PAGE),
        _ => waiting(panel),
    }
}

/// Whether a link of Google waits for an answer.
pub(crate) fn waits(ops: &crate::Operations) -> bool {
    ops.cloud_authorization_uri.is_some()
        && ops
            .result
            .is_some_and(|state| WAITING.contains(&state) || state == "google-continuing")
}

/// Opens the window of the link that waits and closes it when nobody waits any more.
pub(crate) fn follow(panel: &mut Panel) {
    let expected = crate::backup_center::sample(panel).and_then(|sample| {
        let ops = &sample.operations;
        let state = ops.result.filter(|state| WAITING.contains(state))?;
        Some((ops.cloud_authorization_uri.clone()?, state))
    });
    if waiting(panel).is_some()
        && waiting(panel) != expected.as_ref().map(|(link, _)| link.as_str())
    {
        panel.form = None;
    }
    if let Some((link, state)) = expected
        && panel.form.is_none()
        && !panel.diagnostics.pending
        && panel.section == Section::Backup
    {
        let mut form = Form::new(Operation::Cloud(if state == "google-enable" {
            CloudOperation::EnableGoogle { link }
        } else {
            CloudOperation::AnswerGoogle {
                link,
                address: zeroize::Zeroizing::default(),
            }
        }));
        form.notice = (state == "google-address-wrong").then_some(state);
        panel.form = Some(form);
        panel.access_notice = None;
    }
}

/// Closing the window ends the wait: nothing stays open on the server.
pub(crate) fn leave(panel: &mut Panel) {
    if let Some(link) = waiting(panel).map(str::to_owned) {
        panel.diagnostics.requested = Some(ObservationRequest::Operate(Operation::Cloud(
            CloudOperation::LeaveGoogle { link },
        )));
        panel.diagnostics.pending = true;
    }
}

/// The folder in use is a Google Drive, whose code can authorize again.
pub(crate) fn saved(panel: &Panel) -> bool {
    crate::backup_center::sample(panel)
        .and_then(|sample| sample.operations.object_destination.as_ref())
        .is_some_and(|(label, _)| label.starts_with("Google Drive · "))
}

/// Goes from the choice of Google Drive to the code of the account, and holds an answer that
/// is not complete. Nothing is sent when it returns true.
pub(crate) fn review(panel: &mut Panel) -> bool {
    let saved = saved(panel);
    let Some(form) = &mut panel.form else {
        return false;
    };
    let value = |index: usize| form.values.get(index).map_or("", |value| value.trim());
    let (field, notice) = match &form.operation {
        Operation::Cloud(CloudOperation::ChooseGoogle { replaces, .. }) => {
            let next = CloudOperation::AuthorizeGoogle {
                id: String::new(),
                secret: zeroize::Zeroizing::default(),
                daily: value(1) == "yes",
                replaces: replaces.clone(),
            };
            panel.form = Some(Form::new(Operation::Cloud(next)));
            return true;
        }
        Operation::Cloud(CloudOperation::AuthorizeGoogle { .. }) => {
            let (id, secret) = (value(0), value(1));
            if saved && id.is_empty() && secret.is_empty() {
                return false;
            }
            if !id.ends_with(".apps.googleusercontent.com") {
                (0, "google-id-invalid")
            } else if secret.is_empty() {
                (1, "google-secret-missing")
            } else {
                return false;
            }
        }
        Operation::Cloud(CloudOperation::AnswerGoogle { .. }) if value(0).is_empty() => {
            (0, "google-paste-first")
        }
        Operation::Cloud(CloudOperation::EnableGoogle { .. }) => return true,
        _ => return false,
    };
    form.field = field;
    form.notice = Some(notice);
    true
}

/// The link in lines of the window's width. A browser ignores the breaks when it is pasted.
fn lines(link: &str, width: u16) -> Vec<Line<'static>> {
    let link = crate::dashboard::safe_text(link, 1024);
    link.chars()
        .collect::<Vec<_>>()
        .chunks(usize::from(width.max(1)))
        .map(|part| Line::styled(part.iter().collect::<String>(), theme::ACCENT))
        .collect()
}

fn wrapped(frame: &mut Frame, area: Rect, y: &mut u16, text: String, style: Style) {
    let paragraph = Paragraph::new(text).style(style).wrap(Wrap { trim: true });
    let rows = u16::try_from(paragraph.line_count(area.width)).unwrap_or(1);
    let rows = rows.min(area.bottom().saturating_sub(*y));
    frame.render_widget(paragraph, Rect::new(area.x, *y, area.width, rows));
    *y += rows;
}

/// What each window says: title, what to open, what comes next, a note and its button.
fn words(panel: &Panel) -> Option<[&'static str; 5]> {
    Some(match action(panel)? {
        CloudOperation::AuthorizeGoogle { .. } => [
            "google-key-title",
            "google-key-open",
            "google-key-copy",
            if saved(panel) {
                "google-key-saved"
            } else {
                "google-key-private"
            },
            "google-key-send",
        ],
        CloudOperation::EnableGoogle { .. } => [
            "google-enable-title",
            "google-enable-open",
            "google-enable-then",
            "",
            "",
        ],
        CloudOperation::AnswerGoogle { .. } => [
            "google-title",
            "google-step-open",
            "google-step-allow",
            "google-elsewhere",
            "google-send",
        ],
        _ => return None,
    })
}

/// Draws the window of a link in the place of the usual form. Returns false for other forms.
pub(crate) fn draw(
    frame: &mut Frame,
    panel: &Panel,
    m: &Messages,
    ascii: bool,
    scene: &mut Scene,
) -> bool {
    let (Some(form), Some(link), Some([title, open, then, note, send])) =
        (&panel.form, link(panel), words(panel))
    else {
        return false;
    };
    let screen = frame.area();
    let width = screen.width.min(76);
    let popup = Rect::new(
        screen.x + screen.width.saturating_sub(width) / 2,
        screen.y + screen.height.saturating_sub(24) / 2,
        width,
        screen.height.min(24),
    );
    frame.render_widget(Clear, popup);
    let block = crate::view::block(format!(" {} ", m.get(title)), ascii)
        .title_style(Style::new().fg(theme::TEXT).add_modifier(Modifier::BOLD));
    let inner = block.inner(popup).inner(Margin::new(1, 0));
    frame.render_widget(block, popup);
    let plain = Style::new().fg(theme::TEXT);
    // The smallest screen has no room for blank lines.
    let gap = u16::from(inner.height >= 20);
    let mut y = inner.y;
    wrapped(frame, inner, &mut y, m.get(open), plain);
    let address = lines(link, inner.width);
    let rows = u16::try_from(address.len())
        .unwrap_or(8)
        .min(inner.bottom().saturating_sub(y));
    frame.render_widget(
        Paragraph::new(address),
        Rect::new(inner.x, y, inner.width, rows),
    );
    y += rows;
    link_buttons(frame, Rect::new(inner.x, y, inner.width, 1), m, scene);
    y += 1 + gap;
    wrapped(frame, inner, &mut y, m.get(then), plain);
    y += gap;
    if !note.is_empty() {
        wrapped(
            frame,
            inner,
            &mut y,
            m.get(note),
            Style::new().fg(theme::MUTED),
        );
    }
    let bottom = inner.bottom().saturating_sub(1);
    let rows = u16::try_from(form.labels.len() * 2).unwrap_or(2);
    crate::operation_view::fields(
        frame,
        form,
        Rect::new(inner.x, y, inner.width, bottom.saturating_sub(y).min(rows)),
        m,
        scene,
    );
    if let Some(notice) = form.notice {
        frame.render_widget(
            Paragraph::new(m.get(notice)).style(Style::new().fg(theme::WARNING)),
            Rect::new(inner.x, bottom.saturating_sub(1), inner.width, 1),
        );
    }
    let [first, second] = Layout::horizontal([Constraint::Fill(1); 2])
        .spacing(1)
        .areas(Rect::new(inner.x, bottom, inner.width, 1));
    if !send.is_empty() {
        Button::new(m.get(send), Action::Submit, Variant::Secondary).draw(frame, first, scene);
    }
    Button::new(
        m.get("desk-cancel"),
        Action::Key(KeyCode::Esc),
        Variant::Secondary,
    )
    .draw(frame, second, scene);
    true
}

fn link_buttons(frame: &mut Frame, area: Rect, m: &Messages, scene: &mut Scene) {
    let mut choices = vec![("google-copy", Action::Link(false))];
    if scene.desktop {
        choices.insert(0, ("google-open", Action::Link(true)));
    }
    let slots = Layout::horizontal([Constraint::Fill(1); 2])
        .spacing(1)
        .split(area);
    for (index, ((key, action), slot)) in choices.into_iter().zip(slots.iter()).enumerate() {
        let variant = if index == 0 {
            Variant::Primary
        } else {
            Variant::Secondary
        };
        Button::new(m.get(key), action, variant).draw(frame, *slot, scene);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Institution, Mode, Snapshot};
    use ratatui::{
        Terminal,
        backend::TestBackend,
        crossterm::event::{Event, KeyEvent, KeyModifiers},
    };

    const LINK: &str = "https://accounts.google.com/o/oauth2/v2/auth?client_id=1234567890-abcdefghijklmnopqrstuvwxyz012345.apps.googleusercontent.com&redirect_uri=http%3A%2F%2F127.0.0.1%3A40123&response_type=code&scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fdrive.file&state=abcdefghijklmnopqrstuvwxyzabcdefghijklmnopq&code_challenge=abcdefghijklmnopqrstuvwxyzabcdefghijklmnopq&code_challenge_method=S256&prompt=consent";

    fn panel(link: Option<&str>, state: Option<&'static str>) -> Panel {
        let mut panel = Panel::live(Institution::default());
        panel.section = Section::Backup;
        answer(&mut panel, link, state);
        panel
    }

    fn answer(panel: &mut Panel, link: Option<&str>, state: Option<&'static str>) {
        if let Mode::Live(live) = &mut panel.mode {
            let sample = live.snapshot.get_or_insert_with(Snapshot::default);
            sample.operations.cloud_authorization_uri = link.map(str::to_owned);
            sample.operations.result = state;
        }
        follow(panel);
    }

    fn press(panel: &mut Panel, code: KeyCode) {
        panel.handle(&Event::Key(KeyEvent::new(code, KeyModifiers::NONE)), 80, 24);
    }

    fn sent(panel: &Panel) -> &CloudOperation {
        match &panel.diagnostics.requested {
            Some(ObservationRequest::Operate(Operation::Cloud(action))) => action,
            other => panic!("unexpected request: {other:?}"),
        }
    }

    fn screen(panel: &Panel, width: u16, height: u16, language: &str, desktop: bool) -> String {
        let messages = Messages::new(language).unwrap();
        let mut scene = Scene::default();
        scene.desktop = desktop;
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        scene
            .draw(&mut terminal, |f, scene| {
                crate::view::interactive(f, panel, &messages, true, scene);
            })
            .unwrap();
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
    fn the_window_shows_the_whole_link_and_every_choice_at_each_size() {
        let mut panel = panel(Some(LINK), Some("google-waiting"));
        if let Some(form) = &mut panel.form {
            form.notice = Some("google-address-wrong");
        }
        for language in ["en", "pt-BR"] {
            let m = Messages::new(language).unwrap();
            for (width, height) in [(80, 18), (80, 24), (160, 50), (240, 70)] {
                let text = screen(&panel, width, height, language, true);
                let left = usize::from((width - 76) / 2);
                let joined = text
                    .lines()
                    .flat_map(|line| line.chars().skip(left).take(76))
                    .filter(|c| !c.is_whitespace() && *c != '|')
                    .collect::<String>();
                assert!(joined.contains(LINK), "{width}x{height}\n{text}");
                for key in [
                    "google-open",
                    "google-copy",
                    "google-address",
                    "google-send",
                    "desk-cancel",
                    "google-address-wrong",
                ] {
                    assert!(text.contains(&m.get(key)), "{key} {width}x{height}\n{text}");
                }
            }
        }
        let text = screen(&panel, 80, 24, "en", false);
        assert!(!text.contains("Open in the browser"), "{text}");
        assert!(text.contains("Copy link"), "{text}");
    }

    const DRIVE: &str =
        "https://console.cloud.google.com/apis/library/drive.googleapis.com?project=1234567890";

    fn asked(id: &str, secret: &str) -> CloudOperation {
        CloudOperation::AuthorizeGoogle {
            id: id.into(),
            secret: secret.to_owned().into(),
            daily: true,
            replaces: None,
        }
    }

    #[test]
    fn the_code_of_the_account_is_asked_for_and_checked() {
        let mut panel = panel(None, None);
        let choice = Operation::Cloud(CloudOperation::configure("google", None));
        panel.form = Some(Form::new(choice.clone()));
        assert!(review(&mut panel));
        assert_eq!(link(&panel), Some(crate::GOOGLE_KEY_PAGE));
        for language in ["en", "pt-BR"] {
            let m = Messages::new(language).unwrap();
            for (width, height) in [(80, 18), (80, 24), (240, 70)] {
                let text = screen(&panel, width, height, language, true);
                for key in [
                    "google-open",
                    "google-copy",
                    "google-key-send",
                    "desk-cancel",
                ] {
                    assert!(text.contains(&m.get(key)), "{key}\n{text}");
                }
                for key in ["google-id", "google-secret"] {
                    assert!(text.contains(m.get(key).trim_end()), "{key}\n{text}");
                }
            }
        }
        // One part at a time, each with its own answer.
        let id = "1234567890-fictional.apps.googleusercontent.com";
        assert!(review(&mut panel));
        let notice = |panel: &Panel| panel.form.as_ref().and_then(|form| form.notice);
        assert_eq!(notice(&panel), Some("google-id-invalid"));
        panel.handle(&Event::Paste(format!(" {id}\n")), 80, 24);
        assert!(review(&mut panel));
        assert_eq!(notice(&panel), Some("google-secret-missing"));
        panel.handle(&Event::Paste("GOCSPX-fictional".into()), 80, 24);
        let text = screen(&panel, 80, 24, "en", true);
        assert!(text.contains(id) && !text.contains("GOCSPX"), "{text}");
        assert!(!review(&mut panel));
        let done = |panel: &mut Panel| {
            let mut form = panel.form.take().unwrap();
            form.field = form.field_count();
            form.finish()
        };
        let expected = Some(Operation::Cloud(asked(id, "GOCSPX-fictional")));
        assert_eq!(done(&mut panel), expected);

        // The file that Google offers fills both.
        panel.form = Some(Form::new(choice));
        review(&mut panel);
        let file = format!(
            r#"{{"installed":{{"client_id":"{id}","auth_uri":"https://accounts.google.com/o/oauth2/auth",
            "token_uri":"https://oauth2.googleapis.com/token","client_secret":"GOCSPX-fictional","redirect_uris":["http://localhost"]}}}}"#
        );
        panel.handle(&Event::Paste(file), 80, 24);
        assert!(!review(&mut panel));
        assert_eq!(done(&mut panel), expected);
    }

    #[test]
    fn the_code_in_use_authorizes_again_without_being_typed() {
        let mut panel = panel(None, None);
        panel.form = Some(Form::new(Operation::Cloud(asked("", ""))));
        assert!(review(&mut panel));
        if let Mode::Live(live) = &mut panel.mode {
            live.snapshot
                .as_mut()
                .unwrap()
                .operations
                .object_destination =
                Some(("Google Drive · a@example.org · Elzevir".into(), "b".into()));
        }
        assert!(!review(&mut panel));
        let text = screen(&panel, 80, 24, "en", true);
        assert!(text.contains("Leave"), "{text}");
    }

    #[test]
    fn a_drive_that_is_off_takes_the_place_of_the_authorization() {
        let mut panel = panel(Some(LINK), Some("google-waiting"));
        answer(&mut panel, Some(DRIVE), Some("google-enable"));
        assert_eq!(link(&panel), Some(DRIVE));
        for language in ["en", "pt-BR"] {
            let text = screen(&panel, 80, 18, language, true);
            assert!(text.contains(DRIVE.split_at(70).0), "{text}");
        }
        // Nothing is sent from here, except the end of the wait.
        for code in [KeyCode::Enter, KeyCode::Char('y')] {
            press(&mut panel, code);
            assert!(panel.form.is_some() && panel.diagnostics.requested.is_none());
        }
        press(&mut panel, KeyCode::Esc);
        assert_eq!(
            sent(&panel),
            &CloudOperation::LeaveGoogle { link: DRIVE.into() }
        );
    }

    #[test]
    fn the_window_follows_the_wait_and_leaves_with_it() {
        let mut panel = panel(Some(LINK), Some("google-waiting"));
        assert_eq!(link(&panel), Some(LINK));
        answer(&mut panel, None, Some("google-ready"));
        assert!(panel.form.is_none());
        // Another section, another form and a link of rclone are left alone.
        panel.section = Section::Dashboard;
        answer(&mut panel, Some(LINK), Some("google-waiting"));
        assert!(panel.form.is_none());
        panel.section = Section::Backup;
        answer(&mut panel, Some("http://127.0.0.1:53682/auth"), None);
        assert!(panel.form.is_none());
    }

    #[test]
    fn the_address_of_the_page_goes_back_with_its_link() {
        let mut panel = panel(Some(LINK), Some("google-waiting"));
        press(&mut panel, KeyCode::Enter);
        assert!(panel.diagnostics.requested.is_none());
        assert_eq!(
            panel.form.as_ref().and_then(|f| f.notice),
            Some("google-paste-first")
        );
        let address = "http://127.0.0.1:40123/?state=a&code=4/0A";
        panel.handle(&Event::Paste(address.into()), 80, 24);
        press(&mut panel, KeyCode::Enter);
        let expected = CloudOperation::AnswerGoogle {
            link: LINK.into(),
            address: address.to_owned().into(),
        };
        assert_eq!(sent(&panel), &expected);
        assert!(!format!("{expected:?}").contains("4/0A"));
        // The wrong page asks again and says so.
        panel.diagnostics.pending = false;
        answer(&mut panel, Some(LINK), Some("google-address-wrong"));
        assert_eq!(
            panel.form.as_ref().and_then(|f| f.notice),
            Some("google-address-wrong")
        );
    }

    #[test]
    fn closing_the_window_ends_the_wait() {
        let mut panel = panel(Some(LINK), Some("google-waiting"));
        press(&mut panel, KeyCode::Esc);
        assert!(panel.form.is_none());
        assert_eq!(
            sent(&panel),
            &CloudOperation::LeaveGoogle { link: LINK.into() }
        );
        // While the server ends it, the window does not come back.
        panel.diagnostics.pending = false;
        answer(&mut panel, Some(LINK), Some("google-continuing"));
        assert!(panel.form.is_none());
    }
}
