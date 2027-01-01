// SPDX-License-Identifier: GPL-3.0-or-later
//! The digital files of a test library: the real metadata, over a storage that keeps no
//! bytes and answers for every object, so that any desk over the same store sees the same
//! files.

use std::io::Read;
use std::sync::Arc;

use elzevir_app::repository::{
    Clock, DepositId, DeskEdit, DeskInstance, DeskView, Download, InstalledObject, InstanceId,
    Integrity, ObjectHash, ObjectInfo, ObjectStore, Operator, Playing, Repository, RepositoryDesk,
    RepositoryError, Result, Seekable, Upload, UploadReceipt, VersionRef,
};
use elzevir_store::ElzevirStore;
use elzevir_store::repository::MetadataStore;
use sha2::{Digest as _, Sha256};

struct Fixed;

impl Clock for Fixed {
    fn now(&self) -> i64 {
        1_800_000_000
    }
}

struct NoBytes;
struct Installed(ObjectInfo);

impl InstalledObject for Installed {
    fn info(&self) -> ObjectInfo {
        self.0
    }
}

impl ObjectStore for NoBytes {
    type Installed = Installed;

    fn install(&self, source: &mut dyn Read, _: Option<ObjectHash>, _: i64) -> Result<Installed> {
        let mut bytes = Vec::new();
        source
            .read_to_end(&mut bytes)
            .map_err(|_| RepositoryError::Unavailable)?;
        Ok(Installed(ObjectInfo {
            hash: ObjectHash(Sha256::digest(&bytes).into()),
            bytes: bytes.len() as u64,
        }))
    }

    fn integrity(&self, _: ObjectInfo) -> Integrity {
        Integrity::Ok
    }

    fn open(&self, _: ObjectInfo) -> Result<Box<dyn Read + Send>> {
        Ok(Box::new(std::io::empty()))
    }

    fn open_to_play(&self, _: ObjectInfo) -> Result<Box<dyn Seekable>> {
        Ok(Box::new(std::io::empty()))
    }
}

struct Desk(Repository<MetadataStore, NoBytes, Fixed>);

impl RepositoryDesk for Desk {
    fn find(&self, _: Operator, instance: InstanceId) -> Result<DeskInstance> {
        self.0.metadata.staff_deposit(instance)
    }

    fn draft(&self, actor: Operator, id: DepositId, instance: InstanceId) -> Result<()> {
        self.0.create_draft(actor, id, instance)
    }

    fn view(&self, _: Operator, id: DepositId, filter: &str) -> Result<DeskView> {
        self.0.metadata.desk_view(id, filter)
    }

    fn change(&self, actor: Operator, id: DepositId, edit: DeskEdit) -> Result<()> {
        match edit {
            DeskEdit::File(file) => self.0.add_file(actor, id, file),
            DeskEdit::Publish => self.0.publish(actor, id),
            DeskEdit::Withdraw => self.0.withdraw(actor, id),
            _ => Err(RepositoryError::Unavailable),
        }
    }

    fn upload(
        &self,
        actor: Operator,
        upload: Upload,
        bytes: &mut dyn Read,
    ) -> Result<UploadReceipt> {
        self.0.upload(actor, upload, bytes, None)
    }

    fn download(&self, _: Operator, _: VersionRef) -> Result<Download> {
        Err(RepositoryError::ObjectUnavailable)
    }

    fn play(&self, actor: Operator, version: VersionRef, starts: bool) -> Result<Playing> {
        self.0.play(actor, version, starts)
    }
}

/// The repository over `store`.
pub(crate) fn files_desk(store: &Arc<ElzevirStore>) -> Arc<dyn RepositoryDesk> {
    Arc::new(Desk(Repository {
        metadata: MetadataStore::shared(Arc::clone(store)),
        objects: NoBytes,
        clock: Fixed,
    }))
}
