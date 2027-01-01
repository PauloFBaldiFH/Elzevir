// SPDX-License-Identifier: GPL-3.0-or-later
//! What the record of the OPAC says can be read online
//! (docs/specs/acquisitions/electronic-resources.md, section 8). The address of what the
//! library subscribes to leaves the server only for who may open it.

use axum::http::HeaderMap;
use elzevir_app::authority_duplicates::folded;
use elzevir_app::catalog::CodeLists;
use elzevir_app::description::ElectronicLocation;
use elzevir_app::full_text::Proxy;
use elzevir_app::online_collection::access::{
    AccessLine, Audience, AudienceList, HeldTitle, Reader, Way, lines,
};
use elzevir_app::online_collection::title_search::MAX_SHOWN;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    I18n, LooseTitles, OnlineAccess, OnlineAddress, SubscribedLine, SubscribedTitle,
};

use crate::AppState;
use crate::online_collection::title_words::stretch;

/// Who asks for the record, before their category is read.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Asks {
    patron: Option<PatronId>,
    in_library: bool,
    may_sign_in: bool,
}

impl Asks {
    pub(crate) fn of(state: &AppState, headers: &HeaderMap, patron: Option<PatronId>) -> Self {
        Self {
            patron,
            in_library: crate::opac_closed::in_library(headers),
            may_sign_in: patron.is_none()
                && state.accounts.is_some()
                && state.inner.i18n.portal().accounts,
        }
    }
}

/// The block, and whether another reader would get another one.
#[derive(Default)]
pub(crate) struct Access {
    pub(crate) block: OnlineAccess,
    pub(crate) depends_on_reader: bool,
}

/// What `asks` can read of the record today. Blocking. What cannot be read now is left out,
/// as the record stays readable.
pub(crate) fn of(
    state: &AppState,
    id: InstanceId,
    addresses: &[ElectronicLocation],
    asks: Asks,
) -> Access {
    let full_text = state.full_text();
    let proxy = full_text.proxy.as_ref();
    let sites = &state.technical().player_sites().value.clone();
    let mut access = Access {
        block: OnlineAccess {
            addresses: addresses
                .iter()
                .map(|location| OnlineAddress {
                    address: location.address.clone(),
                    link: location.is_link(),
                    through: proxy.and_then(|proxy| proxy.through(&location.address)),
                    view: crate::player::of_site(sites, &location.address),
                })
                .collect(),
            ..OnlineAccess::default()
        },
        depends_on_reader: false,
    };
    let held = held(state, id);
    if held.is_empty() {
        return access;
    }
    access.depends_on_reader = held.iter().any(|one| one.audience != Audience::Everybody);
    let today = crate::circulation::now(state).date();
    let lines = lines(&held, reader(state, asks), today);
    let signing_in_helps = |line: &AccessLine| {
        matches!(&line.way, Way::For(list)
            if !list.categories.is_empty() || !list.branches.is_empty())
    };
    if asks.may_sign_in && lines.iter().any(signing_in_helps) {
        access.block.sign_in = Some(format!("/conta/entrar?voltar=%2Frecord%2F{}", id.0));
    }
    let names = Names::read(state);
    access.block.subscribed = (lines.into_iter())
        .map(|line| said(&state.inner.i18n, &names, proxy, line))
        .collect();
    access
}

/// The titles of packages with `words` that have no record and that somebody can read today
/// (docs/specs/acquisitions/electronic-resources.md, item 73), and whether another reader
/// would get other lines. Blocking. None for a search that shows no such block, while the
/// module is off, or when they cannot be
/// read, as the results stay readable.
pub(crate) fn loose(state: &AppState, words: &str, asks: Option<Asks>) -> (LooseTitles, bool) {
    let Some(asks) = asks else {
        return (LooseTitles::default(), false);
    };
    let found = state
        .modules
        .online_collection()
        .zip(state.modules.loose_titles())
        .and_then(|(port, index)| {
            let ids = index.find_titles(words).ok()?;
            port.loose_titles(&ids).ok()
        })
        .unwrap_or_default();
    if found.is_empty() {
        return (LooseTitles::default(), false);
    }
    let (reader, today) = (reader(state, asks), crate::circulation::now(state).date());
    let (names, full_text) = (Names::read(state), state.full_text());
    let mut depends = false;
    let mut shown = LooseTitles::default();
    for held in one_of_each(found) {
        let lines = lines(&held, reader, today);
        let Some(first) = held.first().filter(|_| !lines.is_empty()) else {
            continue;
        };
        if shown.titles.len() == MAX_SHOWN {
            shown.has_more = true;
            break;
        }
        depends |= held.iter().any(|one| one.audience != Audience::Everybody);
        shown.titles.push(SubscribedTitle {
            name: first.title.title.clone(),
            author: first.title.author.clone(),
            lines: (lines.into_iter())
                .map(|line| said(&state.inner.i18n, &names, full_text.proxy.as_ref(), line))
                .collect(),
        });
    }
    (shown, depends)
}

/// Those with the same name and number together, as they are one title in many packages.
fn one_of_each(found: Vec<HeldTitle>) -> Vec<Vec<HeldTitle>> {
    let key = |one: &HeldTitle| {
        let title = &one.title;
        let number = [&title.online_number, &title.print_number]
            .into_iter()
            .find(|number| !number.is_empty());
        (folded(&title.title), number.cloned())
    };
    let mut kept: Vec<Vec<HeldTitle>> = Vec::new();
    for one in found {
        let same = |others: &&mut Vec<HeldTitle>| others.first().map(key) == Some(key(&one));
        match kept.iter_mut().find(same) {
            Some(others) => others.push(one),
            None => kept.push(vec![one]),
        }
    }
    kept
}

fn reader(state: &AppState, asks: Asks) -> Reader {
    Reader {
        patron: asks.patron.and_then(|patron| place_of(state, patron)),
        in_library: asks.in_library,
    }
}

/// The titles of packages tied to the record; none while the module is off.
fn held(state: &AppState, id: InstanceId) -> Vec<HeldTitle> {
    state
        .modules
        .online_collection()
        .and_then(|port| port.held_titles(id).ok())
        .unwrap_or_default()
}

/// The category and the branch of the patron signed in.
fn place_of(
    state: &AppState,
    patron: PatronId,
) -> Option<(
    elzevir_domain::patron::PatronCategoryId,
    elzevir_domain::catalog::BranchId,
)> {
    let kept = state.patrons.as_ref()?.patron(patron).ok()??;
    Some((kept.fields.category, kept.fields.branch))
}

fn said(t: &I18n, names: &Names, proxy: Option<&Proxy>, line: AccessLine) -> SubscribedLine {
    let (way, whom) = match line.way {
        Way::Open {
            address,
            needs_proxy,
        } => {
            // On a platform that asks for it, the way goes by the proxy whatever its list of
            // sites (item 40).
            let through = proxy
                .filter(|_| needs_proxy)
                .map(|proxy| proxy.way_to(&address));
            (Some(through.unwrap_or(address)), Vec::new())
        }
        Way::For(list) => (None, names.of(t, &list)),
    };
    SubscribedLine {
        name: line.name,
        covers: (line.covers.iter())
            .filter_map(|one| stretch(t, &one.first, &one.last))
            .collect(),
        way,
        whom,
    }
}

/// The names of whom a package is for.
#[derive(Default)]
struct Names {
    categories: Vec<elzevir_app::patrons::PatronCategory>,
    codes: Option<CodeLists>,
}

impl Names {
    fn read(state: &AppState) -> Self {
        let categories = state.patrons.as_ref().map(|port| port.categories());
        Self {
            categories: categories.and_then(Result::ok).unwrap_or_default(),
            codes: state.inner.opac.catalog.codes().ok(),
        }
    }

    /// Those of `list`. A branch the public does not see is not named
    /// (docs/specs/opac/branches.md, item 11).
    fn of(&self, t: &I18n, list: &AudienceList) -> Vec<String> {
        let categories = (self.categories.iter())
            .filter(|one| list.categories.contains(&one.id))
            .map(|one| t.get_with("opac-record-online-whom-category", "name", &one.name));
        let branches = (self.codes.iter())
            .flat_map(|codes| {
                (codes.branches.iter()).filter(|one| !codes.not_public.contains(&one.id))
            })
            .filter(|one| list.branches.contains(&one.id))
            .map(|one| t.get_with("opac-record-online-whom-branch", "name", &one.name));
        let in_library = (list.in_library).then(|| t.get("opac-record-online-whom-in-library"));
        categories.chain(branches).chain(in_library).collect()
    }
}
