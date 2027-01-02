// SPDX-License-Identifier: GPL-3.0-or-later
//! The servers of the vendors with their secrets, which are in private files of the data
//! folder and nowhere else (docs/specs/acquisitions/edifact.md, items 91 to 98).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use elzevir::ai_key::{KeyFile, Secrets, StagedKey};
use elzevir_app::edi::{
    Edi as _, EdiCommand, EdiConnectionId, EdiError, EdiOutput, EdiServer, EdiServers,
    ServerDetails, ServerSecret, ServerTrouble,
};
use elzevir_app::staff::StaffId;
use elzevir_store::ElzevirStore;
use jiff::Timestamp;
use tokio::runtime::Handle;

use crate::vendor_files::{Entrance, Visit};

/// The servers of the store, with the files of their secrets. Every change of the running
/// program goes through the one of the pages; that of a round only reads.
pub(crate) struct Servers {
    store: Arc<ElzevirStore>,
    /// The data folder, where the secrets are.
    folder: PathBuf,
    /// Held through a change, so that no other erases a file before the store names it.
    changing: Mutex<()>,
}

impl Servers {
    pub(crate) fn new(store: Arc<ElzevirStore>, folder: PathBuf) -> Self {
        Self {
            store,
            folder,
            changing: Mutex::default(),
        }
    }

    /// The same, once what a stop halfway left behind is erased; if it cannot be, it is at the
    /// next change. For the one that the pages change servers by.
    pub(crate) fn swept(self) -> Self {
        self.sweep().unwrap_or_default();
        self
    }

    /// Erases the secrets no server has any more.
    fn sweep(&self) -> Result<(), EdiError> {
        let kept = self.store.edi_secret_files()?;
        let kept: Vec<&str> = kept.iter().map(String::as_str).collect();
        KeyFile::keep_only(&self.folder, Secrets::VendorServers, &kept)
            .map_err(|error| EdiError::Unavailable(error.to_string()))
    }

    fn kept(&self, server: &EdiServer) -> Option<ServerSecret> {
        let name = server.secret.as_deref()?;
        // A file that cannot be read is a secret to type again.
        let kept = KeyFile::own(&self.folder, Secrets::VendorServers, name)
            .read()
            .ok()??;
        ServerSecret::new(
            server.details.by,
            kept.for_address(&server.details.secret_address())?,
        )
    }

    /// Writes `secret` in a file of its own, for the server and the user of `details`.
    fn write(
        &self,
        details: &ServerDetails,
        secret: &ServerSecret,
    ) -> Result<(String, KeyFile), EdiError> {
        let address = details.checked()?.secret_address();
        let failed = |error: elzevir::ai_key::KeyError| EdiError::Unavailable(error.to_string());
        let name = KeyFile::draw(&self.folder, Secrets::VendorServers).map_err(failed)?;
        let file = KeyFile::own(&self.folder, Secrets::VendorServers, &name);
        file.stage(&address, secret.expose(), Timestamp::now())
            .and_then(StagedKey::publish)
            .map_err(failed)?;
        Ok((name, file))
    }

    /// Goes in at `server`. Waits for the network, so it is not for a thread of the runtime.
    pub(crate) fn visit(
        &self,
        runtime: &Handle,
        server: &EdiServer,
    ) -> Result<Visit, ServerTrouble> {
        let entrance = Entrance {
            details: server.details.clone(),
            secret: self.kept(server).ok_or(ServerTrouble::NoSecret)?,
            host_key: server.host_key.clone(),
        };
        Visit::open(runtime, &entrance)
    }
}

impl EdiServers for Servers {
    /// A server whose secret is not in the folder any more, as after a backup is restored,
    /// needs it again.
    fn server(&self, connection: EdiConnectionId) -> Result<Option<EdiServer>, EdiError> {
        let mut server = self.store.edi_server(connection)?;
        if let Some(server) = &mut server
            && self.kept(server).is_none()
        {
            server.secret = None;
        }
        Ok(server)
    }

    fn change_server(
        &self,
        actor: StaffId,
        mut command: EdiCommand,
        typed: Option<&ServerSecret>,
    ) -> Result<EdiOutput, EdiError> {
        let _changing = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut written = None;
        if let EdiCommand::SetServer {
            details, secret, ..
        } = &mut command
            && let Some(typed) = typed
        {
            let (name, file) = self.write(details, typed)?;
            *secret = Some(name);
            written = Some(file);
        }
        let output = self.store.change_edi(actor, command);
        match (&output, written) {
            // Were one to stay, the next change or start erases it.
            (Err(_), Some(file)) => file.remove().unwrap_or_default(),
            (Err(_), None) => {}
            (Ok(_), _) => self.sweep().unwrap_or_default(),
        }
        output
    }

    fn try_server(&self, server: &EdiServer) -> Result<usize, ServerTrouble> {
        self.visit(&Handle::current(), server)?.look()
    }
}
