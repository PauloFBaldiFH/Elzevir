// SPDX-License-Identifier: GPL-3.0-or-later
//! The lists of `migrate-koha` and `switch-from-koha`
//! (docs/specs/opac/lists.md, items 30 to 36).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaListOwner, KohaListWritten, KohaPlan, ListsRead};
use elzevir_store::ElzevirStore;

/// What writing the lists did, by count (item 36).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ListsDone {
    /// Library lists brought (Koha's public lists).
    pub(crate) library: usize,
    /// Patron lists brought.
    pub(crate) patron: usize,
    /// Lists an earlier switch brought, left as they are.
    pub(crate) again: usize,
    /// Lists whose owner did not come or was anonymized, left out.
    pub(crate) owner_missing: usize,
    /// Lists whose name was taken and got a number.
    pub(crate) renamed: usize,
    /// Titles brought.
    pub(crate) entries: usize,
    /// Titles whose record did not come, left out.
    pub(crate) records_missing: usize,
    /// Titles brought without the patron who added them.
    pub(crate) adders_missing: usize,
    /// Shares brought.
    pub(crate) shares: usize,
    /// Shares whose patron did not come, left out.
    pub(crate) sharees_missing: usize,
    /// Lists past 5,000 titles.
    pub(crate) over_entries: usize,
    /// Lists that put their owner past 100 lists.
    pub(crate) over_lists: usize,
}

impl ListsDone {
    /// Counts one answer of the writer.
    fn count(&mut self, owner: KohaListOwner, written: KohaListWritten) {
        let brought = match written {
            KohaListWritten::Again => {
                self.again += 1;
                return;
            }
            KohaListWritten::OwnerMissing => {
                self.owner_missing += 1;
                return;
            }
            KohaListWritten::Brought(brought) => brought,
        };
        match owner {
            KohaListOwner::Library => self.library += 1,
            KohaListOwner::Patron(_) => self.patron += 1,
        }
        self.renamed += usize::from(brought.renamed);
        self.entries += brought.entries;
        self.records_missing += brought.records_missing;
        self.adders_missing += brought.adders_missing;
        self.shares += brought.shares;
        self.sharees_missing += brought.sharees_missing;
        self.over_entries += usize::from(brought.over_entries);
        self.over_lists += usize::from(brought.over_lists);
    }
}

/// The lists, one command each, after the patrons and records they point at.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<(ListsDone, ListsRead), String> {
    let mut done = ListsDone::default();
    for list in &plan.lists {
        let owner = list.owner;
        let answer = store
            .submit(WriteCommand::MigrateKohaList(Box::new(list.clone())))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::KohaListMigrated(written) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        done.count(owner, written);
    }
    Ok((done, plan.lists_read.clone()))
}

/// The report: counts only, never a list's name or a patron (item 36).
pub(crate) fn report(done: &ListsDone, read: &ListsRead) -> String {
    let mut text = format!(
        "lists: {} read, {} brought as library lists, {} as patron lists, {} already here\n\
         list titles: {} read, {} brought\n\
         list shares: {} read, {} brought\n",
        read.lists,
        done.library,
        done.patron,
        done.again,
        read.entries,
        done.entries,
        read.shares,
        done.shares,
    );
    let counts = [
        (read.ownerless, "private lists without an owner, left out"),
        (
            done.owner_missing,
            "private lists whose owner did not come or was anonymized, left out",
        ),
        (read.nameless, "lists without a name, left out"),
        (read.names_cut, "list names cut to 100 characters"),
        (done.renamed, "list names already taken, numbered"),
        (
            read.sorts_unknown,
            "list sorts Elzevir does not know, made title",
        ),
        (done.over_entries, "lists past 5,000 titles, brought whole"),
        (
            done.over_lists,
            "lists that put their owner past 100 lists, brought whole",
        ),
        (
            read.entries_left,
            "list titles of a list left out, or listed twice, left out",
        ),
        (
            done.records_missing,
            "list titles whose record did not come, left out",
        ),
        (
            done.adders_missing,
            "list titles brought without the patron who added them",
        ),
        (
            read.invitations,
            "list invitations no one accepted, left out (their links point at Koha)",
        ),
        (read.public_shares, "shares of public lists, left out"),
        (
            read.shares_left,
            "list shares of a list left out, naming its owner, or repeated, left out",
        ),
        (
            done.sharees_missing,
            "list shares whose patron did not come, left out",
        ),
    ];
    // Writing to a String cannot fail.
    for (count, what) in counts {
        if count > 0 {
            writeln!(text, "{what}: {count}").unwrap_or_default();
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use elzevir_app::koha_migration::KohaListBrought;

    use super::*;

    #[test]
    fn the_writer_answers_add_up_by_owner_and_reason() {
        let mut done = ListsDone::default();
        let brought = KohaListBrought {
            renamed: true,
            entries: 3,
            records_missing: 1,
            shares: 2,
            over_lists: true,
            ..KohaListBrought::default()
        };
        done.count(KohaListOwner::Patron(7), KohaListWritten::Brought(brought));
        done.count(
            KohaListOwner::Library,
            KohaListWritten::Brought(KohaListBrought::default()),
        );
        done.count(KohaListOwner::Patron(8), KohaListWritten::OwnerMissing);
        done.count(KohaListOwner::Library, KohaListWritten::Again);
        assert_eq!(
            done,
            ListsDone {
                library: 1,
                patron: 1,
                again: 1,
                owner_missing: 1,
                renamed: 1,
                entries: 3,
                records_missing: 1,
                shares: 2,
                over_lists: 1,
                ..ListsDone::default()
            }
        );
    }

    #[test]
    fn the_report_gives_counts_with_their_reasons_only() {
        let done = ListsDone {
            library: 1,
            patron: 4,
            again: 2,
            owner_missing: 1,
            entries: 30,
            records_missing: 2,
            shares: 3,
            ..ListsDone::default()
        };
        let read = ListsRead {
            lists: 9,
            public: 1,
            nameless: 1,
            entries: 33,
            entries_left: 1,
            shares: 5,
            invitations: 2,
            ..ListsRead::default()
        };
        assert_eq!(
            report(&done, &read),
            "lists: 9 read, 1 brought as library lists, 4 as patron lists, 2 already here\n\
             list titles: 33 read, 30 brought\n\
             list shares: 5 read, 3 brought\n\
             private lists whose owner did not come or was anonymized, left out: 1\n\
             lists without a name, left out: 1\n\
             list titles of a list left out, or listed twice, left out: 1\n\
             list titles whose record did not come, left out: 2\n\
             list invitations no one accepted, left out (their links point at Koha): 2\n"
        );
    }
}
