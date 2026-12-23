// SPDX-License-Identifier: GPL-3.0-or-later
//! The wider reading of a photograph on the station (docs/specs/catalog/ai-proposals.md,
//! "The wider reading").

use elzevir_domain::capture::StatedText;

use super::*;

/// What the photograph says beside what the source says of the same edition.
fn photograph() -> CaptureFields {
    CaptureFields {
        work_title: Some("Dom Casmurro".into()),
        isbns: vec!["85-359-1066-2".into()],
        stated: [
            (StatedText::Edition, "3ª edição".to_owned()),
            (StatedText::Publisher, "Editora <Buriti>".to_owned()),
            (StatedText::Date, "2008".to_owned()),
        ]
        .into(),
        languages: vec!["por".into()],
        ..Default::default()
    }
}

#[tokio::test]
async fn every_property_of_the_reading_is_compared_chosen_and_shown_with_its_origin() {
    let store = Arc::new(ReviewStore::default());
    let app = router(
        state(Arc::new(common::Editor::default()))
            .with_draft_sources(Arc::new(Books(AtomicUsize::new(0))))
            .with_capture_photo_review([1; 16], Arc::clone(&store), |_, _| async {
                Ok(photograph())
            }),
    );
    let cookie = signed_in(&app).await;
    let csrf = page_token(&app, &cookie).await;
    let post = |key: &Value, suffix: &str, input: &str| {
        post_json(
            &format!("{ROOT}/{}/{suffix}", key.as_str().unwrap()),
            Some(&cookie),
            Some(&csrf),
            input,
        )
    };
    let reading = upload(&app, &cookie, &csrf).await;
    assert_eq!(reading["edition"], "3ª edição");
    assert_eq!(reading["publisher"], "Editora <Buriti>");
    assert_eq!(reading["place"], Value::Null);
    assert_eq!(reading["languages"][0], "Portuguese (por)");

    let page = json(send(&app, post(&reading["id"], "isbn/0", "")).await).await;
    let view = json(send(&app, post(&page["page"], "comparar", SOURCE)).await).await;
    let field = |name: &str| {
        let fields = view["fields"].as_array().unwrap();
        fields.iter().find(|one| one["property"] == name).unwrap()
    };
    assert_eq!(view["fields"].as_array().unwrap().len(), 10);
    assert_eq!(field("edition")["name"], "Edition");
    assert_eq!(field("edition")["status"], "Photograph only");
    assert_eq!(field("series")["status"], "Missing from both");
    assert_eq!(field("series")["optional"], true);
    assert_eq!(field("title").get("optional"), None);
    assert_eq!(field("languages")["suggested"], true);
    assert_eq!(field("publisher")["suggested"], false);
    let languages = view["languages"].as_array().unwrap();
    assert!(languages.contains(&serde_json::json!(["por", "Portuguese (por)"])));

    let choose = serde_json::json!({ "choose": {
        "title": "photograph", "contributions": "omit", "isbns": "omit",
        "edition": "photograph", "place": {"replace": " Olinda "}, "publisher": "photograph",
        "date": "photograph", "extent": "omit", "series": "omit", "languages": "photograph",
    }});
    let sent = post(&view["comparison"], "previa", &choose.to_string());
    let ready = json(send(&app, sent).await).await;
    let path = ready["url"].as_str().unwrap();
    let html = body(send(&app, get(path, Some(&cookie), None)).await).await;
    let row = |label: &str| {
        let row = html.split(&format!("<dt>{label}</dt>")).nth(1);
        row.unwrap_or_else(|| panic!("{label}: {html}"))
            .split("</dd>")
            .next()
            .unwrap()
            .to_owned()
    };
    assert!(row("Edition").contains("3ª edição</div>Photograph"));
    assert!(row("Publisher").contains("Editora &#60;Buriti&#62;"));
    assert!(row("Place of publication").contains("Olinda</div>Entered by staff"));
    // The page does not state the language: the model judged it.
    assert!(row("Languages").contains("Portuguese (por)</div>Suggested by the model"));
    assert!(!html.contains("<dt>Extent</dt>"));
    assert_eq!(store.writes.load(Ordering::Relaxed), 0);
}
