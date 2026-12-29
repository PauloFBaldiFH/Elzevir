// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of possible duplicates, with "Merge…" and "Not the same", and the pairs told
//! apart (docs/specs/catalog/record-merge.md, section 11).

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::record_duplicates::{
    Apart, ApartRow, MAX_APART, PER_PAGE, RecordGroup, RecordRow, SHOWN, TellApart,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{InstanceId, MatchRule};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::{
    ApartPairView, I18n, RecordDuplicateView, RecordDuplicatesPage, RecordGroupView,
};
use serde::Deserialize;

use crate::block_deletion::{count, number_text};
use crate::editing::family_page;
use crate::record_merging::{endpoint, named, refusal_text};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The list's path.
const PATH: &str = "/equipe/acervo/duplicados";

/// `ver` of the pairs told apart (item 47).
const APART: &str = "separados";

/// What of the list was asked for.
#[derive(Debug, Default, Deserialize)]
struct PageQuery {
    /// The page, from 1.
    #[serde(default)]
    pagina: Option<usize>,
    /// [`APART`] for the pairs told apart.
    #[serde(default)]
    ver: Option<String>,
    /// Whether the last act of this page is said above the list.
    #[serde(default)]
    feito: Option<u8>,
}

/// "Not the same" and "List again", as the page sends them: Instances by number, the others
/// joined by commas.
#[derive(Debug, Deserialize)]
struct ApartForm {
    csrf: String,
    #[serde(default)]
    pagina: Option<usize>,
    one: i64,
    others: String,
    /// Present to take back what was said of the pair.
    #[serde(default)]
    juntar: Option<String>,
}

/// The address of the list.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(PATH, get(list).post(tell_apart))
}

/// Whether `session` sees the list.
pub(crate) fn compares(state: &AppState, session: &ActiveSession) -> bool {
    state.record_duplicates.is_some() && session.identity.can(Permission::MergeRecords)
}

/// The command a form asks for; `None` when it names nothing readable.
fn told(form: &ApartForm) -> Option<TellApart> {
    let one = InstanceId(form.one);
    let others = form
        .others
        .split(',')
        .map(|id| id.trim().parse().ok().map(InstanceId))
        .collect::<Option<Vec<_>>>()?;
    if form.juntar.is_none() {
        return Some(TellApart::From { one, others });
    }
    let [other] = others.as_slice() else {
        return None;
    };
    Apart::new(one, *other).map(TellApart::Join)
}

fn page_path(page: usize, apart: bool, done: bool) -> String {
    let query: Vec<String> = [
        apart.then(|| format!("ver={APART}")),
        (page > 1).then(|| format!("pagina={page}")),
        done.then(|| "feito=1".to_owned()),
    ]
    .into_iter()
    .flatten()
    .collect();
    if query.is_empty() {
        PATH.to_owned()
    } else {
        format!("{PATH}?{}", query.join("&"))
    }
}

async fn read(state: &AppState) -> Option<Vec<RecordGroup>> {
    let reader = Arc::clone(state.record_duplicates.as_ref()?);
    tokio::task::spawn_blocking(move || reader.duplicate_records())
        .await
        .ok()?
        .ok()
}

/// How many groups the list has, for the Catalog hub (item 51).
pub(crate) async fn opening_count(state: &AppState) -> Option<u64> {
    read(state).await.map(|groups| count(groups.len()))
}

fn number(t: &I18n, instance: InstanceId) -> String {
    let entity = EntityKind::Instance;
    number_text(
        t,
        EntityRef {
            entity,
            id: instance.0,
        },
    )
}

/// A group as the page shows it: every member but the first offers to merge into it.
fn group_view(t: &I18n, group: &RecordGroup) -> RecordGroupView {
    let ids: Vec<InstanceId> = group.members.iter().map(|row| row.instance).collect();
    let first = ids.first().copied();
    // More than one command names is a number that is wrong in the records (item 50).
    let tells = ids.len() <= MAX_APART;
    RecordGroupView {
        why: group
            .keys
            .iter()
            .map(|key| {
                let kind = match key.rule {
                    MatchRule::Issn => "record-duplicates-same-issn",
                    // The other rules have no pairs here.
                    MatchRule::Isbn | MatchRule::KohaBiblionumber | MatchRule::ControlNumber => {
                        "record-duplicates-same-isbn"
                    }
                };
                t.get_with(kind, "value", &key.key)
            })
            .collect::<Vec<_>>()
            .join(" · "),
        members: group
            .members
            .iter()
            .take(SHOWN)
            .map(|row| {
                let others = ids.iter().filter(|other| **other != row.instance);
                let others = others.map(|other| other.0.to_string()).collect::<Vec<_>>();
                member_view(t, row, first, tells.then(|| others.join(",")))
            })
            .collect(),
        more: (ids.len() > SHOWN).then(|| {
            t.get_numbers(
                "record-duplicates-more",
                &[("count", count(ids.len().saturating_sub(SHOWN)))],
            )
        }),
        wrong_number: !tells,
    }
}

fn member_view(
    t: &I18n,
    row: &RecordRow,
    first: Option<InstanceId>,
    others: Option<String>,
) -> RecordDuplicateView {
    let block = |instance: InstanceId| EntityRef {
        entity: EntityKind::Instance,
        id: instance.0,
    };
    let detail = [row.agent.clone(), row.publisher.clone(), row.date.clone()]
        .into_iter()
        .flatten()
        .chain([
            t.get_numbers("record-duplicates-items", &[("count", row.items)]),
            number(t, row.instance),
        ])
        .collect::<Vec<_>>()
        .join(" · ");
    RecordDuplicateView {
        id: row.instance.0,
        title: row.title.clone(),
        href: family_page(row.family),
        detail,
        merge: first
            .filter(|first| *first != row.instance)
            .map(|first| (endpoint(block(row.instance)), named(block(first)))),
        others,
    }
}

fn pair_view(t: &I18n, row: ApartRow) -> ApartPairView {
    let [one, other] = row.pair.both();
    ApartPairView {
        one: one.0,
        other: other.0,
        titles: row
            .titles
            .map(|(instance, title)| (title, number(t, instance))),
    }
}

/// `GET /equipe/acervo/duplicados` (items 47, 49 and 50).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !compares(&state, &session) {
        return crate::refusal::lacks(&[Permission::MergeRecords]);
    }
    let done = query.feito.is_some();
    show(&state, &session, &query, done.then_some(""), StatusCode::OK).await
}

/// The page, with `problem` above the list, or what was just done when it is empty.
async fn show(
    state: &AppState,
    session: &ActiveSession,
    query: &PageQuery,
    said: Option<&str>,
    status: StatusCode,
) -> Response {
    let t = &state.inner.i18n;
    let apart = query.ver.as_deref() == Some(APART);
    let page = query.pagina.unwrap_or(1).max(1);
    let start = (page - 1).saturating_mul(PER_PAGE);
    let read = if apart {
        told_apart(state, page).await.map(|(pairs, total)| {
            let pairs = pairs.into_iter().map(|row| pair_view(t, row)).collect();
            (Vec::new(), pairs, total)
        })
    } else {
        read(state).await.map(|groups| {
            let shown = groups.iter().skip(start).take(PER_PAGE);
            let shown = shown.map(|group| group_view(t, group)).collect();
            (shown, Vec::new(), groups.len())
        })
    };
    let Some((groups, pairs, total)) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let done = if apart {
        "record-duplicates-listed-again"
    } else {
        "record-duplicates-told-apart"
    };
    let mut answer = render(&RecordDuplicatesPage {
        t,
        csrf: &session.csrf,
        problem: said.filter(|said| !said.is_empty()),
        done: said.filter(|said| said.is_empty()).map(|_| t.get(done)),
        groups,
        pairs,
        apart,
        total: t.get_numbers(
            if apart {
                "record-duplicates-pairs"
            } else {
                "record-duplicates-total"
            },
            &[("count", count(total))],
        ),
        page,
        previous: (page > 1).then(|| page_path(page - 1, apart, false)),
        next: (total > start.saturating_add(PER_PAGE)).then(|| page_path(page + 1, apart, false)),
    });
    if answer.status() == StatusCode::OK {
        *answer.status_mut() = status;
    }
    answer
}

async fn told_apart(state: &AppState, page: usize) -> Option<(Vec<ApartRow>, usize)> {
    let reader = Arc::clone(state.record_duplicates.as_ref()?);
    tokio::task::spawn_blocking(move || reader.told_apart(page))
        .await
        .ok()?
        .ok()
}

/// `POST /equipe/acervo/duplicados`: "Not the same" or "List again" (items 46 and 47).
async fn tell_apart(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ApartForm>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) || !compares(&state, &session) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(told) = told(&form) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let joined = matches!(told, TellApart::Join(_));
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let outcome =
        tokio::task::spawn_blocking(move || editor.apply(actor, Edit::TellApart(told))).await;
    let page = form.pagina.unwrap_or(1);
    match outcome {
        Ok(Ok(_)) => Redirect::to(&page_path(page, joined, true)).into_response(),
        Ok(Err(EditFailed::Refused(refusal))) => {
            let t = &state.inner.i18n;
            let (status, text) = match &refusal {
                CatalogRefusal::UnknownInstance(gone) => (
                    StatusCode::CONFLICT,
                    t.get_with("record-duplicates-gone", "record", &number(t, *gone)),
                ),
                _ => (StatusCode::UNPROCESSABLE_ENTITY, refusal_text(t, &refusal)),
            };
            let query = PageQuery {
                pagina: Some(page),
                ver: joined.then(|| APART.to_owned()),
                feito: None,
            };
            show(&state, &session, &query, Some(&text), status).await
        }
        Ok(Err(EditFailed::Busy)) => (
            StatusCode::SERVICE_UNAVAILABLE,
            [(axum::http::header::RETRY_AFTER, "1")],
        )
            .into_response(),
        Ok(Err(EditFailed::Unavailable(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::listing::FamilyHead;
    use elzevir_app::matching::MatchKey;
    use elzevir_domain::catalog::WorkId;

    use super::*;

    fn form(one: i64, others: &str, juntar: bool) -> ApartForm {
        ApartForm {
            csrf: String::new(),
            pagina: None,
            one,
            others: others.to_owned(),
            juntar: juntar.then(String::new),
        }
    }

    #[test]
    fn the_form_names_records_by_number() {
        let ids = |ids: &[i64]| ids.iter().copied().map(InstanceId).collect::<Vec<_>>();
        assert_eq!(
            told(&form(7, "3, 9", false)),
            Some(TellApart::From {
                one: InstanceId(7),
                others: ids(&[3, 9]),
            })
        );
        assert_eq!(
            told(&form(7, "3", true)),
            Apart::new(InstanceId(3), InstanceId(7)).map(TellApart::Join)
        );
        for (others, join) in [("", false), ("3,x", false), ("3,9", true), ("7", true)] {
            assert_eq!(told(&form(7, others, join)), None, "{others}");
        }
        assert_eq!(page_path(1, false, false), PATH);
        assert_eq!(
            page_path(3, true, true),
            format!("{PATH}?ver=separados&pagina=3&feito=1")
        );
    }

    #[test]
    fn a_number_on_many_records_is_said_to_be_wrong() {
        let t = I18n::english().unwrap();
        let group = |members: i64| RecordGroup {
            members: (1..=members)
                .map(|id| RecordRow {
                    instance: InstanceId(id),
                    title: "T".to_owned(),
                    family: FamilyHead::Work(WorkId(id)),
                    agent: None,
                    date: None,
                    publisher: None,
                    items: 0,
                })
                .collect(),
            keys: vec![MatchKey {
                rule: MatchRule::Isbn,
                key: "0".to_owned(),
            }],
        };
        let shown = group_view(&t, &group(20));
        assert_eq!((shown.members.len(), shown.more), (20, None));
        assert!(shown.members.iter().all(|member| member.others.is_some()));
        let shown = group_view(&t, &group(65));
        assert_eq!(shown.members.len(), 20);
        assert!(shown.more.is_some() && shown.wrong_number);
        assert!(shown.members.iter().all(|member| member.others.is_none()));
    }
}
