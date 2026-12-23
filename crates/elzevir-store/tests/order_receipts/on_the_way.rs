// SPDX-License-Identifier: GPL-3.0-or-later
//! The copies the OPAC says are on the way (docs/specs/acquisitions/orders.md, item 24a).

use elzevir_app::catalog_settings::{CatalogChoice, CatalogSettingsCommand};
use elzevir_app::order_lines::OrderLines;
use elzevir_domain::catalog::InstanceId;

use super::*;

impl Library {
    fn shows(&self, on: bool) {
        self.store
            .submit(WriteCommand::CatalogSettings(
                CatalogSettingsCommand::MigrateKohaChoice(CatalogChoice::OpacOnOrder(on)),
            ))
            .unwrap()
            .wait()
            .unwrap();
    }

    /// The copies of the library's record the OPAC says are on the way, if any.
    fn on_the_way(&self) -> Option<u64> {
        let shown = self
            .store
            .shown_on_the_way(&[InstanceId(10), InstanceId(99)]);
        let shown = shown.unwrap();
        assert!(shown.len() <= 1, "{shown:?}");
        shown.get(&InstanceId(10)).copied()
    }

    fn write(&self, sql: &str) {
        self.connection().execute_batch(sql).unwrap();
    }
}

#[test]
fn the_copies_on_the_way_follow_the_order_lines() {
    let library = library();
    library.line(1, 1, 5, false);
    // Off until the library turns it on; the page of the choice counts them all the same.
    assert_eq!(library.on_the_way(), None);
    assert_eq!(library.store.titles_on_the_way(), Ok(1));
    library.shows(true);
    assert_eq!(library.on_the_way(), Some(5));

    // Two came, then the other three: nothing is left, and no record was touched.
    let first = library.received(receipt(1, 1, 2, "29.99"));
    assert!(first.split.is_some());
    assert_eq!(library.on_the_way(), Some(3));
    library.received(receipt(1, 2, 3, "29.99"));
    assert_eq!(library.on_the_way(), None);
    assert_eq!(library.store.titles_on_the_way(), Ok(0));

    // Another vendor's line counts with it, and one cancelled or not sent yet does not.
    library.line(5, 3, 2, false);
    library.line(6, 3, 4, false);
    library.line(7, 1, 1, false);
    library.write("UPDATE order_lines SET status = 'cancelled' WHERE id = 6;");
    assert_eq!(library.on_the_way(), Some(3));
    library.write("UPDATE order_lines SET status = 'new' WHERE id = 7;");
    assert_eq!(library.on_the_way(), Some(2));
    // A standing order is waited for before it is sent, as in Koha.
    library.write("UPDATE order_lines SET basket_id = 2 WHERE id = 7;");
    assert_eq!(library.on_the_way(), Some(3));

    // A title the public does not see is not counted.
    library.write("UPDATE instances SET opac_hidden = 1;");
    assert_eq!(library.store.titles_on_the_way(), Ok(0));
    library.shows(false);
    assert_eq!(library.on_the_way(), None);
}

#[test]
fn items_made_on_ordering_and_subscriptions_are_not_counted_twice() {
    let library = library();
    library.shows(true);
    library.line(1, 1, 5, false);
    // The OPAC lists the three Items on order; the other two copies have no such Item.
    library.items_on_order(1);
    assert_eq!(library.on_the_way(), Some(2));
    library.line(2, 1, 1, false);
    assert_eq!(library.on_the_way(), Some(3));
    library.write(
        "INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
             value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
             VALUES (1, 10, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2027-01-15', '2027-01-15');
         INSERT INTO order_line_subscriptions (line_id, subscription_id) VALUES (2, 1);",
    );
    assert_eq!(library.on_the_way(), Some(2));
}
