// SPDX-License-Identifier: GPL-3.0-or-later
//! The advanced search in the catalog listing: the year range, the rows, the sort and the
//! panel (docs/specs/catalog/advanced-search.md).

use super::*;

#[tokio::test]
async fn a_year_range_in_the_address_becomes_one_chip_and_stays_in_every_link() {
    let app = app();
    let session = signed_in(&app).await;
    // Swapped ends are read in order; the range alone searches.
    let ranged = body(
        send(
            &app,
            get(
                "/equipe/acervo?q=&f=language%3Apor&year_from=1970&year_to=1950",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(ranged.contains("One record found"));
    // The chip names the range, and its link drops only the range.
    assert!(ranged.contains(
        r#"<a class="chip chip-filter" href="/equipe/acervo?q=&#38;f=language%3Apor" title="Remove this filter">Years: 1950–1970"#
    ));
    // The form keeps the range for the next search.
    assert!(ranged.contains(r#"<input type="hidden" name="year_from" value="1950">"#));
    assert!(ranged.contains(r#"<input type="hidden" name="year_to" value="1970">"#));
    // Another value of the same facet adds to the OR group and keeps the range.
    assert!(ranged.contains(
        r#"href="/equipe/acervo?q=&#38;f=language%3Apor&#38;f=language%3Aeng&#38;year_from=1950&#38;year_to=1970""#
    ));
    // An open end reads as "from"; a value that is not a year is ignored.
    let open = body(
        send(
            &app,
            get(
                "/equipe/acervo?q=&year_from=1950&year_to=19x0",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(open.contains("Years: from 1950"));
    assert!(!open.contains(r#"<input type="hidden" name="year_to""#));
}

#[tokio::test]
async fn advanced_rows_in_the_address_search_and_show_as_chips() {
    let app = app();
    let session = signed_in(&app).await;
    let page = body(
        send(
            &app,
            get(
                "/equipe/acervo?q=machado&in=author&q2=contos&op2=or&f=language%3Apor",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(page.contains("One record found"));
    // The header bar is the only box: it shows row 1's text and keeps its field and the
    // later rows, and the catalog has no search row of its own.
    assert!(page.contains(r#"name="q" id="bar-query" value="machado" maxlength="200""#));
    assert!(!page.contains(r#"class="search catalog-search""#));
    assert!(page.contains(r#"<input type="hidden" name="in" value="author">"#));
    assert!(page.contains(r#"<input type="hidden" name="op2" value="or">"#));
    assert!(page.contains(r#"<input type="hidden" name="q2" value="contos">"#));
    // Each row the box does not show is a chip that drops it.
    assert!(page.contains(
        r#"<a class="chip chip-filter" href="/equipe/acervo?q=machado&#38;in=author&#38;f=language%3Apor" title="Remove this filter">Any field: or contos"#
    ));
    assert!(page.contains(">Author: machado <span"));
    // A filter link keeps the rows.
    assert!(page.contains(
        r#"href="/equipe/acervo?q=machado&#38;in=author&#38;in2=any&#38;m2=all&#38;op2=or&#38;q2=contos""#
    ));
}

#[tokio::test]
async fn exact_and_approximate_rows_show_as_chips_and_in_the_panel() {
    let app = app();
    let session = signed_in(&app).await;
    let page = |uri: &'static str| {
        let app = app.clone();
        let session = session.clone();
        async move { body(send(&app, get(uri, Some(&session), None)).await).await }
    };
    let rows = page(
        "/equipe/acervo?q=machdo&in=author&m=approximate&q2=Dom%20Casmurro&in2=title&m2=exact&advanced=1",
    )
    .await;
    assert!(rows.contains(">Author: ≈ machdo <span"));
    assert!(rows.contains("Title: exactly “Dom Casmurro”"));
    // The panel keeps each row's mode and offers both modes.
    assert!(rows.contains(r#"<option value="approximate" selected>Approximate</option>"#));
    assert!(rows.contains(r#"<option value="exact" selected>Exact field</option>"#));
    // The script learns which fields take the exact mode.
    assert!(rows.contains(r#"data-exact-fields="title author"#));
    // In a field without whole values the exact mode reads as all the words.
    let notes = page("/equipe/acervo?q=x&q2=capa&in2=note&m2=exact").await;
    assert!(notes.contains(">Notes: capa <span"), "{notes}");
    assert!(!notes.contains("exactly “capa”"));
}

#[tokio::test]
async fn a_sort_in_the_address_is_kept_by_the_form_and_the_links() {
    let app = app();
    let session = signed_in(&app).await;
    let sorted = |uri: &'static str| {
        let app = app.clone();
        let session = session.clone();
        async move { body(send(&app, get(uri, Some(&session), None)).await).await }
    };
    let page = sorted("/equipe/acervo?q=&f=language%3Apor&sort=date").await;
    assert!(page.contains(r#"<input type="hidden" name="sort" value="date">"#));
    assert!(page.contains(r#"href="/equipe/acervo?q=&#38;sort=date" title="Remove this filter""#));
    // An unknown order is the default and is not carried.
    let unknown = sorted("/equipe/acervo?q=&f=language%3Apor&sort=price").await;
    assert!(!unknown.contains(r#"<input type="hidden" name="sort""#));
}

#[tokio::test]
async fn the_advanced_panel_holds_the_search_shown_and_opens_when_asked() {
    let app = app();
    let session = signed_in(&app).await;
    let page = |uri: &'static str| {
        let app = app.clone();
        let session = session.clone();
        async move { body(send(&app, get(uri, Some(&session), None)).await).await }
    };
    let open = page(
        "/equipe/acervo?advanced=1&q=machado&in=author&q2=contos&op2=or&f=language%3Apor&f=genre%3ANovels&f=subject%3AContos&year_from=1950&sort=date",
    )
    .await;
    assert!(open.contains(
        r#"<section class="advanced-panel" id="advanced-panel" aria-labelledby="advanced-title">"#
    ));
    // The panel comes before the catalog's own buttons.
    assert!(open.find(r#"id="advanced-panel""#) < open.find(r#"class="catalog-bar""#));
    // Row 1 holds the box's text and field; row 2 its operator; row 3 is empty.
    assert!(open.contains(r#"<option value="author" selected>Author</option>"#));
    assert!(open.contains(r#"<option value="or" selected>or</option>"#));
    assert!(open.contains(r#"name="q" value="machado""#));
    assert!(open.contains(r#"name="q2" value="contos""#));
    assert!(open.contains(r#"name="q3" value="""#));
    // Its groups check the filters shown; a facet without a group stays hidden.
    assert!(
        open.contains(
            r#"<input type="checkbox" name="f" value="language:por" data-label="Language: Portuguese" checked> Portuguese"#
        )
    );
    assert!(open.contains(
        r#"<input type="checkbox" name="f" value="genre:Novels" data-label="Form and genre: Novels" checked> Novels"#
    ));
    // Subject is a group too, and its chosen value shows checked.
    assert!(open.contains(
        r#"<input type="checkbox" name="f" value="subject:Contos" data-label="Subject: Contos" checked> Contos"#
    ));
    assert!(
        open.contains(r#"name="year_from" min="1000" max="2999" inputmode="numeric" value="1950""#)
    );
    assert!(open.contains(r#"<option value="date" selected>Newest published</option>"#));
    // Close keeps the search; Clear empties the panel and keeps it open.
    assert!(open.contains(r#"<a class="advanced-close advanced-button" href="/equipe/acervo?q=machado&#38;in=author&#38;in2=any&#38;m2=all&#38;op2=or&#38;q2=contos&#38;f=language%3Apor&#38;f=genre%3ANovels&#38;f=subject%3AContos&#38;year_from=1950&#38;sort=date">"#));
    assert!(open.contains(
        r#"<a class="advanced-clear advanced-button" href="/equipe/acervo?q=&#38;advanced=1">"#
    ));
    // Without `advanced=1` the panel is there, closed.
    let closed = page("/equipe/acervo?q=machado").await;
    assert!(closed.contains(r#"aria-labelledby="advanced-title" hidden>"#));
}

#[tokio::test]
async fn the_panel_carries_what_its_script_draws_chips_and_rows_from() {
    let app = app();
    let session = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo?q=machado", Some(&session), None)).await).await;
    assert!(page.contains(r#"<script type="module" src="/static/elzevir-advanced.js"></script>"#));
    // The form names the limit, the fields of each kind and the chips' messages.
    assert!(page.contains(r#"id="advanced-form""#));
    assert!(page.contains(r#"data-max-rows="8""#));
    assert!(page.contains(r#"data-start-fields="title author""#));
    assert!(page.contains(r#"data-label-row-or="or {text}""#));
    assert!(page.contains(r#"data-label-years-from="from {year}""#));
    // A later row's template, the add button and the preview start hidden for the script.
    assert!(page.contains(r#"<template class="advanced-row-template">"#));
    assert!(
        page.contains(
            r#"<button type="button" class="advanced-add-row" hidden>+ Add row</button>"#
        )
    );
    assert!(page.contains(r#"<p class="advanced-preview" aria-live="polite" hidden></p>"#));
    // The strip's note that the list is from the previous search sends the panel's form.
    assert!(page.contains(
        r#"<span class="advanced-stale" role="status" hidden>The list shows the previous search. <button type="submit" form="advanced-form">Search</button></span>"#
    ));
    // The form names the live count's address; the script reads it from there.
    assert!(page.contains(r#"data-count-url="/equipe/acervo/contagem""#));
    assert!(page.contains(r##"data-bar="#staff-bar""##));
    let script = body(send(&app, get("/static/elzevir-advanced.js", None, None)).await).await;
    assert!(script.contains("dataset.countUrl"));
}

#[tokio::test]
async fn the_live_count_answers_the_panels_state_for_staff_only() {
    let app = app();
    let refused = send(
        &app,
        get(
            "/equipe/acervo/contagem?q=machado&f=language%3Apor",
            None,
            None,
        ),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    let session = signed_in(&app).await;
    let response = send(
        &app,
        get(
            "/equipe/acervo/contagem?q=machado&in=author&f=language%3Apor&year_from=1950",
            Some(&session),
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let answer: serde_json::Value = serde_json::from_str(&body(response).await).unwrap();
    assert_eq!(answer["families"], 1);
    assert_eq!(answer["families_text"], "One family");
    assert_eq!(answer["show_text"], "Show one family");
    assert_eq!(answer["facets"]["language"]["por"], 1);
    assert_eq!(answer["facets"]["language"]["eng"], 1);
}

#[tokio::test]
async fn the_header_bar_is_row_one_and_carries_the_rest_of_the_search() {
    let app = app();
    let session = signed_in(&app).await;
    let page = body(
        send(
            &app,
            get(
                "/equipe/acervo?q=machado&in=author&q2=contos&op2=or&f=language%3Apor",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    // The page's own request for its header names the page, for its keys (§13).
    let mut asked = get(
        "/equipe/barra?escopo=acervo&q=machado&in=author&q2=contos&op2=or&f=language%3Apor",
        Some(&session),
        None,
    );
    asked.headers_mut().insert(
        "hx-current-url",
        "http://localhost/equipe/acervo?q=machado".parse().unwrap(),
    );
    let bar = body(send(&app, asked).await).await;
    // The page carries the header with the search shown (interface §22 item 15).
    assert!(page.contains(&bar));
    assert!(!page.contains("hx-get=\"/equipe/barra"));
    assert!(bar.contains(r#"<span class="bar-field">in Author</span>"#));
    assert!(bar.contains(r#"id="bar-query" value="machado""#));
    assert!(bar.contains(r#"<input type="hidden" name="q2" value="contos">"#));
    assert!(bar.contains(r#"<input type="hidden" name="f" value="language:por">"#));
    // Row 1 in "any" is not named.
    let plain = body(
        send(
            &app,
            get(
                "/equipe/barra?escopo=acervo&q=machado",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(plain.contains(r#"<span class="bar-field" hidden></span>"#));
    // A search from the bar keeps the rest of the search; a plain one stays plain.
    let kept = send(
        &app,
        get(
            "/equipe/busca?escopo=acervo&q=assis&in=author&q2=contos&op2=or&f=language%3Apor",
            Some(&session),
            None,
        ),
    )
    .await;
    assert_eq!(
        kept.headers()[header::LOCATION],
        "/equipe/acervo?q=assis&in=author&in2=any&m2=all&op2=or&q2=contos&f=language%3Apor"
    );
    let plain = send(
        &app,
        get("/equipe/busca?escopo=acervo&q=assis", Some(&session), None),
    )
    .await;
    assert_eq!(plain.headers()[header::LOCATION], "/equipe/acervo?q=assis");
}

#[tokio::test]
async fn the_filters_are_menus_that_count_what_is_chosen_and_skip_empty_groups() {
    let app = app();
    let session = signed_in(&app).await;
    let page = body(
        send(
            &app,
            get(
                "/equipe/acervo?q=&f=language%3Apor&year_from=1950",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    // A group is a menu like the strip's; its summary counts what is chosen.
    assert!(page.contains(
        r#"<details class="facet-menu advanced-group advanced-active" data-facet="language">"#
    ));
    assert!(page.contains(r#"<summary>Language<span class="advanced-chosen">1</span></summary>"#));
    assert!(page.contains(r#"<fieldset class="advanced-values">"#));
    assert!(page.contains(r#"<legend>Years <span class="advanced-chosen">1</span></legend>"#));
    // A group without values in this search is left out.
    assert!(!page.contains(r#"advanced-group" data-facet="collection""#));
    assert!(page.contains(r#"<span class="advanced-submit-phone">Show one family</span>"#));
}

#[tokio::test]
async fn item_status_and_acquisition_range_are_staff_filters_with_chips() {
    // docs/specs/catalog/advanced-search.md, items 45 and 47.
    let app = app();
    let session = signed_in(&app).await;
    let page = body(
        send(
            &app,
            get(
                "/equipe/acervo?advanced=1&q=&f=item_status%3Adamaged&acquired_from=2025-12-31&acquired_to=2025-01-01",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    // The filter's chip names the status; the range's chip reads in order.
    assert!(page.contains(
        r#"<a class="chip chip-filter" href="/equipe/acervo?q=&#38;acquired_from=2025-01-01&#38;acquired_to=2025-12-31" title="Remove this filter">Item status: Damaged"#
    ));
    assert!(page.contains(
        r#"<a class="chip chip-filter" href="/equipe/acervo?q=&#38;f=item_status%3Adamaged" title="Remove this filter">Acquired: 2025-01-01–2025-12-31"#
    ));
    // The panel has the status group, its chosen value checked, and the dates.
    assert!(page.contains(r#"data-facet="item_status""#));
    assert!(page.contains(
        r#"<input type="checkbox" name="f" value="item_status:damaged" data-label="Item status: Damaged" checked> Damaged"#
    ));
    assert!(page.contains(r#"<input type="date" name="acquired_from" value="2025-01-01""#));
    assert!(page.contains(r#"<input type="date" name="acquired_to" value="2025-12-31""#));
    // The search form keeps the range for the next search.
    assert!(page.contains(r#"<input type="hidden" name="acquired_from" value="2025-01-01">"#));
    // How the Items came is a group of its own, beside the statuses (item 45a).
    let given = "/equipe/acervo?advanced=1&q=&f=item_source%3Agift";
    let given = body(send(&app, get(given, Some(&session), None)).await).await;
    assert!(given.contains(r#"data-facet="item_source""#));
    assert!(given.contains(r#"title="Remove this filter">How the Item came: Gift"#));
    // A date that does not read is left out.
    let open = body(
        send(
            &app,
            get(
                "/equipe/acervo?q=&acquired_from=2025-02-30&acquired_to=2025-03-01",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(open.contains("Acquired: until 2025-03-01"));
}

#[tokio::test]
async fn the_staff_panel_offers_the_call_number_and_acquisition_orders() {
    // docs/specs/catalog/advanced-search.md, item 49.
    let app = app();
    let session = signed_in(&app).await;
    let page = body(
        send(
            &app,
            get(
                "/equipe/acervo?advanced=1&q=&sort=call-number-desc",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(page.contains(r#"<option value="call-number">Call number (shelf order)</option>"#));
    assert!(
        page.contains(
            r#"<option value="call-number-desc" selected>Call number (reverse)</option>"#
        )
    );
    assert!(page.contains(r#"<option value="acquired">Oldest acquisition</option>"#));
    assert!(page.contains(r#"<option value="acquired-desc">Newest acquisition</option>"#));
    assert!(page.contains(r#"<input type="hidden" name="sort" value="call-number-desc">"#));
}

#[tokio::test]
async fn a_koha_staff_search_address_leads_to_the_staff_listing() {
    // docs/specs/catalog/advanced-search.md, items 51 and 52: staff fields and orders
    // reach the staff.
    let app = app();
    let session = signed_in(&app).await;
    let answer = send(
        &app,
        get(
            "/cgi-bin/koha/catalogue/search.pl?idx=bc&q=000123&op=and&idx=ti,phr&q=dom%20casmurro&sort_by=acqdate_dsc",
            Some(&session),
            None,
        ),
    )
    .await;
    assert_eq!(answer.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        answer.headers()[header::LOCATION],
        "/equipe/acervo?q=000123&in=barcode&in2=title&m2=phrase&op2=and&q2=dom%20casmurro&sort=acquired-desc"
    );
    // A catalog that never switched from Koha knows no biblionumber.
    let unknown = send(
        &app,
        get(
            "/cgi-bin/koha/catalogue/detail.pl?biblionumber=7",
            Some(&session),
            None,
        ),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn browsing_lists_headings_that_open_their_exact_search() {
    let app = app();
    let session = signed_in(&app).await;
    let page = body(
        send(
            &app,
            get(
                "/equipe/acervo?q=Mach&in=author&m=browse&f=language%3Apor",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(page.contains(r#"<h2 class="browse-title" id="browse-title">Headings: Author</h2>"#));
    // Each heading opens the exact search of the field, with the filters in force.
    assert!(page.contains(
        r#"<li><a href="/equipe/acervo?q=Machado%20de%20Assis&#38;in=author&#38;m=exact&#38;f=language%3Apor">Machado de Assis</a> <span class="browse-count muted">3 records</span></li>"#
    ), "{page}");
    assert!(page.contains(r#"<span class="browse-count muted">1 record</span>"#));
    // Previous and Next keep the browse and carry the key.
    assert!(page.contains(
        r#"href="/equipe/acervo?q=Mach&#38;in=author&#38;m=browse&#38;f=language%3Apor&#38;browse_before=machado%20de%20assis" rel="prev""#
    ));
    assert!(page.contains(
        r#"href="/equipe/acervo?q=Mach&#38;in=author&#38;m=browse&#38;f=language%3Apor&#38;browse_from=maciel" rel="next""#
    ));
    // No family list under the headings, and the row shows as a chip.
    assert!(!page.contains("Nothing to show."));
    assert!(page.contains("Author: headings from “Mach”"));
    // Row 1 offers browsing; later rows and the row template do not.
    assert!(page.contains(r#"<option value="browse" selected>Browse headings</option>"#));
    assert_eq!(page.matches(r#"<option value="browse""#).count(), 1);
    assert!(page.contains(r#"data-browse-fields="title author subject series""#));
}

#[tokio::test]
async fn a_search_that_finds_nothing_offers_the_corrected_one() {
    let app = app();
    let session = signed_in(&app).await;
    let page = body(
        send(
            &app,
            get(
                "/equipe/acervo?q=vemto%20azul&f=language%3Apor",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    // Zero reads as none, not as one.
    assert!(page.contains("No records found"), "{page}");
    // The corrected search keeps the filters in force.
    assert!(page.contains(
        r#"<p class="did-you-mean">Did you mean: <a href="/equipe/acervo?q=vento%20azul&#38;f=language%3Apor">vento azul</a></p>"#
    ), "{page}");
    // A search that finds something offers nothing.
    let found = body(send(&app, get("/equipe/acervo?q=vento", Some(&session), None)).await).await;
    assert!(!found.contains("did-you-mean"));
}
