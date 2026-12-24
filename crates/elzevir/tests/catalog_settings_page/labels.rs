// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-18 through the running server: the labels a batch leaves to replace, printed, told by a
//! person and waiting again when the batch is undone (docs/specs/catalog/call-number.md,
//! sections 46 and 47).
use super::audit::{Desk, pick, row, shelf, written};
use super::review::{get, review, seen};
use super::*;

const LIST: &str = "/equipe/etiquetas/trocar";

/// Changes the numbers of `barcodes` to the ones of their profile, and gives the batch's page.
fn change(desk: &Desk, barcodes: &[&str]) -> String {
    let page = desk.ask(&[]);
    let picked: Vec<String> = barcodes.iter().map(|b| pick(&page, b)).collect();
    let shown = review(desk, &picked, &[]);
    let done = review(desk, &picked, &[("seen", &seen(&shown))]);
    assert_status(&done, 303);
    location(&done)
}

fn numbered(data: &Path, barcode: &str, number: &str) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute(
        "UPDATE items SET call_number = ?2 WHERE barcode = ?1",
        [barcode, number],
    )
    .unwrap();
}

fn location(answer: &str) -> String {
    let to = answer.split_once("location: ").unwrap().1;
    to.split_once("\r\n").unwrap().0.to_owned()
}

fn tell(desk: &Desk, action: &str, picked: &[&str]) -> String {
    let mut fields = vec![("csrf", desk.token.as_str()), ("action", action)];
    fields.extend(picked.iter().map(|item| ("item", *item)));
    post(desk.address, &desk.chief, LIST, &fields)
}

fn undo(desk: &Desk, batch: &str) {
    let path = batch.split_once('?').unwrap().0;
    let fields = [("csrf", desk.token.as_str())];
    let done = post(
        desk.address,
        &desk.chief,
        &format!("{path}/desfazer"),
        &fields,
    );
    assert_status(&done, 303);
}

/// The public search by call number, once the index has what was written.
fn found(address: SocketAddr, number: &str, expected: bool) {
    let path = format!(
        "/search?advanced=1&in=call-number&q={}",
        number.replace(' ', "+")
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let page = request(address, "GET", &path, "", "");
        assert_status(&page, 200);
        if page.contains("Tratado") == expected {
            return;
        }
        assert!(Instant::now() < deadline, "{number}, {expected}: {page}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A sheet that failed is printed again with nothing written, and the label waits until a
/// person says it is on the book. Undoing asks for the old label.
#[test]
fn the_labels_of_a_batch_are_printed_told_and_asked_again_when_it_is_undone() {
    let data = tempfile::tempdir().unwrap();
    shelf(data.path());
    numbered(data.path(), "B10", "Z 1");
    let (_server, address) = start(data.path());
    let desk = Desk::open(address);
    desk.create_profiles();
    assert!(get(&desk, LIST).contains("No label here."));
    found(address, "340 OLD", true);

    let batch = change(&desk, &["B1", "B9"]);
    let page = get(&desk, &batch);
    assert!(page.contains("2 labels to replace"), "{page}");
    let id = batch.split_once('?').unwrap().0.rsplit_once('/').unwrap().1;
    let queue = get(&desk, &format!("{LIST}?lote={id}"));
    assert_status(&queue, 200);
    assert!(queue.contains("To replace: 2"), "{queue}");
    assert!(
        row(&queue, "B1").contains("Centro 340 OLD 340 ASS"),
        "{queue}"
    );
    assert!(row(&queue, "B9").contains("No label 340 ASS"), "{queue}");

    // The print takes the number the Item has now, as often as it is asked.
    let before = written(data.path());
    let picked = pick(&queue, "B1");
    let mut sheets = Vec::new();
    for _ in 0..2 {
        let print = tell(&desk, "print", &[&picked]);
        assert_status(&print, 303);
        let to = location(&print);
        let form = get(&desk, &to);
        assert!(form.contains("Back to the labels to replace"), "{form}");
        let (path, query) = to.split_once('?').unwrap();
        let file = get(&desk, &format!("{path}/csv?{query}"));
        assert_status(&file, 200);
        sheets.push(file.split_once("\r\n\r\n").unwrap().1.to_owned());
    }
    assert!(sheets[0].contains("340 ASS"), "{sheets:?}");
    assert_eq!(sheets[0], sheets[1]);
    assert_eq!(written(data.path()), before, "a print writes nothing");
    assert!(get(&desk, LIST).contains("To replace: 2"));
    found(address, "340 OLD", false);

    let told = tell(&desk, "on_the_book", &[&picked]);
    assert!(told.contains("1 label replaced."), "{told}");
    assert!(told.contains("To replace: 1"), "{told}");
    let later = tell(&desk, "set_aside", &[&pick(&queue, "B9")]);
    assert!(later.contains("1 label left for later."), "{later}");
    assert_eq!(written(data.path()).1, before.1, "no number changes");

    // Undone: the label on the book is the new one, and the other book never got one.
    undo(&desk, &batch);
    let queue = get(&desk, LIST);
    assert!(row(&queue, "B1").contains("340 ASS 340 OLD"), "{queue}");
    assert!(queue.contains("To replace: 1"), "{queue}");
    assert!(queue.contains("No need to replace: 1"), "{queue}");
    let back = get(&desk, &format!("{LIST}?situacao=came_back"));
    assert!(row(&back, "B9").contains("No label"), "{back}");
    assert!(!back.contains("name=\"action\""), "nothing to do there");
    found(address, "340 OLD", true);
}

#[test]
fn a_label_seen_with_another_number_is_left_and_the_queue_needs_the_permission() {
    let data = tempfile::tempdir().unwrap();
    shelf(data.path());
    numbered(data.path(), "B10", "Z 1");
    let (_server, address) = start(data.path());
    let desk = Desk::open(address);
    desk.create_profiles();
    change(&desk, &["B1"]);
    let picked = pick(&get(&desk, LIST), "B1");
    numbered(data.path(), "B1", "by hand");
    let told = tell(&desk, "on_the_book", &[&picked]);
    assert!(told.contains("0 labels replaced."), "{told}");
    assert!(told.contains("1 item was left as it was"), "{told}");
    assert!(row(&told, "B1").contains("340 OLD by hand"), "{told}");

    assert!(tell(&desk, "on_the_book", &[]).contains("Pick at least one item."));
    let empty = tell(&desk, "print", &[]);
    assert!(empty.contains("Pick at least one item that has a call number."));
    assert_status(&tell(&desk, "other", &[&picked]), 400);
    let fields = [("csrf", "wrong"), ("action", "on_the_book")];
    assert_status(&post(address, &desk.chief, LIST, &fields), 403);
    let editor = sign_in(address, "editor");
    assert_status(&request(address, "GET", LIST, &editor, ""), 403);
    let token = csrf(&request(address, "GET", "/equipe", &editor, ""));
    let fields = [("csrf", token.as_str()), ("action", "on_the_book")];
    assert_status(&post(address, &editor, LIST, &fields), 403);
}
