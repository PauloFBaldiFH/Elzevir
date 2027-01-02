// SPDX-License-Identifier: GPL-3.0-or-later
//! The addresses of the authorities column (docs/specs/catalog/authorities.md).

use axum::Router;
use axum::routing::{get, post};

use crate::{
    AppState, authorities, authority_duplicates, authority_exporting, authority_in_work,
    authority_linking, authority_list, authority_merge, authority_page, authority_relations,
    authority_station, authority_unlink, authority_unrecorded, authority_unused, authority_works,
};

/// The authorities column: agents and subjects edited once for every record, and linked
/// to Works by role (docs/specs/catalog/authorities.md).
pub(crate) fn routes() -> Router<AppState> {
    pages()
        .route(
            "/equipe/acervo/fontes-de-autoridade",
            get(authority_station::search),
        )
        .route(
            "/equipe/acervo/fontes-de-autoridade/{id}",
            get(authority_station::answer),
        )
        .route(
            "/equipe/acervo/assunto/{id}/campos",
            get(authorities::subject_form),
        )
        .route(
            "/equipe/acervo/assunto/{id}",
            post(authorities::edit_subject),
        )
        .route(
            "/equipe/acervo/obra/{id}/autoridade/nova",
            get(authorities::link_form),
        )
        .route(
            "/equipe/acervo/obra/{id}/autoridades",
            post(authorities::link_authority),
        )
        .route(
            "/equipe/acervo/autoridade/{id}",
            post(authorities::edit_agent),
        )
        .route(
            "/equipe/acervo/autoridade/{id}/campos",
            get(authorities::agent_form),
        )
        .route(
            "/equipe/acervo/autoridade/{id}/obras",
            get(authority_works::agent_dialog),
        )
        .route(
            "/equipe/acervo/assunto/{id}/obras",
            get(authority_works::subject_dialog),
        )
        .route(
            "/equipe/acervo/autoridade/{id}/desvincular",
            get(authority_unlink::agent_dialog).post(authority_unlink::unlink_agent),
        )
        .route(
            "/equipe/acervo/assunto/{id}/desvincular",
            get(authority_unlink::subject_dialog).post(authority_unlink::unlink_subject),
        )
        .route(
            "/equipe/acervo/autoridade/{id}/so-esta-obra",
            get(authority_in_work::agent_dialog).post(authority_in_work::name_agent),
        )
        .route(
            "/equipe/acervo/assunto/{id}/so-esta-obra",
            get(authority_in_work::subject_dialog).post(authority_in_work::name_subject),
        )
        .route(
            "/equipe/acervo/autoridade/{id}/fundir",
            get(authority_merge::agent_dialog).post(authority_merge::merge_agent),
        )
        .route(
            "/equipe/acervo/assunto/{id}/fundir",
            get(authority_merge::subject_dialog).post(authority_merge::merge_subject),
        )
        .route("/equipe/acervo/autoridades", get(authority_list::list))
        .route(
            "/equipe/acervo/autoridades/duplicadas",
            get(authority_duplicates::list).post(authority_duplicates::mark_distinct),
        )
        .route(
            "/equipe/acervo/autoridades/sem-registro",
            get(authority_unrecorded::list),
        )
        .route(
            "/equipe/acervo/autoridades/sem-uso",
            get(authority_unused::list).post(authority_unused::delete),
        )
        .route(
            "/equipe/acervo/autoridades/ligar",
            get(authority_linking::show).post(authority_linking::confirm),
        )
        .route(
            "/equipe/acervo/autoridades/exportar",
            get(authority_exporting::form),
        )
        .route(
            "/equipe/acervo/autoridades/exportar/arquivo",
            get(authority_exporting::file),
        )
}

/// Making an authority, and its page with its relations (items 105 to 121).
fn pages() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/acervo/autoridades/nova",
            get(authority_page::new_form).post(authority_page::make),
        )
        .route(
            "/equipe/acervo/autoridade/{id}/ficha",
            get(authority_page::agent_page).post(authority_page::describe_agent),
        )
        .route(
            "/equipe/acervo/assunto/{id}/ficha",
            get(authority_page::subject_page).post(authority_page::describe_subject),
        )
        .route(
            "/equipe/acervo/autoridade/{id}/relacoes",
            post(authority_relations::relate_agent),
        )
        .route(
            "/equipe/acervo/assunto/{id}/relacoes",
            post(authority_relations::relate_subject),
        )
}
