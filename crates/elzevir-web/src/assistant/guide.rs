// SPDX-License-Identifier: GPL-3.0-or-later
//! The registries of the system as the assistant reads them, for one operator
//! (docs/specs/interface/assistant.md, sections 5.4 and 5.5). Each access test is the one
//! that the screens themselves use.

use elzevir_app::assistant::guide::{
    DeskCounts, Opening, Place, ScreenEntry, SystemGuide, Topic, TopicKind,
};
use elzevir_app::catalog_settings::{CatalogChoice, CatalogChoiceKey, CatalogSettings};
use elzevir_app::circulation_settings::{Policies, choice_permission};
use elzevir_app::staff::Permission;
use elzevir_data::policy_choice::{ChoiceInfo, ChoiceKey, ChoiceType};
use elzevir_domain::catalog::InstanceId;

use crate::generated::staff_screens::{HUBS, SCREEN_KEYS};
use crate::screens::Screen;
use crate::session::ActiveSession;
use crate::{
    AppState, bin_period, circulation_choices, contextual_help, refusal, staff_bar, system_map,
};

/// What `session` may know of the system.
pub(super) struct Guide<'a> {
    pub(super) state: &'a AppState,
    pub(super) session: &'a ActiveSession,
    /// The counters of the desk, read before the tools run when one asks for them.
    pub(super) desk: DeskCounts,
}

impl Guide<'_> {
    fn text(&self, key: &str) -> String {
        self.state.inner.i18n.get(key)
    }

    fn area(&self, hub: &str) -> String {
        let named = HUBS.iter().find(|entry| entry.key == hub);
        self.text(named.map_or("staff-home-title", |entry| entry.name_key))
    }

    fn permission(&self, permission: Permission) -> String {
        self.text(&format!("staff-permission-{}", permission.as_str()))
    }

    fn opening(&self, screen: &Screen) -> Opening {
        if (screen.allowed)(self.state, self.session) {
            return Opening::Open(Place {
                name: self.text(screen.name_key),
                area: self.area(screen.hub),
                href: screen.route.to_owned(),
            });
        }
        let needs = refusal::opened_by(self.session, |session| {
            (screen.allowed)(self.state, session)
        });
        Opening::Closed(needs.into_iter().map(|one| self.permission(one)).collect())
    }

    fn screen(&self, screen: &Screen) -> ScreenEntry {
        let keys = SCREEN_KEYS
            .iter()
            .filter(|key| key.screen == screen.route && (key.allowed)(self.state, self.session))
            .map(|key| (key.keys.to_owned(), self.text(key.label_key)));
        let scope = crate::hub_pages::scope_keys(screen, self.state, self.session)
            .map(|keys| (keys, self.text(screen.name_key)));
        ScreenEntry {
            name: self.text(screen.name_key),
            area: self.area(screen.hub),
            words: screen.words.iter().map(|&word| word.to_owned()).collect(),
            keys: scope.into_iter().chain(keys).collect(),
            opening: self.opening(screen),
        }
    }

    /// A choice, with its value when `policies` has it and the operator sees the page.
    fn choice(&self, choice: ChoiceKey, policies: Option<&Policies>) -> Topic {
        let info = choice.info();
        let t = &self.state.inner.i18n;
        let mut text = circulation_choices::applies_text(t, info);
        if let ChoiceType::Options { values, .. } | ChoiceType::OptionSet { values, .. } =
            info.value
        {
            for name in values {
                text.push('\n');
                text.push_str(&t.get(&format!("{}-{name}", info.question)));
            }
        }
        let opening = if policies.is_some() {
            Opening::Open(Place {
                name: t.get(info.question),
                area: t.get(info.group),
                href: circulation_choices::href(choice),
            })
        } else {
            // Whoever sees the page and still has no value lacks no permission.
            let needed = (!circulation_choices::offered(self.state, self.session))
                .then(|| self.permission(choice_permission(choice)));
            Opening::Closed(needed.into_iter().collect())
        };
        let now = policies.map(|policies| circulation_choices::in_force_text(t, choice, policies));
        self.explained(info, text, now, opening)
    }

    /// A choice of the catalog, in the same way. Its page is the bin's period.
    fn catalog_choice(&self, key: CatalogChoiceKey, settings: Option<CatalogSettings>) -> Topic {
        let info = key.info();
        let t = &self.state.inner.i18n;
        let mut text = circulation_choices::applies_text(t, info);
        let said: &[&str] = match key {
            CatalogChoiceKey::BinDays => &["bin-period-origin"],
            CatalogChoiceKey::BinAutoPurge => {
                &["bin-auto-purge-option-no", "bin-auto-purge-option-yes"]
            }
            CatalogChoiceKey::OpacOnOrder => &["opac-on-order-no", "opac-on-order-yes"],
            CatalogChoiceKey::MissedSearchDays => &["missed-days-hint"],
            CatalogChoiceKey::HarvestItems => &["harvest-items-no", "harvest-items-yes"],
            CatalogChoiceKey::RecordReports => &[
                "record-reports-option-nobody",
                "record-reports-option-patrons",
                "record-reports-option-anyone",
            ],
            CatalogChoiceKey::PageProblems => &[
                "record-reports-option-nobody",
                "record-reports-option-patrons",
                "page-problems-option-anyone",
            ],
            CatalogChoiceKey::PopularTitles => &["popular-choice-no", "popular-choice-yes"],
            CatalogChoiceKey::OwnSearches => &["own-searches-no", "own-searches-yes"],
            CatalogChoiceKey::NextShelf => &[
                "next-shelf-part-shown",
                "next-shelf-part-branch",
                "next-shelf-part-location",
                "next-shelf-part-collection",
            ],
        };
        for line in said {
            text.push('\n');
            text.push_str(&t.get(line));
        }
        let opening = if settings.is_some() {
            Opening::Open(Place {
                name: t.get(info.question),
                area: t.get(info.group),
                href: match key {
                    CatalogChoiceKey::BinDays | CatalogChoiceKey::BinAutoPurge => bin_period::PAGE,
                    CatalogChoiceKey::OpacOnOrder
                    | CatalogChoiceKey::MissedSearchDays
                    | CatalogChoiceKey::RecordReports
                    | CatalogChoiceKey::PageProblems
                    | CatalogChoiceKey::PopularTitles
                    | CatalogChoiceKey::OwnSearches
                    | CatalogChoiceKey::NextShelf => crate::opac_rules::PAGE,
                    CatalogChoiceKey::HarvestItems => crate::harvest_sets::LIST,
                }
                .to_owned(),
            })
        } else {
            let needed = (!self.session.identity.can(Permission::CatalogPolicy))
                .then(|| self.permission(Permission::CatalogPolicy));
            Opening::Closed(needed.into_iter().collect())
        };
        let now = settings.map(|settings| {
            let choice = match key {
                CatalogChoiceKey::BinDays => CatalogChoice::BinDays(settings.bin_period),
                CatalogChoiceKey::BinAutoPurge => {
                    CatalogChoice::BinAutoPurge(settings.bin_auto_purge)
                }
                CatalogChoiceKey::OpacOnOrder => CatalogChoice::OpacOnOrder(settings.opac_on_order),
                CatalogChoiceKey::MissedSearchDays => {
                    CatalogChoice::MissedSearchDays(settings.missed_search_days)
                }
                CatalogChoiceKey::HarvestItems => {
                    CatalogChoice::HarvestItems(settings.harvest_items)
                }
                CatalogChoiceKey::RecordReports => {
                    CatalogChoice::RecordReports(settings.record_reports)
                }
                CatalogChoiceKey::PageProblems => {
                    CatalogChoice::PageProblems(settings.page_problems)
                }
                CatalogChoiceKey::PopularTitles => {
                    CatalogChoice::PopularTitles(settings.popular_titles)
                }
                CatalogChoiceKey::NextShelf => CatalogChoice::NextShelf(settings.next_shelf),
                CatalogChoiceKey::OwnSearches => CatalogChoice::OwnSearches(settings.own_searches),
            };
            bin_period::value_text(t, choice)
        });
        self.explained(info, text, now, opening)
    }

    fn explained(
        &self,
        info: &ChoiceInfo,
        text: String,
        now: Option<String>,
        opening: Opening,
    ) -> Topic {
        let words = [info.search_words, info.group].map(|key| self.text(key));
        let koha = info.koha_origin.iter().map(|&name| name.to_owned());
        Topic {
            kind: TopicKind::Choice,
            name: self.text(info.question),
            words: words.into_iter().chain(koha).collect(),
            text,
            now,
            opening: Some(opening),
        }
    }

    fn procedure(&self, procedure: &contextual_help::Procedure) -> Topic {
        let text = self.text(procedure.text);
        let name = self.text(procedure.label);
        Topic {
            kind: TopicKind::Procedure,
            name: name.clone(),
            words: vec![text.clone()],
            text,
            now: None,
            opening: Some(Opening::Open(Place {
                name,
                area: self.text("help-title"),
                href: procedure.href.to_owned(),
            })),
        }
    }
}

impl SystemGuide for Guide<'_> {
    fn deposit(&self, instance: InstanceId) -> Place {
        Place {
            name: self.text("desk-title"),
            area: self.area("repository"),
            href: crate::repository_staff::deposit_page(instance),
        }
    }

    fn screens(&self) -> Vec<ScreenEntry> {
        system_map::listed()
            .map(|screen| self.screen(screen))
            .collect()
    }

    fn desk(&self) -> DeskCounts {
        self.desk.clone()
    }

    fn topics(&self) -> Vec<Topic> {
        // Without the values the choices are still explained.
        let policies = self
            .state
            .circulation_settings
            .as_ref()
            .filter(|_| circulation_choices::offered(self.state, self.session))
            .and_then(|store| store.policies_in_force().ok());
        let choices = ChoiceKey::ALL
            .iter()
            .map(|choice| self.choice(*choice, policies.as_ref()));
        let settings = self
            .state
            .catalog_settings
            .as_ref()
            .filter(|_| self.session.identity.can(Permission::CatalogPolicy))
            .and_then(|store| store.catalog_settings().ok());
        let catalog = CatalogChoiceKey::ALL
            .iter()
            .map(|key| self.catalog_choice(*key, settings));
        let terms = elzevir_data::TERMS.iter().map(|term| Topic {
            kind: TopicKind::Term,
            name: format!("{} / {}", term.pt_br, term.en),
            words: term
                .avoided
                .iter()
                .copied()
                .chain([term.en, term.pt_br, term.definition])
                .map(str::to_owned)
                .collect(),
            text: term.definition.to_owned(),
            now: None,
            opening: None,
        });
        let procedures = contextual_help::procedures(self.state, &self.session.identity);
        choices
            .chain(catalog)
            .chain(terms)
            .chain(procedures.iter().map(|one| self.procedure(one)))
            .collect()
    }
}

/// The screen a page is, by its route in the registry, when it says something of where the
/// person is. The home does not.
pub(super) fn named(state: &AppState, route: &str) -> Option<String> {
    staff_bar::declared(route).map(|screen| state.inner.i18n.get(screen.name_key))
}
