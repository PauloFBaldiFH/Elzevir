// SPDX-License-Identifier: GPL-3.0-or-later
//! The way back of a staff screen (docs/specs/interface/interaction-patterns.md, keyboard
//! grammar, rule 6): the hub and the screen above, drawn from the registry of staff screens at
//! the start of the page when the page itself links to neither.

use askama::Template;
use elzevir_web_templates::{I18n, ScreenTrail, TrailStep};

use crate::AppState;
use crate::generated::staff_screens::{HUBS, SCREENS};
use crate::screens::Screen;
use crate::session::ActiveSession;

/// Where the page's own content starts.
const CONTENT: &str = "<main";

/// The home, which is above every hub and in every header.
const HOME: &str = "/equipe";

/// `page`, which answers `path` as `screen`, with its way back.
pub(crate) fn with_trail(
    page: String,
    path: &str,
    screen: &Screen,
    (state, session): (&AppState, &ActiveSession),
) -> String {
    let steps: Vec<TrailStep> = above(path, screen)
        .into_iter()
        .filter(|(step, _)| (step.allowed)(state, session))
        .map(|(step, href)| TrailStep {
            href,
            label_key: step.name_key,
        })
        .collect();
    drawn(&page, &state.inner.i18n, steps).unwrap_or(page)
}

/// The screens above `screen`, as it answers `path`: its hub, then the nearest of the one it is
/// reached from and those whose address its own continues. An answer under the screen's
/// address, as to a form, has the screen itself above.
fn above(path: &str, screen: &Screen) -> Vec<(&'static Screen, String)> {
    if screen.kind == "hub" || screen.hub == "home" {
        return Vec::new();
    }
    let hub = HUBS.iter().find(|hub| hub.key == screen.hub);
    let hub = hub.and_then(|hub| declared(hub.route));
    let from = screen.from.and_then(declared);
    let nearest = from.map(|from| (from, from.route.to_owned())).or_else(|| {
        (SCREENS.iter())
            .filter(|step| step.route != HOME && step.kind != "hub")
            .filter_map(|step| Some((step, start_of(path, step.route)?)))
            .max_by_key(|(step, _)| {
                let written = step.route.split('/').filter(|part| !part.starts_with('{'));
                (step.route.split('/').count(), written.count())
            })
    });
    (hub.map(|hub| (hub, hub.route.to_owned())).into_iter())
        .chain(nearest.filter(|(step, _)| hub.is_none_or(|hub| hub.route != step.route)))
        .collect()
}

fn declared(route: &str) -> Option<&'static Screen> {
    SCREENS.iter().find(|screen| screen.route == route)
}

/// The start of `path` that `route` names, when the path goes on after it.
fn start_of(path: &str, route: &str) -> Option<String> {
    let mut rest = path.split('/');
    let mut start = Vec::new();
    for expected in route.split('/') {
        let part = rest.next()?;
        if part != expected && (!expected.starts_with('{') || part.is_empty()) {
            return None;
        }
        start.push(part);
    }
    rest.next().map(|_| start.join("/"))
}

/// The page with `steps` before its content; `None` when there is nothing to draw.
fn drawn(page: &str, t: &I18n, steps: Vec<TrailStep>) -> Option<String> {
    let main = page.find(CONTENT)?;
    let start = main + page.get(main..)?.find('>')? + 1;
    let (before, content) = page.split_at_checked(start)?;
    let linked = (steps.iter()).any(|step| {
        ["\"", "?"]
            .iter()
            .any(|end| content.contains(&format!("href=\"{}{end}", step.href)))
    });
    if steps.is_empty() || linked {
        return None;
    }
    let trail = ScreenTrail { t, steps }.render().ok()?;
    Some([before, &trail, content].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(path: &str, route: &str) -> Vec<String> {
        let screen = declared(route).unwrap();
        (above(path, screen).into_iter())
            .map(|(_, href)| href)
            .collect()
    }

    #[test]
    fn a_screen_is_under_its_hub_and_the_screen_its_address_continues() {
        let hub = |key: &str| HUBS.iter().find(|hub| hub.key == key).unwrap().route;
        let list = "/equipe/aquisicao/cestas";
        assert_eq!(steps(list, list), [hub("acquisitions")]);
        let documents = "/equipe/aquisicao/cestas/{id}/documentos";
        assert_eq!(
            steps("/equipe/aquisicao/cestas/7/documentos", documents),
            [hub("acquisitions"), "/equipe/aquisicao/cestas/7"]
        );
        // The answer to a form under the address goes back to the screen.
        assert_eq!(
            steps(
                "/equipe/aquisicao/cestas/7/fechar",
                "/equipe/aquisicao/cestas/{id}"
            ),
            [hub("acquisitions"), "/equipe/aquisicao/cestas/7"]
        );
        // The screen it says it comes from is nearer than any address.
        assert_eq!(
            steps(
                "/equipe/circulacao/filas/3",
                "/equipe/circulacao/filas/{instance}"
            ),
            [hub("circulation"), "/equipe/circulacao/filas"]
        );
        for hub in HUBS {
            assert_eq!(steps(hub.route, hub.route), [""; 0], "{}", hub.route);
        }
        assert_eq!(steps(HOME, HOME), [""; 0]);
    }

    #[test]
    fn the_trail_is_drawn_only_where_the_page_has_no_way_back() {
        let t = I18n::english().unwrap();
        let steps = || {
            vec![TrailStep {
                href: "/equipe/hub".to_owned(),
                label_key: "bar-navigation",
            }]
        };
        let page = |link: &str| {
            format!(
                "<header><a href=\"/equipe/hub\"></a></header><main id=\"m\"><h1>A</h1>{link}</main>"
            )
        };
        let with = drawn(&page(""), &t, steps()).unwrap();
        assert!(
            with.contains("<main id=\"m\"><nav class=\"screen-trail\""),
            "{with}"
        );
        assert!(with.contains("</nav><h1>A</h1>"), "{with}");
        for link in ["<a href=\"/equipe/hub\">", "<a href=\"/equipe/hub?q=1\">"] {
            assert_eq!(drawn(&page(link), &t, steps()), None, "{link}");
        }
        assert!(drawn(&page("<a href=\"/equipe/hub/2\">"), &t, steps()).is_some());
        assert_eq!(drawn(&page(""), &t, Vec::new()), None);
        assert_eq!(drawn("no content", &t, steps()), None);
    }
}
