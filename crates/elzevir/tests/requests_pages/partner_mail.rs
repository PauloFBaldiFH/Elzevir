// SPDX-License-Identifier: GPL-3.0-or-later
//! Partner libraries asked by e-mail on the staff pages, with a mail server of the test
//! (docs/specs/circulation/interlibrary-loan.md, section 8). No message leaves the machine.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use super::*;

/// Every message taken, as it was written.
type Taken = Arc<Mutex<Vec<String>>>;

/// A mail server for as many sessions as come, which refuses whatever goes to `refused`.
fn mail_server(refused: &'static str) -> (u16, Taken) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let taken = Taken::default();
    let keep = Arc::clone(&taken);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            session(stream.unwrap(), refused, &keep);
        }
    });
    (port, taken)
}

fn session(stream: TcpStream, refused: &str, taken: &Taken) {
    let mut writer = stream.try_clone().unwrap();
    let mut reader = BufReader::new(stream);
    writer.write_all(b"220 localhost ESMTP\r\n").unwrap();
    let mut line = String::new();
    while reader.read_line(&mut line).unwrap() > 0 {
        let command = line.to_ascii_uppercase();
        let answer: &[u8] = if command.starts_with("EHLO") {
            b"250-localhost\r\n250 8BITMIME\r\n"
        } else if command.starts_with("RCPT") && line.contains(refused) {
            b"550 no such mailbox\r\n"
        } else if command.starts_with("DATA") {
            writer.write_all(b"354 go on\r\n").unwrap();
            let mut message = String::new();
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line == ".\r\n" {
                    break;
                }
                message.push_str(&line);
            }
            taken.lock().unwrap().push(message);
            b"250 queued\r\n"
        } else if command.starts_with("QUIT") {
            writer.write_all(b"221 bye\r\n").unwrap();
            break;
        } else {
            b"250 ok\r\n"
        };
        writer.write_all(answer).unwrap();
        line.clear();
    }
}

fn change(data: &Path, sql: &str) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(sql)
        .unwrap();
}

/// A library that sends mail by the server at `port`, with four partners that lend books, one
/// of them without an e-mail, and a request for a book.
fn asking(data: &Path, port: Option<u16>) -> (Server, [Person; 3], String) {
    if let Some(port) = port {
        std::fs::write(
            data.join("elzevir.toml"),
            format!(
                "[notices.email]\nfrom = \"biblioteca@example.org\"\nhost = \"127.0.0.1\"\n\
                 port = {port}\nsecurity = \"none\"\n"
            ),
        )
        .unwrap();
    }
    let (server, people) = served(data);
    let all = &people[0];
    let token = all.token();
    for form in [
        "nome=Near+Library&email=near@library.example",
        "nome=Far+Library&email=far@library.example",
        "nome=Gone+Library&email=gone@library.example",
    ] {
        let form = format!("csrf={token}&acao=salvar&empresta=sim&em_uso=sim&{form}");
        assert_status(&all.post(&format!("{PARTNERS}/nova"), &form), 303);
    }
    change(data, "UPDATE branches SET email = 'central@example.org'");
    let new = format!("{REQUESTS}/nova");
    let place = branch(&all.get(&new));
    let form = format!(
        "csrf={token}&cartao=000123&tipo=livro&titulo=Rare+Book&autor=Fictional+Author&ano=1931\
         &unidade={place}&ate=2999-12-31&nota=By+the+window"
    );
    all.done(&new, &form);
    (server, people, format!("{REQUESTS}/1"))
}

/// What the form of the page sends: its version, with `rest`.
fn mail_form(all: &Person, by_mail: &str, rest: &str) -> String {
    let page = all.get(by_mail);
    let version = value_of(&page, "versao");
    format!("csrf={}&versao={version}&{rest}", all.token())
}

const TEXT: &str = "assunto=Request+1&texto=Can+you+lend+it%3F";

#[test]
fn several_partners_are_asked_at_once_and_each_answers() {
    let data = tempfile::tempdir().unwrap();
    let (port, taken) = mail_server("gone@library.example");
    let (server, [all, sees, _], one) = asking(data.path(), Some(port));
    let by_mail = format!("{one}/pedir-por-email");
    says(&all.get(&one), &[&format!("href=\"{by_mail}\"")]);

    // The text says what is asked for and never who asked, nor the note.
    let page = all.get(&by_mail);
    says(
        &page,
        &[
            "value=\"Interlibrary loan: request number 1\"",
            "Title of the book, article or chapter: Rare Book",
            "Author: Fictional Author",
            "Year: 1931",
            "central@example.org",
            "Near Library · near@library.example",
            "Lends Library has no e-mail address.",
        ],
    );
    never(&page, &["000123", "By the window", "Asks Library"]);
    let text = page.split_once("<textarea").unwrap().1;
    never(text.split_once("</textarea>").unwrap().0, &["Silva", "{"]);
    // Who only sees the requests asks nobody.
    assert_status(&sees.get(&by_mail), 403);

    // What is refused comes back as typed, and nothing goes.
    for (rest, why) in [
        (TEXT.to_owned(), "no partner library was chosen"),
        (
            format!("parceira=3&parceira=1&{TEXT}"),
            "Not sent to any: the partner library",
        ),
        (
            "parceira=3&assunto=Request+1&texto=+".to_owned(),
            "needs a subject and a text",
        ),
    ] {
        let answer = all.post(&by_mail, &mail_form(&all, &by_mail, &rest));
        assert_status(&answer, 422);
        says(&answer, &[why, "value=\"Request 1\""]);
    }
    let old = format!("csrf={}&versao=0&parceira=3&{TEXT}", all.token());
    says(
        &all.post(&by_mail, &old),
        &["somebody changed this request"],
    );
    assert!(taken.lock().unwrap().is_empty());

    let form = mail_form(
        &all,
        &by_mail,
        &format!("parceira=3&parceira=4&parceira=5&{TEXT}"),
    );
    let page = all.done(&by_mail, &form);
    says(
        &page,
        &[
            "Asked by e-mail: Far Library, Near Library.",
            "The message did not go to Gone Library",
            "waiting for the answer of the partner",
            "by e-mail to near@library.example",
            "Which library answered",
        ],
    );
    let messages = taken.lock().unwrap().clone();
    assert_eq!(messages.len(), 2, "{messages:?}");
    for (message, to, other) in [
        (&messages[0], "far@library.example", "near@"),
        (&messages[1], "near@library.example", "far@"),
    ] {
        says(
            message,
            &[to, "Reply-To: central@example.org", "Can you lend it?"],
        );
        never(message, &[other, "Silva"]);
    }
    answers(&all, &one);
    let trail = sees.get(&format!("{one}/historico"));
    says(
        &trail,
        &[
            "Asked of a partner library by e-mail: Near Library",
            "The partner library Near Library said it will send it",
            "The partner library Far Library cannot: On loan",
        ],
    );
    never(&trail, &["Can you lend it?", "000123"]);
    drop(server);
}

/// Near Library (3) and Far Library (4) wait: one promises, then the other cannot.
fn answers(all: &Person, one: &str) {
    let version = value_of(&all.get(one), "versao").clone();
    let nobody = format!("csrf={}&versao={version}&acao=vai-enviar", all.token());
    let answer = all.post(one, &nobody);
    assert_status(&answer, 422);
    says(&answer, &["several partner libraries were asked"]);
    let page = step(all, one, "vai-enviar&parceira=3&referencia=N-7");
    says(
        &page,
        &[
            "Now: The partner will send it.",
            "N-7",
            "Also asked, and still to answer: Far Library.",
        ],
    );
    let page = step(all, one, "nao-pode&parceira=4&motivo=On+loan");
    says(&page, &["Now: The partner will send it."]);
    never(&page, &["still to answer", "Which library answered"]);
    // Nobody is asked now, and the page of the message goes back to that of the request.
    let answer = all.get(&format!("{one}/pedir-por-email"));
    assert_status(&answer, 303);
}

#[test]
fn with_no_message_gone_nothing_is_kept_and_what_was_typed_stays() {
    let data = tempfile::tempdir().unwrap();
    let (port, _) = mail_server("@library.example");
    let (server, [all, ..], one) = asking(data.path(), Some(port));
    let by_mail = format!("{one}/pedir-por-email");
    let form = mail_form(&all, &by_mail, &format!("parceira=3&{TEXT}"));
    let answer = all.post(&by_mail, &form);
    assert_status(&answer, 422);
    says(
        &answer,
        &[
            "The message did not go to Near Library",
            "Can you lend it?</textarea>",
            "value=\"3\" checked",
        ],
    );
    says(&all.get(&one), &["still to be asked of a partner"]);
    // An ended request says so instead of sending.
    let form = mail_form(&all, &by_mail, &format!("parceira=3&{TEXT}"));
    step(&all, &one, "cancelar&motivo=Given+up");
    let page = all.done(&by_mail, &form);
    says(&page, &["does not fit this request now"]);
    says(&page, &["codes-refused"]);
    drop(server);
}

#[test]
fn the_text_is_the_library_s_to_change_while_it_has_a_mail_server() {
    const TEXTS: &str = "/equipe/admin/avisos";
    let data = tempfile::tempdir().unwrap();
    let (port, _) = mail_server("nobody@");
    let (server, [all, ..], one) = asking(data.path(), Some(port));
    says(&all.get(TEXTS), &["Request to a partner library"]);
    let text = |body: &str| {
        format!(
            "csrf={}&kind=ILL_PARTNER_REQ&subject=Lend+us&body={body}",
            all.token()
        )
    };
    let preview = all.post(
        &format!("{TEXTS}/textos/previa"),
        &text("%7Bwork%7D%0AUntil+%7Bdate%7D"),
    );
    says(&preview, &["The Lighthouse Letters", "Until "]);
    let refused = all.post(&format!("{TEXTS}/textos"), &text("%7Bname%7D"));
    says(&refused, &["{name}"]);
    assert_status(&refused, 422);
    assert_status(
        &all.post(&format!("{TEXTS}/textos"), &text("%7Bwork%7D")),
        303,
    );
    let page = all.get(&format!("{one}/pedir-por-email"));
    says(&page, &["value=\"Lend us\"", "Author: Fictional Author"]);
    drop(server);
}

#[test]
fn without_a_mail_server_the_page_is_not_there() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ..], one) = asking(data.path(), None);
    let page = all.get(&one);
    never(&page, &["pedir-por-email"]);
    says(&page, &["Write down that it was asked"]);
    assert_status(&all.get(&format!("{one}/pedir-por-email")), 404);
    never(
        &all.get("/equipe/admin/avisos"),
        &["Request to a partner library"],
    );
    drop(server);
}
