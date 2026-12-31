// SPDX-License-Identifier: GPL-3.0-or-later
//! Acquisitions: currencies, budgets and funds (docs/specs/acquisitions/budgets.md), vendors
//! and their contracts (docs/specs/acquisitions/vendors.md), baskets
//! and order lines (docs/specs/acquisitions/orders.md), and invoices
//! (docs/specs/acquisitions/receiving.md).
//! Purchase suggestions are in [`crate::suggestion`].

pub mod access;
pub mod adjustment;
pub mod agreement;
pub mod amount;
pub mod basket;
pub mod basket_group;
pub mod basket_totals;
pub mod budget;
pub mod budget_copy;
pub mod contract;
pub mod cost_per_use;
pub mod counter;
pub mod currency;
pub mod distribution;
pub mod donor;
pub mod fund;
pub mod gift;
pub mod invoice;
pub mod kbart;
pub mod late_order;
pub mod order_line;
pub mod order_price;
pub mod purchasing;
pub mod rate;
pub mod receipt;
pub mod receiving_price;
pub mod totals;
pub mod vendor;
