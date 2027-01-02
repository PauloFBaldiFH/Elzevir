// SPDX-License-Identifier: GPL-3.0-or-later
//! The form of a copy, as a person sends it at the desk or on the OPAC
//! (docs/specs/circulation/article-copies.md, section 2).

use elzevir_app::interlibrary::copies::{CopyAsked, CopyKept, CopyOffer, OwnCopy};
use elzevir_app::interlibrary::requests::{RequestDetails, WorkAsked};
use elzevir_domain::article_copies::{CopyFormat, MayCopy};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money};
use elzevir_domain::interlibrary_terms::{Accepted, Terms};
use elzevir_web_templates::{CopyFields, CopyWay, I18n, IllChoice, IllTerms};
use serde::Deserialize;

use super::words;

/// What a person sent.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct Sent {
    pub(super) csrf: String,
    pub(super) versao: i64,
    pub(super) registro: String,
    pub(super) cartao: String,
    exemplar: String,
    /// `paper` or `file`.
    formato: String,
    titulo: String,
    autor: String,
    volume: String,
    fasciculo: String,
    data: String,
    paginas: String,
    capitulos: String,
    sumario: String,
    unidade: String,
    nota: String,
    /// What the form said it costs, in cents; empty for nothing.
    taxa: String,
    /// Filled when the page said the same was asked before, and it is sent all the same.
    confirmar: String,
    /// Filled when the desk goes past the limit.
    limite: String,
    termos: String,
    resposta: String,
    /// The terms the library asks to accept now; no form sends it.
    #[serde(skip)]
    asked: Option<Terms>,
}

impl Sent {
    /// An empty form about `instance`.
    pub(super) fn about(instance: InstanceId, card: String) -> Self {
        Self {
            registro: instance.0.to_string(),
            cartao: card,
            ..Self::default()
        }
    }

    /// The form already has what the record of the article says (item 13).
    pub(super) fn starting(mut self, title: String, author: String) -> Self {
        self.titulo = title;
        self.autor = author;
        self
    }

    /// The form of a copy that is there.
    pub(super) fn of(kept: &CopyKept, details: &RequestDetails) -> Self {
        let (work, note) = (details.work.clone(), details.note.clone());
        Self {
            titulo: work.title,
            autor: work.author,
            volume: work.volume,
            fasciculo: work.issue,
            data: work.year,
            paginas: work.pages,
            capitulos: kept.chapters.clone(),
            sumario: if kept.contents_only { "1" } else { "" }.to_owned(),
            unidade: details.branch.0.to_string(),
            nota: note,
            ..Self::default()
        }
    }

    /// The record it is in; `None` when the address names none.
    pub(super) fn instance(&self) -> Option<InstanceId> {
        self.registro.trim().parse().ok().map(InstanceId)
    }

    pub(super) fn confirms(&self) -> bool {
        !self.confirmar.is_empty()
    }

    /// Sending the form again confirms what the page said.
    pub(super) fn confirmed(mut self) -> Self {
        "1".clone_into(&mut self.confirmar);
        self
    }

    pub(super) fn past_limit(&self) -> bool {
        !self.limite.is_empty()
    }

    /// Sending the form again goes past the limit.
    pub(super) fn goes_past(&mut self) {
        "1".clone_into(&mut self.limite);
    }

    pub(super) fn contents_only(&self) -> bool {
        !self.sumario.is_empty()
    }

    pub(super) fn chapters(&self) -> String {
        self.capitulos.clone()
    }

    /// What the form said it costs. One that is no number is of a form nobody sent, and
    /// differs from every fee.
    pub(super) fn fee(&self) -> Option<Money> {
        match self.taxa.trim() {
            "" => None,
            cents => Some(Money(cents.parse().unwrap_or(-1))),
        }
    }

    /// What was accepted, when it was.
    pub(super) fn accepted(&self) -> Option<Accepted> {
        (!self.resposta.trim().is_empty()).then(|| Accepted {
            text: self.termos.clone(),
            answer: self.resposta.clone(),
        })
    }

    /// The form asks for `terms`, whatever was answered before.
    pub(super) fn asks_for(&mut self, terms: Terms) {
        self.resposta.clear();
        self.asked = Some(terms);
    }

    /// The terms in the form: those to accept, or what was answered already.
    pub(super) fn terms(&self, t: &I18n, accept: &str) -> Option<IllTerms> {
        if let Some(terms) = &self.asked {
            return Some(IllTerms {
                text: terms.text().to_owned(),
                answers: terms.answers().to_vec(),
                accept: t.get(accept),
                given: None,
            });
        }
        self.accepted().map(|given| IllTerms {
            text: given.text,
            answers: Vec::new(),
            accept: String::new(),
            given: Some(given.answer),
        })
    }

    /// What is described; `old` keeps what no field of this form says.
    pub(super) fn details(&self, old: Option<&RequestDetails>) -> RequestDetails {
        let kept = old.map(|old| old.work.clone());
        RequestDetails {
            work: WorkAsked {
                title: self.titulo.clone(),
                author: self.autor.clone(),
                volume: self.volume.clone(),
                issue: self.fasciculo.clone(),
                year: self.data.clone(),
                pages: self.paginas.clone(),
                ..kept.unwrap_or_default()
            },
            // One that is no number is a branch that is not there.
            branch: BranchId(self.unidade.parse().unwrap_or(0)),
            needed_by: old.and_then(|old| old.needed_by),
            note: self.nota.clone(),
        }
    }

    /// What is asked for.
    pub(super) fn asked(&self, instance: InstanceId) -> CopyAsked {
        CopyAsked {
            instance,
            item: self.exemplar.trim().parse().ok().map(ItemId),
            format: if self.formato == CopyFormat::File.as_str() {
                CopyFormat::File
            } else {
                CopyFormat::Paper
            },
            chapters: self.chapters(),
            contents_only: self.contents_only(),
            details: self.details(None),
        }
    }

    /// The one of `own` that is open and seems the same: the same article of the same record
    /// (edge case 3).
    pub(super) fn again<'a>(&self, own: &'a [OwnCopy]) -> Option<&'a OwnCopy> {
        let plain = |text: &str| text.trim().to_lowercase();
        let (instance, title) = (self.instance()?, plain(&self.titulo));
        own.iter().find(|one| {
            let asked = &one.details.work.title;
            let same = if title.is_empty() {
                plain(asked) == plain(&one.row.kept.title)
            } else {
                plain(asked) == title
            };
            one.row.state.is_open()
                && one.row.kept.instance == Some(instance)
                && same
                && plain(&one.details.work.pages) == plain(&self.paginas)
        })
    }

    /// The fields, as the page shows them: with what may be chosen, for a new one.
    pub(super) fn fields(&self, t: &I18n, offer: Option<&CopyOffer>) -> CopyFields {
        let wanted = |label: &str| {
            offer.is_some_and(|offer| {
                (offer.wanted.iter()).any(|field| words::field(*field) == label)
            })
        };
        let item = self.exemplar.trim();
        let items = offer.map_or_else(Vec::new, |offer| {
            (offer.items.iter())
                .map(|one| IllChoice {
                    id: one.id.0,
                    name: [&one.volume, &one.call_number, &one.branch, &one.barcode]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join(" · "),
                    selected: one.id.0.to_string() == item,
                })
                .collect()
        });
        let formats = offer.map_or_else(Vec::new, |offer| {
            let any = offer.formats.iter().any(|one| one.as_str() == self.formato);
            (offer.formats.iter().enumerate())
                .map(|(at, one)| CopyWay {
                    value: one.as_str(),
                    label: t.get(words::format(*one)),
                    chosen: if any {
                        one.as_str() == self.formato
                    } else {
                        at == 0
                    },
                })
                .collect()
        });
        CopyFields {
            items,
            item_needed: offer.is_some_and(|offer| offer.may == MayCopy::Item),
            formats,
            title: (self.titulo.clone(), wanted("copies-title-of")),
            author: (self.autor.clone(), wanted("ill-author")),
            volume: (self.volume.clone(), wanted("ill-volume")),
            issue: (self.fasciculo.clone(), wanted("ill-issue")),
            date: (self.data.clone(), wanted("copies-date")),
            pages: (self.paginas.clone(), wanted("ill-pages-asked")),
            chapters: (self.capitulos.clone(), wanted("copies-chapters")),
            contents_only: self.contents_only(),
            note: self.nota.clone(),
            fee: offer
                .and_then(|offer| offer.fee)
                .map_or_else(String::new, |fee| fee.0.to_string()),
        }
    }

    /// The branch where it is picked up.
    pub(super) fn branch(&self) -> Option<BranchId> {
        self.unidade.parse().ok().map(BranchId)
    }
}
