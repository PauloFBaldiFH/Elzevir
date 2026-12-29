// SPDX-License-Identifier: GPL-3.0-or-later
//! The form that adds or edits a fund on a budget's page (docs/specs/acquisitions/
//! budgets.md, items 9 to 12).

use std::collections::BTreeSet;

use elzevir_app::budgets::{BudgetCommand, FundDraft, FundLine};
use elzevir_app::catalog::Named;
use elzevir_app::read_mark::ReadMark;
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::amount::{Amount, DecimalMark, NumberRefusal};
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::fund::{Fund, FundAccess, FundCode, FundId, Percent};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{FundChoice, FundForm, I18n};

use crate::budgets::{amount_field, decimal_mark};

/// The rules a fund may follow, in the order the form offers them.
pub(crate) const ACCESS: [FundAccess; 4] = [
    FundAccess::Anyone,
    FundAccess::Owner,
    FundAccess::OwnerUsersBranch,
    FundAccess::OwnerUsers,
];

/// Most staff members a fund may name as its users, as a form limit.
const MAX_USERS: usize = 500;

/// A staff member the form may name: id and login.
pub(crate) type StaffName = (StaffId, String);

/// A percentage as its field shows it: `90`, `12.5`.
pub(crate) fn percent_field(t: &I18n, percent: Percent) -> String {
    let mark = match decimal_mark(t) {
        DecimalMark::Comma => ',',
        DecimalMark::Point => '.',
    };
    let hundredths = percent.hundredths();
    let fraction = format!("{:02}", hundredths % 100);
    match fraction.trim_end_matches('0') {
        "" => (hundredths / 100).to_string(),
        kept => format!("{}{mark}{kept}", hundredths / 100),
    }
}

/// The form's fields as posted, also used to fill the form again after a refusal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FundFields {
    pub(crate) csrf: String,
    pub(crate) editing: Option<i64>,
    pub(crate) code: String,
    pub(crate) name: String,
    pub(crate) parent: String,
    pub(crate) branch: String,
    pub(crate) allocated: String,
    pub(crate) warn_percent: String,
    pub(crate) warn_amount: String,
    pub(crate) notes: String,
    pub(crate) owner: String,
    pub(crate) access: String,
    pub(crate) users: Vec<String>,
    /// The branch the staff member works at, which a fund's rule may name.
    pub(crate) desk: String,
    /// The mark of the fund as the form read it (budgets.md, item 28).
    pub(crate) read: String,
}

/// Why the form could not become a fund, before the writer saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldProblem {
    /// A select or box sent a value the page never offers.
    Choice,
    Code,
    Allocated(NumberRefusal),
    WarnPercent(NumberRefusal),
    WarnAmount(NumberRefusal),
}

/// An optional number chosen in a select: empty is none.
pub(crate) fn chosen(text: &str) -> Result<Option<i64>, FieldProblem> {
    if text.is_empty() {
        return Ok(None);
    }
    text.parse().map(Some).map_err(|_| FieldProblem::Choice)
}

impl FundFields {
    /// The fields as posted; `None` for a field the form never sends or too many users.
    pub(crate) fn posted(pairs: Vec<(String, String)>) -> Option<Self> {
        let mut fields = Self::default();
        for (name, value) in pairs {
            let slot = match name.as_str() {
                "users" => {
                    fields.users.push(value);
                    continue;
                }
                "editing" => {
                    fields.editing = chosen(&value).ok()?;
                    continue;
                }
                "csrf" => &mut fields.csrf,
                "code" => &mut fields.code,
                "name" => &mut fields.name,
                "parent" => &mut fields.parent,
                "branch" => &mut fields.branch,
                "allocated" => &mut fields.allocated,
                "warn_percent" => &mut fields.warn_percent,
                "warn_amount" => &mut fields.warn_amount,
                "notes" => &mut fields.notes,
                "owner" => &mut fields.owner,
                "access" => &mut fields.access,
                "desk" => &mut fields.desk,
                "read" => &mut fields.read,
                _ => return None,
            };
            *slot = value;
        }
        (fields.users.len() <= MAX_USERS).then_some(fields)
    }

    /// The fields of a stored fund, for its edit form.
    pub(crate) fn of(t: &I18n, line: &FundLine, desk: &str) -> Self {
        let fund = &line.draft.fund;
        Self {
            csrf: String::new(),
            editing: Some(line.id.0),
            code: fund.code.as_str().to_owned(),
            name: fund.name.clone(),
            parent: fund.parent.map(|id| id.0.to_string()).unwrap_or_default(),
            branch: fund.branch.map(|id| id.0.to_string()).unwrap_or_default(),
            allocated: amount_field(t, fund.allocated),
            warn_percent: fund
                .warn_percent
                .map(|percent| percent_field(t, percent))
                .unwrap_or_default(),
            warn_amount: fund
                .warn_amount
                .map(|amount| amount_field(t, amount))
                .unwrap_or_default(),
            notes: fund.notes.clone(),
            owner: line
                .draft
                .owner
                .map(|id| id.0.to_string())
                .unwrap_or_default(),
            access: fund.access.as_str().to_owned(),
            users: line.draft.users.iter().map(|id| id.0.to_string()).collect(),
            desk: desk.to_owned(),
            read: ReadMark::of(&line.draft).as_str().to_owned(),
        }
    }

    /// An empty form for a fund under `parent`.
    pub(crate) fn under(parent: Option<i64>, desk: &str) -> Self {
        Self {
            parent: parent.map(|id| id.to_string()).unwrap_or_default(),
            access: FundAccess::Anyone.as_str().to_owned(),
            desk: desk.to_owned(),
            ..Self::default()
        }
    }

    /// The command the form asks for, or the field that is wrong.
    pub(crate) fn command(
        &self,
        mark: DecimalMark,
        budget: BudgetId,
    ) -> Result<BudgetCommand, FieldProblem> {
        let code = FundCode::parse(&self.code).map_err(|_| FieldProblem::Code)?;
        let warn_amount = if self.warn_amount.trim().is_empty() {
            None
        } else {
            Some(Amount::parse(&self.warn_amount, mark).map_err(FieldProblem::WarnAmount)?)
        };
        let users = self
            .users
            .iter()
            .map(|id| id.parse().map(StaffId).map_err(|_| FieldProblem::Choice))
            .collect::<Result<BTreeSet<_>, _>>()?;
        let fund = Fund {
            code,
            name: self.name.clone(),
            parent: chosen(&self.parent)?.map(FundId),
            branch: chosen(&self.branch)?.map(BranchId),
            allocated: Amount::parse(&self.allocated, mark).map_err(FieldProblem::Allocated)?,
            warn_percent: Percent::parse(&self.warn_percent, mark)
                .map_err(FieldProblem::WarnPercent)?,
            warn_amount,
            notes: self.notes.clone(),
            access: FundAccess::from_name(&self.access).ok_or(FieldProblem::Choice)?,
        };
        let draft = FundDraft {
            fund,
            owner: chosen(&self.owner)?.map(StaffId),
            users,
        };
        let desk = chosen(&self.desk)?.map(BranchId);
        Ok(match self.editing {
            Some(id) => BudgetCommand::EditFund {
                id: FundId(id),
                draft,
                desk,
                read: ReadMark::sent(&self.read),
            },
            None => BudgetCommand::AddFund {
                budget,
                draft,
                desk,
            },
        })
    }
}

/// The text of a field problem.
pub(crate) fn problem_text(t: &I18n, problem: FieldProblem) -> String {
    match problem {
        FieldProblem::Choice => t.get("funds-error-unknown"),
        FieldProblem::Code => t.get("funds-error-code"),
        FieldProblem::Allocated(NumberRefusal::Malformed { .. })
        | FieldProblem::WarnAmount(NumberRefusal::Malformed { .. }) => t.get("funds-error-amount"),
        FieldProblem::Allocated(NumberRefusal::TooLarge)
        | FieldProblem::WarnAmount(NumberRefusal::TooLarge) => t.get("budgets-error-total-large"),
        FieldProblem::WarnPercent(_) => t.get("funds-error-percent"),
    }
}

/// The ids of `fund` and of every fund under it, read from the tree order: a fund's own
/// funds follow it until the depth returns to its own.
fn subtree(fund: FundId, ordered: &[(&FundLine, usize)]) -> BTreeSet<FundId> {
    let mut below = BTreeSet::new();
    let mut depth_of_fund = None;
    for (line, depth) in ordered {
        match depth_of_fund {
            None if line.id == fund => depth_of_fund = Some(*depth),
            Some(top) if *depth <= top => break,
            _ => {}
        }
        if depth_of_fund.is_some() {
            below.insert(line.id);
        }
    }
    below
}

/// A select's first choice, which means none.
fn none_choice(label: String, selected: bool) -> FundChoice {
    FundChoice {
        value: String::new(),
        label,
        selected,
    }
}

/// What the form's selects and boxes offer besides the funds.
pub(crate) struct Offered<'a> {
    /// The branches.
    pub(crate) branches: &'a [Named<BranchId>],
    /// The staff members who may be named: active ones, by login.
    pub(crate) staff: &'a [StaffName],
}

/// The form, its selects filled: a fund cannot go under itself or its own funds.
pub(crate) fn form(
    t: &I18n,
    fields: &FundFields,
    ordered: &[(&FundLine, usize)],
    offered: &Offered<'_>,
) -> FundForm {
    let editing = fields
        .editing
        .and_then(|id| ordered.iter().find(|(line, _)| line.id.0 == id));
    let below = editing.map_or_else(BTreeSet::new, |(line, _)| subtree(line.id, ordered));
    let mut parents = vec![none_choice(
        t.get("funds-no-parent"),
        fields.parent.is_empty(),
    )];
    parents.extend(
        ordered
            .iter()
            .filter(|(line, _)| !below.contains(&line.id))
            .map(|(line, depth)| FundChoice {
                value: line.id.0.to_string(),
                label: format!(
                    "{}{} – {}",
                    "\u{a0}\u{a0}".repeat(*depth),
                    line.draft.fund.code.as_str(),
                    line.draft.fund.name
                ),
                selected: fields.parent == line.id.0.to_string(),
            }),
    );
    let mut branches = vec![none_choice(
        t.get("funds-any-branch"),
        fields.branch.is_empty(),
    )];
    branches.extend(offered.branches.iter().map(|branch| FundChoice {
        value: branch.id.0.to_string(),
        label: branch.name.clone(),
        selected: fields.branch == branch.id.0.to_string(),
    }));
    let mut owners = vec![none_choice(
        t.get("funds-no-owner"),
        fields.owner.is_empty(),
    )];
    owners.extend(offered.staff.iter().map(|(id, login)| FundChoice {
        value: id.0.to_string(),
        label: login.clone(),
        selected: fields.owner == id.0.to_string(),
    }));
    let access = ACCESS
        .iter()
        .map(|access| FundChoice {
            value: access.as_str().to_owned(),
            label: t.get(&format!("funds-access-{}", access.as_str())),
            selected: fields.access == access.as_str(),
        })
        .collect();
    let users = offered
        .staff
        .iter()
        .map(|(id, login)| FundChoice {
            value: id.0.to_string(),
            label: login.clone(),
            selected: fields.users.contains(&id.0.to_string()),
        })
        .collect();
    FundForm {
        editing: editing.map(|(line, _)| (line.id.0, line.draft.fund.code.as_str().to_owned())),
        code: fields.code.clone(),
        name: fields.name.clone(),
        parents,
        branches,
        allocated: fields.allocated.clone(),
        warn_percent: fields.warn_percent.clone(),
        warn_amount: fields.warn_amount.clone(),
        notes: fields.notes.clone(),
        owners,
        access,
        users,
        desk: fields.desk.clone(),
        read: fields.read.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_posted_form_becomes_a_fund_with_its_people() {
        let fields = FundFields::posted(pairs(&[
            ("csrf", "x"),
            ("editing", "7"),
            ("code", " LIV "),
            ("name", "Livros"),
            ("allocated", "1.000,5"),
            ("warn_percent", "90"),
            ("owner", "3"),
            ("access", "owner_users_branch"),
            ("users", "4"),
            ("users", "5"),
            ("desk", "2"),
        ]))
        .unwrap();
        let Ok(BudgetCommand::EditFund {
            id, draft, desk, ..
        }) = fields.command(DecimalMark::Comma, BudgetId(1))
        else {
            panic!("expected an edit")
        };
        assert_eq!((id, desk), (FundId(7), Some(BranchId(2))));
        assert_eq!(draft.fund.access, FundAccess::OwnerUsersBranch);
        assert_eq!(draft.owner, Some(StaffId(3)));
        assert_eq!(draft.users, [StaffId(4), StaffId(5)].into());
        assert_eq!(draft.fund.allocated.millionths(), 1_000_500_000);
        assert_eq!(
            draft.fund.warn_percent.map(Percent::hundredths),
            Some(9_000)
        );

        assert_eq!(FundFields::posted(pairs(&[("role", "x")])), None);
        assert_eq!(FundFields::posted(pairs(&[("editing", "x")])), None);
        for (name, value) in [("parent", "x"), ("access", "everyone"), ("users", "ana")] {
            let mut odd = fields.clone();
            match name {
                "parent" => odd.parent = value.to_owned(),
                "access" => odd.access = value.to_owned(),
                _ => odd.users.push(value.to_owned()),
            }
            assert_eq!(
                odd.command(DecimalMark::Comma, BudgetId(1)),
                Err(FieldProblem::Choice),
                "{name}"
            );
        }
        let blank = FundFields {
            code: " ".to_owned(),
            ..fields
        };
        assert_eq!(
            blank.command(DecimalMark::Comma, BudgetId(1)),
            Err(FieldProblem::Code)
        );
    }

    #[test]
    fn percentages_show_as_typed() {
        let t = I18n::portuguese().unwrap();
        let shown = |hundredths| percent_field(&t, Percent::from_hundredths(hundredths).unwrap());
        assert_eq!(shown(9_000), "90");
        assert_eq!(shown(1_250), "12,5");
        assert_eq!(shown(5), "0,05");
    }
}
