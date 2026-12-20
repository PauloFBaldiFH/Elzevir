// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff projection of the same verified source inventory used by the CLI.
use super::{AppState, ImportSession, tokens_match};
use axum::{
    extract::{Form, Path, State},
    http::StatusCode,
    response::Response,
};
use elzevir_app::import::{
    batches::{BatchCommand, BatchError, BatchReply, InspectedMember, SourceReview},
    evidence::keys::roles::{self, Decision as RoleDecision, Issue},
    evidence::{Assessment, Classification, Column, Inventory, keys},
    inspection::{Decision, Report, Request},
    relations::Cardinality,
};
use elzevir_web_templates::{FieldMapping, ImportView, JunctionMapping};
use std::collections::BTreeMap;

fn submission(id: String, form: Vec<(String, String)>) -> Result<BatchCommand, String> {
    let invalid = "invalid inspection form";
    let mut fields = BTreeMap::new();
    for (key, value) in form {
        if fields.insert(key, value).is_some() {
            return Err(invalid.into());
        }
    }
    fields.remove("csrf");
    let revision = fields
        .remove("revision")
        .ok_or(invalid)?
        .parse()
        .map_err(|_| invalid)?;
    let digest = fields.remove("digest").ok_or(invalid)?;
    let reader = fields.remove("reader").ok_or(invalid)?;
    let request = if let Some(binding) = fields.remove("binding") {
        let targets = (1..=fields.len())
            .map(|n| fields.remove(&format!("target-{n}")).ok_or(invalid))
            .collect::<Result<_, _>>()?;
        Request::fields(&reader, binding, targets)?
    } else {
        let plan = fields.remove("plan").filter(|s| !s.is_empty());
        if !fields.is_empty() {
            return Err(invalid.into());
        }
        Request::parse(&reader, plan.as_deref().map(str::as_bytes))?
    };
    Ok(BatchCommand::Inspect(id, revision, digest, request))
}

pub(super) async fn preview(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Vec<(String, String)>>,
) -> Response {
    let csrf = crate::import_sheets::field(&form, "csrf").unwrap_or_default();
    if !session.can_inventory_sources() || !tokens_match(&session.active.csrf, csrf) {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let command = match submission(id, form) {
        Ok(r) => r,
        Err(e) => return session.failure(&state, BatchError::Invalid(e)),
    };
    let reply = session.run(command).await;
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

fn member_name(
    data: &SourceReview<InspectedMember>,
    position: usize,
) -> Result<String, BatchError> {
    data.sources
        .members
        .iter()
        .find(|m| m.position == position)
        .map(|m| m.name.clone())
        .ok_or_else(|| BatchError::Unavailable("missing inspected member".into()))
}

fn view(data: SourceReview<InspectedMember>, t: &super::I18n) -> Result<ImportView, BatchError> {
    let json = serde_json::to_string_pretty(&data)
        .map_err(|_| BatchError::Unavailable("cannot encode inspection".into()))?;
    let member = member_name(&data, data.report.member)?;
    let mapping = mapping_view(&data, t)?;
    let fields = field_view(&data, t)?;
    let mut rows = Vec::new();
    let (counts, headers) = match data.report.inventory {
        Report::Authorities { inventory, .. } => (authority_counts(&inventory, t), Vec::new()),
        Report::Roles { inventory, .. } => (
            junction_rows(&inventory, t, &mut rows)?,
            JUNCTION_HEADERS.to_vec(),
        ),
        Report::Keys { inventory, .. } => {
            (key_rows(&inventory, t, &mut rows), KEY_HEADERS.to_vec())
        }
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
        mapping,
        fields,
        batch: data.batch,
        origin: data.sources.origin,
        member,
        counts,
        headers,
        rows,
        json,
    })
}

fn field_view(
    data: &SourceReview<InspectedMember>,
    t: &super::I18n,
) -> Result<Option<Box<FieldMapping>>, BatchError> {
    use elzevir_app::import::{inspection::fields::Status, sheet, table::Delimiter};
    let Report::Columns {
        delimiter,
        fields: Some(review),
        inventory,
    } = &data.report.inventory
    else {
        return Ok(None);
    };
    let reader = match delimiter {
        Delimiter::Comma => "columns-csv",
        Delimiter::Semicolon => "columns-semicolon",
        Delimiter::Tab => "columns-tsv",
    };
    let status = t.get(match review.status {
        Status::Pending => "import-fields-pending",
        Status::Checked => "import-fields-checked",
        Status::MissingTitle => "import-fields-title",
        Status::Refused => "import-fields-refused",
    });
    let mut counts = vec![
        (t.get("import-fields-valid"), review.valid),
        (t.get("import-fields-invalid"), review.invalid),
        (t.get("import-fields-blank"), review.blank),
        (t.get("import-fields-preserved"), review.preserved_cells),
    ];
    if let Some(n) = review.first_invalid {
        counts.push((t.get("import-fields-first"), n));
    }
    let choices = inventory
        .columns
        .iter()
        .zip(&review.plan.targets)
        .map(|(column, target)| {
            (
                column.position,
                column.candidates.join(", "),
                target.clone(),
            )
        })
        .collect();
    let plan = serde_json::to_string(&review.plan)
        .map_err(|_| BatchError::Unavailable("cannot encode field plan".into()))?;
    Ok(Some(Box::new(FieldMapping {
        status,
        counts,
        choices,
        plan,
        reader,
        revision: data.revision,
        digest: data.report.member_sha256.clone(),
        binding: review.plan.binding_sha256.clone(),
        targets: sheet::description_targets(),
    })))
}

fn mapping_view(
    data: &SourceReview<InspectedMember>,
    t: &super::I18n,
) -> Result<Option<Box<JunctionMapping>>, BatchError> {
    use keys::mapping::Status;
    let Report::Roles {
        mapping: Some(review),
        ..
    } = &data.report.inventory
    else {
        return Ok(None);
    };
    let status = t.get(match review.status {
        Status::Proposed => "import-junction-proposed",
        Status::Compatible => "import-junction-compatible",
        Status::OriginChanged => "import-junction-origin",
        Status::DelimiterChanged => "import-junction-delimiter",
        Status::NoCandidate => "import-junction-none",
        Status::AmbiguousLayout => "import-junction-ambiguous",
        Status::LayoutChanged => "import-junction-layout",
        Status::MappingChanged => "import-junction-changed",
    });
    let plan = review
        .plan
        .as_ref()
        .map(serde_json::to_string_pretty)
        .transpose()
        .map_err(|_| BatchError::Unavailable("cannot encode junction plan".into()))?;
    let members = review
        .members_by_slot
        .iter()
        .map(|&position| member_name(data, position))
        .collect::<Result<_, _>>()?;
    Ok(Some(Box::new(JunctionMapping {
        status,
        plan,
        members,
    })))
}

fn class_label(class: &Classification) -> &'static str {
    match class {
        Classification::Catalog => "import-evidence-catalog",
        Classification::Authorities => "import-evidence-authorities",
        Classification::Mixed => "import-evidence-mixed",
        Classification::Undetermined => "import-evidence-undetermined",
    }
}

const JUNCTION_HEADERS: [&str; 6] = [
    "import-roles-left",
    "import-roles-right",
    "import-roles-witness",
    "import-roles-distinct",
    "import-roles-repeated",
    "import-rel-outcome",
];

fn junction_rows(
    report: &roles::Report,
    t: &super::I18n,
    rows: &mut Vec<Vec<String>>,
) -> Result<Vec<(String, u64)>, BatchError> {
    let mut counts = vec![(t.get("import-roles-total"), report.junctions.len() as u64)];
    for m in &report.members {
        let class = t.get(class_label(&m.records.classification));
        counts.push((format!("{} · {class}", m.member), m.rows));
    }
    let edge = |n: usize| {
        let p = n
            .checked_sub(1)
            .and_then(|i| report.pairs.get(i))
            .ok_or_else(|| BatchError::Unavailable("missing comparison".into()))?;
        Ok::<_, BatchError>(format!(
            "{} → {} · {}",
            positions(&p.child),
            p.parent.member,
            positions(&p.parent)
        ))
    };
    for j in report.junctions.iter().take(50) {
        let [left, right] = j.comparisons;
        let [a, b, c] = j.rows;
        let mut reasons = vec![t.get(match j.assessment {
            RoleDecision::Ambiguous => "import-evidence-ambiguous",
            RoleDecision::Structural => "import-roles-structural",
            RoleDecision::CatalogAuthority => "import-roles-catalog",
        })];
        reasons.extend(j.issues.iter().map(|reason| {
            t.get(match reason {
                Issue::Alternatives => "import-roles-alternatives",
                Issue::SharedColumn => "import-roles-shared",
                Issue::Repeated => "import-roles-repeated",
                Issue::NoBranching => "import-roles-branching",
                Issue::JunctionRecords => "import-roles-junction-records",
                Issue::ParentRecords => "import-roles-parent-records",
            })
        }));
        rows.push(vec![
            edge(left)?,
            edge(right)?,
            format!("{a}, {b}, {c}"),
            j.distinct.to_string(),
            j.repeated.to_string(),
            reasons.join(" · "),
        ]);
    }
    Ok(counts)
}

const KEY_HEADERS: [&str; 9] = [
    "import-keys-child",
    "import-keys-member",
    "import-keys-parent",
    "import-keys-blank",
    "import-keys-matches",
    "import-keys-orphans",
    "import-keys-multiple",
    "import-keys-cardinality",
    "import-rel-outcome",
];

fn key_rows(
    inventory: &keys::Inventory,
    t: &super::I18n,
    rows: &mut Vec<Vec<String>>,
) -> Vec<(String, u64)> {
    let overlaps = inventory
        .pairs
        .iter()
        .filter(|p| p.matched + p.multiple > 0);
    let total = overlaps.clone().count();
    rows.extend(overlaps.take(50).map(|p| key_row(p, t)));
    let mut counts = vec![
        (t.get("import-keys-compared"), inventory.pairs.len() as u64),
        (t.get("import-keys-overlap"), total as u64),
    ];
    if let Some(paths) = &inventory.paths {
        counts.push((t.get("import-composite-paths"), paths.len() as u64));
    }
    if let Some(coverage) = inventory.coverage.as_ref().filter(|c| !c.complete) {
        counts.push((t.get("import-keys-dropped"), coverage.dropped.len() as u64));
    }
    counts
}

fn positions(key: &keys::Column) -> String {
    key.components()
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn key_row(p: &keys::Pair, t: &super::I18n) -> Vec<String> {
    let decision = match p.assessment {
        keys::Assessment::Candidate => "import-keys-candidate",
        keys::Assessment::CandidateWithOrphans => "import-keys-candidate-orphans",
        keys::Assessment::Ambiguous if p.competing => "import-keys-competing",
        keys::Assessment::Ambiguous => "import-evidence-ambiguous",
        keys::Assessment::Incompatible if p.parent.distinct != p.parent.rows => {
            "import-keys-incomplete"
        }
        keys::Assessment::Incompatible => "import-rel-orphan",
        keys::Assessment::Unmapped => "import-evidence-unmapped",
    };
    vec![
        format!("{} · {}", p.child.member, positions(&p.child)),
        p.parent.member.to_string(),
        positions(&p.parent),
        p.child.blank.to_string(),
        p.matched.to_string(),
        p.orphans.to_string(),
        p.multiple.to_string(),
        match p.cardinality {
            Some(Cardinality::ManyToOne) => t.get("import-rel-many"),
            Some(Cardinality::OneToOne) => t.get("import-rel-one"),
            None => String::new(),
        },
        t.get(decision),
    ]
}

fn evidence_counts(inventory: &Inventory, t: &super::I18n) -> Vec<(String, u64)> {
    let records = &inventory.records;
    if records.locations.is_empty() {
        return vec![(t.get("import-evidence-data"), inventory.rows)];
    }
    let class = class_label(&records.classification);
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

const COLUMN_HEADERS: [&str; 11] = [
    "import-columns-header",
    "import-evidence-filled",
    "import-evidence-distinct",
    "import-evidence-zeroes",
    "import-evidence-label",
    "import-evidence-isbn",
    "import-evidence-issn",
    "import-evidence-doi",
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
        c.valid_issns.to_string(),
        c.doi_patterns.to_string(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use keys::{Budget, Coverage, Dropped, Inventory, Nulls, ORPHANS, WEIGHTS};

    fn inventory(dropped: Vec<Dropped>) -> Inventory {
        Inventory {
            version: 3,
            pairs: Vec::new(),
            paths: None,
            coverage: Some(Coverage {
                complete: dropped.is_empty(),
                dropped,
                nulls: Nulls::NeverEqual,
                weights: WEIGHTS,
                orphans: ORPHANS,
            }),
        }
    }

    #[test]
    fn an_incomplete_key_inventory_says_how_many_files_were_left_out() {
        let t = super::super::I18n::english().unwrap();
        let label = t.get("import-keys-dropped");
        let complete = key_rows(&inventory(Vec::new()), &t, &mut Vec::new());
        assert!(complete.iter().all(|(name, _)| *name != label));
        let left_out = Dropped {
            member: 3,
            columns: 32,
            budget: Budget::Pairs,
        };
        let counts = key_rows(&inventory(vec![left_out]), &t, &mut Vec::new());
        assert!(counts.contains(&(label, 1)));
    }
}
