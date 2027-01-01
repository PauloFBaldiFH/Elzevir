// SPDX-License-Identifier: GPL-3.0-or-later
//! Conversion of earlier plans into recipe drafts.
//!
//! Each conversion keeps every decision that has a place in a recipe and
//! lists the rest. A sheet profile's Item targets make a version 2 recipe;
//! nothing is dropped silently. The caller has already
//! bound the earlier plan to the batch (its own review accepted it), and
//! passes the members it was bound to.
use super::{
    Column, Decision, Engine, ForeignKey, Format, IGNORE, Mapping, Member, PENDING, PRESERVE,
    Reader, Recipe, RecipeError, Source, VERSION, VERSION_ITEMS, is_item_target, item_targets,
};
use crate::import::evidence::keys::mapping::Plan as JunctionPlan;
use crate::import::sheet::{Profile, description_targets};
use serde::Serialize;
use std::collections::BTreeSet;

/// One staged member as the earlier plan saw it.
#[derive(Clone, Copy)]
pub struct Staged<'a> {
    /// SHA-256 of the member's bytes.
    pub sha256: &'a str,
    /// Reader the earlier plan was reviewed with.
    pub reader: Reader,
    /// Header as decoded by that reader.
    pub header: &'a [String],
}

/// Why an earlier decision became `pending`.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// A Hub, unknown or (outside a sheet profile) Item target, which the
    /// recipe cannot hold.
    OutsideVersionOne,
    /// The same target was already given to an earlier column.
    Repeated,
}

/// A decision that did not carry over.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Unconverted {
    /// 1-based column of the subject member.
    pub position: usize,
    /// The earlier plan's target, from Elzevir's own vocabulary.
    pub target: String,
    /// Why it is now `pending`.
    pub reason: Reason,
}

/// A converted draft and what did not carry over.
#[derive(Debug)]
pub struct Conversion {
    /// The new recipe, checked by [`Recipe::validate`].
    pub recipe: Recipe,
    /// Decisions now `pending`, in column order.
    pub unconverted: Vec<Unconverted>,
    /// True when the subject member was chosen by default and needs review.
    pub subject_assumed: bool,
}

fn columns(header: &[String]) -> Vec<Column> {
    header
        .iter()
        .enumerate()
        .map(|(index, text)| Column {
            position: index + 1,
            header: text.clone(),
            null: Vec::new(),
            separator: None,
            trim: false,
            clean: None,
        })
        .collect()
}

pub(super) fn member(staged: &Staged<'_>) -> Member {
    Member {
        sha256: staged.sha256.to_owned(),
        reader: staged.reader,
        columns: columns(staged.header),
        primary_key: None,
        foreign_keys: None,
    }
}

pub(super) fn recipe(members: Vec<Member>, subject: usize, decisions: Vec<Decision>) -> Recipe {
    Recipe {
        recipe: Format::ElzevirImport,
        version: VERSION,
        engine: Engine::current(),
        source: Source { members },
        mapping: Mapping {
            fixed: std::collections::BTreeMap::default(),
            leave_out: Vec::new(),
            untitled: None,
            subject,
            columns: decisions,
            items: None,
            links: None,
            patrons: None,
        },
    }
}

/// Turns earlier targets into decisions, demoting what the recipe refuses. A sheet
/// profile's `ignore` stays `ignore`: nothing of the column is kept. `items` keeps
/// Item targets, which only a sheet profile can hold.
fn decide(targets: &[&str], items: bool) -> (Vec<Decision>, Vec<Unconverted>) {
    let mut allowed: BTreeSet<String> = description_targets().into_iter().collect();
    if items {
        allowed.extend(item_targets());
    }
    let mut used = BTreeSet::new();
    let mut unconverted = Vec::new();
    let decisions = targets
        .iter()
        .enumerate()
        .map(|(index, &target)| {
            let position = index + 1;
            let kept = match target {
                PRESERVE | IGNORE | PENDING => Ok(target),
                _ if !allowed.contains(target) => Err(Reason::OutsideVersionOne),
                _ if !used.insert(target) => Err(Reason::Repeated),
                _ => Ok(target),
            };
            let target = kept.unwrap_or_else(|reason| {
                unconverted.push(Unconverted {
                    position,
                    target: target.to_owned(),
                    reason,
                });
                PENDING
            });
            Decision {
                position,
                target: target.to_owned(),
            }
        })
        .collect();
    (decisions, unconverted)
}

fn finish(
    recipe: Recipe,
    unconverted: Vec<Unconverted>,
    subject_assumed: bool,
) -> Result<Conversion, RecipeError> {
    recipe.validate()?;
    Ok(Conversion {
        recipe,
        unconverted,
        subject_assumed,
    })
}

/// Converts the targets of a field plan (step 4g) for its bound member.
///
/// # Errors
/// [`RecipeError::Header`] when the plan does not cover the header, or the
/// first rule the converted recipe breaks.
pub fn from_field_plan(targets: &[String], staged: &Staged<'_>) -> Result<Conversion, RecipeError> {
    if targets.len() != staged.header.len() {
        return Err(RecipeError::Header { member: 1 });
    }
    let names: Vec<&str> = targets.iter().map(String::as_str).collect();
    let (decisions, unconverted) = decide(&names, false);
    finish(
        recipe(vec![member(staged)], 1, decisions),
        unconverted,
        false,
    )
}

/// Converts a sheet profile for the member it describes.
///
/// `ignore` stays `ignore`, `trim` moves to the source column, and Item targets
/// stay on the subject, which makes the recipe version 2.
///
/// # Errors
/// [`RecipeError::Header`] when the profile's positions or headers differ
/// from the member's header, or the first rule the recipe breaks.
pub fn from_sheet_profile(
    profile: &Profile,
    staged: &Staged<'_>,
) -> Result<Conversion, RecipeError> {
    let matches =
        profile.columns.len() == staged.header.len()
            && profile.columns.iter().zip(staged.header).enumerate().all(
                |(index, (column, text))| column.position == index + 1 && column.header == *text,
            );
    if !matches {
        return Err(RecipeError::Header { member: 1 });
    }
    let mut source = member(staged);
    for (column, from) in source.columns.iter_mut().zip(&profile.columns) {
        column.trim = from.trim;
    }
    let names: Vec<&str> = profile.columns.iter().map(|c| c.target.as_str()).collect();
    let (decisions, unconverted) = decide(&names, true);
    let mut recipe = recipe(vec![source], 1, decisions);
    if recipe
        .mapping
        .columns
        .iter()
        .any(|decision| is_item_target(&decision.target))
    {
        recipe.version = VERSION_ITEMS;
    }
    finish(recipe, unconverted, false)
}

/// Converts a junction plan (step 4f) for the members of its slots.
///
/// The junction's two references become foreign keys. The plan has no
/// mapping, so the first referenced parent becomes the subject with every
/// decision `pending`, and [`Conversion::subject_assumed`] is set.
///
/// # Errors
/// [`RecipeError::Members`] or [`RecipeError::Header`] when the slots do not
/// match the members, or the first rule the recipe breaks.
pub fn from_junction_plan(
    plan: &JunctionPlan,
    by_slot: &[Staged<'_>],
) -> Result<Conversion, RecipeError> {
    let widths: Vec<usize> = plan.widths().collect();
    if widths.len() != by_slot.len() {
        return Err(RecipeError::Members {
            count: by_slot.len(),
        });
    }
    let reader = Reader::for_delimiter(plan.delimiter());
    for (index, (width, staged)) in widths.iter().zip(by_slot).enumerate() {
        if staged.header.len() != *width || staged.reader != reader {
            return Err(RecipeError::Header { member: index + 1 });
        }
    }
    let mut members: Vec<Member> = by_slot.iter().map(member).collect();
    let foreign: Vec<ForeignKey> = plan
        .references()
        .map(|(columns, parent, key)| ForeignKey {
            columns: columns.to_vec(),
            member: parent,
            key: key.to_vec(),
            orphans: None,
            chosen: None,
        })
        .collect();
    let subject = foreign.first().map_or(1, |reference| reference.member);
    let junction = plan
        .junction_slot()
        .checked_sub(1)
        .and_then(|index| members.get_mut(index))
        .ok_or(RecipeError::Mapping(super::MappingProblem::Subject))?;
    junction.foreign_keys = Some(foreign);
    let width = subject
        .checked_sub(1)
        .and_then(|index| members.get(index))
        .map_or(0, |parent| parent.columns.len());
    let decisions = (1..=width)
        .map(|position| Decision {
            position,
            target: PENDING.to_owned(),
        })
        .collect();
    finish(recipe(members, subject, decisions), Vec::new(), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

    fn binding(digest: &str, width: usize) -> String {
        format!(r#"{{"header_sha256":"{digest}","width":{width},"records":"plain"}}"#)
    }

    fn junction() -> JunctionPlan {
        let json = format!(
            r#"{{"version":2,"origin_sha256":"{A}","delimiter":"comma",
            "layout":[{},{},{}],"junction_slot":3,
            "references":[{{"foreign":[1],"parent_slot":1,"key":[1]}},
                          {{"foreign":[2],"parent_slot":2,"key":[1]}}]}}"#,
            binding(A, 3),
            binding(B, 2),
            binding(C, 2)
        );
        JunctionPlan::parse(json.as_bytes()).unwrap()
    }

    fn header(names: &[&str]) -> Vec<String> {
        names.iter().map(|&n| n.to_owned()).collect()
    }

    #[test]
    fn junction_references_become_foreign_keys_on_a_pending_draft() {
        let works = header(&["id", "titulo", "ano"]);
        let authors = header(&["id", "nome"]);
        let links = header(&["obra", "autor"]);
        let by_slot = [
            Staged {
                sha256: A,
                reader: Reader::Csv,
                header: &works,
            },
            Staged {
                sha256: B,
                reader: Reader::Csv,
                header: &authors,
            },
            Staged {
                sha256: C,
                reader: Reader::Csv,
                header: &links,
            },
        ];
        let conversion = from_junction_plan(&junction(), &by_slot).unwrap();
        assert!(conversion.subject_assumed);
        let recipe = &conversion.recipe;
        assert_eq!(recipe.mapping.subject, 1);
        assert_eq!(recipe.mapping.columns.len(), 3);
        assert!(recipe.mapping.columns.iter().all(|d| d.target == PENDING));
        let keys = recipe.source.members[2].foreign_keys.as_ref().unwrap();
        assert_eq!(keys.len(), 2);
        assert_eq!((keys[0].member, keys[1].member), (1, 2));
        assert_eq!(recipe.status(), super::super::Status::Draft);

        let mut wrong = by_slot;
        wrong[1].reader = Reader::Tsv;
        assert_eq!(
            from_junction_plan(&junction(), &wrong).unwrap_err(),
            RecipeError::Header { member: 2 }
        );
        assert_eq!(
            from_junction_plan(&junction(), &by_slot[..2]).unwrap_err(),
            RecipeError::Members { count: 2 }
        );
    }
}
