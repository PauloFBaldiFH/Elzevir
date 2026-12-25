// SPDX-License-Identifier: GPL-3.0-or-later
//! The proposal to start or publish the deposit of a record (docs/specs/interface/
//! assistant.md, sections 5.15 and 7): its card, and the step once the person confirmed it.

use elzevir_app::assistant::{DepositDone, DepositShown, DepositSide, DepositStep, Shown};
use elzevir_app::repository::{Operator, RepositoryError};
use elzevir_app::staff::StaffIdentity;
use elzevir_web_templates::{
    AssistantDepositCard, AssistantDepositFile, AssistantDepositStep, I18n, Notice,
};
use jiff::Zoned;
use tokio::task::spawn_blocking;

use super::answering::Asker;
use super::proposal::{Outcome, until};
use crate::AppState;
use crate::repository_staff::{deposit_page, new_deposit, role_key};

/// The digital files of the library, for an account that may manage them.
pub(super) fn side<'a>(state: &'a AppState, identity: &StaffIdentity) -> Option<DepositSide<'a>> {
    Some(DepositSide {
        desk: state.modules.repository_desk()?.port(),
        actor: Operator::try_from(identity).ok()?,
    })
}

/// The steps a turn prepared, the last one of each record.
pub(super) fn prepared(shown: &[Shown]) -> Vec<DepositShown> {
    let mut deposits: Vec<DepositShown> = Vec::new();
    for one in shown {
        if let Shown::Deposit(deposit) = one {
            deposits.retain(|other| other.instance != deposit.instance);
            deposits.push((**deposit).clone());
        }
    }
    deposits
}

/// The card as it was prepared at `made`.
pub(super) fn draw(t: &I18n, shown: &DepositShown, made: &Zoned) -> AssistantDepositCard {
    let step = match &shown.step {
        DepositStep::Start => AssistantDepositStep::Start,
        DepositStep::Publish { again, files, .. } => AssistantDepositStep::Publish {
            again: *again,
            files: files
                .iter()
                .map(|file| AssistantDepositFile {
                    label: file.label.clone(),
                    role: t.get(role_key(file.role)),
                    access: t.get(match (file.version, file.public) {
                        (None, _) => "assistant-deposit-file-empty",
                        (Some(_), true) => "assistant-deposit-file-public",
                        (Some(_), false) => "assistant-deposit-file-staff",
                    }),
                })
                .collect(),
        },
    };
    AssistantDepositCard {
        href: deposit_page(shown.instance),
        title: shown.title.clone(),
        step,
        until: until(t, made),
    }
}

/// Takes the step the card shows, if the deposit still is as it was, and says what came of
/// it. The command verifies the main file and its version again.
pub(super) async fn carry_out(state: &AppState, asker: &Asker, shown: DepositShown) -> Outcome {
    let (ports, identity) = (state.clone(), asker.identity.clone());
    let done = match shown.step {
        DepositStep::Start => "assistant-deposit-started",
        DepositStep::Publish { .. } => "assistant-deposit-published",
    };
    let ended = spawn_blocking(move || {
        let side = side(&ports, &identity).ok_or(RepositoryError::PermissionDenied)?;
        let new = new_deposit().ok_or(RepositoryError::Unavailable)?;
        shown.carry_out(side, new)
    })
    .await;
    let t = &state.inner.i18n;
    Outcome::refused(
        t,
        match ended {
            Ok(Ok(DepositDone::Done)) => {
                return Outcome {
                    notices: vec![Notice {
                        refused: false,
                        text: t.get(done),
                    }],
                    undo: None,
                };
            }
            Ok(Ok(DepositDone::Changed)) => "assistant-deposit-changed",
            Ok(Err(RepositoryError::PermissionDenied)) => "assistant-failed-cataloguing",
            Ok(Err(RepositoryError::ObjectUnavailable)) => "desk-error-object_unavailable",
            Ok(Err(_)) | Err(_) => "assistant-deposit-unsure",
        },
    )
}
