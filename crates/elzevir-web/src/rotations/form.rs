// SPDX-License-Identifier: GPL-3.0-or-later
//! What a person sends from the page of a rotation.

use elzevir_app::rotations::{
    Rotation, RotationCommand, RotationDetails, RotationId, StageEntry, StageSeen,
};
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_web_templates::{BarBranch, RotationFields, StageFields};
use jiff::civil::Date;

/// Lines that add a stage.
const BLANK: usize = 3;

/// A stage, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct TypedStage {
    /// The stage; empty in a line that adds one.
    id: String,
    place: String,
    branch: String,
    days: String,
}

/// What a person sent.
#[derive(Debug, Default)]
pub(super) struct Typed {
    pub(super) csrf: String,
    row_version: i64,
    name: String,
    note: String,
    starts_again: bool,
    changes_home: bool,
    stages: Vec<TypedStage>,
    barcodes: String,
    items: Vec<ItemId>,
    pub(super) page: Option<usize>,
    /// `salvar`, `ligar`, `desligar`, `etapas`, `adicionar`, `tirar`, `manter:<Item>` or
    /// `remover`.
    pub(super) act: String,
}

/// Why no command came of a form.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum NoCommand {
    /// It is none of this page.
    Unknown,
    /// The days or the place of a stage are not a number.
    NotANumber,
}

impl Typed {
    /// The form; `None` when it is none of this page. The fields of a stage follow its
    /// number.
    pub(super) fn read(fields: Vec<(String, String)>) -> Option<Self> {
        let mut typed = Self::default();
        for (name, value) in fields {
            match name.as_str() {
                "csrf" => typed.csrf = value,
                "versao" => typed.row_version = value.parse().ok()?,
                "nome" => typed.name = value,
                "nota" => typed.note = value,
                "recomeca" => typed.starts_again = true,
                "muda" => typed.changes_home = true,
                "etapa" => typed.stages.push(TypedStage {
                    id: value,
                    ..TypedStage::default()
                }),
                "ordem" => typed.stages.last_mut()?.place = value,
                "unidade" => typed.stages.last_mut()?.branch = value,
                "dias" => typed.stages.last_mut()?.days = value,
                "codigos" => typed.barcodes = value,
                "exemplar" => typed.items.push(ItemId(value.parse().ok()?)),
                "pagina" => typed.page = value.parse().ok(),
                "acao" => typed.act = value,
                _ => return None,
            }
        }
        Some(typed)
    }

    /// The stages with a branch, in the order asked; the others are taken out.
    fn entries(&self) -> Result<Vec<StageEntry>, NoCommand> {
        let number = |text: &str| {
            text.trim()
                .parse::<u16>()
                .map_err(|_| NoCommand::NotANumber)
        };
        let mut placed = Vec::new();
        for stage in self.stages.iter().filter(|stage| !stage.branch.is_empty()) {
            let id = match stage.id.as_str() {
                "" => None,
                id => Some(id.parse().map_err(|_| NoCommand::Unknown)?),
            };
            let branch = stage.branch.parse().map_err(|_| NoCommand::Unknown)?;
            let entry = StageEntry {
                id,
                branch: BranchId(branch),
                days: number(&stage.days)?,
            };
            placed.push((number(&stage.place)?, entry));
        }
        placed.sort_by_key(|(place, _)| *place);
        Ok(placed.into_iter().map(|(_, entry)| entry).collect())
    }

    fn details(&self) -> RotationDetails {
        RotationDetails {
            name: self.name.clone(),
            note: self.note.clone(),
            starts_again: self.starts_again,
            changes_home: self.changes_home,
        }
    }

    /// The command asked over `rotation`, or to add one.
    pub(super) fn command(
        &self,
        rotation: Option<RotationId>,
        today: Date,
    ) -> Result<RotationCommand, NoCommand> {
        let row_version = self.row_version;
        let Some(rotation) = rotation else {
            return match self.act.as_str() {
                "salvar" => Ok(RotationCommand::Add(self.details())),
                _ => Err(NoCommand::Unknown),
            };
        };
        Ok(match self.act.as_str() {
            "salvar" => RotationCommand::Change {
                rotation,
                row_version,
                details: self.details(),
            },
            act @ ("ligar" | "desligar") => RotationCommand::Switch {
                rotation,
                row_version,
                on: act == "ligar",
            },
            "etapas" => RotationCommand::SetStages {
                rotation,
                row_version,
                stages: self.entries()?,
            },
            "remover" => RotationCommand::Remove {
                rotation,
                row_version,
            },
            "adicionar" => RotationCommand::AddItems {
                rotation,
                barcodes: self.barcodes.lines().map(str::to_owned).collect(),
                today,
            },
            "tirar" => RotationCommand::RemoveItems {
                rotation,
                items: self.items.clone(),
            },
            act => {
                let item = act.strip_prefix("manter:").and_then(|id| id.parse().ok());
                RotationCommand::KeepLonger {
                    rotation,
                    item: ItemId(item.ok_or(NoCommand::Unknown)?),
                    today,
                }
            }
        })
    }

    /// The details typed, when they were what was sent.
    pub(super) fn fields(&self) -> Option<RotationFields> {
        (self.act == "salvar").then(|| fields(&self.details()))
    }

    /// The barcodes typed, when they were what was sent.
    pub(super) fn barcodes(&self) -> Option<String> {
        (self.act == "adicionar").then(|| self.barcodes.clone())
    }

    /// The stages typed, when they were what was sent.
    pub(super) fn stages(
        &self,
        kept: &Rotation,
        branches: &[(i64, String)],
    ) -> Option<Vec<StageFields>> {
        let of = |typed: &TypedStage| {
            let same = |seen: &&StageSeen| seen.stage.id.0.to_string() == typed.id;
            StageFields {
                id: typed.id.clone(),
                place: typed.place.trim().parse().unwrap_or_default(),
                branches: offered(branches, typed.branch.parse().ok()),
                days: typed.days.clone(),
                items: kept.stages.iter().find(same).map_or(0, |seen| seen.items),
            }
        };
        (self.act == "etapas").then(|| self.stages.iter().map(of).collect())
    }
}

/// What is said of a rotation, as the form holds it.
pub(super) fn fields(details: &RotationDetails) -> RotationFields {
    RotationFields {
        name: details.name.clone(),
        note: details.note.clone(),
        starts_again: details.starts_again,
        changes_home: details.changes_home,
    }
}

fn offered(branches: &[(i64, String)], chosen: Option<i64>) -> Vec<BarBranch> {
    (branches.iter())
        .map(|(id, name)| BarBranch {
            id: *id,
            name: name.clone(),
            selected: Some(*id) == chosen,
        })
        .collect()
}

/// The stages of a rotation, and the lines that add one.
pub(super) fn stages(kept: &Rotation, branches: &[(i64, String)]) -> Vec<StageFields> {
    let kept = kept.stages.iter().map(|seen| {
        let (id, branch) = (seen.stage.id.0.to_string(), Some(seen.stage.branch.0));
        (id, branch, seen.stage.days.to_string(), seen.items)
    });
    let blank = std::iter::repeat_with(|| (String::new(), None, String::new(), 0)).take(BLANK);
    (1..)
        .zip(kept.chain(blank))
        .map(|(place, (id, branch, days, items))| StageFields {
            id,
            place,
            branches: offered(branches, branch),
            days,
            items,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(fields: &[(&str, &str)]) -> Option<Typed> {
        let fields = fields.iter();
        Typed::read(
            fields
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
        )
    }

    const ROTATION: Option<RotationId> = Some(RotationId(4));

    fn asked(fields: &[(&str, &str)]) -> Result<RotationCommand, NoCommand> {
        read(fields)
            .unwrap()
            .command(ROTATION, jiff::civil::date(2027, 1, 4))
    }

    #[test]
    fn the_stages_come_in_the_order_asked_and_one_without_a_branch_goes() {
        let command = asked(&[
            ("acao", "etapas"),
            ("versao", "2"),
            ("etapa", "7"),
            ("ordem", "2"),
            ("unidade", "1"),
            ("dias", "30"),
            ("etapa", "8"),
            ("ordem", "3"),
            ("unidade", ""),
            ("dias", "10"),
            ("etapa", ""),
            ("ordem", "1"),
            ("unidade", "3"),
            ("dias", " 15 "),
        ]);
        let stage = |id, branch, days| StageEntry {
            id,
            branch: BranchId(branch),
            days,
        };
        assert_eq!(
            command,
            Ok(RotationCommand::SetStages {
                rotation: RotationId(4),
                row_version: 2,
                stages: vec![stage(None, 3, 15), stage(Some(7), 1, 30)],
            })
        );
    }

    #[test]
    fn a_stage_without_days_is_told_and_what_is_not_of_the_page_is_refused() {
        let stage = [
            ("acao", "etapas"),
            ("etapa", ""),
            ("ordem", "1"),
            ("unidade", "3"),
            ("dias", ""),
        ];
        assert_eq!(asked(&stage), Err(NoCommand::NotANumber));
        assert_eq!(asked(&[("acao", "manter:x")]), Err(NoCommand::Unknown));
        assert_eq!(asked(&[("acao", "outro")]), Err(NoCommand::Unknown));
        assert!(read(&[("dias", "3")]).is_none());
        assert!(read(&[("outro", "3")]).is_none());
    }
}
