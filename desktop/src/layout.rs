// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the two webviews sit in the window. Decided apart from Tauri, in
//! logical pixels, so it can be tested without a window.

use serde::Serialize;

/// Height of the bar with the gear, in logical pixels.
pub(crate) const BAR_HEIGHT: u32 = 36;

/// What the main area shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum View {
    /// The Elzevir web interface below the bar.
    Web,
    /// The terminal panel, which fills the window together with the bar.
    Panel,
    /// The desk without a server, which fills it the same way.
    Desk,
}

/// A rectangle in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Bounds {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// Bounds of the bar webview, and of the web webview when it is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Layout {
    pub(crate) bar: Bounds,
    pub(crate) web: Option<Bounds>,
}

/// Places the webviews for `view` in a window of `width` by `height`.
///
/// The web interface never sits under the bar, so the OPAC and staff layouts
/// only become shorter. The panel hides the web webview instead of navigating
/// it, so pending edits in a staff form survive the switch.
pub(crate) fn layout(view: View, width: u32, height: u32) -> Layout {
    match view {
        View::Web => {
            let bar = BAR_HEIGHT.min(height);
            Layout {
                bar: Bounds {
                    x: 0,
                    y: 0,
                    width,
                    height: bar,
                },
                web: Some(Bounds {
                    x: 0,
                    y: bar,
                    width,
                    height: height.saturating_sub(bar),
                }),
            }
        }
        View::Panel | View::Desk => Layout {
            bar: Bounds {
                x: 0,
                y: 0,
                width,
                height,
            },
            web: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_web_interface_starts_below_the_bar_and_fills_the_rest() {
        let plan = layout(View::Web, 1100, 720);
        assert_eq!(plan.bar.height, BAR_HEIGHT);
        let web = plan.web.unwrap();
        assert_eq!((web.y, web.height), (BAR_HEIGHT, 720 - BAR_HEIGHT));
        assert_eq!(web.width, 1100);
    }

    #[test]
    fn the_panel_and_the_desk_fill_the_window_and_hide_the_web_interface() {
        for view in [View::Panel, View::Desk] {
            let plan = layout(view, 800, 600);
            assert_eq!(plan.web, None);
            assert_eq!((plan.bar.width, plan.bar.height), (800, 600));
        }
    }

    #[test]
    fn a_window_shorter_than_the_bar_gives_the_web_interface_no_height() {
        let plan = layout(View::Web, 300, 20);
        assert_eq!(plan.bar.height, 20);
        assert_eq!(plan.web.unwrap().height, 0);
    }
}
