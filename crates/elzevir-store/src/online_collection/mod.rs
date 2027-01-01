// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library subscribes to and does not keep, on `SQLite`
//! (docs/specs/acquisitions/electronic-resources.md).

mod access;
mod agreements;
mod costs;
mod koha;
mod loose;
mod packages;
mod platforms;
mod titles;
mod usage;

use std::collections::BTreeSet;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::modules::ElectronicResourcesUse;
use elzevir_app::online_collection::access::HeldTitle;
use elzevir_app::online_collection::agreements::{
    Agreement, AgreementId, AgreementPage, AgreementQuery, RelatedAgreement,
};
use elzevir_app::online_collection::costs::PackageCost;
use elzevir_app::online_collection::packages::{Package, PackageId, PackagePage, PackageQuery};
use elzevir_app::online_collection::platforms::{Platform, PlatformId, PlatformPage};
use elzevir_app::online_collection::titles::{
    ListSample, LoadedList, PackageTitle, TitleCounts, TitleId, TitlePage, TitleQuery,
};
use elzevir_app::online_collection::usage::{
    UsageLoad, UsagePage, UsageQuery, UsageYear, UsedTitleId, UsedTitleSheet,
};
use elzevir_app::online_collection::{
    OnlineCollection, OnlineCommand, OnlineCounts, OnlineError, OnlineOutput, OnlineRefusal,
    WarnedAgreement,
};
use elzevir_app::staff::StaffId;
use elzevir_app::vendors::VendorId;
use elzevir_domain::catalog::InstanceId;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, Row};

pub(crate) use access::{open_among, tell_all};
pub(crate) use costs::{move_payments, packages_paid_by};
pub(crate) use koha::bring;
pub(crate) use loose::announce_deletion;

use crate::cached::CachedStatements as _;
use crate::{
    CommandFailed, ElzevirHandler, ElzevirStore, Pending, StoreError, SubmitError, WriteTx,
};

type Failed = CommandFailed<WriteRefusal>;

fn refused(refusal: impl Into<OnlineRefusal>) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Online(refusal.into()))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// Applies one command inside the writer's transaction.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &OnlineCommand) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let output = match command {
        OnlineCommand::Agreement(command) => {
            OnlineOutput::Agreement(agreements::apply(connection, command)?)
        }
        OnlineCommand::Platform(command) => {
            OnlineOutput::Platform(platforms::apply(connection, command)?)
        }
        OnlineCommand::Package(command) => OnlineOutput::Package(packages::apply(tx, command)?),
        OnlineCommand::Titles(command) => OnlineOutput::Titles(titles::apply(connection, command)?),
        OnlineCommand::Usage(command) => OnlineOutput::Usage(usage::apply(connection, command)?),
        OnlineCommand::Cost(command) => OnlineOutput::Cost(costs::apply(tx, command)?),
        OnlineCommand::Refresh { today, instances } => {
            OnlineOutput::Refreshed(access::refresh(connection, *today, instances)?)
        }
    };
    loose::announce_after(tx, command, &output)?;
    Ok(WriteOutput::Online(output))
}

/// The migration of the online collection.
const VERSION: i64 = 491;

/// Migration 491: adds how many days before a date of an agreement the library is warned
/// (item 13).
pub(crate) fn add_columns(connection: &Connection, version: i64) -> rusqlite::Result<()> {
    if version != VERSION {
        return Ok(());
    }
    crate::circulation_columns::add_missing_to(
        connection,
        "technical_settings",
        &[(
            "online_notice_days",
            "ALTER TABLE technical_settings ADD COLUMN online_notice_days INTEGER
               CHECK (online_notice_days BETWEEN 0 AND 4294967295)",
        )],
    )
}

/// How many periods of agreements name the contract (item 8).
pub(crate) fn periods_of_contract(connection: &Connection, contract: i64) -> rusqlite::Result<u64> {
    count(
        connection,
        "SELECT count(*) FROM online_agreement_periods WHERE contract_id = ?1",
        contract,
    )
}

/// How many agreements, platforms, and packages name the vendor (item 14).
pub(crate) fn of_vendor(connection: &Connection, vendor: i64) -> rusqlite::Result<u64> {
    count(
        connection,
        "SELECT (SELECT count(*) FROM online_agreements WHERE vendor_id = ?1)
              + (SELECT count(*) FROM online_platforms WHERE vendor_id = ?1)
              + (SELECT count(*) FROM online_packages WHERE vendor_id = ?1)",
        vendor,
    )
}

/// What the library keeps in the module.
pub(crate) fn in_use(connection: &Connection) -> rusqlite::Result<ElectronicResourcesUse> {
    let counts = counts(connection)?;
    Ok(ElectronicResourcesUse {
        agreements: counts.agreements,
        packages: counts.packages,
    })
}

fn counts(connection: &Connection) -> rusqlite::Result<OnlineCounts> {
    connection.query_row_cached(
        "SELECT (SELECT count(*) FROM online_agreements), (SELECT count(*) FROM online_platforms),
                (SELECT count(*) FROM online_packages)",
        [],
        |row| {
            Ok(OnlineCounts {
                agreements: count_at(row, 0)?,
                platforms: count_at(row, 1)?,
                packages: count_at(row, 2)?,
            })
        },
    )
}

/// The one count that `sql` gives of `id`.
fn count(connection: &Connection, sql: &str, id: i64) -> rusqlite::Result<u64> {
    connection.query_row_cached(sql, [id], |row| count_at(row, 0))
}

/// A count, which is never negative.
fn count_at(row: &Row<'_>, column: usize) -> rusqlite::Result<u64> {
    Ok(row.get::<_, i64>(column)?.unsigned_abs())
}

/// Whether there is a vendor of this number; none is always there.
fn has_vendor(connection: &Connection, vendor: Option<VendorId>) -> rusqlite::Result<bool> {
    let Some(vendor) = vendor else {
        return Ok(true);
    };
    let found = count(
        connection,
        "SELECT count(*) FROM vendors WHERE id = ?1",
        vendor.0,
    )?;
    Ok(found > 0)
}

/// What the column `at` says, by `read`, which knows its names.
fn word<T>(row: &Row<'_>, at: usize, read: impl FnOnce(&str) -> Option<T>) -> rusqlite::Result<T> {
    let stored: String = row.get(at)?;
    read(&stored).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            at,
            Type::Text,
            format!("{stored:?} is not a word of this column").into(),
        )
    })
}

/// The day in the column `at`.
fn day(row: &Row<'_>, at: usize) -> rusqlite::Result<Option<Date>> {
    let stored: Option<String> = row.get(at)?;
    stored
        .map(|day| {
            day.parse().map_err(|error: jiff::Error| {
                rusqlite::Error::FromSqlConversionFailure(at, Type::Text, error.into())
            })
        })
        .transpose()
}

/// The day as stored.
fn said(day: Option<Date>) -> Option<String> {
    day.map(|day| day.to_string())
}

fn unavailable(error: impl std::fmt::Display) -> OnlineError {
    OnlineError::Unavailable(error.to_string())
}

impl OnlineCollection for ElzevirStore {
    fn counts(&self) -> Result<OnlineCounts, OnlineError> {
        self.readers().read(counts).map_err(unavailable)
    }

    fn warned(&self, today: Date, notice_days: u16) -> Result<Vec<WarnedAgreement>, OnlineError> {
        self.readers()
            .read(|connection| agreements::warned(connection, today, notice_days))
            .map_err(unavailable)
    }

    fn agreements(&self, query: &AgreementQuery) -> Result<AgreementPage, OnlineError> {
        self.readers()
            .read(agreements::lines)
            .map(|lines| elzevir_app::online_collection::agreements::page_of(lines, query))
            .map_err(unavailable)
    }

    fn agreement(&self, id: AgreementId) -> Result<Option<Agreement>, OnlineError> {
        self.readers()
            .read(|connection| agreements::one(connection, id))
            .map_err(unavailable)
    }

    fn related_to(&self, id: AgreementId) -> Result<Vec<RelatedAgreement>, OnlineError> {
        self.readers()
            .read(|connection| agreements::related_to(connection, id))
            .map_err(unavailable)
    }

    fn agreement_names(&self) -> Result<Vec<(AgreementId, String)>, OnlineError> {
        self.readers().read(agreements::names).map_err(unavailable)
    }

    fn platforms(&self, asked: &str, offset: usize) -> Result<PlatformPage, OnlineError> {
        self.readers()
            .read(platforms::all)
            .map(|all| elzevir_app::online_collection::platforms::page_of(all, asked, offset))
            .map_err(unavailable)
    }

    fn platform(&self, id: PlatformId) -> Result<Option<Platform>, OnlineError> {
        self.readers()
            .read(|connection| platforms::one(connection, id))
            .map_err(unavailable)
    }

    fn packages(&self, query: &PackageQuery) -> Result<PackagePage, OnlineError> {
        self.readers()
            .read(packages::all)
            .map(|all| elzevir_app::online_collection::packages::page_of(all, query))
            .map_err(unavailable)
    }

    fn package(&self, id: PackageId) -> Result<Option<Package>, OnlineError> {
        self.readers()
            .read(|connection| packages::one(connection, id))
            .map_err(unavailable)
    }

    fn package_titles(
        &self,
        package: PackageId,
        query: &TitleQuery,
    ) -> Result<TitlePage, OnlineError> {
        self.readers()
            .read(|connection| titles::titles(connection, package, query))
            .map_err(unavailable)
    }

    fn title_counts(&self, package: PackageId) -> Result<TitleCounts, OnlineError> {
        self.readers()
            .read(|connection| titles::counts(connection, package))
            .map_err(unavailable)
    }

    fn package_title(&self, id: TitleId) -> Result<Option<PackageTitle>, OnlineError> {
        self.readers()
            .read(|connection| titles::title(connection, id))
            .map_err(unavailable)
    }

    fn title_candidates(&self, id: TitleId) -> Result<Vec<(InstanceId, String)>, OnlineError> {
        self.readers()
            .read(|connection| titles::candidates(connection, id))
            .map_err(unavailable)
    }

    fn last_title_list(&self, package: PackageId) -> Result<Option<LoadedList>, OnlineError> {
        self.readers()
            .read(|connection| titles::last_list(connection, package))
            .map_err(unavailable)
    }

    fn title_list_sample(&self, list: &LoadedList) -> Result<ListSample, OnlineError> {
        self.readers()
            .read(|connection| titles::sample(connection, list))
            .map_err(unavailable)
    }

    fn last_usage_load(&self, platform: PlatformId) -> Result<Option<UsageLoad>, OnlineError> {
        self.readers()
            .read(|connection| usage::last_load(connection, platform))
            .map_err(unavailable)
    }

    fn usage_years(&self, platform: PlatformId) -> Result<Vec<UsageYear>, OnlineError> {
        self.readers()
            .read(|connection| usage::years(connection, platform))
            .map_err(unavailable)
    }

    fn usage(&self, platform: PlatformId, query: &UsageQuery) -> Result<UsagePage, OnlineError> {
        self.readers()
            .read(|connection| usage::usage(connection, platform, query))
            .map_err(unavailable)
    }

    fn package_cost(&self, id: PackageId) -> Result<Option<PackageCost>, OnlineError> {
        self.readers()
            .read(|connection| costs::cost(connection, id))
            .map_err(unavailable)
    }

    fn used_title(&self, id: UsedTitleId) -> Result<Option<UsedTitleSheet>, OnlineError> {
        self.readers()
            .read(|connection| usage::used_title(connection, id))
            .map_err(unavailable)
    }

    fn held_titles(&self, instance: InstanceId) -> Result<Vec<HeldTitle>, OnlineError> {
        self.readers()
            .read(|connection| access::held(connection, instance))
            .map_err(unavailable)
    }

    fn readable_now(&self, instances: &[InstanceId]) -> Result<BTreeSet<InstanceId>, OnlineError> {
        self.readers()
            .read(|connection| open_among(connection, instances))
            .map_err(unavailable)
    }

    fn loose_titles(&self, ids: &[TitleId]) -> Result<Vec<HeldTitle>, OnlineError> {
        self.readers()
            .read(|connection| loose::held(connection, ids))
            .map_err(unavailable)
    }

    fn follow_access(&self, today: Date) -> Result<u64, OnlineError> {
        let (mut told, mut after) = (0_u64, None);
        loop {
            let (turned, last) = self
                .readers()
                .read(|connection| access::turned(connection, today, after))
                .map_err(unavailable)?;
            for slice in turned.chunks(elzevir_app::online_collection::titles::SLICE) {
                let command = OnlineCommand::Refresh {
                    today,
                    instances: slice.to_vec(),
                };
                // Nobody asked for it: the calendar, or a change already recorded, did.
                if let OnlineOutput::Refreshed(count) =
                    answered(self.submit(WriteCommand::Online(command)))?
                {
                    told = told.saturating_add(u64::try_from(count).unwrap_or(u64::MAX));
                }
            }
            if last.is_none() {
                return Ok(told);
            }
            after = last;
        }
    }

    fn change_online(
        &self,
        actor: StaffId,
        command: OnlineCommand,
    ) -> Result<OnlineOutput, OnlineError> {
        answered(self.submit_as(actor.0, WriteCommand::Online(command)))
    }
}

/// Waits for the writer's answer.
fn answered(
    sent: Result<Pending<ElzevirHandler>, SubmitError>,
) -> Result<OnlineOutput, OnlineError> {
    let pending = sent.map_err(|error| match error {
        SubmitError::Busy => OnlineError::Busy,
        SubmitError::Closed => unavailable(error),
    })?;
    match pending.wait() {
        Ok(WriteOutput::Online(output)) => Ok(output),
        Ok(_) => Err(unavailable("another command's answer")),
        Err(CommandFailed::Rejected(WriteRefusal::Online(refusal))) => Err(refusal.into()),
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => Err(OnlineError::Denied),
        Err(failure) => Err(unavailable(failure)),
    }
}
