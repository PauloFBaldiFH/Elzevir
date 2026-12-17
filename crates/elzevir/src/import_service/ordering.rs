// SPDX-License-Identifier: GPL-3.0-or-later
//! The records of a reviewed MARC batch, read for ordering
//! (docs/specs/acquisitions/orders.md, item 15): the same preparation and checks as
//! confirming the batch, without storing anything.

use std::collections::BTreeMap;
use std::io::BufReader;
use std::path::Path;

use elzevir_app::import::batches::{BatchError, BatchState as State, OrderBatch, OrderPick};
use elzevir_app::import::ordering::{OrderTarget, order_sources};
use elzevir_app::koha_types::TypeTranslationSource;

use super::{LiveStore, Prepared, PreparedInput, options, prepare};
use crate::import_batches::{Batch, Batches};

/// Reads the records `pick` names from `batch`, which must be a MARC batch reviewed at
/// the catalog's present state, as confirming it requires.
pub(super) fn order(
    data_dir: &Path,
    live: LiveStore<'_>,
    batches: &Batches,
    batch: &Batch,
    pick: &OrderPick,
) -> Result<OrderBatch, BatchError> {
    if batch.is_source_set() || batch.is_table() || batch.archive.is_some() {
        return Err(BatchError::Conflict(
            "only a staged MARC file can be ordered".into(),
        ));
    }
    if batch.state != State::Ready {
        return Err(BatchError::Conflict(format!(
            "batch is {:?}; review it before ordering",
            batch.state
        )));
    }
    let Prepared {
        input,
        mut preview,
        stamp,
    } = prepare(data_dir, live, batches, batch, None)?;
    if batch.preview_sha256.as_deref() != Some(stamp.as_str()) {
        return Err(BatchError::Conflict(
            "preview identity changed; review the batch again".into(),
        ));
    }
    if !preview.report.issues.is_empty() {
        return Err(BatchError::Conflict(
            "catalog validation changed; review the batch again".into(),
        ));
    }
    let PreparedInput::Marc(file) = input else {
        return Err(BatchError::Conflict(
            "only a staged MARC file can be ordered".into(),
        ));
    };
    let mut options = options(batch);
    options.originals = std::mem::take(&mut preview.rendered.originals);
    options.reviewed = preview
        .report
        .scopes
        .iter()
        .map(|(_, scope)| scope.clone())
        .collect();
    if let Some((imports, _)) = live {
        options.translations = imports
            .store
            .type_translations()
            .map_err(|error| BatchError::Unavailable(error.to_string()))?;
    }
    let mut found = BTreeMap::new();
    for (index, instance) in preview.report.matches {
        found.entry(index).or_insert(instance);
    }
    let (read, sources) = order_sources(BufReader::new(file), &options, |index| pick.wants(index))
        .map_err(|error| BatchError::Invalid(error.to_string()))?;
    let matching = batch.recipe.matching;
    let sources = sources
        .into_iter()
        .map(|source| {
            let target = OrderTarget::of(matching.as_ref(), found.get(&source.index).copied());
            (source, target)
        })
        .collect();
    Ok(OrderBatch {
        batch: batch.summary(),
        read,
        sources,
    })
}

#[cfg(test)]
mod tests {
    use elzevir_app::import::batches::{BatchCommand, BatchReply};
    use elzevir_app::import::ordering::OrderTarget;
    use elzevir_marc::{Field, Record, Subfield, Tag};

    use super::*;

    fn file(titles: &[&str]) -> Vec<u8> {
        let mut out = Vec::new();
        for title in titles {
            let record = Record {
                leader: *b"00000nam a2200000 a 4500",
                fields: vec![Field::Data {
                    tag: Tag::new(*b"245"),
                    indicators: *b"00",
                    subfields: vec![Subfield {
                        code: b'a',
                        value: title.as_bytes().to_vec(),
                    }],
                }],
            };
            record.write_iso2709(&mut out).unwrap();
        }
        out
    }

    fn run(data: &Path, command: BatchCommand) -> Result<BatchReply, BatchError> {
        crate::import_service::execute(data, 1, None, false, command)
    }

    #[test]
    fn a_reviewed_marc_batch_is_read_for_ordering() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let input = file(&["Primeiro livro", "Segundo livro", "Terceiro livro"]);
        let staged = run(
            data,
            BatchCommand::Stage(Box::new(std::io::Cursor::new(input)), None),
        );
        let Ok(BatchReply::Batch(view)) = staged else {
            panic!("staged");
        };
        let (id, revision) = (view.batch.id.clone(), view.batch.revision);
        let early = run(
            data,
            BatchCommand::Order(id.clone(), revision, OrderPick::Each([0].into())),
        );
        assert!(matches!(early, Err(BatchError::Conflict(_))));
        run(
            data,
            BatchCommand::Preview(id.clone(), Some(revision), None),
        )
        .unwrap();
        let pick = OrderPick::Page { from: 1, count: 5 };
        let Ok(BatchReply::Order(order)) = run(data, BatchCommand::Order(id, revision, pick))
        else {
            panic!("read for ordering");
        };
        assert_eq!(order.read, 3);
        let titles: Vec<(u64, &str, OrderTarget)> = order
            .sources
            .iter()
            .map(|(source, target)| {
                let read = source.read.as_ref().unwrap();
                (source.index, read.record.work_title.as_str(), *target)
            })
            .collect();
        assert_eq!(
            titles,
            [
                (1, "Segundo livro", OrderTarget::New),
                (2, "Terceiro livro", OrderTarget::New)
            ]
        );
    }
}
