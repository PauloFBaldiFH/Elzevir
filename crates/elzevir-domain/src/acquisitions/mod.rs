// SPDX-License-Identifier: GPL-3.0-or-later
//! Acquisitions: currencies, budgets and funds (docs/specs/acquisitions/budgets.md), vendors
//! and their contracts (docs/specs/acquisitions/vendors.md), and later orders and invoices.
//! Purchase suggestions are in [`crate::suggestion`].

pub mod amount;
pub mod budget;
pub mod budget_copy;
pub mod contract;
pub mod currency;
pub mod fund;
pub mod purchasing;
pub mod rate;
pub mod totals;
pub mod vendor;
