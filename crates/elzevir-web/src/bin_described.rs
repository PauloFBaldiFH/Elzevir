// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of a block deleted before the bin kept images, and restoring it from what was
//! kept of it (docs/specs/catalog/record-bin.md, section 10).

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::bin_listing::{DescribedBlock, RecordPlace};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::record_bin::{Restore, RestoredItems};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::{BinDescribedItem, BinDescribedPage, I18n};

use crate::bin_pages::{
    PATH, admitted, answer, detail, key, known_as, nothing_left, parse_key, refusal_text,
    restore_form, who, withheld,
};
use crate::block_deletion::number_text;
use crate::patrons::logged_text;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The page of `block`.
pub(crate) fn href(block: EntityRef) -> String {
    format!("{PATH}/descricao/{}", key(block))
}

async fn read(state: &AppState, block: EntityRef) -> Result<Option<DescribedBlock>, Response> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    match tokio::task::spawn_blocking(move || catalog.described(block)).await {
        Ok(Ok(found)) => Ok(found),
        _ => Err((StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response()),
    }
}

/// `GET /equipe/acervo/lixeira/descricao/{block}` (item 65).
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(block): Path<String>,
) -> Response {
    let session = match admitted(&state, &headers) {
        Ok(session) => session,
        Err(refused) => return *refused,
    };
    let t = &state.inner.i18n;
    let Some(block) = parse_key(&block) else {
        return nothing_left(t);
    };
    match read(&state, block).await {
        Ok(Some(found)) => render(&page(t, &session, &found, None)),
        Ok(None) => nothing_left(t),
        Err(failed) => failed,
    }
}

/// The command that brings `block` back, with the Items `items` of an Instance.
fn command(block: EntityRef, items: RestoredItems) -> Restore {
    Restore {
        entity: block,
        items,
    }
}

fn page<'a>(
    t: &'a I18n,
    session: &'a ActiveSession,
    found: &DescribedBlock,
    refused: Option<String>,
) -> BinDescribedPage<'a> {
    let block = found.block.entity;
    let item = block.entity == EntityKind::Item;
    let number = |id| {
        number_text(
            t,
            EntityRef {
                entity: EntityKind::Instance,
                id,
            },
        )
    };
    let record = found.block.parent.map(|record| record.id);
    let waits = found.record.zip(record).and_then(|(place, record)| {
        let text = |message| t.get_with(message, "block", &number(record));
        match place {
            RecordPlace::Catalog => None,
            RecordPlace::Deletion(deletion) => Some((
                text("bin-described-record-first"),
                Some(format!("{PATH}/{deletion}")),
            )),
            RecordPlace::Described => Some((
                text("bin-described-record-first"),
                Some(href(EntityRef {
                    entity: EntityKind::Instance,
                    id: record,
                })),
            )),
            RecordPlace::Gone => Some((text("bin-described-record-gone"), None)),
        }
    });
    let needed = command(block, RestoredItems::None).permission();
    let withheld = withheld(t, session, needed);
    BinDescribedPage {
        t,
        csrf: &session.csrf,
        endpoint: href(block),
        key: key(block),
        title: known_as(t, &found.block, false),
        number: number_text(t, block),
        detail: detail(&found.block),
        about: t.get_texts(
            "bin-deletion-about",
            &[
                ("when", &logged_text(t, &found.at)),
                ("who", &who(t, found.by.as_deref())),
            ],
        ),
        lost: t.get(if item {
            "bin-described-lost-item"
        } else {
            "bin-described-lost-instance"
        }),
        offers: withheld.is_none() && waits.is_none(),
        withheld,
        waits,
        refused,
        items: found
            .items
            .iter()
            .map(|item| BinDescribedItem {
                id: item.block.entity.id,
                title: known_as(t, &item.block, true),
                detail: detail(&item.block),
                when: logged_text(t, &item.at),
                chosen: item.with_record,
            })
            .collect(),
    }
}

/// `POST /equipe/acervo/lixeira/descricao/{block}`: `catalog.restore`.
pub(crate) async fn restore(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(block): Path<String>,
    body: Bytes,
) -> Response {
    let session = match admitted(&state, &headers) {
        Ok(session) => session,
        Err(refused) => return *refused,
    };
    let form = serde_urlencoded::from_bytes(&body)
        .ok()
        .and_then(restore_form);
    let (Some(block), Some(form)) = (parse_key(&block), form) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if form.block != Some(block) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let found = match read(&state, block).await {
        Ok(Some(found)) => found,
        Ok(None) => return nothing_left(t),
        Err(failed) => return failed,
    };
    let command = command(block, RestoredItems::These(form.items));
    let needed = command.permission();
    if !session.identity.can(needed) {
        return crate::refusal::lacks(&[needed]);
    }
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    match tokio::task::spawn_blocking(move || editor.apply(actor, Edit::Restore(command))).await {
        Ok(Ok(CatalogOutput::Restored(restored))) => {
            let titles = HashMap::from([(block, found.block.title)]);
            answer(&state, titles, None, restored).await
        }
        Ok(Err(EditFailed::Refused(CatalogRefusal::Restore(refusal)))) => {
            // Someone else may have changed the bin: the page shows what is there now.
            let again = match read(&state, block).await {
                Ok(Some(again)) => again,
                Ok(None) => return nothing_left(t),
                Err(failed) => return failed,
            };
            let text = refusal_text(t, &refusal);
            let mut page = render(&page(t, &session, &again, Some(text)));
            *page.status_mut() = StatusCode::CONFLICT;
            page
        }
        Ok(Ok(_)) => (StatusCode::INTERNAL_SERVER_ERROR, "unexpected answer").into_response(),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
