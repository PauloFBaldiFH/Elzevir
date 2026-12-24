// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports of an operator as the assistant finds and opens them
//! (docs/specs/interface/assistant.md, sections 5.16 and 5.17). It lists what the pages of
//! the Studio list, and never runs a report.

use elzevir_app::assistant::guide::Place;
use elzevir_app::assistant::{
    ReportAsk, ReportEntry, ReportId, ReportLook, ReportShape, ReportShelf, ReportShown,
};
use elzevir_app::reports::compiler::Given;
use elzevir_app::reports::definition::{self, Checked, Show};
use elzevir_app::reports::ready::Ready;
use elzevir_app::reports::studio::Draft;
use elzevir_app::reports::{ReportError, ReportReader};
use elzevir_app::staff::{Permission, StaffIdentity};
use elzevir_web_templates::{AssistantReport, I18n};

use super::lines;
use super::questions::{self, Saved};
use crate::circulation::money;
use crate::patrons::shown as shown_day;

/// The reports of who asks.
pub(crate) struct Shelf<'a> {
    pub(crate) t: &'a I18n,
    pub(crate) reader: &'a dyn ReportReader,
    pub(crate) identity: &'a StaffIdentity,
}

impl Shelf<'_> {
    fn sql(&self) -> bool {
        self.identity.can(Permission::ReportSql)
    }

    fn entry(&self, id: ReportId, name: String) -> ReportEntry {
        let href = match id {
            // This page goes on to the one that runs the report, when that is another.
            ReportId::Own(id) => format!("/equipe/relatorios/estudio?id={id}"),
            ReportId::Received { id, revision } => Saved::Received(id, revision).address(),
            ReportId::Ready(_) => "/equipe/relatorios/estudio/modelos#studio-ready".to_owned(),
        };
        let area = self.t.get("studio-title");
        ReportEntry {
            id,
            place: Place { name, area, href },
        }
    }

    fn shape(&self, report: &Checked) -> Result<ReportShape, ReportError> {
        let t = self.t;
        let may = &self.identity.permissions;
        let lists = (self.reader).list_choices(questions::lists_of(report, may))?;
        let offers = questions::offers(t, report, lists, may);
        let questions = (report.questions().zip(offers))
            .map(|((question, asked), offered)| {
                let about = questions::label(t, asked);
                ReportAsk {
                    field: questions::field_of(question),
                    title: question.title.clone().unwrap_or_else(|| about.clone()),
                    about,
                    asked,
                    offered,
                }
            })
            .collect();
        let definition = report.definition();
        Ok(ReportShape {
            rows: t.get(definition.entity.entity().label),
            adds_up: matches!(definition.show, Show::Summary(_)),
            fields: lines::fields(t, report),
            questions,
        })
    }

    fn look_at(&self, draft: &Draft) -> Result<ReportLook, ReportError> {
        if !questions::runs_here(draft) {
            return Ok(ReportLook::OwnPage);
        }
        match definition::open(&draft.body) {
            Ok(report) => Ok(ReportLook::Asks(self.shape(&report)?)),
            Err(_) => Ok(ReportLook::OwnPage),
        }
    }
}

impl ReportShelf for Shelf<'_> {
    fn reports(&self) -> Result<Vec<ReportEntry>, ReportError> {
        let own = self.reader.library(self.identity.id, self.sql())?;
        let received = self.reader.received(self.identity.id)?;
        let own = (own.into_iter()).map(|one| self.entry(ReportId::Own(one.0), one.1));
        let received = received
            .into_iter()
            .map(|(id, name, revision)| self.entry(ReportId::Received { id, revision }, name));
        let ready = (Ready::ALL.iter())
            .map(|one| self.entry(ReportId::Ready(*one), self.t.get(one.title())));
        Ok(own.chain(received).chain(ready).collect())
    }

    fn look(&self, report: ReportId) -> Result<Option<ReportLook>, ReportError> {
        let operator = self.identity.id;
        let draft = match report {
            ReportId::Own(id) => self.reader.draft(operator, id, self.sql())?,
            ReportId::Received { id, revision } => {
                self.reader.received_draft(operator, id, revision)?
            }
            ReportId::Ready(ready) => {
                let report = definition::open(ready.definition())
                    .map_err(|error| ReportError(error.to_string()))?;
                return Ok(Some(ReportLook::Asks(self.shape(&report)?)));
            }
        };
        draft.map(|draft| self.look_at(&draft)).transpose()
    }
}

/// The card of a report, whose button opens it with the answers filled in.
pub(crate) fn card(t: &I18n, report: &ReportShown) -> AssistantReport {
    let mut fields = Vec::new();
    let mut asks = Vec::with_capacity(report.questions.len());
    for question in &report.questions {
        let typed: Vec<String> = (question.values.iter())
            .map(|(given, _)| match given {
                Given::Text(text) => text.clone(),
                Given::Number(number) => number.to_string(),
                Given::Day(day) => day.to_string(),
                Given::Amount(amount) => money(t, *amount),
            })
            .collect();
        let said: Vec<String> = (question.values.iter().zip(&typed))
            .map(|((given, name), typed)| match (given, name) {
                (_, Some(name)) => name.clone(),
                (Given::Day(day), None) => shown_day(t, *day),
                (_, None) => typed.clone(),
            })
            .collect();
        asks.push((
            question.title.clone(),
            (!said.is_empty()).then(|| said.join("; ")),
        ));
        // The page takes a list that is typed as one field with a line for each value.
        if question.values.iter().any(|(_, name)| name.is_some()) {
            fields.extend(typed.into_iter().map(|one| (question.field.clone(), one)));
        } else if !typed.is_empty() {
            fields.push((question.field.clone(), typed.join("\n")));
        }
    }
    let fills = match report.id {
        ReportId::Own(id) => Some(Saved::Own(id).address()),
        ReportId::Received { id, revision } => Some(Saved::Received(id, revision).address()),
        ReportId::Ready(_) => None,
    };
    let whose = match report.id {
        ReportId::Own(_) => "assistant-report-own",
        ReportId::Received { .. } => "assistant-report-received",
        ReportId::Ready(_) => "assistant-report-ready",
    };
    AssistantReport {
        name: report.place.name.clone(),
        whose: t.get(whose),
        href: report.place.href.clone(),
        action: fills.filter(|_| !fields.is_empty()),
        fields,
        asks,
    }
}
