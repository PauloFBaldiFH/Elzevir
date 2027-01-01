// SPDX-License-Identifier: GPL-3.0-or-later
//! The providers of the institution's sign-in with their secrets, which are in private files
//! of the data folder and nowhere else
//! (docs/specs/operations/institutional-login.md, item 6).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use elzevir::ai_key::{KeyFile, Secrets, StagedKey};
use elzevir_app::sign_in_providers::{
    ClientSecret, ProviderCommand, ProviderEntry, ProviderError, ProviderOutput, SecretState,
    SignInProvider, SignInProviders,
};
use elzevir_app::staff::StaffId;
use jiff::Timestamp;

/// The register of the store, with the files of its secrets. Every change of the running
/// program goes through here.
pub(crate) struct Directory {
    store: Arc<dyn SignInProviders>,
    /// The data folder, where the secrets are.
    folder: PathBuf,
    /// Held through a change, so that no other erases a file before the register names it.
    changing: Mutex<()>,
}

/// The name of the file with the secret of `entry`, when one is kept.
fn secret_file(entry: &ProviderEntry) -> Option<&str> {
    match &entry.secret {
        SecretState::Kept(name) => Some(name),
        SecretState::Needed => None,
    }
}

impl Directory {
    pub(crate) fn new(store: Arc<dyn SignInProviders>, folder: PathBuf) -> Self {
        let directory = Self {
            store,
            folder,
            changing: Mutex::default(),
        };
        // What a stop halfway left behind goes now; if it cannot, at the next change.
        directory.sweep().unwrap_or_default();
        directory
    }

    /// Erases the secrets no provider has any more.
    fn sweep(&self) -> Result<(), ProviderError> {
        let providers = self.store.providers()?;
        let kept: Vec<&str> = providers
            .iter()
            .filter_map(|provider| secret_file(&provider.entry))
            .collect();
        KeyFile::keep_only(&self.folder, Secrets::SignInSecrets, &kept)
            .map_err(|_| ProviderError::Unavailable)
    }

    fn kept(&self, entry: &ProviderEntry) -> Option<ClientSecret> {
        // A file that cannot be read is a secret to type again.
        let kept = KeyFile::own(&self.folder, Secrets::SignInSecrets, secret_file(entry)?)
            .read()
            .ok()??;
        ClientSecret::new(kept.for_address(&entry.secret_address())?)
    }

    /// Writes `secret` in a file of its own, for the address and the client of `entry`, which
    /// then names it.
    fn write(
        &self,
        entry: &mut ProviderEntry,
        secret: &ClientSecret,
    ) -> Result<KeyFile, ProviderError> {
        *entry = entry.clone().checked().map_err(|problem| {
            ProviderError::Refused(elzevir_app::sign_in_providers::ProviderRefusal::from(
                problem,
            ))
        })?;
        let name = KeyFile::draw(&self.folder, Secrets::SignInSecrets)
            .map_err(|_| ProviderError::Unavailable)?;
        let file = KeyFile::own(&self.folder, Secrets::SignInSecrets, &name);
        file.stage(&entry.secret_address(), secret.expose(), Timestamp::now())
            .and_then(StagedKey::publish)
            .map_err(|_| ProviderError::Unavailable)?;
        entry.secret = SecretState::Kept(name);
        Ok(file)
    }
}

impl SignInProviders for Directory {
    /// A provider whose secret is not in the folder any more, as after a backup is restored,
    /// needs it again.
    fn providers(&self) -> Result<Vec<SignInProvider>, ProviderError> {
        let mut providers = self.store.providers()?;
        for SignInProvider { entry, .. } in &mut providers {
            if self.kept(entry).is_none() {
                entry.secret = SecretState::Needed;
            }
        }
        Ok(providers)
    }

    fn change_provider(
        &self,
        staff: Option<StaffId>,
        mut command: ProviderCommand,
        secret: Option<&ClientSecret>,
    ) -> Result<ProviderOutput, ProviderError> {
        let _changing = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let written = match (&mut command, secret) {
            (ProviderCommand::Add(entry) | ProviderCommand::Edit { entry, .. }, Some(secret)) => {
                Some(self.write(entry, secret)?)
            }
            _ => None,
        };
        let output = self.store.change_provider(staff, command, None);
        match (&output, written) {
            // Were one to stay, the next change or start erases it.
            (Err(_), Some(file)) => file.remove().unwrap_or_default(),
            (Err(_), None) => {}
            (Ok(_), _) => self.sweep().unwrap_or_default(),
        }
        output
    }

    fn secret(&self, provider: &SignInProvider) -> Option<ClientSecret> {
        self.kept(&provider.entry)
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
    use elzevir_app::staff::Permission;
    use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

    use super::*;

    fn entry(name: &str, client: &str) -> ProviderEntry {
        ProviderEntry {
            name: name.to_owned(),
            issuer: "https://login.example.edu".to_owned(),
            client_id: client.to_owned(),
            domains: Vec::new(),
            own_network: false,
            secret: SecretState::Needed,
        }
    }

    /// The account that may register a provider.
    fn keeper(store: &ElzevirStore) -> StaffId {
        let create = WriteCommand::Staff(StaffCommand::Create {
            login: "keeper".to_owned(),
            password_hash: "not a hash".to_owned(),
            permissions: [
                Permission::StaffInterface,
                Permission::StaffAccounts,
                Permission::System,
            ]
            .into_iter()
            .collect(),
        });
        match store.submit(create).unwrap().wait().unwrap() {
            WriteOutput::StaffCreated(id) => id,
            other => panic!("expected an account, got {other:?}"),
        }
    }

    #[test]
    fn a_secret_lives_in_its_file_and_goes_with_its_provider() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store =
            Arc::new(ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap());
        let keeper = Some(keeper(&store));
        let open = || Directory::new(Arc::clone(&store) as _, dir.path().to_owned());
        let directory = open();
        let files =
            || std::fs::read_dir(dir.path().join("sign-in-secrets")).map_or(0, Iterator::count);
        let secret = ClientSecret::new("fictional-secret-1").unwrap();
        let add = |entry| ProviderCommand::Add(Box::new(entry));
        directory
            .change_provider(keeper, add(entry("One", "a")), Some(&secret))
            .unwrap();
        directory
            .change_provider(keeper, add(entry("Two", "b")), None)
            .unwrap();
        // A refused one leaves no file.
        directory
            .change_provider(keeper, add(entry("One", "c")), Some(&secret))
            .unwrap_err();
        assert_eq!(files(), 1);

        let [one, two] = <[SignInProvider; 2]>::try_from(directory.providers().unwrap())
            .ok()
            .unwrap();
        assert_eq!(directory.secret(&one).unwrap(), secret);
        assert!(directory.secret(&two).is_none());
        // Of another client, it is not given.
        let mut other = one.clone();
        other.entry.client_id = "d".to_owned();
        assert!(directory.secret(&other).is_none());

        // Another secret takes the place of the first, whose file goes.
        let newer = ClientSecret::new("fictional-secret-2").unwrap();
        let edit = ProviderCommand::Edit {
            id: one.id,
            row_version: one.row_version,
            entry: Box::new(one.entry.clone()),
        };
        directory
            .change_provider(keeper, edit, Some(&newer))
            .unwrap();
        assert_eq!(files(), 1);
        let one = directory.providers().unwrap().remove(0);
        assert_eq!(directory.secret(&one).unwrap(), newer);

        // As after a backup is restored: the folder is not there.
        std::fs::remove_dir_all(dir.path().join("sign-in-secrets")).unwrap();
        let again = open();
        assert_eq!(
            again.providers().unwrap()[0].entry.secret,
            SecretState::Needed
        );
        let remove = ProviderCommand::Remove {
            id: one.id,
            row_version: one.row_version,
        };
        again.change_provider(keeper, remove, None).unwrap();
        assert_eq!(again.providers().unwrap().len(), 1);
    }
}
