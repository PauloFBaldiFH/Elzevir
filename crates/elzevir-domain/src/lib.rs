// SPDX-License-Identifier: GPL-3.0-or-later
//! Pure library domain: circulation, holds, fines and calendars. No I/O: time, rules and calendars are passed in.

#![forbid(unsafe_code)]

pub mod account;
pub mod acquisitions;
pub mod auto_renewal;
pub mod barcode;
pub mod barcode_format;
pub mod calendar;
pub mod call_number;
pub mod capture;
pub mod card_design;
pub mod catalog;
pub mod checkin;
pub mod checkout;
pub mod circulation;
pub mod circulation_rules;
pub mod due_date;
pub mod due_notice;
pub mod fine;
pub mod guarantor;
pub mod high_holds;
pub mod hold;
pub mod holds_to_pull;
pub mod inventory;
pub mod item_note;
pub mod label_design;
pub mod labels;
pub mod length;
pub mod long_overdue;
pub mod lost_item;
pub mod mobile_number;
pub mod notice;
pub mod notice_text;
pub mod patron;
pub mod policy;
pub mod print_sheet;
pub mod record_list;
pub mod renewal;
pub mod serial;
pub mod situation;
pub mod starting_rules;
pub mod statement;
pub mod suggestion;
pub mod suspension;
pub mod symbology;
