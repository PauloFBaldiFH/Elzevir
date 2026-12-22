// SPDX-License-Identifier: GPL-3.0-or-later
//! The forms of a new record, blank or carried over from another
//! (docs/specs/catalog/editing.md).

use super::*;

#[tokio::test]
async fn the_new_record_forms_start_blank_or_carry_over_the_previous_record() {
    let app = app();
    let bia = signed_in_as(&app, "bia").await;
    let listing = body(send(&app, get("/equipe/acervo", Some(&bia), None)).await).await;
    assert!(!listing.contains(r#"data-action="new-family""#));
    let refused = send(&app, get("/equipe/acervo/nova", Some(&bia), None)).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let ana = signed_in(&app).await;
    let listing = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(listing.contains(r#"data-action="new-family""#));
    assert!(listing.contains(r#"data-action="new-instance" data-from="10""#));

    let blank = body(send(&app, get("/equipe/acervo/nova", Some(&ana), None)).await).await;
    assert!(blank.contains(r#"data-endpoint="/equipe/acervo/nova" data-create="family""#));
    // The page reads what was typed from the first element of each part: only the block has it.
    assert_eq!(blank.matches(r#"data-part="work""#).count(), 1);
    assert_eq!(blank.matches(r#"data-part="instance""#).count(), 1);
    // A blank family starts as a printed book, each class with its icon.
    assert!(
        blank.contains(r#"<option value="Text" data-icon="content-text" selected>Text</option>"#)
    );
    assert!(
        blank.contains(
            r#"<option value="Print" data-icon="carrier-print" selected>Printed</option>"#
        )
    );
    assert!(blank.contains(r#"<svg class="select-icon" aria-hidden="true" focusable="false"><use href="/static/elzevir-icons.svg#content-text"></use></svg>"#));
    assert!(!blank.contains("data-inherited"));

    let next = body(send(&app, get("/equipe/acervo/nova?from=10", Some(&ana), None)).await).await;
    // Language and classes carry over, marked; title and contributors do not.
    assert!(next.contains(r#"data-change="Languages" data-error="languages" data-inherited"#));
    assert!(next.contains(r#"data-change="Classes" data-error="classes" data-inherited"#));
    assert!(next.contains("from the previous record"));
    assert!(!next.contains("Dom Casmurro") && !next.contains("Assis, Machado de"));

    let instance = body(
        send(
            &app,
            get("/equipe/acervo/instancia/10/nova", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(
        instance
            .contains(r#"data-endpoint="/equipe/acervo/obra/1/instancias" data-create="instance""#)
    );
    assert!(instance.contains(r#"value="Dom Casmurro""#));
    assert!(!instance.contains("9788535910667"));
    assert!(!instance.contains("256 p."));

    // "Like this" copies the Instance but its identifiers (item 22).
    assert!(listing.contains(r#"data-action="copy-instance" data-from="10""#));
    let copy = body(
        send(
            &app,
            get(
                "/equipe/acervo/instancia/10/nova?copiar=1",
                Some(&ana),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(
        copy.contains(r#"data-endpoint="/equipe/acervo/obra/1/instancias" data-create="instance""#)
    );
    assert!(copy.contains("New Instance like this one"));
    assert!(copy.contains(r#"value="Dom Casmurro""#) && copy.contains("256 p."));
    assert!(!copy.contains("9788535910667"));
}
