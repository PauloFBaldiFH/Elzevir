// SPDX-License-Identifier: GPL-3.0-or-later
//! The CLI and Staff inventory `pg_dump`'s custom archive alike (ADR 0036,
//! step 5c; spec `universal-import-v4.md`, "`PostgreSQL` custom archive"). The
//! archive holds fictional rows only.
use super::*;

fn archive(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../elzevir-app/tests/data/pgdmp")
        .join(name)
}

fn cli(file: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "inventory"])
        .arg(file)
        .output()
        .unwrap()
}

/// Uploads bytes that are not text, which the shared helper cannot send.
fn upload(address: SocketAddr, cookie: &str, token: &str, bytes: &[u8]) -> String {
    let head = format!(
        "--B\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{token}\r\n--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"backup.dump\"\r\n\r\n"
    );
    let body = [head.as_bytes(), bytes, b"\r\n--B--\r\n"].concat();
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    write!(
        stream,
        "POST /equipe/acervo/importar/inventario/postgresql HTTP/1.0\r\nHost: localhost\r\nCookie: {cookie}\r\nContent-Type: multipart/form-data; boundary=B\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )
    .unwrap();
    stream.write_all(&body).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

#[test]
fn staff_and_the_cli_inventory_an_archive_alike_and_name_its_large_objects() {
    let output = cli(&archive("zlib.dump"));
    assert!(output.status.success(), "{output:?}");
    let note = String::from_utf8_lossy(&output.stderr);
    assert!(note.contains("3 large objects"), "{note}");
    let tables: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(tables["lab.titles"]["rows"], 400);
    assert_eq!(tables["lab.empty_table"]["rows"], 0);

    let data = tempfile::tempdir().unwrap();
    account(data.path());
    let (_server, address) = start(data.path());
    let bia = sign_in(address, "bia");
    let home = request(address, "GET", IMPORT, &format!("Cookie: {bia}\r\n"), "");
    let token = csrf(&home);
    let page = upload(
        address,
        &bia,
        token,
        &std::fs::read(archive("zlib.dump")).unwrap(),
    );
    assert_status(&page, 200);
    assert!(page.contains(">lab.titles</th><td>id, title, note</td><td>400</td>"));
    let t = elzevir_web_templates::I18n::english().unwrap();
    assert!(page.contains(&format!("{}: 3.", t.get("import-pg-large-objects"))));
    assert!(!page.contains("Casmurro"));

    // An archive without large objects says nothing of them.
    let plain = std::fs::read(archive("consumers.dump")).unwrap();
    let page = upload(address, &bia, token, &plain);
    assert_status(&page, 200);
    assert!(!page.contains(&t.get("import-pg-large-objects")));

    let refused = std::fs::read(archive("lz4.dump")).unwrap();
    let page = upload(address, &bia, token, &refused);
    assert_status(&page, 422);
    assert!(page.contains("lz4 compression"));
    let output = cli(&archive("version-1.15.dump"));
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("archive version 1.15.0"));
}
