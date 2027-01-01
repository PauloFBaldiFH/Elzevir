// SPDX-License-Identifier: GPL-3.0-or-later
//! Recordings on the record, through the server
//! (docs/specs/repository/deposit.md, "Audio and video on the record").
use super::staff::{Browser, accounts, input, open, status};
use super::{WriteCommand, institution, run, start_http, upload_as};
use elzevir_app::commands::StaffCommand;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_marc::{Field, Record, Subfield, Tag};
use std::path::Path;

const PIECE: usize = 1 << 20;

/// A published interview of two pieces and a half with its captions and its transcript, as
/// files not yet tied to it: the deposit, the interview, the captions, and the transcript.
fn interview(dir: &Path) -> [String; 4] {
    let deposit = run(dir, &["draft", "1"]);
    let add = |label: &str, role: &str| run(dir, &["add-file", &deposit, label, role, "public"]);
    let [sound, captions, transcript] = [
        add("Interview", "primary"),
        add("Captions in English", "supplement"),
        add("The interview in writing", "supplement"),
    ];
    let bytes: Vec<u8> = (0..=250).cycle().take(PIECE * 5 / 2).collect();
    upload_as(dir, &deposit, &sound, (1, None), &bytes, "audio/mpeg");
    let words = b"WEBVTT\n\n00:00.000 --> 00:02.000\nGood morning.\n";
    upload_as(dir, &deposit, &captions, (2, None), words, "text/vtt");
    upload_as(
        dir,
        &deposit,
        &transcript,
        (3, None),
        b"%PDF",
        "application/pdf",
    );
    run(dir, &["publish", &deposit]);
    [deposit, sound, captions, transcript]
}

/// What an address answers to a range: the status, the range sent, and the bytes.
fn ranged(agent: &ureq::Agent, url: &str, cookie: &str, range: &str) -> (u16, String, Vec<u8>) {
    let mut answer = agent
        .get(url)
        .header("Cookie", cookie)
        .header("Range", range)
        .call()
        .unwrap();
    let sent = answer.headers().get("content-range");
    let sent = sent.map_or("", |value| value.to_str().unwrap()).to_owned();
    let bytes = answer.body_mut().read_to_vec().unwrap();
    (answer.status().as_u16(), sent, bytes)
}

#[test]
fn a_recording_plays_in_pieces_and_leaves_the_downloads_free() {
    let fixture = institution();
    let [deposit, sound, _, transcript] = interview(fixture.path());
    let (_server, host, agent) = start_http(fixture.path());
    let file = |id: &str| format!("{host}/repository/{deposit}/files/{id}/versions/1");
    let view = format!("{}?view=1", file(&sound));
    let (code, sent, bytes) = ranged(&agent, &view, "", "bytes=0-");
    assert_eq!(
        (code, sent.as_str(), bytes.len()),
        (206, "bytes 0-1048575/2621440", PIECE)
    );
    let (code, sent, bytes) = ranged(&agent, &view, "", "bytes=2097152-");
    assert_eq!(
        (code, sent.as_str(), bytes.len()),
        (206, "bytes 2097152-2621439/2621440", PIECE / 2)
    );
    assert_eq!(usize::from(bytes[0]), 2_097_152 % 251);
    let (code, sent, _) = ranged(&agent, &view, "", "bytes=2621440-");
    assert_eq!((code, sent.as_str()), (416, "bytes */2621440"));
    // Players that asked and do not read keep no slot of the downloads.
    let paused: Vec<_> = (0..4)
        .map(|_| {
            let answer = agent.get(&view).header("Range", "bytes=0-").call().unwrap();
            assert_eq!(answer.status(), 206);
            answer
        })
        .collect();
    let mut whole = agent.get(file(&sound)).call().unwrap();
    assert_eq!(whole.status(), 200);
    let read = whole.body_mut().read_to_vec().unwrap();
    assert_eq!(read.len(), PIECE * 5 / 2);
    drop(paused);
    // The rules of the page hold for each piece, and a file that does not play is a download.
    let older = view.replace("versions/1", "versions/2");
    assert_eq!(ranged(&agent, &older, "", "bytes=0-").0, 404);
    let read = ranged(
        &agent,
        &format!("{}?view=1", file(&transcript)),
        "",
        "bytes=1-",
    );
    assert_eq!((read.0, read.2.as_slice()), (206, b"PDF".as_slice()));
}

#[test]
fn a_recording_shows_with_the_texts_the_library_tied_to_it() {
    let fixture = institution();
    let [deposit, sound, captions, transcript] = interview(fixture.path());
    accounts(fixture.path());
    let (server, host, agent) = start_http(fixture.path());
    let record = || {
        let mut page = agent.get(format!("{host}/record/1")).call().unwrap();
        page.body_mut().read_to_string().unwrap()
    };
    let url = |id: &str| format!("/repository/{deposit}/files/{id}/versions/1?view=1");
    // Before the click the page only holds the player aside, where nothing loads.
    let sound_alone = format!(
        "<template class=\"player-parts\"><audio controls autoplay src=\"{}\" aria-label=\"Interview\"></audio></template>",
        url(&sound)
    );
    let page = record();
    assert!(page.contains(&sound_alone), "{page}");
    assert_eq!(page.matches("<audio").count(), 1);
    assert!(page.contains("data-viewer=\"player\"") && page.contains(">Listen</a>"));

    let mut browser = Browser::new(host.clone());
    browser.sign_in("cataloguer");
    let path = format!("/equipe/repositorio/{deposit}");
    let screen = browser.request(&path, None);
    let csrf = input(screen.body(), "csrf").to_owned();
    assert_eq!(screen.body().matches("value=\"text\">").count(), 2);
    let tie = |file: &str, recording: &str, kind: &str| {
        let form = format!("action=text&file={file}&recording={recording}&kind={kind}");
        browser.change(&path, &csrf, &form)
    };
    let refused = tie(&transcript, &sound, "captions");
    status(&refused, 409);
    assert!(refused.body().contains(".vtt"), "{}", refused.body());
    status(&tie(&captions, &sound, "subtitles"), 400);
    status(&tie(&captions, &sound, "captions"), 303);
    status(&tie(&transcript, &sound, "transcript"), 303);
    // A sound with captions plays where a browser draws them.
    let with_texts = format!(
        "<video controls autoplay src=\"{}\" aria-label=\"Interview\"><track kind=\"captions\" label=\"Captions in English\" src=\"{}\" default></video><p class=\"player-transcripts\">Transcript: <a href=\"{}\" target=\"_blank\" rel=\"noopener\">The interview in writing</a></p>",
        url(&sound),
        url(&captions),
        url(&transcript)
    );
    let page = record();
    assert!(page.contains(&with_texts), "{page}");
    let mut words = agent
        .get(format!("{host}{}", url(&captions)))
        .call()
        .unwrap();
    assert_eq!(words.headers()["content-type"], "text/vtt");
    assert!(
        words
            .body_mut()
            .read_to_string()
            .unwrap()
            .starts_with("WEBVTT")
    );

    // The staff card plays it too, and only the start of the playing is audited.
    let card = browser.request("/equipe/acervo/instancia/1/deposito/arquivos", None);
    assert!(card.body().contains("data-card-viewer=\"player\""));
    assert!(card.body().contains("<video controls autoplay"));
    let play = format!("{host}{path}/files/{sound}/download?seq=1&view=1");
    for range in ["bytes=0-", "bytes=1048576-", "bytes=2097152-"] {
        assert_eq!(ranged(&agent, &play, &browser.session, range).0, 206);
    }
    let screen = browser.request(&path, None);
    assert!(screen.body().contains(&format!(
        "<option value=\"{sound}\" selected>Interview</option>"
    )));
    status(&tie(&captions, "", "captions"), 303);
    status(&tie(&transcript, "", "captions"), 303);
    assert!(record().contains(&sound_alone));
    drop(server);
    let store = open(fixture.path());
    let kept = store.readers().read(|connection| {
        let of = |kind: &str| {
            connection.query_row(
                "SELECT count(*) FROM audit_log WHERE kind = ?1",
                [kind],
                |row| row.get::<_, i64>(0),
            )
        };
        Ok::<_, elzevir_store::StoreError>((of("repository.text")?, of("repository.download")?))
    });
    assert_eq!(kept.unwrap(), (4, 1));
}

/// A record of a talk on two sites, one of them of the library, and whoever chooses.
fn talk(dir: &Path) {
    let field = |tag: &[u8; 3], indicators: [u8; 2], code: u8, text: &str| Field::Data {
        tag: Tag::new(*tag),
        indicators,
        subfields: vec![Subfield {
            code,
            value: text.as_bytes().to_vec(),
        }],
    };
    let record = Record {
        leader: *b"00000nam a2200000 i 4500",
        fields: vec![
            field(b"245", *b"00", b'a', "A talk about rivers"),
            field(
                b"856",
                *b"40",
                b'u',
                "https://media.library.example/rivers.mp4",
            ),
            field(b"856", *b"40", b'u', "https://elsewhere.example/rivers.mp4"),
        ],
    };
    let mut file = Vec::new();
    record.write_iso2709(&mut file).unwrap();
    let store = open(dir);
    let report = import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 1, "{report:?}");
    let chief = StaffCommand::Create {
        login: "chief".into(),
        password_hash: hash_password("synthetic-password").unwrap(),
        permissions: [Permission::StaffInterface, Permission::CatalogPolicy].into(),
    };
    let created = store.submit(WriteCommand::Staff(chief)).unwrap().wait();
    created.unwrap();
    store.shutdown().unwrap();
}

#[test]
fn only_a_site_the_library_named_plays_on_its_page() {
    const CHOICES: &str = "/equipe/admin/escolhas";
    let fixture = institution();
    talk(fixture.path());
    let (_server, host, _) = start_http(fixture.path());
    let mut browser = Browser::new(host);
    browser.sign_in("chief");
    let record = || {
        let page = browser.request("/record/2", None);
        let policy = page.headers()["content-security-policy"].to_str().unwrap();
        (policy.to_owned(), page.into_body())
    };
    let (closed, page) = record();
    assert!(!closed.contains("media-src") && !page.contains("<video"));
    let choose = |sites: &str| {
        let choice = "technical.cataloging.player_sites";
        let page = browser.request(CHOICES, None);
        let csrf = input(page.body(), "csrf").to_owned();
        let named = format!("name=\"choice\" value=\"{choice}\"");
        let (_, form) = page.body().split_once(&named).unwrap();
        let version = input(form, "row_version");
        let form =
            format!("choice={choice}&row_version={version}&action=save&value=text&amount={sites}");
        browser.change(CHOICES, &csrf, &form)
    };
    status(&choose("*.example"), 422);
    status(&choose("media.library.example"), 303);
    let (opened, page) = record();
    assert_eq!(
        opened,
        format!("{closed}; media-src 'self' https://media.library.example")
    );
    assert_eq!(page.matches("<video").count(), 1, "{page}");
    assert!(
        page.contains("<video controls autoplay src=\"https://media.library.example/rivers.mp4\"")
    );
    // Only the page of the record that plays it has the wider policy.
    let other = browser.request("/record/1", None);
    assert_eq!(other.headers()["content-security-policy"], closed);
}
