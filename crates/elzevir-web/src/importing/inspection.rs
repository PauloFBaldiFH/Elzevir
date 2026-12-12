// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff projection of the same verified member inventory used by the CLI.
use super::{AppState, ImportSession, tokens_match};
use axum::{
    extract::{Form, Path, State},
    http::StatusCode,
    response::Response,
};
use elzevir_app::import::{
    batches::{BatchCommand, BatchError, BatchReply, InspectedMember, SourceReview},
    evidence::{Assessment, Classification, Column, Inventory},
    inspection::{Decision, Reader, Report},
};
use elzevir_web_templates::ImportView;
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Review {
    csrf: String,
    revision: u64,
    digest: String,
    reader: String,
}

pub(super) async fn preview(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Review>,
) -> Response {
    if !session.can_inventory_sources() || !tokens_match(&session.active.csrf, &form.csrf) {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let reader = match Reader::parse(&form.reader) {
        Ok(r) => r,
        Err(e) => return session.failure(&state, BatchError::Invalid(e)),
    };
    let reply = session
        .run(BatchCommand::Inspect(
            id,
            form.revision,
            form.digest,
            reader,
        ))
        .await;
    let data = match reply {
        Ok(BatchReply::Inspection(data)) => data,
        Err(e) => return session.failure(&state, e),
        Ok(_) => {
            return session.error(
                &state,
                StatusCode::SERVICE_UNAVAILABLE,
                "import-unavailable",
                None,
            );
        }
    };
    match view(*data, session.translations(&state)) {
        Ok(view) => session.page(&state, view, StatusCode::OK, None, None),
        Err(error) => session.failure(&state, error),
    }
}

fn view(data: SourceReview<InspectedMember>, t: &super::I18n) -> Result<ImportView, BatchError> {
    let json = serde_json::to_string_pretty(&data)
        .map_err(|_| BatchError::Unavailable("cannot encode inspection".into()))?;
    let member = data
        .sources
        .members
        .iter()
        .find(|m| m.position == data.report.member)
        .ok_or_else(|| BatchError::Unavailable("missing inspected member".into()))?;
    let mut rows = Vec::new();
    let (counts, headers) = match data.report.inventory {
        Report::Authorities { inventory, .. } => (authority_counts(&inventory, t), Vec::new()),
        Report::Columns { inventory, .. } => {
            rows.extend(inventory.columns.iter().take(50).map(|c| column_row(c, t)));
            (evidence_counts(&inventory, t), COLUMN_HEADERS.to_vec())
        }
        Report::SqlValues { tables } => {
            let mut counts = Vec::new();
            for (name, table) in tables {
                for layout in table.layouts.into_iter().take(50 - rows.len()) {
                    rows.push(vec![
                        name.clone(),
                        layout.first_tuple.to_string(),
                        layout
                            .columns
                            .map_or_else(|| layout.width.to_string(), |c| c.join(", ")),
                        layout.rows.to_string(),
                        layout.nulls.to_string(),
                        layout.empty_text.to_string(),
                        layout.pending_expressions.to_string(),
                    ]);
                }
                counts.push((name, table.rows));
            }
            (
                counts,
                vec![
                    "import-pg-table",
                    "import-inspect-offset",
                    "import-inspect-columns",
                    "import-pg-rows",
                    "import-pg-nulls",
                    "import-pg-empty",
                    "import-inspect-pending",
                ],
            )
        }
        Report::MarcXmlReport(r) => {
            for row in r.page {
                let key = match row.decision {
                    Decision::Proposed => "import-inspect-proposed",
                    Decision::IdentityConflict => "import-inspect-conflict",
                    Decision::DuplicateBarcode => "import-inspect-duplicate",
                    Decision::ReviewBlock => "import-inspect-review",
                    Decision::EmbeddedItems => "import-inspect-embedded",
                };
                rows.push(vec![
                    row.line.to_string(),
                    row.start.to_string(),
                    row.xml_start.to_string(),
                    row.suffix_start.to_string(),
                    row.end.to_string(),
                    t.get(key),
                ]);
            }
            (
                vec![
                    (t.get("import-inspect-records"), r.records),
                    (t.get("import-inspect-proposals"), r.proposals),
                    (t.get("import-inspect-internal"), r.internal_952),
                ],
                vec![
                    "import-inspect-line",
                    "import-inspect-prefix",
                    "import-inspect-xml-start",
                    "import-inspect-suffix",
                    "import-inspect-end",
                    "import-rel-outcome",
                ],
            )
        }
    };
    let headers = headers.into_iter().map(|key| t.get(key)).collect();
    Ok(ImportView::Inspection {
        batch: data.batch,
        origin: data.sources.origin,
        member: member.name.clone(),
        counts,
        headers,
        rows,
        json,
    })
}

fn evidence_counts(inventory: &Inventory, t: &super::I18n) -> Vec<(String, u64)> {
    let records = &inventory.records;
    if records.locations.is_empty() {
        return vec![(t.get("import-evidence-data"), inventory.rows)];
    }
    let class = match records.classification {
        Classification::Catalog => "import-evidence-catalog",
        Classification::Authorities => "import-evidence-authorities",
        Classification::Mixed => "import-evidence-mixed",
        Classification::Undetermined => "import-evidence-undetermined",
    };
    let rows = &records.rows;
    [
        (class, inventory.rows),
        ("import-evidence-only-catalog", rows.catalog),
        ("import-evidence-only-authorities", rows.authorities),
        ("import-evidence-both", rows.both),
        ("import-evidence-neither", rows.neither),
        ("import-evidence-unresolved", rows.unresolved),
    ]
    .into_iter()
    .map(|(key, count)| (t.get(key), count))
    .collect()
}

const COLUMN_HEADERS: [&str; 9] = [
    "import-columns-header",
    "import-evidence-filled",
    "import-evidence-distinct",
    "import-evidence-zeroes",
    "import-evidence-label",
    "import-evidence-isbn",
    "import-evidence-targets",
    "import-evidence-records",
    "import-rel-outcome",
];

fn column_row(c: &Column, t: &super::I18n) -> Vec<String> {
    let e = &c.embedded;
    let key = match c.assessment {
        Assessment::Likely => "import-evidence-likely",
        Assessment::Ambiguous if c.competing => "import-evidence-competing",
        Assessment::Ambiguous => "import-evidence-ambiguous",
        Assessment::Incompatible => "import-evidence-incompatible",
        Assessment::Unmapped if !e.is_empty() => "import-evidence-review-records",
        Assessment::Unmapped => "import-evidence-unmapped",
    };
    vec![
        c.position.to_string(),
        c.filled.to_string(),
        c.distinct
            .map_or_else(|| t.get("import-evidence-capped"), |n| n.to_string()),
        c.leading_zeroes.to_string(),
        c.header_target.clone().unwrap_or_default(),
        c.valid_isbns.to_string(),
        c.candidates.join(", "),
        if e.is_empty() {
            String::new()
        } else {
            t.get_numbers(
                "import-evidence-summary",
                &[
                    ("catalog", e.catalog),
                    ("authorities", e.authorities),
                    ("invalid", e.invalid),
                    ("unresolved", e.unresolved),
                ],
            )
        },
        t.get(key),
    ]
}

fn authority_counts(
    r: &elzevir_app::import::authority::Inventory,
    t: &super::I18n,
) -> Vec<(String, u64)> {
    [
        ("import-authority-records", r.records),
        ("import-authority-unqualified", r.unqualified),
        ("import-authority-conflicts", r.conflicting_records),
        ("import-authority-variants", r.variants),
        ("import-authority-resolved", r.resolved),
        ("import-authority-pending", r.pending),
        ("import-authority-unprojected", r.unprojected_fields),
    ]
    .into_iter()
    .map(|(key, n)| (t.get(key), n as u64))
    .collect()
}
