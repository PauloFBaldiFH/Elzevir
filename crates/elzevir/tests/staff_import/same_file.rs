// SPDX-License-Identifier: GPL-3.0-or-later
//! A file sent again (docs/specs/catalog/import.md, item 16).

use elzevir_app::import::undoing::undo_import;
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::BatchId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use sha2::{Digest, Sha256};

use super::damaged::{Desk, numbered, says, staged, started};
use super::*;

const SAID: &str = "Este mesmo arquivo já entrou em ";

/// Sends `file` and answers its preview.
fn previewed(desk: &Desk, data: &Path, operator: StaffId, file: &[u8]) -> (String, String) {
    let url = staged(data, operator, file);
    let review = desk.post(&format!("{url}/prever"), 1, "");
    assert_status(&review, 200);
    (url, review)
}

fn elzevir(data: &Path, command: &[&str], file: &Path) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(command)
        .arg("--data-dir")
        .arg(data)
        .arg(file)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn the_preview_says_that_the_same_file_came_in_and_by_which_import() {
    let (data, operator, server, address) = started();
    let desk = Desk::new(address);
    let file = numbered(3).concat();
    let (url, review) = previewed(&desk, data.path(), operator, &file);
    assert!(!review.contains(SAID), "{review}");
    assert_status(&desk.post(&format!("{url}/confirmar"), 1, ""), 303);

    // The same content, whatever the name it is sent by.
    let (again, review) = previewed(&desk, data.path(), operator, &file);
    says(
        &review,
        &[
            SAID,
            "na importação 1, que gravou 3 registros.",
            "Importar de novo pode repetir os registros no acervo.",
            "<a href=\"/equipe/acervo/importacoes/1\">Ver a importação 1</a>",
        ],
    );

    // One more record makes another file.
    let (_, other) = previewed(&desk, data.path(), operator, &numbered(4).concat());
    assert!(!other.contains(SAID), "{other}");

    // It is a notice: who wants to import it again may, and the last one is told next.
    assert_status(&desk.post(&format!("{again}/confirmar"), 1, ""), 303);
    let (_, review) = previewed(&desk, data.path(), operator, &file);
    says(&review, &["na importação 2, que gravou 3 registros."]);
    drop(server);
}

#[test]
fn an_undone_import_is_not_told_and_the_command_line_tells_the_others() {
    let (data, operator, server, _) = started();
    drop(server);
    let source = data.path().join("acervo.mrc");
    std::fs::write(&source, numbered(2).concat()).unwrap();
    let said = "this same file came in on";

    let preview = ["import", "--preview"];
    assert!(!elzevir(data.path(), &preview, &source).contains(said));
    assert!(!elzevir(data.path(), &["import"], &source).contains(said));
    let renamed = data.path().join("outro.mrc");
    std::fs::copy(&source, &renamed).unwrap();
    for command in [&preview[..], &["import"]] {
        let output = elzevir(data.path(), command, &renamed);
        assert!(output.contains(said), "{output}");
        assert!(
            output.contains("as import 1, which wrote 2 records"),
            "{output}"
        );
    }

    // Undoing asks for the permission to delete records.
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO staff_permissions (staff_id, permission) VALUES (?1, 'delete_records')",
            [operator.0],
        )
        .unwrap();
    let store = ElzevirStore::open(
        &data.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (number, left) in [(2, Some(1)), (1, None)] {
        undo_import(&store, operator, BatchId(number), Timestamp::UNIX_EPOCH).unwrap();
        let digest = format!("{:x}", Sha256::digest(numbered(2).concat()));
        let found = store.import_of_file(&digest).unwrap();
        assert_eq!(found.map(|import| import.batch.0), left);
    }
}
