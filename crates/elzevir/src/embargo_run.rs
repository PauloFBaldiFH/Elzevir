// SPDX-License-Identifier: GPL-3.0-or-later
//! Ends the embargoes that are over (docs/specs/repository/academic-output.md, items 4 and 5):
//! each deposit is published when it can be. Until then nothing of it reaches the public, so a
//! run that fails only delays it.

use std::path::Path;
use std::sync::Arc;

use elzevir_app::repository as r;
use elzevir_app::tasks::TaskEnd;
use elzevir_store::ElzevirStore;
use elzevir_store::repository::MetadataStore;
use jiff::Zoned;

/// How many embargoes ended with the deposit public, and how many without it.
fn end_all(store: Arc<ElzevirStore>, data_dir: &Path, at: &Zoned) -> r::Result<(u64, u64)> {
    let metadata = MetadataStore::shared(store);
    let over = metadata.embargoes_over(at.date())?;
    if over.is_empty() {
        return Ok((0, 0));
    }
    let unavailable = |_| r::RepositoryError::Unavailable;
    let scope = cap_std::fs::Dir::open_ambient_dir(data_dir, cap_std::ambient_authority())
        .map_err(unavailable)?;
    let sound = |object| {
        let file = crate::repository_fs::object_source(&scope, object).ok()?;
        crate::repository_fs::verify_bytes(file, object).ok()
    };
    let by = (
        crate::repository_cli::offline_actor()?,
        at.timestamp().as_second(),
    );
    let (mut published, mut left) = (0, 0);
    for deposit in over {
        match r::end_embargo(&metadata, sound, by, deposit, at.date()) {
            Ok(true) => published += 1,
            // Still a draft, for the staff to look at, or changed meanwhile.
            Ok(false) | Err(_) => left += 1,
        }
    }
    Ok((published, left))
}

/// Ends every embargo whose last day is before today.
pub(crate) async fn run(store: &Arc<ElzevirStore>, data_dir: &Path, at: &Zoned) -> TaskEnd {
    let (store, data_dir, at) = (Arc::clone(store), data_dir.to_owned(), at.clone());
    match tokio::task::spawn_blocking(move || end_all(store, &data_dir, &at)).await {
        Ok(Ok((published, left))) => TaskEnd::done(published).leaving(left),
        Ok(Err(_)) | Err(_) => TaskEnd::FAILED,
    }
}
