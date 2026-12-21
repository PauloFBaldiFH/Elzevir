// SPDX-License-Identifier: GPL-3.0-or-later
//! The register of desk exception reasons (docs/specs/circulation/desk-exceptions.md,
//! items 4 to 7): kept with the circulation choices, retired and never deleted, and in
//! their History.

use elzevir_app::desk_exceptions::{
    ExceptionReason, ExceptionReasonChange, ExceptionReasonId, ExceptionReasonRefusal,
};

use super::*;

fn reason(library: &Library, change: ExceptionReasonChange) -> Result<(), ExceptionReasonRefusal> {
    match super::change(library, CirculationSettingsCommand::ExceptionReason(change)) {
        Ok(WriteOutput::CirculationSettings) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::CirculationSettings(
            CirculationSettingsRefusal::ExceptionReason(refusal),
        ))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

fn add(name: &str) -> ExceptionReasonChange {
    ExceptionReasonChange::Add {
        name: name.to_owned(),
    }
}

fn offered(library: &Library) -> Vec<(i64, String)> {
    library
        .store
        .exception_reasons()
        .unwrap()
        .into_iter()
        .filter(|reason| !reason.retired)
        .map(|reason| (reason.id.0, reason.name))
        .collect()
}

#[test]
fn the_register_adds_renames_and_retires_without_losing_a_name() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let store = &library.store;
    assert_eq!(offered(&library), vec![]);
    assert_eq!(reason(&library, add("  Course reading ")), Ok(()));
    assert_eq!(reason(&library, add("Board decision")), Ok(()));
    assert_eq!(
        offered(&library),
        vec![
            (2, "Board decision".to_owned()),
            (1, "Course reading".to_owned())
        ]
    );
    // Unique among the offered reasons, without regard to case; a name needs a letter.
    assert_eq!(
        reason(&library, add("course READING")),
        Err(ExceptionReasonRefusal::Taken)
    );
    assert_eq!(
        reason(&library, add("   ")),
        Err(ExceptionReasonRefusal::BadName)
    );
    let rename = |id, name: &str| ExceptionReasonChange::Rename {
        id: ExceptionReasonId(id),
        name: name.to_owned(),
    };
    assert_eq!(
        reason(&library, rename(2, "course reading")),
        Err(ExceptionReasonRefusal::Taken)
    );
    assert_eq!(reason(&library, rename(2, "Board's decision")), Ok(()));
    assert_eq!(
        reason(&library, rename(9, "Nobody")),
        Err(ExceptionReasonRefusal::Unknown)
    );
    let retire = |id, name: &str| ExceptionReasonChange::Retire {
        id: ExceptionReasonId(id),
        name: name.to_owned(),
    };
    // A page read before the rename does not retire the renamed reason.
    assert_eq!(
        reason(&library, retire(2, "Board decision")),
        Err(ExceptionReasonRefusal::Unknown)
    );
    assert_eq!(reason(&library, retire(1, "Course reading")), Ok(()));
    assert_eq!(
        reason(&library, retire(1, "Course reading")),
        Err(ExceptionReasonRefusal::Unknown)
    );
    assert_eq!(
        reason(&library, rename(1, "Coursework")),
        Err(ExceptionReasonRefusal::Unknown)
    );
    assert_eq!(offered(&library), vec![(2, "Board's decision".to_owned())]);
    // The retired reason keeps its name, which becomes free for a new reason.
    assert_eq!(reason(&library, add("Course reading")), Ok(()));
    let all = store.exception_reasons().unwrap();
    assert_eq!(
        all,
        vec![
            ExceptionReason {
                id: ExceptionReasonId(2),
                name: "Board's decision".to_owned(),
                retired: false,
            },
            ExceptionReason {
                id: ExceptionReasonId(1),
                name: "Course reading".to_owned(),
                retired: true,
            },
            ExceptionReason {
                id: ExceptionReasonId(3),
                name: "Course reading".to_owned(),
                retired: false,
            },
        ]
    );

    // The register leaves the row's version, and its changes are in the choices' History.
    assert_eq!(store.circulation_row().unwrap().row_version, 1);
    let changes = store.changes().unwrap();
    let kinds: Vec<&str> = changes.iter().map(|change| change.command.kind()).collect();
    assert_eq!(
        kinds,
        [
            "circulation_settings.add_exception_reason",
            "circulation_settings.add_exception_reason",
            "circulation_settings.rename_exception_reason",
            "circulation_settings.retire_exception_reason",
            "circulation_settings.add_exception_reason",
        ]
    );
}
