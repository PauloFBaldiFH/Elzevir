// SPDX-License-Identifier: GPL-3.0-or-later
//! Takes the files of vendors from their folders, applies what the library wants applied by
//! itself, and puts the orders that wait (docs/specs/acquisitions/edifact.md, items 80 to 90).
//!
//! Koha: `misc/cronjobs/edi_cron.pl`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use elzevir_app::edi::{
    Edi, EdiCommand, EdiConnection, EdiConnectionId, EdiError, EdiOrderId, EdiOutput, EdiRefusal,
    Exchange, Fault, FaultKind, LeftOut, MAX_FILE, MAX_TAKEN, ReceivedFile, WhyLeftOut,
};
use elzevir_app::modules::Module;
use elzevir_app::tasks::{TaskEnd, TaskSwitch};
use elzevir_store::ElzevirStore;
use elzevir_web::{AppState, apply_messages};

use crate::edi_folder::Folder;

/// Whether the module is on, and a connection that is on does something by itself.
pub(crate) fn asked(store: &ElzevirStore) -> TaskSwitch {
    if !store.module_switches().is_on(Module::Edi) {
        return TaskSwitch::Off;
    }
    let works = |one: &EdiConnection| {
        let alone = &one.details.alone;
        one.details.on && (alone.folder.is_some() || !alone.applies.is_empty())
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
}

/// One round: what came, then what is applied, then what goes, so that the order of a basket
/// made now goes now.
pub(crate) async fn round(
    store: &Arc<ElzevirStore>,
    root: Option<PathBuf>,
    state: AppState,
) -> TaskEnd {
    let (taking, from) = (Arc::clone(store), root.clone());
    let taken = tokio::task::spawn_blocking(move || take_all(&*taking, from.as_deref())).await;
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
    let put = tokio::task::spawn_blocking(move || put_all(&*putting, root.as_deref(), rounds));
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

/// Takes what is in each folder: how many files, and what could not be done.
fn take_all(port: &dyn Edi, root: Option<&Path>) -> Result<(u64, Rounds), EdiError> {
    let (mut taken, mut rounds) = (0, Rounds::new());
    for exchange in port.exchanges()? {
        let round = rounds.entry(exchange.connection).or_default();
        match open(root, &exchange) {
            Some(folder) => taken += take(port, &folder, round)?,
            None => round.fault(FaultKind::NoFolder, ""),
        }
    }
    Ok((taken, rounds))
}

fn open(root: Option<&Path>, exchange: &Exchange) -> Option<Folder> {
    Folder::open(root?, &exchange.folder).ok()
}

/// Takes the files of one folder (items 81 and 82). One with something wrong stays there.
fn take(port: &dyn Edi, folder: &Folder, round: &mut Round) -> Result<u64, EdiError> {
    let Ok(names) = folder.waiting(SystemTime::now(), MAX_TAKEN) else {
        round.fault(FaultKind::NoFolder, "");
        return Ok(0);
    };
    let mut taken = 0;
    for name in names {
        let wrong = match folder.read(&name, MAX_FILE) {
            Err(_) => Some(FaultKind::NotOpened),
            Ok(None) => Some(FaultKind::TooLarge),
            Ok(Some(bytes)) => receive(port, &name, bytes)?,
        };
        let wrong = wrong.or_else(|| folder.taken(&name).err().map(|_| FaultKind::NotMoved));
        match wrong {
            Some(kind) => round.fault(kind, &name),
            None => taken += 1,
        }
    }
    Ok(taken)
}

/// Keeps the messages of a file, or says why the file stays where it is.
fn receive(port: &dyn Edi, name: &str, bytes: Vec<u8>) -> Result<Option<FaultKind>, EdiError> {
    let file = match ReceivedFile::read(name, bytes) {
        Ok(file) => file,
        Err(EdiRefusal::TooManyMessages) => return Ok(Some(FaultKind::TooLarge)),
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
    port: &dyn Edi,
    root: Option<&Path>,
    mut rounds: Rounds,
) -> Result<(u64, u64), EdiError> {
    for exchange in port.exchanges()? {
        let round = rounds.entry(exchange.connection).or_default();
        // A folder that did not open before is not tried again until the next round.
        if exchange.orders.is_empty()
            || round
                .faults
                .iter()
                .any(|one| one.kind == FaultKind::NoFolder)
        {
            continue;
        }
        let Some(folder) = open(root, &exchange) else {
            round.fault(FaultKind::NoFolder, "");
            continue;
        };
        for order in &exchange.orders {
            let name = order.file_name();
            match folder.put(&name, &order.bytes) {
                Ok(()) => round.sent.push(order.order),
                Err(_) => round.fault(FaultKind::NotWritten, &name),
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
