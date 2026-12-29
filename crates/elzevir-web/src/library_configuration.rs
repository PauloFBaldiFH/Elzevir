// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/configuracao`: how the library is configured, every choice and every key of
//! the server's file with its value in force, its source and where it is changed, and the
//! search that finds them by the task (docs/specs/operations/library-configuration.md).

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::catalog_settings::{CatalogChoice, CatalogChoiceKey, CatalogSettings};
use elzevir_app::circulation_settings::{Policies, choice_permission};
use elzevir_app::file_keys::{FILE_KEYS, FileKey, FileValue, Kept, Unset, Why};
use elzevir_app::staff::Permission;
use elzevir_data::policy_choice::{ChoiceInfo, ChoiceKey, ChoiceType};
use elzevir_web_templates::{ConfigurationGroup, ConfigurationLine, I18n, StaffConfiguration};
use serde::Deserialize;

use crate::session::ActiveSession;
use crate::system_map::{matches, query_words};
use crate::{AppState, bin_period, circulation_choices, render};

/// The page's address.
const PATH: &str = "/equipe/admin/configuracao";

/// The longest search read; the field allows no more.
const MAX_QUERY: usize = 200;

/// The page.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(PATH, get(page))
}

/// The page where the library changes a choice of its catalog.
pub(crate) const fn catalog_page(key: CatalogChoiceKey) -> &'static str {
    match key {
        CatalogChoiceKey::BinDays | CatalogChoiceKey::BinAutoPurge => bin_period::PAGE,
        CatalogChoiceKey::OpacOnOrder
        | CatalogChoiceKey::MissedSearchDays
        | CatalogChoiceKey::RecordReports
        | CatalogChoiceKey::PageProblems
        | CatalogChoiceKey::PopularTitles
        | CatalogChoiceKey::NextShelf
        | CatalogChoiceKey::OwnSearches => crate::opac_rules::PAGE,
        CatalogChoiceKey::HarvestItems => crate::harvest_sets::LIST,
    }
}

/// The value of a choice of the catalog in force.
pub(crate) fn catalog_value(t: &I18n, key: CatalogChoiceKey, settings: CatalogSettings) -> String {
    let choice = match key {
        CatalogChoiceKey::BinDays => CatalogChoice::BinDays(settings.bin_period),
        CatalogChoiceKey::BinAutoPurge => CatalogChoice::BinAutoPurge(settings.bin_auto_purge),
        CatalogChoiceKey::OpacOnOrder => CatalogChoice::OpacOnOrder(settings.opac_on_order),
        CatalogChoiceKey::MissedSearchDays => {
            CatalogChoice::MissedSearchDays(settings.missed_search_days)
        }
        CatalogChoiceKey::HarvestItems => CatalogChoice::HarvestItems(settings.harvest_items),
        CatalogChoiceKey::RecordReports => CatalogChoice::RecordReports(settings.record_reports),
        CatalogChoiceKey::PageProblems => CatalogChoice::PageProblems(settings.page_problems),
        CatalogChoiceKey::PopularTitles => CatalogChoice::PopularTitles(settings.popular_titles),
        CatalogChoiceKey::NextShelf => CatalogChoice::NextShelf(settings.next_shelf),
        CatalogChoiceKey::OwnSearches => CatalogChoice::OwnSearches(settings.own_searches),
    };
    bin_period::value_text(t, choice)
}

/// What the page is searched for.
#[derive(Default, Deserialize)]
struct PageParams {
    #[serde(default)]
    busca: String,
}

/// `GET /equipe/admin/configuracao?busca=` (items 1 to 4).
///
/// Koha: `preferences.pl`, whose search finds system preferences by their names and texts.
async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, store) = match circulation_choices::open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let catalog = state.catalog_settings.clone();
    let read = move || {
        let policies = store.policies_in_force().ok()?;
        let settings = match catalog {
            Some(catalog) => Some(catalog.catalog_settings().ok()?),
            None => None,
        };
        Some((policies, settings))
    };
    let Ok(Some((policies, settings))) = tokio::task::spawn_blocking(read).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let query: String = params.busca.trim().chars().take(MAX_QUERY).collect();
    let shown = Shown {
        t: &state.inner.i18n,
        state: &state,
        session: &session,
        words: query_words(&query),
    };
    let screens = shown.screens();
    let groups = shown.groups(&policies, settings);
    let file = shown.file(settings);
    let t = shown.t;
    let found =
        screens.len() + file.len() + groups.iter().map(|group| group.lines.len()).sum::<usize>();
    let status = if found == 0 {
        t.get_with("configuration-none", "query", &query)
    } else {
        t.get_numbers(
            "configuration-count",
            &[("count", u64::try_from(found).unwrap_or(u64::MAX))],
        )
    };
    render(&StaffConfiguration {
        t,
        query,
        status,
        screens,
        groups,
        file,
    })
}

/// What every line of the page is drawn from.
struct Shown<'a> {
    t: &'a I18n,
    state: &'a AppState,
    session: &'a ActiveSession,
    /// The words searched for, folded; none finds everything.
    words: Vec<String>,
}

impl Shown<'_> {
    /// The pages of rules and registers the operator may open and the search finds.
    fn screens(&self) -> Vec<(&'static str, String)> {
        crate::system_map::listed()
            .filter(|screen| matches!(screen.kind, "policy" | "register") && screen.route != PATH)
            .filter(|screen| (screen.allowed)(self.state, self.session))
            .map(|screen| (screen, self.t.get(screen.name_key)))
            .filter(|(screen, name)| matches(&self.words, name, screen.words))
            .map(|(screen, name)| (screen.route, name))
            .collect()
    }

    /// Whether the search finds a choice: by its question, its search words, its subject, the
    /// names of its options or, for one the file also sets, the name of the key.
    fn finds(&self, info: &ChoiceInfo, key: Option<&str>) -> bool {
        let t = self.t;
        let mut name = [info.question, info.search_words, info.group]
            .map(|text| t.get(text))
            .join(" ");
        if let ChoiceType::Options { values, .. } | ChoiceType::OptionSet { values, .. } =
            info.value
        {
            for value in values {
                name.push(' ');
                name.push_str(&t.get(&format!("{}-{value}", info.question)));
            }
        }
        name.push(' ');
        name.push_str(key.unwrap_or_default());
        matches(&self.words, &name, &[])
    }

    /// Where a value is changed by who has `permission`, and who that is for whoever has not.
    fn change(
        &self,
        href: String,
        permission: Permission,
    ) -> (Option<(String, String)>, Option<String>) {
        let t = self.t;
        let can = self.session.identity.can(permission);
        let note = (!can).then(|| {
            t.get_with(
                "configuration-needs",
                "permission",
                &t.get(&format!("staff-permission-{}", permission.as_str())),
            )
        });
        let words = if can {
            "configuration-change"
        } else {
            "configuration-see"
        };
        (Some((href, t.get(words))), note)
    }

    /// The choices found, in the groups of their page and then those of the catalog.
    fn groups(
        &self,
        policies: &Policies,
        settings: Option<CatalogSettings>,
    ) -> Vec<ConfigurationGroup> {
        let t = self.t;
        let mut groups: Vec<ConfigurationGroup> = Vec::new();
        let mut add = |group: &str, line: ConfigurationLine| {
            let name = t.get(group);
            if let Some(group) = groups.iter_mut().find(|group| group.name == name) {
                group.lines.push(line);
            } else {
                groups.push(ConfigurationGroup {
                    name,
                    lines: vec![line],
                });
            }
        };
        for choice in ChoiceKey::ALL {
            let info = choice.info();
            if !self.state.modules.has_choice(info.key) || !self.finds(info, key_of(choice)) {
                continue;
            }
            let href = circulation_choices::href(choice);
            let (link, note) = self.change(href, choice_permission(choice));
            add(
                info.group,
                ConfigurationLine {
                    what: t.get(info.question),
                    key: None,
                    value: circulation_choices::in_force_text(t, choice, policies),
                    link,
                    note,
                },
            );
        }
        for (key, settings) in settings
            .iter()
            .flat_map(|settings| CatalogChoiceKey::ALL.map(|key| (key, *settings)))
        {
            let info = key.info();
            if !self.finds(info, None) {
                continue;
            }
            let (link, note) = self.change(catalog_page(key).to_owned(), Permission::CatalogPolicy);
            add(
                info.group,
                ConfigurationLine {
                    what: t.get(info.question),
                    key: None,
                    value: catalog_value(t, key, settings),
                    link: link.filter(|_| note.is_none()),
                    note,
                },
            );
        }
        groups
    }

    /// The keys of the file that are not choices, found by what they set, their name in the
    /// file or why they stay there. A key that is a choice shows in the choice.
    fn file(&self, settings: Option<CatalogSettings>) -> Vec<ConfigurationLine> {
        let t = self.t;
        FILE_KEYS
            .iter()
            .filter_map(|key| {
                let (link, note) = match key.kept {
                    Kept::Choice(_) => return None,
                    Kept::Page(route) => {
                        (Some((route.to_owned(), t.get("configuration-see"))), None)
                    }
                    Kept::Server(why) => (
                        None,
                        Some(t.get(&format!("configuration-why-{}", why.name()))),
                    ),
                };
                let what = t.get(&key.label());
                matches(&self.words, &format!("{what} {}", key.path), &[]).then(|| {
                    ConfigurationLine {
                        what,
                        key: Some(key.path),
                        value: self.saved(key, settings).unwrap_or_else(|| self.said(key)),
                        link,
                        note,
                    }
                })
            })
            .collect()
    }

    /// The value the library saved on the page of `key`, which stands over the file
    /// (docs/specs/catalog/automatic-barcodes.md, item 16).
    fn saved(&self, key: &FileKey, settings: Option<CatalogSettings>) -> Option<String> {
        let format = settings
            .filter(|_| key.path == "catalog.auto_barcode")?
            .auto_barcode?;
        let name = self.t.get(crate::catalog_settings::label_key(format));
        let t = self.t;
        Some(t.get_with("configuration-from-page", "value", &name))
    }

    /// The value of `key` when the server started, and where it came from.
    fn said(&self, key: &FileKey) -> String {
        let t = self.t;
        let yes_or_no = |on: bool| {
            t.get(if on {
                "configuration-yes"
            } else {
                "configuration-no"
            })
        };
        let value = match self.state.inner.config.file_says.of(key) {
            Some(FileValue::Configured) => return t.get("configuration-configured"),
            Some(FileValue::On(on)) => yes_or_no(*on),
            Some(FileValue::Said(text)) => text.clone(),
            Some(FileValue::Entries(count)) => t.get_numbers(
                "configuration-entries",
                &[("count", u64::try_from(*count).unwrap_or(u64::MAX))],
            ),
            None if key.kept == Kept::Server(Why::Secret) => {
                return t.get("configuration-not-configured");
            }
            None => {
                let by_default =
                    |value: &str| t.get_with("configuration-unset-said", "value", value);
                return match key.unset {
                    Unset::On(on) => by_default(&yes_or_no(on)),
                    Unset::Said(value) => by_default(value),
                    other => t.get(&format!("configuration-unset-{}", other.name())),
                };
            }
        };
        t.get_with("configuration-from-file", "value", &value)
    }
}

/// The name in the file of the key that sets `choice` while the library saved nothing.
fn key_of(choice: ChoiceKey) -> Option<&'static str> {
    FILE_KEYS
        .iter()
        .find(|key| key.kept == Kept::Choice(choice))
        .map(|key| key.path)
}
