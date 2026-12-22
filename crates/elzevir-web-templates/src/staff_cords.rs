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
    /// The form token, for who may give a role; `None` for who only reads.
    pub csrf: Option<String>,
    /// What the role just sent did, or why the list was read again.
    pub notice: Option<CordNotice>,
}

/// What the list says about the role just sent (item 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CordNotice {
    /// It was stored.
    Done(String),
    /// It was not, and why.
    Refused(String),
}

/// The form of a contribution's line that gives its role (item 17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CordRoleForm {
    /// The Work.
    pub work: i64,
    /// The agent.
    pub agent: i64,
    /// The Work's version the line was read at.
    pub version: i64,
    /// What the field starts with: the role stored, or what was typed and refused.
    pub typed: String,
    /// Whether the line has a role already.
    pub given: bool,
    /// Why what was typed was refused; the form is open then.
    pub problem: Option<String>,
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
    /// The form that gives its role, for a contribution and for who may catalogue.
    pub role: Option<CordRoleForm>,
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

impl CordRoleForm {
    /// The words of the action: give a role, or change the one given.
    #[must_use]
    pub const fn action_key(&self) -> &'static str {
        if self.given {
            "cords-role-change"
        } else {
            "cords-role-give"
        }
    }

    /// The action with whose role it is, for who does not see the line above it.
    #[must_use]
    pub fn label(&self, t: &I18n, name: &str) -> String {
        let key = if self.given {
            "cords-role-change-label"
        } else {
            "cords-role-give-label"
        };
        t.get_with(key, "name", name)
    }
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
