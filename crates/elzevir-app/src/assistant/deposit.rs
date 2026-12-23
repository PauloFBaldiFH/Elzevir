// SPDX-License-Identifier: GPL-3.0-or-later
//! `prepare_publication`: the next step of the digital files of one record
//! (docs/specs/interface/assistant.md, section 5.15). It writes nothing: what it leaves is
//! a proposal, and [`DepositShown::carry_out`] acts only while the deposit is as the card
//! showed it.

use elzevir_domain::catalog::InstanceId;
use serde::Deserialize;
use serde_json::{Value, json};

use super::tools::{Outcome, Refused, Stopped, Toolbox};
use super::{References, Shown};
use crate::repository::{
    DepositId, DepositState, DeskEdit, DeskView, FileAccess, FileHead, FileRole, Operator,
    RepositoryDesk, RepositoryError, Result,
};

pub(super) const DESCRIPTION: &str = "Looks at the digital files of one record in the library's \
repository and prepares the next step: to start a deposit, as a draft only the staff see, or to \
publish one that is ready. It changes nothing: Elzevir shows the person a card, and only the \
button of that card does it. When something is missing, it says what. It cannot send files.";

/// The digital files of the library, for who asks.
#[derive(Clone, Copy)]
pub struct DepositSide<'a> {
    /// The repository.
    pub desk: &'a dyn RepositoryDesk,
    /// Who asks, who may manage deposits.
    pub actor: Operator,
}

/// A file of a deposit, as the card shows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepositFile {
    /// Its label.
    pub label: String,
    /// What it is in the deposit.
    pub role: FileRole,
    /// Whether anybody may open it once the deposit is public.
    pub public: bool,
    /// Its current version, or `None` while it has no content.
    pub version: Option<u64>,
}

/// What the person would confirm.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DepositStep {
    /// To start a deposit, as a draft.
    Start,
    /// To make the deposit public.
    Publish {
        /// The deposit.
        deposit: DepositId,
        /// Whether it was public before and was withdrawn.
        again: bool,
        /// Its files, in the order of the public page.
        files: Vec<DepositFile>,
    },
}

/// The next step of a deposit as it would be, for the screen.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepositShown {
    /// The record.
    pub instance: InstanceId,
    /// Its title.
    pub title: String,
    /// The step.
    pub step: DepositStep,
}

/// How a confirmed step ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DepositDone {
    /// It was done.
    Done,
    /// The deposit is no longer as it was shown, and nothing was done.
    Changed,
}

/// What a record has in the repository now.
enum Now {
    /// Something a person may confirm.
    Ready(DepositShown),
    /// A draft or a withdrawn deposit that cannot go public, and why.
    Missing(DepositState, Vec<&'static str>),
    /// It is public.
    Published,
}

fn listed(head: &FileHead) -> DepositFile {
    DepositFile {
        label: head.description.label.clone(),
        role: head.description.role,
        public: head.description.access == FileAccess::Public,
        version: head.current.as_ref().map(|current| current.version.seq),
    }
}

/// What keeps a deposit from going public, by the rule of the publication itself.
fn missing(view: &DeskView) -> Vec<&'static str> {
    let mut missing = Vec::new();
    if !view.opac_visible {
        missing.push("the record is hidden from the public catalog");
    }
    if view.deposit.primary().is_err() {
        let main = view
            .deposit
            .files
            .values()
            .find(|file| file.description.role == FileRole::Primary);
        missing.push(match main {
            None => "a main file",
            Some(main) if main.description.access == FileAccess::Staff => {
                "a main file that the public may open: this one is only for the staff"
            }
            Some(_) => "the content of the main file",
        });
    }
    missing
}

fn look(side: DepositSide<'_>, instance: InstanceId) -> Result<Now> {
    let found = side.desk.find(side.actor, instance)?;
    let Some(deposit) = found.deposit else {
        return Ok(Now::Ready(DepositShown {
            instance,
            title: found.title,
            step: DepositStep::Start,
        }));
    };
    let view = side.desk.view(side.actor, deposit, "")?;
    let state = view.deposit.state;
    if state == DepositState::Published {
        return Ok(Now::Published);
    }
    let missing = missing(&view);
    if !missing.is_empty() {
        return Ok(Now::Missing(state, missing));
    }
    let mut files: Vec<&FileHead> = view.deposit.files.values().collect();
    files.sort_by_key(|file| file.rank());
    Ok(Now::Ready(DepositShown {
        instance,
        title: view.title,
        step: DepositStep::Publish {
            deposit,
            again: state == DepositState::Withdrawn,
            files: files.into_iter().map(listed).collect(),
        },
    }))
}

impl DepositShown {
    /// Does it, when the deposit still is as this shows it. A new deposit is `new`.
    ///
    /// # Errors
    /// When the repository cannot be read or written, or the main file is damaged.
    pub fn carry_out(&self, side: DepositSide<'_>, new: DepositId) -> Result<DepositDone> {
        match look(side, self.instance) {
            Ok(Now::Ready(now)) if now.step == self.step => {}
            Ok(_) | Err(RepositoryError::InstanceNotFound | RepositoryError::NotVisible) => {
                return Ok(DepositDone::Changed);
            }
            Err(error) => return Err(error),
        }
        let done = match &self.step {
            DepositStep::Start => side.desk.draft(side.actor, new, self.instance),
            DepositStep::Publish { deposit, .. } => {
                side.desk.change(side.actor, *deposit, DeskEdit::Publish)
            }
        };
        match done {
            Ok(()) => Ok(DepositDone::Done),
            // It changed between the look and the step.
            Err(
                RepositoryError::DepositAlreadyExists
                | RepositoryError::InstanceNotFound
                | RepositoryError::NotVisible
                | RepositoryError::InvalidState
                | RepositoryError::VersionConflict,
            ) => Ok(DepositDone::Changed),
            Err(error) => Err(error),
        }
    }

    /// What the model reads, besides the record and the screen.
    fn told(&self) -> Value {
        match &self.step {
            DepositStep::Start => json!({
                "deposit": "none",
                "next_step": "start a deposit, as a draft that only the staff see",
                "after_it": "the person sends the files on the screen of the deposit",
                "changed_so_far": 0,
            }),
            DepositStep::Publish { again, files, .. } => {
                let open = |file: &&DepositFile| file.public && file.version.is_some();
                json!({
                    "deposit": name(if *again { DepositState::Withdrawn } else { DepositState::Draft }),
                    "next_step": "publish it",
                    "files": files.len(),
                    "files_anybody_may_open_then": files.iter().filter(open).count(),
                    "changed_so_far": 0,
                })
            }
        }
    }
}

const fn name(state: DepositState) -> &'static str {
    match state {
        DepositState::Draft => "draft",
        DepositState::Published => "published",
        DepositState::Withdrawn => "withdrawn",
    }
}

pub(super) fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["record"],
        "properties": {
            "record": { "type": "string", "description": "A reference from this conversation, such as r1." }
        }
    })
}

/// What the model asked.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Asked {
    record: String,
}

pub(super) fn run(tools: &Toolbox<'_>, references: &mut References, asked: &Asked) -> Outcome {
    let reference = asked.record.trim();
    let instance = references
        .record(reference)
        .ok_or_else(|| Refused::because("no record of this conversation has this reference"))?;
    let side = tools
        .deposits
        .ok_or_else(|| Refused::because("this library does not keep digital files here"))?;
    let now = match look(side, instance) {
        Ok(now) => now,
        Err(RepositoryError::InstanceNotFound | RepositoryError::NotVisible) => {
            return Err(Refused::because("this record is no longer in the catalog").into());
        }
        Err(_) => return Err(Stopped::Unavailable),
    };
    let (mut content, shown) = match now {
        Now::Ready(shown) => (shown.told(), Some(Shown::Deposit(Box::new(shown)))),
        Now::Missing(state, missing) => (
            json!({ "deposit": name(state), "cannot_be_published_yet": true, "missing": missing }),
            None,
        ),
        Now::Published => (json!({ "deposit": name(DepositState::Published) }), None),
    };
    if let Some(fields) = content.as_object_mut() {
        let screen = references.of_place(tools.guide.deposit(instance));
        fields.insert("record".to_owned(), json!(reference));
        fields.insert("screen".to_owned(), json!(screen));
    }
    Ok((content, shown))
}
