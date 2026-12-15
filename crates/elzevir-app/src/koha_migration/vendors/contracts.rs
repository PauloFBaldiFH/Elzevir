// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's contracts (`aqcontract`) for the switch, fitted to the rules of item 21
//! (docs/specs/acquisitions/vendors.md, item 25.6).

use std::collections::BTreeMap;

use elzevir_domain::acquisitions::contract::{
    ContractDraft, MAX_CONTRACT_DESCRIPTION, MAX_CONTRACT_NAME,
};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::super::dump::{Row, Table};
use super::super::{KohaPlan, date, number, text};
use super::cut;

/// A row of `aqcontract`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaContractRow {
    /// `contractnumber`, Koha's key.
    pub id: u64,
    /// `booksellerid`, its vendor.
    pub vendor: u64,
    /// `contractname`.
    pub name: Option<String>,
    /// `contractdescription`.
    pub description: Option<String>,
    /// `contractstartdate`.
    pub start: Option<Date>,
    /// `contractenddate`.
    pub end: Option<Date>,
}

/// A Koha contract, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaContract {
    /// Koha's `contractnumber`, kept at the edge so task 11.4 maps baskets to it.
    pub koha_id: u64,
    /// The contract, fitted to item 21.
    pub contract: ContractDraft,
}

/// What fitting the contracts fitted or left out, by count (item 25.6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContractsRead {
    /// Names cut to 50 characters.
    pub names_cut: usize,
    /// Contracts without a name, named "Contract N" with Koha's number.
    pub names_given: usize,
    /// Descriptions cut to 2,000 characters.
    pub descriptions_cut: usize,
    /// Contracts with one day missing, given the other.
    pub days_given: usize,
    /// Contracts ending before they start, ended on their start day.
    pub ends_moved: usize,
    /// Contracts without either day, left out, by Koha number.
    pub without_days: Vec<u64>,
    /// Contracts whose vendor is not in the dump.
    pub orphan: usize,
}

/// Reads `aqcontract` into the plan, by Koha number.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = tables.get(&Table::Contracts).map_or(&[][..], Vec::as_slice);
    let contracts = &mut plan.vendor_extras.contracts;
    *contracts = rows
        .iter()
        .filter_map(|row| {
            Some(KohaContractRow {
                id: number(text(row, "contractnumber").as_deref())?,
                vendor: number(text(row, "booksellerid").as_deref())?,
                name: text(row, "contractname"),
                description: text(row, "contractdescription"),
                start: date(text(row, "contractstartdate").as_deref()),
                end: date(text(row, "contractenddate").as_deref()),
            })
        })
        .collect();
    contracts.sort_by_key(|row| row.id);
}

/// A vendor's contracts in Koha's order, fitted to item 21: a name cut to 50 characters,
/// a missing name as "Contract N", a missing day as the other day and an end before the
/// start as the start day, each counted; one without either day is left out.
pub(super) fn fitted(rows: &[&KohaContractRow], read: &mut ContractsRead) -> Vec<KohaContract> {
    let mut contracts = Vec::new();
    for row in rows {
        let (start, end) = match (row.start, row.end) {
            (Some(start), Some(end)) if end < start => {
                read.ends_moved += 1;
                (start, start)
            }
            (Some(start), Some(end)) => (start, end),
            (Some(day), None) | (None, Some(day)) => {
                read.days_given += 1;
                (day, day)
            }
            (None, None) => {
                read.without_days.push(row.id);
                continue;
            }
        };
        let name = row.name.as_deref().map_or_else(
            || {
                read.names_given += 1;
                format!("Contract {}", row.id)
            },
            |name| cut(name, MAX_CONTRACT_NAME, &mut read.names_cut),
        );
        let description = cut(
            row.description.as_deref().unwrap_or_default(),
            MAX_CONTRACT_DESCRIPTION,
            &mut read.descriptions_cut,
        );
        contracts.push(KohaContract {
            koha_id: row.id,
            contract: ContractDraft {
                name,
                description,
                start: Some(start),
                end: Some(end),
            },
        });
    }
    contracts
}
