// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/relatorios/unidades`: what waits for the staff at each branch, side by side, for
//! who coordinates a network (docs/specs/operations/branch-groups.md, items 13 to 17).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::CodeLists;
use elzevir_app::enrolments_ending::EndingFilter;
use elzevir_app::loans::LoanDesk;
use elzevir_app::pending::{CirculationWork, HubPending};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::transfers::{BranchWork, is_late};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{DeskOption, I18n, NetworkLine, NetworkNumber, StaffNetwork};
use jiff::Zoned;
use serde::Deserialize;

use crate::circulation::open_for;
use crate::screens::Screen;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/relatorios/unidades";

/// What was read of one branch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Work {
    circulation: CirculationWork,
    /// The Items sent from it on no shipment.
    unlisted: u64,
    /// The Items on their way to it, and those of them that are late.
    coming: u64,
    late: u64,
    /// The enrolments about to end; nothing when the library asks for no warning.
    ending: u64,
}

/// At which branches the list of a column opens for an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opens {
    /// At any.
    Anywhere,
    /// Where it sees the patrons, since the list names them.
    WherePatronsAreSeen,
    /// Where it works, since the list is of what is done there.
    WhereItWorks,
}

/// A column of the page: a list of work and how many lines it has at a branch.
struct Column {
    /// The list, whose name is the heading and whose access test shows the column.
    route: &'static str,
    /// The heading, when it is not the name of the list.
    heading: Option<&'static str>,
    opens: Opens,
    count: fn(&Work) -> u64,
}

const COLUMNS: [Column; 9] = [
    Column {
        route: crate::holds_to_pull::PATH,
        heading: None,
        opens: Opens::WherePatronsAreSeen,
        count: |work| work.circulation.holds_to_pull,
    },
    Column {
        route: crate::waiting_holds::PATH,
        heading: None,
        opens: Opens::WherePatronsAreSeen,
        count: |work| work.circulation.waiting_holds,
    },
    Column {
        route: crate::overdue_loans::PATH,
        heading: None,
        opens: Opens::Anywhere,
        count: |work| work.circulation.overdue,
    },
    Column {
        route: crate::claims_to_look_for::PATH,
        heading: None,
        opens: Opens::Anywhere,
        count: |work| work.circulation.claimed_items,
    },
    Column {
        route: crate::loan_notes::PATH,
        heading: None,
        opens: Opens::WherePatronsAreSeen,
        count: |work| work.circulation.loan_notes,
    },
    Column {
        route: crate::branch_shipments::PATH,
        heading: Some("network-unlisted"),
        opens: Opens::WhereItWorks,
        count: |work| work.unlisted,
    },
    Column {
        route: TRANSFERS,
        heading: Some("network-coming"),
        opens: Opens::WhereItWorks,
        count: |work| work.coming,
    },
    Column {
        route: TRANSFERS,
        heading: Some("network-page-late"),
        opens: Opens::WhereItWorks,
        count: |work| work.late,
    },
    Column {
        route: crate::enrolments_ending::PATH,
        heading: None,
        opens: Opens::WherePatronsAreSeen,
        count: |work| work.ending,
    },
];

const TRANSFERS: &str = "/equipe/circulacao/transferencias";

/// Query string of the page: the group, or every branch.
#[derive(Deserialize)]
pub(crate) struct NetworkParams {
    #[serde(default)]
    grupo: String,
}

/// The ports the page reads.
struct Ports {
    pending: Arc<dyn HubPending>,
    loans: Arc<dyn LoanDesk>,
    ending: Option<EndingFilter>,
    late_after: u32,
}

/// Reads the work of each of `branches`; `None` when anything cannot be read, since a sum
/// that leaves a branch out would be false.
fn read(ports: &Ports, actor: StaffId, now: &Zoned, branches: &[BranchId]) -> Option<Vec<Work>> {
    let travelling: BTreeMap<i64, BranchWork> = ports
        .loans
        .network_work()
        .ok()?
        .into_iter()
        .map(|work| (work.branch.0, work))
        .collect();
    let whole = |number: usize| u64::try_from(number).unwrap_or(u64::MAX);
    let today = now.date();
    branches
        .iter()
        .map(|branch| {
            let circulation = ports
                .pending
                .circulation_work(actor, now, Some(*branch))
                .ok()?;
            let ending = match ports.ending {
                Some(filter) => ports
                    .pending
                    .enrolments_ending_count(EndingFilter {
                        branch: Some(*branch),
                        ..filter
                    })
                    .ok()?,
                None => 0,
            };
            let travelling = travelling.get(&branch.0);
            let coming = travelling.map_or(&[][..], |work| &work.coming);
            Some(Work {
                circulation,
                unlisted: travelling.map_or(0, |work| u64::from(work.unlisted)),
                coming: whole(coming.len()),
                late: whole(
                    coming
                        .iter()
                        .filter(|sent| is_late(sent, ports.late_after, today))
                        .count(),
                ),
                ending,
            })
        })
        .collect()
}

/// The branches of the page: those of `group`, or every one, that `granted` has, by name;
/// with the groups that have any of them.
fn chosen(codes: &CodeLists, granted: &[BranchId], group: Option<i64>) -> Chosen {
    let groups: Vec<_> = codes
        .groups
        .iter()
        .filter(|group| (group.content.branches.iter()).any(|branch| granted.contains(branch)))
        .collect();
    let of = group.and_then(|id| codes.groups.iter().find(|group| group.id.0 == id));
    Chosen {
        branches: codes
            .branches
            .iter()
            .filter(|branch| granted.contains(&branch.id))
            .filter(|branch| of.is_none_or(|of| of.content.branches.contains(&branch.id)))
            .map(|branch| (branch.id, branch.name.clone()))
            .collect(),
        groups: groups
            .into_iter()
            .map(|group| DeskOption {
                id: group.id.0,
                name: group.content.name.clone(),
                selected: Some(group.id.0) == group_id(of),
            })
            .collect(),
    }
}

fn group_id(group: Option<&elzevir_app::branch_groups::StoredGroup>) -> Option<i64> {
    group.map(|group| group.id.0)
}

struct Chosen {
    branches: Vec<(BranchId, String)>,
    groups: Vec<DeskOption>,
}

/// Where the lists of the columns open for this account; `None` for every branch.
struct Doors {
    works: Vec<i64>,
    sees: Option<BTreeMap<i64, String>>,
}

impl Doors {
    fn open(&self, opens: Opens, branch: BranchId) -> bool {
        match opens {
            Opens::Anywhere => true,
            Opens::WherePatronsAreSeen => {
                (self.sees.as_ref()).is_none_or(|sees| sees.contains_key(&branch.0))
            }
            Opens::WhereItWorks => self.works.contains(&branch.0),
        }
    }
}

/// The columns whose lists this account opens, with the screen of each.
fn columns(state: &AppState, session: &ActiveSession) -> Vec<(&'static Column, &'static Screen)> {
    COLUMNS
        .iter()
        .filter_map(|column| {
            let screen = crate::generated::staff_screens::SCREENS
                .iter()
                .find(|screen| screen.route == column.route)?;
            (screen.allowed)(state, session).then_some((column, screen))
        })
        .collect()
}

fn page(
    t: &I18n,
    chosen: Chosen,
    work: &[Work],
    columns: &[(&Column, &Screen)],
    doors: &Doors,
) -> StaffNetwork {
    let number = |column: &Column, branch: BranchId, work: &Work| NetworkNumber {
        count: (column.count)(work),
        href: doors
            .open(column.opens, branch)
            .then(|| format!("{}?biblioteca={}", column.route, branch.0)),
    };
    StaffNetwork {
        headings: columns
            .iter()
            .map(|(column, screen)| t.get(column.heading.unwrap_or(screen.name_key)))
            .collect(),
        totals: columns
            .iter()
            .map(|(column, _)| work.iter().map(column.count).fold(0, u64::saturating_add))
            .collect(),
        lines: chosen
            .branches
            .into_iter()
            .zip(work)
            .map(|((branch, name), work)| NetworkLine {
                name,
                numbers: columns
                    .iter()
                    .map(|(column, _)| number(column, branch, work))
                    .collect(),
            })
            .collect(),
        groups: chosen.groups,
        scope: None,
    }
}

/// `GET /equipe/relatorios/unidades?grupo=`: the report branches of the account
/// (reports.md, "Report branches"), or those of them in a group.
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<NetworkParams>,
) -> Response {
    let (session, _, loans) = match open_for(&state, &headers, Permission::OperateDesk) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (Some(pending), Some(profiles)) = (state.pending.clone(), state.staff_profiles.clone())
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let policy = match crate::policy_in_force::read(&state).await {
        Ok(policy) => policy,
        Err(status) => return status.into_response(),
    };
    let doors = Doors {
        works: crate::active_branch::branches(&state, &session)
            .await
            .iter()
            .map(|branch| branch.id)
            .collect(),
        sees: crate::patron_sight::seen(&state, &session).await,
    };
    let columns = columns(&state, &session);
    let ports = Ports {
        pending,
        loans,
        ending: crate::enrolments_ending::warned(&state, &policy).await,
        late_after: policy.transfer_late_after_days().value,
    };
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let now = jiff::Timestamp::now().to_zoned(state.inner.config.time_zone.clone());
    let (actor, group) = (session.identity.id, params.grupo.trim().parse().ok());
    let read = tokio::task::spawn_blocking(move || {
        let granted: Vec<BranchId> = profiles
            .report_branches(actor)
            .ok()?
            .into_iter()
            .flat_map(|(_, branches)| branches)
            .filter(|branch| branch.granted)
            .map(|branch| branch.id)
            .collect();
        let chosen = chosen(&catalog.codes().ok()?, &granted, group);
        let branches: Vec<BranchId> = chosen.branches.iter().map(|branch| branch.0).collect();
        Some((
            read(&ports, actor, &now, &branches)?,
            chosen,
            granted.is_empty(),
        ))
    })
    .await;
    let Ok(Some((work, chosen, none_granted))) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let page = StaffNetwork {
        scope: none_granted.then(|| t.get("reports-branches-none")),
        ..page(t, chosen, &work, &columns, &doors)
    };
    render(&page.with(t))
}

#[cfg(test)]
mod tests {
    use elzevir_app::branch_groups::{BranchGroupId, GroupContent, StoredGroup};
    use elzevir_app::catalog::Named;

    use super::*;

    fn codes() -> CodeLists {
        let group = |id, name: &str, branches: &[i64]| StoredGroup {
            id: BranchGroupId(id),
            content: GroupContent {
                name: name.to_owned(),
                holds: false,
                returns: false,
                public_search: false,
                staff_search: false,
                patrons_seen: false,
                items_changed: false,
                branches: branches.iter().copied().map(BranchId).collect(),
            },
        };
        CodeLists {
            branches: [(1, "Central"), (2, "Park"), (3, "Village")]
                .map(|(id, name)| Named {
                    id: BranchId(id),
                    name: name.to_owned(),
                })
                .into(),
            groups: vec![group(7, "Downtown", &[1, 2]), group(8, "Hills", &[3])],
            ..CodeLists::default()
        }
    }

    #[test]
    fn a_group_shows_only_the_report_branches_of_the_account() {
        let names = |chosen: &Chosen| -> Vec<String> {
            chosen
                .branches
                .iter()
                .map(|(_, name)| name.clone())
                .collect()
        };
        let granted = [BranchId(2), BranchId(1)];
        let every = chosen(&codes(), &granted, None);
        assert_eq!(names(&every), ["Central", "Park"]);
        // A group with none of them is not offered, and shows nothing when it is asked for.
        assert_eq!(every.groups.len(), 1);
        assert_eq!(names(&chosen(&codes(), &granted[..1], Some(7))), ["Park"]);
        assert!(chosen(&codes(), &granted, Some(8)).branches.is_empty());
        // One that is gone is every branch.
        assert_eq!(names(&chosen(&codes(), &granted, Some(9))).len(), 2);
    }

    #[test]
    fn a_number_opens_the_list_only_where_the_account_opens_it() {
        let doors = Doors {
            works: vec![1],
            sees: Some([(1, "Central".to_owned()), (2, "Park".to_owned())].into()),
        };
        let opens = |opens| [1, 2, 3].map(|branch| doors.open(opens, BranchId(branch)));
        assert_eq!(opens(Opens::Anywhere), [true; 3]);
        assert_eq!(opens(Opens::WherePatronsAreSeen), [true, true, false]);
        assert_eq!(opens(Opens::WhereItWorks), [true, false, false]);
    }
}
