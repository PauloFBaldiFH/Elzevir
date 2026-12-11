// SPDX-License-Identifier: GPL-3.0-or-later
//! Acquisitions: currencies, budgets and funds, and later orders and invoices
//! (docs/specs/acquisitions/budgets.md). Purchase suggestions are in
//! [`crate::suggestion`].

pub mod amount;
pub mod budget;
pub mod budget_copy;
pub mod currency;
pub mod fund;
pub mod totals;
