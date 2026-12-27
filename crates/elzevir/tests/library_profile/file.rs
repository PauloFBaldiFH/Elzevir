// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices of a library taken to another as a file
//! (docs/specs/operations/library-profiles.md, items 33 to 38).

use super::*;

const BOUNDARY: &str = "elzevir-profile-boundary";

fn upload(address: SocketAddr, session: &str, token: &str, file: &str) -> String {
    let headers = format!("{session}Content-Type: multipart/form-data; boundary={BOUNDARY}\r\n");
    let body = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{token}\r\n\
         --{BOUNDARY}\r\nContent-Disposition: form-data; name=\"arquivo\"; filename=\"a.json\"\r\n\
         Content-Type: application/json\r\n\r\n{file}\r\n--{BOUNDARY}--\r\n"
    );
    request(
        address,
        "POST",
        &format!("{PROFILE}/arquivo"),
        &headers,
        &body,
    )
}

/// The choices of a library reach another through the preview; what a newer version wrote
/// is named and stays out, and undoing takes them back.
#[test]
fn the_choices_of_a_library_reach_another_by_a_file() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let token = csrf(&request(address, "GET", PAGE, &admin, ""));
    let saved = decide(address, &admin, &token, [KEY, "1", "save", "yes", ""]);
    assert_status(&saved, 303);
    let download = request(address, "GET", &format!("{PROFILE}/baixar"), &admin, "");
    assert_status(&download, 200);
    let file = download.split_once("\r\n\r\n").unwrap().1;
    assert!(file.contains(&format!("\"{KEY}\": \"1\"")), "{file}");
    drop(server);

    let other = tempfile::tempdir().unwrap();
    library(other.path());
    let (server, address) = start(other.path());
    let admin = sign_in(address, "admin");
    let first = request(address, "GET", PROFILE, &admin, "");
    let token = csrf(&first);
    assert_status(&upload(address, &admin, "wrong", file), 403);
    let newer = upload(address, &admin, &token, r#"{"elzevir_profile": 9}"#);
    assert_status(&newer, 422);
    assert_says(&newer, &["a newer version of Elzevir wrote this file"]);
    let stray = upload(address, &admin, &token, "card,name");
    assert_status(&stray, 422);

    let file = file.replacen(
        "\"choices\": {",
        "\"choices\": {\"circulation.moon\": \"1\",",
        1,
    );
    let preview = upload(address, &admin, &token, &file);
    assert_status(&preview, 200);
    assert_says(
        &preview,
        &["Choices of another library", "circulation.moon"],
    );
    let boxes = marked(&preview);
    assert_eq!(boxes, [KEY]);
    let read = read(&preview);
    let fields = [
        ("csrf", token.as_str()),
        ("perfil", "imported"),
        ("conteudo", file.as_str()),
        ("lido", read.as_str()),
        ("reason", "As the other school"),
        ("marcar", KEY),
    ];
    assert_status(&post(address, &admin, PROFILE, &fields), 303);
    // The same form again is over an older reading.
    assert_status(&post(address, &admin, PROFILE, &fields), 409);
    let page = request(address, "GET", PROFILE, &admin, "");
    assert_says(&page, &["Last profile applied: Choices of another library"]);
    drop(server);
}
