// SPDX-License-Identifier: GPL-3.0-or-later
//! A search followed as a feed (docs/specs/opac/search-feed.md; evolution item W4-11).

use elzevir_app::catalog::{CatalogReader as _, InstanceChange, InstanceUpdate};
use elzevir_domain::catalog::InstanceId;

use super::*;

/// Items 1 to 3, 5, 7 and 8.
#[test]
fn a_search_is_followed_as_a_feed() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let (server, address) = start_with_password(data.path(), ana);
    let results = request(address, "GET", "/search?q=casmurro", "", "");
    assert!(
        results
            .contains("href=\"/search/rss?q=casmurro\" rel=\"nofollow\">Follow this search (RSS)"),
        "{results}"
    );
    let feed = request(address, "GET", "/search/rss?q=casmurro", "", "");
    assert_status(&feed, 200);
    // The portal answers behind https, at the host the browser asked.
    let record = "https://localhost/record/1";
    assert!(
        feed.contains("application/rss+xml")
            && feed.contains("<title>Dom Casmurro</title>")
            && feed.contains(&format!("<guid isPermaLink=\"true\">{record}</guid>"))
            && feed.to_lowercase().contains("max-age=900"),
        "{feed}"
    );
    // Without words it is the feed of new titles, and a search that found nothing has one.
    let new = request(address, "GET", "/search/rss", "", "");
    assert!(new.contains("new titles") && new.contains(record), "{new}");
    let none = request(address, "GET", "/search/rss?q=inexistente", "", "");
    assert_status(&none, 200);
    assert!(!none.contains("<item>"), "{none}");
    drop(server);

    // Hidden from the public, it leaves the feed, whoever asks.
    let store = open(data.path());
    let row_version = store.instance(InstanceId(1)).unwrap().unwrap().version;
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
            instance: InstanceId(1),
            row_version,
            changes: vec![InstanceChange::OpacHidden(true)],
        }))),
    );
    store.shutdown().unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    let staff = sign_in(address, "cat");
    let feed = request(address, "GET", "/search/rss?q=casmurro", &staff, "");
    assert_status(&feed, 200);
    assert!(!feed.contains("<item>"), "{feed}");
}
