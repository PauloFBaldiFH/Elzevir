// SPDX-License-Identifier: GPL-3.0-or-later
//! The titles with a hold queue, and moving a hold in the queue of one of them
//! (docs/specs/circulation/holds.md, items 52 to 61; task W2-21).

mod bookings;
mod recalls;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::audit_entities::AuditEntity;

use super::{add_item, after, assert_status, body, csrf, library, request, sign_in, start, today};
use elzevir_domain::catalog::InstanceId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const TITLES: &str = "/equipe/circulacao/filas";
const REASON: &str = "Precisa+do+livro+para+a+prova";

/// The library of the waiting list with its title's holds in the queue instead: patron `n`
/// is in position `n`, the last one still has its Item set aside, and the second picks up
/// at Norte. Returns the patrons' ids and the title's.
fn queued(data: &Path) -> (Vec<i64>, i64) {
    let ids = library(data);
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let last = ids.last().unwrap();
    db.execute(
        "UPDATE holds SET found = NULL, waiting_since = NULL, expires_on = NULL, item_id = NULL,
                          priority = (SELECT count(*) FROM holds AS h WHERE h.id <= holds.id)
         WHERE patron_id <> ?1",
        [last],
    )
    .unwrap();
    let instance: i64 = db
        .query_row("SELECT id FROM instances", [], |row| row.get(0))
        .unwrap();
    drop(db);
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    add_item(&store, InstanceId(instance), "0002", "B1");
    store.shutdown().unwrap();
    (ids, instance)
}

fn hold_of(data: &Path, patron: i64) -> (i64, u32) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT id, priority FROM holds WHERE patron_id = ?1",
            [patron],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
}

/// Posts a move and returns the answer.
fn move_hold(address: SocketAddr, who: &str, instance: i64, fields: &str) -> String {
    let path = format!("{TITLES}/{instance}");
    let page = request(address, "GET", TITLES, who, "");
    let token = csrf(&page);
    request(
        address,
        "POST",
        &path,
        &format!("{who}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}&{fields}"),
    )
}

/// The place in the queue the patron's record shows.
fn place_on_record(address: SocketAddr, who: &str, patron: i64) -> String {
    let page = request(
        address,
        "GET",
        &format!("/equipe/leitores/{patron}?secao=reservas"),
        who,
        "",
    );
    assert_status(&page, 200);
    let place = page.split_once(" in the queue").unwrap().0;
    place.rsplit_once("Place ").unwrap().1.to_owned()
}

#[test]
fn moving_the_second_hold_to_first_shows_on_both_records_and_at_the_next_checkin() {
    let data = tempfile::tempdir().unwrap();
    let (ids, instance) = queued(data.path());
    let (first, second) = (ids[0], ids[1]);
    let (server, address) = start(data.path());
    let who = sign_in(address, "fila");
    assert_eq!(place_on_record(address, &who, first), "1");
    assert_eq!(place_on_record(address, &who, second), "2");

    // The record of a patron in the queue links to it.
    let record = request(
        address,
        "GET",
        &format!("/equipe/leitores/{second}?secao=reservas"),
        &who,
        "",
    );
    let path = format!("{TITLES}/{instance}");
    assert!(
        record.contains(&format!("href=\"{path}\" data-no-prefetch")),
        "{record}"
    );

    let (hold, _) = hold_of(data.path(), second);
    let moved = move_hold(
        address,
        &who,
        instance,
        &format!("reserva={hold}:2&posicao=1&motivo={REASON}&retirada=&pagina=1"),
    );
    assert_status(&moved, 200);
    assert!(
        moved.contains("The hold went from position 2 to position 1."),
        "{moved}"
    );
    // The focus stays on the hold moved, now in the first row.
    let chosen = after(
        &moved,
        "<tr class=\"queue-chosen\"><td><input type=\"radio\" name=\"reserva\" value=\"",
    );
    assert_eq!(chosen, format!("{hold}:1"));
    assert!(moved.contains(" checked autofocus>"), "{moved}");
    assert_eq!(moved.matches(" autofocus></td>").count(), 1);
    assert_eq!(place_on_record(address, &who, first), "2");
    assert_eq!(place_on_record(address, &who, second), "1");

    // Both holds tell what happened, each from its side, and without naming the other.
    let history = |patron: i64| {
        let (hold, _) = hold_of(data.path(), patron);
        request(
            address,
            "GET",
            &format!("/equipe/leitores/{patron}/reservas/{hold}/historico"),
            &who,
            "",
        )
    };
    let own = history(second);
    assert!(
        own.contains("from position 2 to position 1 of the queue. Reason: Precisa do livro"),
        "{own}"
    );
    let other = history(first);
    assert!(
        other.contains("Another hold of the title went from position 2 to position 1"),
        "{other}"
    );
    assert!(!other.contains("Leitor 02"), "{other}");

    // The next check-in gives the Item to who is first now.
    let desk_page = request(address, "GET", "/equipe/circulacao/devolucao", &who, "");
    let desk = after(desk_page.split_once("name=\"desk\"").unwrap().1, "value=\"");
    let returned = request(
        address,
        "POST",
        "/equipe/circulacao/devolucao",
        &format!("{who}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={}&barcode=0002&desk={desk}", csrf(&desk_page)),
    );
    assert!(
        returned.contains(&format!("value=\"{hold}\"")) && returned.contains("Norte"),
        "{returned}"
    );
    drop(server);
}

#[test]
fn a_refused_move_changes_nothing_and_keeps_what_was_typed() {
    let data = tempfile::tempdir().unwrap();
    let (ids, instance) = queued(data.path());
    let (server, address) = start(data.path());
    let who = sign_in(address, "fila");
    let (hold, _) = hold_of(data.path(), ids[1]);
    let (aside, _) = hold_of(data.path(), *ids.last().unwrap());
    let long = "a".repeat(201);
    for (fields, answer) in [
        (
            format!("posicao=1&motivo={REASON}"),
            "Choose the hold to move first.",
        ),
        (
            format!("reserva={hold}:2&posicao=x&motivo={REASON}"),
            "Type the new position as a whole number",
        ),
        (
            format!("reserva={hold}:2&posicao=1&motivo=+"),
            "Moving a hold needs a reason",
        ),
        (
            format!("reserva={hold}:2&posicao=1&motivo={long}"),
            "The reason has more than 200 characters",
        ),
        (
            format!("reserva={hold}:3&posicao=1&motivo={REASON}"),
            "the hold is now in position 2",
        ),
        (
            format!("reserva={hold}:2&posicao=2&motivo={REASON}"),
            "The hold already is in position 2",
        ),
        (
            format!("reserva={hold}:2&posicao=62&motivo={REASON}"),
            "The queue ends at position 61",
        ),
        (
            format!("reserva={aside}:1&posicao=2&motivo={REASON}"),
            "This hold is no longer in the queue",
        ),
    ] {
        let refused = move_hold(address, &who, instance, &fields);
        assert_status(&refused, 200);
        assert!(
            refused.contains(answer) && refused.contains("role=\"alert\""),
            "{fields}: {answer} not in\n{refused}"
        );
        let typed = after(&refused, "name=\"posicao\" min=\"1\" max=\"61\" value=\"");
        assert!(fields.contains(&format!("posicao={typed}")), "{fields}");
        assert!(refused.contains("data-unsaved=\"true\""), "{fields}");
        assert_eq!(hold_of(data.path(), ids[1]), (hold, 2), "{fields}");
    }
    // A form that this page never sends, or without its token.
    for fields in [
        "reserva=x&posicao=1&motivo=a",
        "reserva=1:1&posicao=1&motivo=a&retirada=x",
    ] {
        assert_status(&move_hold(address, &who, instance, fields), 400);
    }
    let forged = request(
        address,
        "POST",
        &format!("{TITLES}/{instance}"),
        &format!("{who}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf=x&reserva={hold}:2&posicao=1&motivo={REASON}"),
    );
    assert_status(&forged, 403);
    drop(server);
    assert_eq!(hold_of(data.path(), ids[1]), (hold, 2));
}

#[test]
fn the_queue_is_read_only_without_the_permission_to_reorder_it() {
    let data = tempfile::tempdir().unwrap();
    let (ids, instance) = queued(data.path());
    let (server, address) = start(data.path());
    let path = format!("{TITLES}/{instance}");
    let reader = sign_in(address, "res");
    let page = request(address, "GET", &path, &reader, "");
    assert_status(&page, 200);
    assert!(page.contains("Leitor 02, Fictício"), "{page}");
    assert!(
        page.contains("Moving a hold needs the permission “Reorder a hold queue”"),
        "{page}"
    );
    assert!(!page.contains("name=\"reserva\"") && !page.contains("name=\"motivo\""));
    let (hold, _) = hold_of(data.path(), ids[1]);
    let refused = move_hold(
        address,
        &reader,
        instance,
        &format!("reserva={hold}:2&posicao=1&motivo={REASON}"),
    );
    assert_status(&refused, 403);
    assert_eq!(hold_of(data.path(), ids[1]), (hold, 2));

    // Who only operates the desk opens neither page, and the answer names the permission.
    let desk = format!("{}Accept: text/html\r\n", sign_in(address, "cir"));
    for path in [TITLES, &path] {
        let refused = request(address, "GET", path, &desk, "");
        assert_status(&refused, 403);
        assert!(
            refused.contains("Holds for patrons") && !refused.contains("Leitor"),
            "{refused}"
        );
    }
    drop(server);
}

/// The block of the title in the staff catalog (docs/specs/catalog/listing.md, items 45m and
/// 45n): the count is the queue and the holds set aside, and it opens the queue.
#[test]
fn the_catalog_block_counts_the_holds_and_links_the_queue_for_who_may_open_it() {
    let data = tempfile::tempdir().unwrap();
    let (ids, instance) = queued(data.path());
    let (server, address) = start(data.path());
    let holds = |login: &str| {
        let who = sign_in(address, login);
        let page = request(address, "GET", "/equipe/acervo", &who, "");
        assert_status(&page, 200);
        let block = page.split_once("data-use=\"holds\">").unwrap().1;
        block.split_once("</span>").unwrap().0.to_owned()
    };
    let count = format!("{} holds", ids.len());
    let link = format!("<a href=\"{TITLES}/{instance}\" data-no-prefetch");
    let linked = holds("res");
    assert!(
        linked.contains(&link) && linked.contains(&count),
        "{linked}"
    );
    let plain = holds("cir");
    assert!(!plain.contains("<a ") && plain.contains(&count), "{plain}");
    drop(server);
}

#[test]
fn the_titles_and_the_queue_state_their_totals_and_pages() {
    let data = tempfile::tempdir().unwrap();
    let (ids, instance) = queued(data.path());
    let (server, address) = start(data.path());
    let who = sign_in(address, "fila");
    let path = format!("{TITLES}/{instance}");

    // The list is reached from its hub, and names no patron.
    let hub = request(address, "GET", "/equipe/modulo/circulacao", &who, "");
    assert!(hub.contains(TITLES), "{hub}");
    let titles = request(address, "GET", TITLES, &who, "");
    assert_status(&titles, 200);
    for text in [
        "One title has holds in its queue.",
        "Titles 1 to 1 of 1.",
        &format!("<a href=\"{path}\" autofocus>Dom Casmurro</a>"),
        "<td>61</td><td>2</td>",
    ] {
        assert!(body(&titles).contains(text), "{text} not in\n{titles}");
    }
    assert!(!titles.contains("Leitor"), "{titles}");
    for order in ["exemplar", "espera"] {
        let page = request(address, "GET", &format!("{TITLES}?ordem={order}"), &who, "");
        assert!(page.contains("aria-current=\"true\"") && page.contains("Dom Casmurro"));
    }
    assert_status(
        &request(address, "GET", &format!("{TITLES}?ordem=x"), &who, ""),
        400,
    );

    let first = request(address, "GET", &path, &who, "");
    for text in [
        "61 holds in the queue for 2 Items in circulation.",
        "Already set aside (1)",
        "Leitor 62, Fictício",
        "Holds 1 to 50 of 61.",
        "rel=\"next\"",
    ] {
        assert!(body(&first).contains(text), "{text} not in\n{first}");
    }
    assert_eq!(first.matches("name=\"reserva\"").count(), 50);
    let second = request(address, "GET", &format!("{path}?pagina=2"), &who, "");
    assert!(second.contains("Holds 51 to 61 of 61."), "{second}");
    let past = request(address, "GET", &format!("{path}?pagina=9"), &who, "");
    assert_status(&past, 303);
    assert!(
        past.contains(&format!("location: {path}?pagina=2")),
        "{past}"
    );

    // One pickup branch keeps the positions of the whole queue.
    let norte = second
        .split("<option value=\"")
        .skip(1)
        .find(|option| option.contains(">Norte<"))
        .and_then(|option| option.split('"').next())
        .unwrap()
        .to_owned();
    let narrowed = request(
        address,
        "GET",
        &format!("{path}?retirada={norte}"),
        &who,
        "",
    );
    assert!(narrowed.contains("Holds 1 to 1 of 1."), "{narrowed}");
    let (hold, _) = hold_of(data.path(), ids[1]);
    assert!(
        narrowed.contains(&format!("value=\"{hold}:2\"")),
        "{narrowed}"
    );
    assert_status(
        &request(address, "GET", &format!("{TITLES}/999999"), &who, ""),
        404,
    );
    drop(server);

    // Each opening is in the log with the patrons it named: 51, 12, 2 and none for the rest.
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let named: Vec<i64> = db
        .prepare(
            "SELECT count(*) FROM audit_log l JOIN audit_entities e ON e.audit_seq = l.seq
             WHERE l.kind = 'patrons.view_hold_queue' AND e.entity_kind = ?1
             GROUP BY l.seq ORDER BY l.seq",
        )
        .unwrap()
        .query_map([AuditEntity::Patron.number()], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(named, [51, 12, 12, 2]);
}

#[test]
fn a_long_queue_offers_a_purchase_suggestion_that_cites_it() {
    let data = tempfile::tempdir().unwrap();
    let (_, instance) = queued(data.path());
    let (server, address) = start(data.path());
    let who = sign_in(address, "compra");
    let path = format!("{TITLES}/{instance}");
    let form_path = "/equipe/aquisicao/sugestoes/nova";
    let link = format!("{form_path}?fila={instance}");

    let page = request(address, "GET", &path, &who, "");
    assert!(
        body(&page).contains(
            "The queue has more than 3 holds for each Item in circulation. 19 more Items \
             would bring it down to 3 for each."
        ),
        "{page}"
    );
    assert!(page.contains(&format!("<a href=\"{link}\">")), "{page}");

    // The form comes with the title, the quantity and the queue, and nobody's name.
    let form = request(address, "GET", &link, &who, "");
    assert_status(&form, 200);
    let today = today().to_string();
    let note = format!("Hold queue on {today}: 61 holds for 2 Items in circulation.");
    for text in ["value=\"Dom Casmurro\"", "value=\"19\"", note.as_str()] {
        assert!(form.contains(text), "{text} not in\n{form}");
    }
    assert!(!form.contains("Leitor"), "{form}");
    assert_eq!(
        after(&form, "name=\"registro\" value=\""),
        instance.to_string()
    );

    // The library has the title, of course, so nothing asks to confirm it.
    let sent = request(
        address,
        "POST",
        form_path,
        &format!("{who}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!(
            "csrf={}&registro={instance}&title=Dom+Casmurro&quantity=19&note={}",
            csrf(&form),
            note.replace(' ', "+").replace(':', "%3A")
        ),
    );
    assert_status(&sent, 303);

    // The queue leads to the suggestion in progress instead of offering another.
    let page = request(address, "GET", &path, &who, "");
    assert!(
        page.contains(&format!("Purchase already suggested on {today}: Requested"))
            && !page.contains(&link),
        "{page}"
    );
    let made = after(&page, "<a href=\"/equipe/aquisicao/sugestoes/").to_owned();
    let made = request(
        address,
        "GET",
        &format!("/equipe/aquisicao/sugestoes/{made}"),
        &who,
        "",
    );
    assert!(
        made.contains(&note) && made.contains("Dom Casmurro"),
        "{made}"
    );

    // Who does not work the suggestions reads that the queue is long, with no link.
    let reader = sign_in(address, "res");
    let page = request(address, "GET", &path, &reader, "");
    assert!(page.contains("19 more Items would"), "{page}");
    assert!(!page.contains("/equipe/aquisicao/sugestoes"), "{page}");

    for missing in ["?fila=999999", "?fila=x"] {
        let answer = request(address, "GET", &format!("{form_path}{missing}"), &who, "");
        assert!(
            answer.starts_with("HTTP/1.0 404 ") || answer.starts_with("HTTP/1.0 400 "),
            "{answer}"
        );
    }
    drop(server);
}

/// Saves how many holds for each Item a queue may have, on the screen of the choices, and
/// returns what the preview said before.
fn choose_holds_per_item(address: SocketAddr, who: &str, number: u32) -> String {
    let choices = "/equipe/admin/escolhas";
    let headers = format!("{who}Content-Type: application/x-www-form-urlencoded\r\n");
    let page = request(address, "GET", choices, who, "");
    assert_status(&page, 200);
    let token = csrf(&page).to_owned();
    // The form gives the version of the row right before the name of its choice.
    let (before, _) = page
        .split_once("value=\"circulation.holds.holds_per_item\"")
        .unwrap();
    let (_, form) = before.rsplit_once("<form").unwrap();
    let row_version = after(form, "name=\"row_version\" value=\"");
    let post = |action: &str| {
        let fields = format!(
            "csrf={token}&row_version={row_version}&choice=circulation.holds.holds_per_item\
             &value=number&amount={number}&action={action}"
        );
        request(address, "POST", choices, &headers, &fields)
    };
    let preview = post("preview");
    assert_status(&preview, 200);
    assert_status(&post("save"), 303);
    preview
}

#[test]
fn the_number_the_library_chose_changes_the_list_the_queue_and_the_purchase_alike() {
    let data = tempfile::tempdir().unwrap();
    let (_, instance) = queued(data.path());
    let (server, address) = start(data.path());
    let who = sign_in(address, "compra");
    let admin = sign_in(address, "regras");
    let path = format!("{TITLES}/{instance}");
    let form = format!("/equipe/aquisicao/sugestoes/nova?fila={instance}");
    let long = format!("{TITLES}?ordem=fila&#38;longas=1");
    let get = |path: &str| request(address, "GET", path, &who, "");

    // Koha's 3: 61 holds for 2 Items ask for 19 more.
    let list = get(TITLES);
    assert!(list.contains("<td>19</td>"), "{list}");
    assert!(
        list.contains(&format!(
            "<a href=\"{long}\">See only the long queue (more than 3 holds"
        )),
        "{list}"
    );

    let preview = choose_holds_per_item(address, &admin, 10);
    assert!(
        preview.contains("Titles whose hold queue is long: 1 now, 1 with"),
        "{preview}"
    );
    let list = get(&format!("{TITLES}?ordem=fila&longas=1"));
    assert!(
        list.contains("One queue has more than 10 holds") && list.contains("<td>5</td>"),
        "{list}"
    );
    assert!(get(&path).contains("5 more Items would bring it down to 10 for each."));
    assert!(get(&form).contains("value=\"5\""));

    // Past what the queue has, it is long nowhere.
    let preview = choose_holds_per_item(address, &admin, 31);
    assert!(
        preview.contains("Titles whose hold queue is long: 1 now, 0 with"),
        "{preview}"
    );
    let list = get(TITLES);
    assert!(
        list.contains("Dom Casmurro") && !list.contains("See only"),
        "{list}"
    );
    let list = get(&format!("{TITLES}?ordem=fila&longas=1"));
    assert!(
        list.contains("No queue has more than 31 holds") && list.contains("See every queue"),
        "{list}"
    );
    assert!(!get(&path).contains("bring it down"));
    let opened = get(&form);
    assert!(opened.contains("61 holds for 2 Items") && !opened.contains("value=\"5\""));
    drop(server);
}
