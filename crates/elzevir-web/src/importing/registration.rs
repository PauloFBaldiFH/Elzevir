// SPDX-License-Identifier: GPL-3.0-or-later
//! Aggregate patron review with confirmation bound to the owner's private source set.
use super::{AppState, ImportSession, tokens_match};
use axum::{
    extract::{Form, Path, State},
    http::StatusCode,
    response::Response,
};
use elzevir_app::import::{
    batches::{BatchCommand, BatchError, BatchReply},
    independent::{Class, Review},
};
use elzevir_web_templates::ImportView;
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Request {
    revision: u64,
    csrf: String,
    plan: String,
    confirm: Option<String>,
}

pub(super) async fn register(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Request>,
) -> Response {
    submit(state, session, id, form, Class::Patrons, None).await
}

pub(super) async fn movements(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Request>,
) -> Response {
    if !session.can_inventory_sources() || !tokens_match(&session.active.csrf, &form.csrf) {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let plan = match elzevir_app::import::movements::Plan::parse(form.plan.as_bytes()) {
        Ok(plan) => plan,
        Err(e) => return session.failure(&state, BatchError::Invalid(e)),
    };
    let confirmed = form.confirm.is_some();
    match session
        .run(BatchCommand::Movements(
            id.clone(),
            form.revision,
            Box::new(plan),
            form.confirm,
        ))
        .await
    {
        Ok(BatchReply::Movements(r)) => session.page(
            &state,
            ImportView::Movements {
                pending: !r.pending.is_empty(),
                can_confirm: !confirmed && r.can_confirm(),
                id,
                revision: form.revision,
                plan: form.plan,
                stamp: r.stamp,
                confirmed,
                counts: vec![
                    ("import-movement-open", r.open),
                    ("import-movement-identified", r.identified),
                    ("import-movement-anonymous", r.anonymous),
                    ("import-movement-existing", r.already_imported),
                    ("import-movement-missing-patron", r.pending.patron),
                    ("import-movement-missing-item", r.pending.item),
                    ("import-movement-missing-both", r.pending.both),
                    ("import-movement-same-item", r.pending.same_item),
                ],
            },
            StatusCode::OK,
            None,
            None,
        ),
        Err(e) => session.failure(&state, e),
        Ok(_) => session.failure(
            &state,
            BatchError::Unavailable("unexpected movement reply".into()),
        ),
    }
}

pub(super) async fn authorities(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Request>,
) -> Response {
    submit(state, session, id, form, Class::Authorities, None).await
}

pub(super) async fn submit(
    state: AppState,
    session: ImportSession,
    id: String,
    form: Request,
    class: Class,
    scoped: Option<&str>,
) -> Response {
    if (scoped.is_none() && !session.can_inventory_sources())
        || !session.active.identity.can(class.permission())
        || !tokens_match(&session.active.csrf, &form.csrf)
    {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let plan = match class.parse(form.plan.as_bytes()) {
        Ok(plan) => plan,
        Err(e) => return session.failure(&state, BatchError::Invalid(e)),
    };
    let Ok(settings) = serde_json::to_string(&plan) else {
        return session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        );
    };
    let confirmed = form.confirm.is_some();
    match session
        .run(BatchCommand::Register(
            id.clone(),
            form.revision,
            plan,
            form.confirm,
        ))
        .await
    {
        Ok(BatchReply::Registration(r)) => session.page(
            &state,
            ImportView::Registration {
                authorities: class == Class::Authorities,
                action: scoped.map_or_else(
                    || {
                        format!(
                            "{}/{id}/{}",
                            super::ROOT,
                            if class == Class::Authorities {
                                "autoridades"
                            } else {
                                "leitores"
                            }
                        )
                    },
                    |root| format!("{root}/{id}"),
                ),
                back: format!("{}/{id}", scoped.unwrap_or(super::ROOT)),
                revision: form.revision,
                plan: settings,
                counts: class_counts(&r),
                stamp: r.stamp,
                confirmed,
            },
            StatusCode::OK,
            None,
            None,
        ),
        Err(error) => session.failure(&state, error),
        Ok(_) => session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
    }
}

#[derive(Deserialize)]
pub(super) struct CombinedRequest {
    csrf: String,
    revision: u64,
    #[serde(default)]
    patron_plan: String,
    #[serde(default)]
    authority_plan: String,
    catalog_sha256: Option<String>,
    #[serde(default)]
    catalog_copy: String,
    confirm: Option<String>,
}

pub(super) async fn both(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<CombinedRequest>,
) -> Response {
    use elzevir_app::import::{authority, patron};
    if !session.can_inventory_sources() || !tokens_match(&session.active.csrf, &form.csrf) {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let patrons = (!form.patron_plan.trim().is_empty())
        .then(|| patron::Plan::parse(form.patron_plan.as_bytes()))
        .transpose();
    let authorities = (!form.authority_plan.trim().is_empty())
        .then(|| authority::Plan::parse(form.authority_plan.as_bytes()))
        .transpose();
    let catalog = elzevir_app::import::independent::CatalogMember::select(
        form.catalog_sha256.clone().filter(|s| !s.is_empty()),
        (!form.catalog_copy.trim().is_empty()).then_some(form.catalog_copy.as_bytes()),
    );
    let (patrons, authorities, catalog) = match (patrons, authorities, catalog) {
        (Ok(p), Ok(a), Ok(c)) => (p, a, c),
        (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => {
            return session.failure(&state, BatchError::Invalid(e));
        }
    };
    let confirmed = form.confirm.is_some();
    match session
        .run(BatchCommand::RegisterBoth(
            id.clone(),
            form.revision,
            Box::new(elzevir_app::import::independent::RegistrationPlans {
                patrons,
                authorities,
                catalog,
            }),
            form.confirm,
        ))
        .await
    {
        Ok(BatchReply::Registrations(r)) => {
            let progress = r.catalog.as_ref().and_then(|c| c.page);
            let counts = registration_counts(&r, progress);
            session.page(
                &state,
                ImportView::Combined {
                    id,
                    revision: form.revision,
                    patron_plan: form.patron_plan,
                    authority_plan: form.authority_plan,
                    catalog_sha256: form.catalog_sha256.unwrap_or_default(),
                    catalog_copy: form.catalog_copy,
                    stamp: r.stamp,
                    next_page: confirmed && progress.is_some_and(|p| p.end < p.total),
                    confirmed: confirmed || progress.is_some_and(|p| p.committed == p.total),
                    counts,
                },
                StatusCode::OK,
                None,
                None,
            )
        }
        Err(e) => session.failure(&state, e),
        Ok(_) => session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
    }
}

fn class_counts(r: &Review) -> Vec<(&'static str, usize)> {
    if let Some(a) = &r.reconciliation {
        let mut counts = vec![
            ("import-authority-create", r.create),
            ("import-authority-unchanged", r.unchanged),
            ("import-authority-linked", r.linked),
            (
                "import-authority-linked-contributions",
                a.linked_contributions,
            ),
            ("import-authority-linked-subjects", a.linked_subjects),
            (
                "import-authority-pending-contributions",
                a.pending_contributions,
            ),
            ("import-authority-pending-subjects", a.pending_subjects),
            ("import-authority-unprojected", r.unprojected_fields),
        ];
        if let Some(local) = a.local_references {
            counts.extend([
                ("import-authority-local-linked", local.linked),
                ("import-authority-local-already", local.already_linked),
                ("import-authority-local-missing", local.missing),
            ]);
        }
        counts
    } else {
        vec![
            ("import-patron-create", r.create),
            ("import-patron-unchanged", r.unchanged),
        ]
    }
}

fn registration_counts(
    r: &elzevir_app::import::independent::CombinedReview,
    progress: Option<elzevir_app::import::joint_catalog::Page>,
) -> Vec<(&'static str, usize)> {
    r.patrons
        .iter()
        .chain(&r.authorities)
        .flat_map(class_counts)
        .chain(progress.into_iter().flat_map(|p| {
            [
                ("import-page-committed", p.committed),
                ("import-page-end", p.end),
                ("import-page-total", p.total),
            ]
        }))
        .chain(
            progress
                .and_then(|p| p.source_without_barcode)
                .map(|count| ("import-source-without-barcode", count)),
        )
        .chain(r.catalog.iter().flat_map(|c| {
            [
                ("import-joint-create", c.create),
                ("import-joint-existing", c.previously_imported),
                ("import-joint-items", c.items),
                ("import-joint-without-barcode", c.without_barcode),
                ("import-joint-pending", c.pending_headings),
                ("import-joint-shared-controls", c.shared_control_numbers),
            ]
        }))
        .collect()
}
