// SPDX-License-Identifier: GPL-3.0-or-later
//! The relations of a record to others and the history of its title, as the family, the
//! OPAC and the page of a subscription show them (docs/specs/catalog/linking-entries.md,
//! items 19 to 21). Read for each request, like the hosts: a title that arrives or leaves
//! shows without changing the records that name it.

use askama::Template as _;
use elzevir_app::host_view::{HostEntry, LinkedInstance, ShownHost};
use elzevir_app::linking::{ChainTitle, Link, RecordLinks, public};
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{HostLine, I18n, LinkLines, TitleLine};

use crate::AppState;
use crate::cords::linked;
use crate::host_parts::{family, host_line};

/// Who reads the lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reader {
    /// The staff: a title opens its family.
    Staff,
    /// The public: a title opens its record, unless it is hidden from the OPAC.
    Public,
}

impl Reader {
    /// The page of a record, for this reader.
    const fn page(self) -> fn(&LinkedInstance) -> String {
        match self {
            Self::Staff => family,
            Self::Public => crate::opac_hosts::record_page,
        }
    }

    fn sees(self, other: ShownHost) -> ShownHost {
        match self {
            Self::Staff => other,
            Self::Public => public(other),
        }
    }
}

/// The lines of the two blocks of a record, already drawn; empty without relations.
#[derive(Default)]
pub(crate) struct BlockLinks {
    pub(crate) work: String,
    pub(crate) instance: String,
}

/// The lines of the blocks of `id`; none when the server has no links or they cannot be
/// read, so the record still draws, as with its hosts.
pub(crate) fn block_links(state: &AppState, id: InstanceId, reader: Reader) -> BlockLinks {
    let Some(links) = &state.links else {
        return BlockLinks::default();
    };
    let t = &state.inner.i18n;
    let RecordLinks { work, instance } = links.links_of(id).unwrap_or_default();
    // Two titles are the record and its neighbour, which the lines already say.
    let titles = Some(titles(state, id))
        .filter(|chain| chain.len() > 2)
        .unwrap_or_default();
    BlockLinks {
        work: draw(t, lines(t, work, reader), title_lines(t, titles, reader)),
        instance: draw(t, lines(t, instance, reader), Vec::new()),
    }
}

/// Every title of the serial `id`, the earliest first; empty when it never changed.
pub(crate) fn titles(state: &AppState, id: InstanceId) -> Vec<ChainTitle> {
    state
        .links
        .as_ref()
        .and_then(|links| links.chain_of(id).ok())
        .unwrap_or_default()
}

/// The history of the title, already drawn; empty for a title that never changed.
pub(crate) fn title_history(t: &I18n, chain: Vec<ChainTitle>, reader: Reader) -> String {
    draw(t, Vec::new(), title_lines(t, chain, reader))
}

fn draw(t: &I18n, lines: Vec<HostLine>, titles: Vec<TitleLine>) -> String {
    if lines.is_empty() && titles.is_empty() {
        return String::new();
    }
    // The template only writes values into a `String`, which does not fail.
    LinkLines { t, lines, titles }.render().unwrap_or_default()
}

fn lines(t: &I18n, links: Vec<Link>, reader: Reader) -> Vec<HostLine> {
    links
        .into_iter()
        .map(|link| {
            let entry = HostEntry {
                relationship: Some(
                    link.text
                        .unwrap_or_else(|| t.get(linked(link.relationship))),
                ),
                host: reader.sees(link.other),
                place: link.place,
            };
            let mut line = host_line(&entry, reader.page());
            // What is not in the catalog can only be looked for by its number.
            if let ShownHost::Described(described) = &entry.host
                && described.title.is_some()
                && !described.numbers.is_empty()
            {
                let numbers = described.numbers.join(", ");
                line.detail = Some(match line.detail {
                    Some(detail) => format!("{detail} · {numbers}"),
                    None => numbers,
                });
            }
            line
        })
        .collect()
}

fn title_lines(t: &I18n, chain: Vec<ChainTitle>, reader: Reader) -> Vec<TitleLine> {
    chain
        .into_iter()
        .map(|step| {
            let relationship = step.relationship.map(|one| t.get(linked(one)));
            let entry = HostEntry {
                relationship: None,
                host: reader.sees(step.other),
                place: None,
            };
            let line = host_line(&entry, reader.page());
            TitleLine {
                title: line.title,
                href: line.href.filter(|_| relationship.is_some()),
                relationship,
            }
        })
        .collect()
}
