// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of cords of a block of the canvas (docs/specs/catalog/cord-list.md): the same
//! lines as a page of its own and as the dialog the `C` key opens.

use askama::Template;

use crate::I18n;

/// What the page and the dialog show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CordListView {
    /// The block, as `data-block` names it.
    pub block: String,
    /// Message key of what the block is: Hub, Work, Instance, Item, agent or subject.
    pub kind_key: &'static str,
    /// Its symbol in `/static/elzevir-icons.svg`, when it has one.
    pub icon: Option<&'static str>,
    /// Its title, heading or number.
    pub title: String,
    /// How many relations it has, on this page or not.
    pub total: u64,
    /// The page shown, from 1.
    pub page: u64,
    /// How many pages there are.
    pub pages: u64,
    /// The relations of the page.
    pub lines: Vec<CordLineView>,
    /// The canvas with the block, when a family shows it.
    pub family: Option<String>,
}

/// One relation, as the list says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CordLineView {
    /// What the relation is, seen from the block of the list.
    pub relation: String,
    /// The symbol of the other end, when it has one.
    pub icon: Option<&'static str>,
    /// The other end's title, heading or number.
    pub name: String,
    /// Its roles, kind, date, place or desk signal.
    pub detail: Option<String>,
    /// Whether it is a contribution whose role was not given (item 3).
    pub lacks_role: bool,
    /// Where it leads; `None` for what the record only describes.
    pub to: Option<CordTarget>,
}

/// Where a line leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CordTarget {
    /// The address that reaches it from anywhere.
    pub href: String,
    /// Its block and the head of its family on the canvas, such as `obra-12` and `w12`;
    /// `None` when it is a page of its own.
    pub block: Option<(String, String)>,
}

impl CordListView {
    /// "12 relationships", with the page when there are several.
    #[must_use]
    pub fn summary(&self, t: &I18n) -> String {
        let total = t.get_numbers("cords-total", &[("total", self.total)]);
        if self.pages <= 1 {
            return total;
        }
        let page = t.get_numbers("cords-page", &[("page", self.page), ("pages", self.pages)]);
        format!("{total}, {page}")
    }

    /// The address of another page of the list.
    #[must_use]
    pub fn page_link(&self, page: u64) -> String {
        format!("/equipe/acervo/cordas/{}?pagina={page}", self.block)
    }
}

/// The list as a page of its own (item 13).
#[derive(Template)]
#[template(path = "staff_cords.html")]
pub struct StaffCords<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The list.
    pub list: CordListView,
}

/// The list as the dialog over the canvas (item 10).
#[derive(Template)]
#[template(path = "staff_cords_dialog.html")]
pub struct StaffCordsDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The list.
    pub list: CordListView,
}
