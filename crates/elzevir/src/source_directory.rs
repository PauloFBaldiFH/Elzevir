// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of servers as the running program uses it
//! (docs/specs/catalog/copy-cataloging.md, section 1): kept in memory, so a page never
//! waits on the database for it, and read again after each change, so a search asks the
//! new list without a restart. The password of a server is in a private file of the data
//! folder (item 10a): it is read for each search, and nothing keeps it in memory.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Duration;

use elzevir::ai_key::{KeyFile, Secrets};
use elzevir_app::source_health::{Asked, DaySums, Health, Heard, Sign, Watch, counted};
use elzevir_app::source_search::NoAnswer;
use elzevir_app::source_servers::{
    MAX_ASKED, PasswordState, ServerCommand, ServerEntry, ServerError, ServerId, ServerOutput,
    ServerPassword, ServerRecords, ServerRefusal, SourceServer, SourceServers, asked_by,
};
use elzevir_app::staff::StaffId;
use elzevir_sources::DraftServer;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

/// The library's list, over the store that keeps it. Every change of the running program
/// goes through here; no other process changes the database meanwhile.
pub(crate) struct Directory {
    store: Arc<dyn SourceServers>,
    /// The data folder, where the passwords are.
    folder: PathBuf,
    servers: RwLock<Vec<SourceServer>>,
    /// The marks of each operator who searched since the start.
    marks: RwLock<HashMap<StaffId, BTreeMap<ServerId, bool>>>,
    /// How the servers have been answering (items 17 to 21).
    health: Mutex<BTreeMap<ServerId, Health>>,
    /// The library's time zone, which says what day it is.
    zone: TimeZone,
}

impl Directory {
    /// The list of `store`, with the passwords of the data folder `folder`, after the
    /// servers of `elzevir.toml` enter it, once.
    pub(crate) fn open(
        store: Arc<dyn SourceServers>,
        folder: &Path,
        zone: TimeZone,
        of_file: Vec<ServerEntry>,
    ) -> Result<Self, String> {
        if !of_file.is_empty() {
            let output = store
                .change_server(None, ServerCommand::EnterFromFile(of_file))
                .map_err(|error| format!("the servers of [[draft_sources]]: {error}"))?;
            println!("{}", summary(&output));
        }
        let health = store.health().map_err(|error| error.to_string())?;
        let mut directory = Self {
            health: Mutex::new(health),
            zone,
            store,
            folder: folder.to_owned(),
            servers: RwLock::default(),
            marks: RwLock::default(),
        };
        let mut servers = Vec::new();
        directory
            .reload(&mut servers)
            .map_err(|error| error.to_string())?;
        directory.servers = RwLock::new(servers);
        Ok(directory)
    }

    /// Reads the list again, and erases the passwords no server has any more.
    fn reload(&self, servers: &mut Vec<SourceServer>) -> Result<(), ServerError> {
        let kept = self.store.servers()?;
        let files: Vec<&str> = kept
            .iter()
            .filter_map(|server| password_file(&server.entry))
            .collect();
        // One that cannot be erased now goes at the next change or start.
        KeyFile::keep_only(&self.folder, Secrets::ServerPasswords, &files).unwrap_or_default();
        *servers = settled(&self.folder, kept);
        Ok(())
    }

    /// The data folder.
    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    /// The servers that answer with `records` and that `staff` asks, in order.
    pub(crate) fn asked(
        &self,
        staff: StaffId,
        records: ServerRecords,
    ) -> Vec<(ServerId, DraftServer)> {
        // Marks that cannot be read leave the library's own choice.
        let marks = self.marks(staff).unwrap_or_default();
        asked(
            &self.folder,
            &self.servers.read().unwrap_or_else(PoisonError::into_inner),
            &marks,
            records,
        )
    }
}

/// The name of the file with the password of `entry`, when one is kept.
fn password_file(entry: &ServerEntry) -> Option<&str> {
    match &entry.login.password {
        PasswordState::Kept(name) => Some(name),
        PasswordState::None | PasswordState::Needed => None,
    }
}

/// The password kept in `folder` for `entry`, only while the server has the address it was
/// typed for.
pub(crate) fn password(folder: &Path, entry: &ServerEntry) -> Option<ServerPassword> {
    // A file that cannot be read is a password to type again.
    let kept = KeyFile::own(folder, Secrets::ServerPasswords, password_file(entry)?)
        .read()
        .ok()??;
    ServerPassword::new(kept.for_address(&entry.password_address())?)
}

/// `servers`, each one whose password is not in `folder` any more, as after a backup is
/// restored, needing it again (item 10c).
pub(crate) fn settled(folder: &Path, mut servers: Vec<SourceServer>) -> Vec<SourceServer> {
    for SourceServer { entry, .. } in &mut servers {
        if password_file(entry).is_some() && password(folder, entry).is_none() {
            entry.login.password = PasswordState::Needed;
        }
    }
    servers
}

/// Of `servers`, those a search of `records` asks with `marks`, in order, at most
/// [`MAX_ASKED`], each with its password of `folder`.
pub(crate) fn asked(
    folder: &Path,
    servers: &[SourceServer],
    marks: &BTreeMap<ServerId, bool>,
    records: ServerRecords,
) -> Vec<(ServerId, DraftServer)> {
    asked_by(servers, marks, records)
        .take(MAX_ASKED)
        .map(|server| {
            let password = password(folder, &server.entry);
            (server.id, DraftServer::new(&server.entry, password))
        })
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

impl Directory {
    fn known(&self) -> MutexGuard<'_, BTreeMap<ServerId, Health>> {
        // Each change is of one server at a time, so a panic leaves the others whole.
        self.health.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The day of `now`, in the library.
    fn day(&self, now: Timestamp) -> Date {
        now.to_zoned(self.zone.clone()).date()
    }

    fn keep(&self, heard: Vec<Heard>) {
        // Not kept, it is only counted again after a restart.
        self.store
            .change_server(None, ServerCommand::Heard(heard))
            .map(drop)
            .unwrap_or_default();
    }

    /// A changed server is asked again (item 17b).
    fn forget(&self, server: Option<ServerId>) {
        if let Some(server) = server {
            self.known().remove(&server);
        }
    }
}

impl Watch for Directory {
    fn leave_alone(&self, server: ServerId) -> Option<NoAnswer> {
        self.known().get(&server)?.leave_alone(Timestamp::now())
    }

    fn is_slower(&self, server: ServerId) -> bool {
        let now = Timestamp::now();
        self.known()
            .get(&server)
            .is_some_and(|health| health.is_slower(now))
    }

    fn heard(&self, asked: Vec<Asked>) {
        let now = Timestamp::now();
        let day = self.day(now);
        // The nanoseconds of the clock are chance enough to spread libraries apart.
        let chance = u16::try_from(now.subsec_millisecond()).unwrap_or_default();
        let mut known = self.known();
        let heard: Vec<Heard> = counted(asked)
            .into_iter()
            .map(|one| {
                let health = known.entry(one.server).or_default();
                health.note(one.sign, one.took, now, chance);
                health.moved_to = one.moved_to;
                Heard {
                    server: one.server,
                    health: health.clone(),
                    day,
                    sums: DaySums::of(one.sign, one.took),
                }
            })
            .collect();
        // Written under the lock, so that of two searches the later one stays.
        if !heard.is_empty() {
            self.keep(heard);
        }
    }
}

impl SourceServers for Directory {
    fn health(&self) -> Result<BTreeMap<ServerId, Health>, ServerError> {
        Ok(self.known().clone())
    }

    fn days(&self, server: ServerId) -> Result<Vec<(Date, DaySums)>, ServerError> {
        self.store.days(server)
    }

    fn passed(&self, server: ServerId) {
        let now = Timestamp::now();
        let mut known = self.known();
        let Some(health) = known.get_mut(&server) else {
            return;
        };
        health.note(Sign::Answered, Duration::ZERO, now, 0);
        self.keep(vec![Heard {
            server,
            health: health.clone(),
            day: self.day(now),
            sums: DaySums::default(),
        }]);
    }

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
        let changed = match &command {
            ServerCommand::Edit { id, .. } | ServerCommand::Remove { id, .. } => Some(*id),
            _ => None,
        };
        let output = self.store.change_server(staff, command)?;
        self.forget(changed);
        if marks {
            if let Some(staff) = staff {
                let mut known = self.marks.write().unwrap_or_else(PoisonError::into_inner);
                known.remove(&staff);
            }
            return Ok(output);
        }
        // Read under the lock, so that of two changes the later list stays.
        let mut servers = self.servers.write().unwrap_or_else(PoisonError::into_inner);
        self.reload(&mut servers)?;
        Ok(output)
    }

    fn save_server(
        &self,
        staff: Option<StaffId>,
        mut command: ServerCommand,
        password: &ServerPassword,
    ) -> Result<ServerOutput, ServerError> {
        // Held to the end, so that no other change erases the file before the list names it.
        let mut servers = self.servers.write().unwrap_or_else(PoisonError::into_inner);
        let (ServerCommand::Add(entry) | ServerCommand::Edit { entry, .. }) = &mut command else {
            return Err(ServerError::Unavailable);
        };
        **entry = (**entry)
            .clone()
            .checked()
            .map_err(|problem| ServerError::Refused(ServerRefusal::Invalid(problem)))?;
        let name = KeyFile::draw(&self.folder, Secrets::ServerPasswords)
            .map_err(|_| ServerError::Unavailable)?;
        let file = KeyFile::own(&self.folder, Secrets::ServerPasswords, &name);
        file.stage(
            &entry.password_address(),
            password.expose(),
            Timestamp::now(),
        )
        .and_then(elzevir::ai_key::StagedKey::publish)
        .map_err(|_| ServerError::Unavailable)?;
        entry.login.password = PasswordState::Kept(name);
        let changed = match &command {
            ServerCommand::Edit { id, .. } => Some(*id),
            _ => None,
        };
        let output = self.store.change_server(staff, command);
        if output.is_ok() {
            self.forget(changed);
        } else {
            // Were it to stay, the next change or start erases it.
            file.remove().unwrap_or_default();
        }
        let output = output?;
        self.reload(&mut servers)?;
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::source_health::PauseReason;
    use elzevir_app::source_servers::{
        QuerySettings, RecordCharset, RecordSyntax, ServerAccess, ServerLogin, ServerState,
        Z3950Access,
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
            login: ServerLogin::default(),
            own_network: false,
        }
    }

    fn names(directory: &Directory, records: ServerRecords) -> Vec<String> {
        directory
            .asked(StaffId(1), records)
            .iter()
            .map(|(_, server)| server.name().to_owned())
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
        let directory = Directory::open(
            Arc::clone(&store) as _,
            dir.path(),
            TimeZone::UTC,
            file.clone(),
        )
        .unwrap();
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
        let again = Directory::open(store, dir.path(), TimeZone::UTC, file).unwrap();
        assert_eq!(names(&again, Bibliographic), ["Off"]);
    }

    /// docs/specs/catalog/copy-cataloging.md, items 10a to 10c.
    #[test]
    fn a_password_is_kept_out_of_the_database_and_for_its_address_alone() {
        let dir = tempfile::tempdir().unwrap();
        let (directory, path) = library(&dir);
        let files =
            || std::fs::read_dir(dir.path().join("server-passwords")).map_or(0, Iterator::count);
        let hush = ServerPassword::new("hush hush").unwrap();
        let mut entry = server("Closed", ServerRecords::Bibliographic, ServerState::InUse);
        let keeper = Some(StaffId(1));

        // Who does not keep the list leaves no file behind.
        let add = ServerCommand::Add(Box::new(entry.clone()));
        let denied = directory.save_server(Some(StaffId(9)), add.clone(), &hush);
        assert_eq!(denied, Err(ServerError::Denied));
        assert_eq!(files(), 0);

        directory.save_server(keeper, add, &hush).unwrap();
        let kept = directory.servers().unwrap().remove(0);
        assert_eq!(password(dir.path(), &kept.entry), Some(hush.clone()));
        assert_eq!(
            (names(&directory, kept.entry.records).len(), files()),
            (1, 1)
        );
        assert!(
            !std::fs::read(&path)
                .unwrap()
                .windows(4)
                .any(|at| at == b"hush")
        );

        // Another password takes the place of the first, whose file goes.
        let edit = |entry: &ServerEntry, row_version| ServerCommand::Edit {
            id: kept.id,
            row_version,
            entry: Box::new(entry.clone()),
        };
        let other = ServerPassword::new("another").unwrap();
        directory
            .save_server(keeper, edit(&entry, 1), &other)
            .unwrap();
        let now = directory.servers().unwrap().remove(0);
        assert_eq!(password(dir.path(), &now.entry), Some(other.clone()));
        assert_eq!(files(), 1);

        // At another address the server gets nothing, and is not asked.
        entry.login = now.entry.login.clone();
        if let ServerAccess::Z3950(z3950) = &mut entry.access {
            z3950.host = "elsewhere.example.org".to_owned();
        }
        assert_eq!(password(dir.path(), &entry), None);
        directory.change_server(keeper, edit(&entry, 2)).unwrap();
        assert!(directory.servers().unwrap()[0].entry.needs_password());
        assert!(names(&directory, entry.records).is_empty());

        // The file missing, as after a backup is restored, is a password to type again.
        directory
            .save_server(keeper, edit(&entry, 3), &other)
            .unwrap();
        assert_eq!(names(&directory, entry.records), ["Closed"]);
        std::fs::remove_dir_all(dir.path().join("server-passwords")).unwrap();
        let again = Directory::open(
            Arc::clone(&directory.store),
            dir.path(),
            TimeZone::UTC,
            vec![],
        )
        .unwrap();
        assert!(again.servers().unwrap()[0].entry.needs_password());

        // A server deleted takes its password along.
        again.save_server(keeper, edit(&entry, 4), &other).unwrap();
        assert_eq!(files(), 1);
        let remove = ServerCommand::Remove {
            id: kept.id,
            row_version: 5,
        };
        again.change_server(keeper, remove).unwrap();
        assert_eq!(files(), 0);
    }

    /// An empty list, with an account that keeps it, and the path of its database.
    fn library(dir: &tempfile::TempDir) -> (Directory, PathBuf) {
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'keeper', 'x');
             INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'catalog_servers');",
        )
        .unwrap();
        let directory =
            Directory::open(Arc::new(store), dir.path(), TimeZone::UTC, Vec::new()).unwrap();
        (directory, path)
    }

    /// docs/specs/catalog/copy-cataloging.md, items 17, 17b and 20.
    #[test]
    fn a_pause_survives_a_restart_and_a_change_to_the_server_ends_it() {
        let dir = tempfile::tempdir().unwrap();
        let (directory, _) = library(&dir);
        let keeper = Some(StaffId(1));
        let entry = server("Quiet", ServerRecords::Bibliographic, ServerState::InUse);
        let add = ServerCommand::Add(Box::new(entry.clone()));
        directory.change_server(keeper, add).unwrap();
        let id = directory.servers().unwrap()[0].id;
        let silent = |server| Asked {
            server,
            sign: Sign::Silent(NoAnswer::NotListening),
            took: Duration::from_millis(20),
            moved_to: None,
        };

        // A search that reaches nobody blames the network, and counts none of them.
        for _ in 0..3 {
            directory.heard([id.0, 98, 99].map(|id| silent(ServerId(id))).to_vec());
        }
        assert_eq!(directory.leave_alone(id), None);

        for _ in 0..3 {
            assert_eq!(directory.leave_alone(id), None);
            directory.heard(vec![silent(id)]);
        }
        let paused = |directory: &Directory| {
            matches!(
                directory.leave_alone(id),
                Some(NoAnswer::Paused {
                    why: PauseReason::Failures,
                    ..
                })
            )
        };
        assert!(paused(&directory));
        let open = || {
            let store = Arc::clone(&directory.store);
            Directory::open(store, dir.path(), TimeZone::UTC, Vec::new()).unwrap()
        };
        let again = open();
        assert!(paused(&again));

        let edit = ServerCommand::Edit {
            id,
            row_version: 1,
            entry: Box::new(entry),
        };
        again.change_server(keeper, edit).unwrap();
        assert_eq!(again.leave_alone(id), None);
        assert_eq!(open().leave_alone(id), None);

        // So does a test it passes, which is no search of the day.
        let sums = |directory: &Directory| {
            let days = directory.days(id).unwrap();
            days.into_iter()
                .fold(DaySums::default(), |sums, (_, day)| sums.and(day))
        };
        let searched = sums(&again).asked();
        for _ in 0..3 {
            again.heard(vec![silent(id)]);
        }
        assert!(paused(&open()));
        again.passed(id);
        assert_eq!(again.leave_alone(id), None);
        assert_eq!(open().leave_alone(id), None);
        assert_eq!(sums(&again).asked(), searched + 3);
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
        let asked = asked(
            Path::new(""),
            &servers,
            &BTreeMap::new(),
            ServerRecords::Bibliographic,
        );
        assert_eq!(asked.len(), MAX_ASKED);
        assert_eq!(asked.last().unwrap().1.name(), "s21");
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
