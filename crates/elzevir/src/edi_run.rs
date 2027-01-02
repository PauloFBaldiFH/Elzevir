// SPDX-License-Identifier: GPL-3.0-or-later
//! Takes the files of vendors from their folders and servers, applies what the library wants applied by
//! itself, and puts the orders that wait (docs/specs/acquisitions/edifact.md, items 80 to 98).
//!
//! Koha: `misc/cronjobs/edi_cron.pl`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use elzevir_app::edi::{
    Edi, EdiCommand, EdiConnection, EdiConnectionId, EdiError, EdiOrderId, EdiOutput, EdiRefusal,
    Exchange, Fault, FaultKind, LeftOut, MAX_FILE, MAX_TAKEN, ReceivedFile, Way, WhyLeftOut,
    is_marc,
};
use elzevir_app::modules::Module;
use elzevir_app::tasks::{TaskEnd, TaskSwitch};
use elzevir_store::ElzevirStore;
use elzevir_web::{AppState, apply_messages};
use tokio::runtime::Handle;

use crate::edi_servers::Servers;
use crate::vendor_files::{Folder, Place, Stop};

/// Whether the module is on, and a connection that is on does something by itself.
pub(crate) fn asked(store: &ElzevirStore) -> TaskSwitch {
    if !store.module_switches().is_on(Module::Edi) {
        return TaskSwitch::Off;
    }
    let works = |one: &EdiConnection| {
        let alone = &one.details.alone;
        one.details.on && (one.by_server || alone.folder.is_some() || !alone.applies.is_empty())
    };
    match store.connections() {
        Err(_) => TaskSwitch::Unread,
        Ok(all) if all.iter().any(works) => TaskSwitch::On,
        Ok(_) => TaskSwitch::Off,
    }
}

/// What was done with the folder of a connection.
#[derive(Default)]
struct Round {
    sent: Vec<EdiOrderId>,
    faults: Vec<Fault>,
}

impl Round {
    fn fault(&mut self, kind: FaultKind, file: &str) {
        self.faults.push(Fault {
            file: file.to_owned(),
            kind,
        });
    }

    /// What stopped `what` with a file, and whether the others may go on.
    fn stopped(&mut self, stop: Stop, (what, file): (FaultKind, &str)) -> bool {
        match stop {
            Stop::OfFile => self.fault(what, file),
            Stop::All(kind) => self.fault(kind, ""),
        }
        stop == Stop::OfFile
    }

    /// Whether the place did not open, or closed halfway: it is not tried again until the
    /// next round.
    fn is_shut(&self) -> bool {
        self.faults
            .iter()
            .any(|one| one.file.is_empty() && one.kind != FaultKind::MayNot)
    }
}

/// Where the files are.
struct Places {
    /// The folder of the folders, when the server has one.
    root: Option<PathBuf>,
    servers: Arc<Servers>,
    runtime: Handle,
}

impl Places {
    fn open(&self, port: &ElzevirStore, exchange: &Exchange) -> Result<Box<dyn Place>, FaultKind> {
        match &exchange.way {
            Way::Folder(name) => {
                let root = self.root.as_deref().ok_or(FaultKind::NoFolder)?;
                let folder = Folder::open(root, name).map_err(|_| FaultKind::NoFolder)?;
                Ok(Box::new(folder))
            }
            Way::Server => {
                let server = port.edi_server(exchange.connection);
                let server = server.ok().flatten().ok_or(FaultKind::Silent)?;
                let visit = self.servers.visit(&self.runtime, &server);
                Ok(Box::new(visit.map_err(|trouble| trouble.fault())?))
            }
        }
    }
}

/// One round: what came, then what is applied, then what goes, so that the order of a basket
/// made now goes now.
pub(crate) async fn round(
    store: &Arc<ElzevirStore>,
    (root, servers): (Option<PathBuf>, Arc<Servers>),
    state: AppState,
) -> TaskEnd {
    let places = Arc::new(Places {
        root,
        servers,
        runtime: Handle::current(),
    });
    let (taking, from) = (Arc::clone(store), Arc::clone(&places));
    let taken = tokio::task::spawn_blocking(move || take_all(&taking, &from)).await;
    let Ok(Ok((mut handled, mut rounds))) = taken else {
        return TaskEnd::FAILED;
    };
    let applied = apply_messages(&state).await;
    let well = applied.is_ok();
    if let Ok(applied) = applied {
        handled += applied.messages;
        for connection in applied.may_not {
            let round = rounds.entry(connection).or_default();
            round.fault(FaultKind::MayNot, "");
        }
    }
    let putting = Arc::clone(store);
    let put = tokio::task::spawn_blocking(move || put_all(&putting, &places, rounds));
    match put.await {
        Ok(Ok((sent, left))) => TaskEnd {
            done: well,
            handled: handled + sent,
            left_out: left,
        },
        _ => TaskEnd::FAILED,
    }
}

type Rounds = BTreeMap<EdiConnectionId, Round>;

/// Takes what is in each place: how many files, and what could not be done.
fn take_all(port: &ElzevirStore, places: &Places) -> Result<(u64, Rounds), EdiError> {
    let (mut taken, mut rounds) = (0, Rounds::new());
    for exchange in port.exchanges()? {
        let round = rounds.entry(exchange.connection).or_default();
        match places.open(port, &exchange) {
            Ok(mut place) => taken += take((port, exchange.connection), &mut *place, round)?,
            Err(kind) => round.fault(kind, ""),
        }
    }
    Ok((taken, rounds))
}

/// Takes the files of one place (items 81, 82 and 96). One with something wrong stays there.
fn take(
    (port, connection): (&dyn Edi, EdiConnectionId),
    place: &mut dyn Place,
    round: &mut Round,
) -> Result<u64, EdiError> {
    let names = match place.waiting(SystemTime::now(), MAX_TAKEN) {
        Ok(names) => names,
        Err(stop) => {
            round.stopped(stop, (FaultKind::NotOpened, ""));
            return Ok(0);
        }
    };
    let mut taken = 0;
    for name in names {
        let wrong = match place.read(&name, MAX_FILE) {
            Err(stop) if round.stopped(stop, (FaultKind::NotOpened, &name)) => continue,
            Err(_) => break,
            Ok(None) => Some(FaultKind::TooLarge),
            Ok(Some(bytes)) => receive((port, connection), &name, bytes)?,
        };
        if let Some(kind) = wrong {
            round.fault(kind, &name);
            continue;
        }
        match place.taken(&name) {
            Ok(()) => taken += 1,
            Err(stop) if round.stopped(stop, (FaultKind::NotMoved, &name)) => {}
            Err(_) => break,
        }
    }
    Ok(taken)
}

/// Keeps the messages of a file, or says why the file stays where it is.
///
/// A MARC file does not say whose it is: it is of the connection it came by
/// (order-files.md, item 1).
fn receive(
    (port, connection): (&dyn Edi, EdiConnectionId),
    name: &str,
    bytes: Vec<u8>,
) -> Result<Option<FaultKind>, EdiError> {
    let read = if is_marc(&bytes) {
        ReceivedFile::of_marc(name, bytes, connection)
    } else {
        ReceivedFile::read(name, bytes)
    };
    let file = match read {
        Ok(file) => file,
        Err(EdiRefusal::TooManyMessages | EdiRefusal::TooManyRecords) => {
            return Ok(Some(FaultKind::TooLarge));
        }
        Err(_) => return Ok(Some(FaultKind::Unreadable)),
    };
    let left = match port.change_edi_by_itself(EdiCommand::Receive(file)) {
        Ok(EdiOutput::Received { left, .. })
        | Err(EdiError::Refused(EdiRefusal::NothingToKeep(left))) => left,
        Ok(_) | Err(EdiError::Refused(_) | EdiError::Denied) => {
            return Ok(Some(FaultKind::NotKept));
        }
        Err(error @ (EdiError::Busy | EdiError::Unavailable(_))) => return Err(error),
    };
    let here = |left: &LeftOut| matches!(left.why, WhyLeftOut::CameBefore(_));
    Ok((!left.iter().all(here)).then_some(FaultKind::NotKept))
}

/// Puts the orders that wait (items 83 and 84) and keeps what each round did: how many orders
/// went, and how many things could not be done.
fn put_all(
    port: &ElzevirStore,
    places: &Places,
    mut rounds: Rounds,
) -> Result<(u64, u64), EdiError> {
    for exchange in port.exchanges()? {
        let round = rounds.entry(exchange.connection).or_default();
        if exchange.orders.is_empty() || round.is_shut() {
            continue;
        }
        let mut place = match places.open(port, &exchange) {
            Ok(place) => place,
            Err(kind) => {
                round.fault(kind, "");
                continue;
            }
        };
        for order in &exchange.orders {
            let name = order.file_name();
            match place.put(&name, &order.bytes) {
                Ok(()) => round.sent.push(order.order),
                Err(stop) if round.stopped(stop, (FaultKind::NotWritten, &name)) => {}
                Err(_) => break,
            }
        }
    }
    let (mut sent, mut left) = (0, 0);
    for connection in port.connections()? {
        let mut round = rounds.remove(&connection.id).unwrap_or_default();
        round.faults.sort();
        round.faults.dedup();
        sent += count(round.sent.len());
        left += count(round.faults.len());
        // What is as it was at the last round is not written again every hour.
        if !round.sent.is_empty() || round.faults != sorted(connection.faults) {
            port.change_edi_by_itself(EdiCommand::Exchanged {
                connection: connection.id,
                sent: round.sent,
                faults: round.faults,
            })?;
        }
    }
    Ok((sent, left))
}

fn sorted(mut faults: Vec<Fault>) -> Vec<Fault> {
    faults.sort();
    faults
}

fn count(length: usize) -> u64 {
    u64::try_from(length).unwrap_or(u64::MAX)
}
