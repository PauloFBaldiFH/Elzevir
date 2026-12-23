// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of servers as the running program uses it
//! (docs/specs/catalog/copy-cataloging.md, section 1): kept in memory, so a page never
//! waits on the database for it, and read again after each change, so a search asks the
//! new list without a restart.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, PoisonError, RwLock};

use elzevir_app::source_servers::{
    MAX_ASKED, ServerCommand, ServerEntry, ServerError, ServerId, ServerOutput, ServerRecords,
    SourceServer, SourceServers, asked_by,
};
use elzevir_app::staff::StaffId;
use elzevir_sources::DraftServer;

/// The library's list, over the store that keeps it. Every change of the running program
/// goes through here; no other process changes the database meanwhile.
pub(crate) struct Directory {
    store: Arc<dyn SourceServers>,
    servers: RwLock<Vec<SourceServer>>,
    /// The marks of each operator who searched since the start.
    marks: RwLock<HashMap<StaffId, BTreeMap<ServerId, bool>>>,
}

impl Directory {
    /// The list of `store`, after the servers of `elzevir.toml` enter it, once.
    pub(crate) fn open(
        store: Arc<dyn SourceServers>,
        of_file: Vec<ServerEntry>,
    ) -> Result<Self, String> {
        if !of_file.is_empty() {
            let output = store
                .change_server(None, ServerCommand::EnterFromFile(of_file))
                .map_err(|error| format!("the servers of [[draft_sources]]: {error}"))?;
            println!("{}", summary(&output));
        }
        let servers = store.servers().map_err(|error| error.to_string())?;
        Ok(Self {
            store,
            servers: RwLock::new(servers),
            marks: RwLock::default(),
        })
    }

    /// The servers that answer with `records` and that `staff` asks, in order.
    pub(crate) fn asked(&self, staff: StaffId, records: ServerRecords) -> Vec<DraftServer> {
        // Marks that cannot be read leave the library's own choice.
        let marks = self.marks(staff).unwrap_or_default();
        asked(
            &self.servers.read().unwrap_or_else(PoisonError::into_inner),
            &marks,
            records,
        )
    }
}

/// Of `servers`, those a search of `records` asks with `marks`, in order, at most
/// [`MAX_ASKED`].
pub(crate) fn asked(
    servers: &[SourceServer],
    marks: &BTreeMap<ServerId, bool>,
    records: ServerRecords,
) -> Vec<DraftServer> {
    asked_by(servers, marks, records)
        .take(MAX_ASKED)
        .map(|server| DraftServer::from(&server.entry))
        .collect()
}

/// What the start says about the file's servers.
fn summary(output: &ServerOutput) -> String {
    match output {
        ServerOutput::Entered(ids) if !ids.is_empty() => format!(
            "elzevir: {} servers of [[draft_sources]] entered the library's list",
            ids.len()
        ),
        _ => "elzevir: [[draft_sources]] is ignored: the library's list of servers is in the \
              database"
            .to_owned(),
    }
}

impl SourceServers for Directory {
    fn servers(&self) -> Result<Vec<SourceServer>, ServerError> {
        Ok(self
            .servers
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    fn marks(&self, staff: StaffId) -> Result<BTreeMap<ServerId, bool>, ServerError> {
        let known = self.marks.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(marks) = known.get(&staff) {
            return Ok(marks.clone());
        }
        drop(known);
        // Read under the lock, so that a mark made meanwhile is not lost.
        let mut known = self.marks.write().unwrap_or_else(PoisonError::into_inner);
        let marks = self.store.marks(staff)?;
        known.insert(staff, marks.clone());
        Ok(marks)
    }

    fn change_server(
        &self,
        staff: Option<StaffId>,
        command: ServerCommand,
    ) -> Result<ServerOutput, ServerError> {
        let marks = command.is_mark();
        let output = self.store.change_server(staff, command)?;
        if marks {
            if let Some(staff) = staff {
                let mut known = self.marks.write().unwrap_or_else(PoisonError::into_inner);
                known.remove(&staff);
            }
            return Ok(output);
        }
        // Read under the lock, so that of two changes the later list stays.
        let mut servers = self.servers.write().unwrap_or_else(PoisonError::into_inner);
        *servers = self.store.servers()?;
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::source_servers::{
        QuerySettings, RecordCharset, RecordSyntax, ServerAccess, ServerState, Z3950Access,
    };
    use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

    use super::*;

    fn server(name: &str, records: ServerRecords, state: ServerState) -> ServerEntry {
        ServerEntry {
            name: name.to_owned(),
            records,
            access: ServerAccess::Z3950(Z3950Access {
                host: "z.example.org".to_owned(),
                port: 210,
                databases: vec!["books".to_owned()],
                syntax: RecordSyntax::Usmarc,
                charset: RecordCharset::Auto,
                query: QuerySettings::default(),
            }),
            timeout_seconds: 10,
            country: None,
            state,
        }
    }

    fn names(directory: &Directory, records: ServerRecords) -> Vec<String> {
        directory
            .asked(StaffId(1), records)
            .iter()
            .map(|server| server.name().to_owned())
            .collect()
    }

    #[test]
    fn a_search_asks_the_list_as_it_is_now() {
        use ServerRecords::{Authority, Bibliographic};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store =
            Arc::new(ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap());
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'keeper', 'x');
             INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'catalog_servers'),
                 (1, 'cataloguing');",
        )
        .unwrap();
        let file = vec![
            server("Books", Bibliographic, ServerState::InUse),
            server("Off", Bibliographic, ServerState::Listed),
            server("Names", Authority, ServerState::InUse),
        ];
        let directory = Directory::open(Arc::clone(&store) as _, file.clone()).unwrap();
        assert_eq!(names(&directory, Bibliographic), ["Books"]);
        assert_eq!(names(&directory, Authority), ["Names"]);

        let servers = directory.servers().unwrap();
        for (index, state) in [(0, ServerState::Hidden), (1, ServerState::InUse)] {
            directory
                .change_server(
                    Some(StaffId(1)),
                    ServerCommand::SetState {
                        id: servers[index].id,
                        row_version: 1,
                        state,
                    },
                )
                .unwrap();
        }
        assert_eq!(names(&directory, Bibliographic), ["Off"]);
        // The operator's own choice counts from the next search on, and can be taken back.
        let off = servers[1].id;
        for (mark, expected) in [(Some(false), &[][..]), (None, &["Off"][..])] {
            let command = ServerCommand::Mark {
                id: off,
                asked: mark,
            };
            directory.change_server(Some(StaffId(1)), command).unwrap();
            assert_eq!(names(&directory, Bibliographic), expected);
        }
        // A second start with the same file keeps what the library decided.
        let again = Directory::open(store, file).unwrap();
        assert_eq!(names(&again, Bibliographic), ["Off"]);
    }

    #[test]
    fn a_search_asks_the_first_twenty_in_use_of_its_kind() {
        let servers: Vec<SourceServer> = (1..=23)
            .map(|id| SourceServer {
                id: ServerId(id),
                row_version: 1,
                entry: server(
                    &format!("s{id}"),
                    ServerRecords::Bibliographic,
                    if id == 2 {
                        ServerState::Listed
                    } else {
                        ServerState::InUse
                    },
                ),
            })
            .collect();
        let asked = asked(&servers, &BTreeMap::new(), ServerRecords::Bibliographic);
        assert_eq!(asked.len(), MAX_ASKED);
        assert_eq!(asked.last().unwrap().name(), "s21");
    }

    #[test]
    fn the_start_says_what_became_of_the_file() {
        let entered = summary(&ServerOutput::Entered(vec![ServerId(1), ServerId(2)]));
        assert_eq!(
            entered,
            "elzevir: 2 servers of [[draft_sources]] entered the library's list"
        );
        assert!(summary(&ServerOutput::Entered(Vec::new())).contains("ignored"));
    }
}
