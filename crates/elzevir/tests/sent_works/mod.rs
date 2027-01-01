// SPDX-License-Identifier: GPL-3.0-or-later
//! The works an author sends to the repository from the OPAC, on the running server
//! (docs/specs/repository/academic-output.md, sections 4 and 5).

use super::cash_pages::{Person, location, never, plain, says};
use super::*;

const WORKS: &str = "/conta/trabalhos";
/// What the main file says.
const PDF: &str = "%PDF-1.7 a fictional thesis";

/// The staff account that may do everything, and Ana, who has a password; the module of the
/// works is off and the repository is on, as in every new library.
fn opened(data: &Path) -> (Server, Person, Person) {
    let ana = library(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "all".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: Permission::ALL.iter().copied().collect(),
        }),
    );
    store.shutdown().unwrap();
    let (server, address) = start_with_password(data, ana);
    let [all, ana] = [sign_in(address, "all"), patron_sign_in(address)]
        .map(|session| Person { address, session });
    (server, all, ana)
}

/// Ticks the category of Ana, as the page of the categories does.
fn tick(data: &Path) {
    let store = open(data);
    let category = PatronCategoryId(1);
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::SetSends {
            category,
            allowed: true,
        })),
    );
    store.shutdown().unwrap();
}

fn token(person: &Person) -> String {
    csrf(&person.get("/conta")).to_owned()
}

/// The form of a work called `title`, with `more`.
fn form(ana: &Person, title: &str, more: &str) -> String {
    format!(
        "csrf={}&kind=doctoral-thesis&title={title}&authors=Silva,+Ana&advisors=Prof.+Fictional\
         &degree=Doctorate+in+winds&institution=University+of+nowhere\
         &summary=About+nothing&keywords=nothing%0D%0Afiction&language=por&year=2026\
         &licence=CC+BY+4.0{more}",
        token(ana)
    )
}

/// Sends `content` as a file called `name`.
fn attach(ana: &Person, work: &str, (role, name): (&str, &str), content: &str) -> String {
    let mark = "----a-fictional-boundary";
    let part = |name: &str, more: &str, value: &str| {
        format!(
            "--{mark}\r\nContent-Disposition: form-data; name=\"{name}\"{more}\r\n\r\n{value}\r\n"
        )
    };
    let body = [
        part("csrf", "", &token(ana)),
        part("role", "", role),
        part("file", &format!("; filename=\"{name}\""), content),
        format!("--{mark}--\r\n"),
    ]
    .concat();
    let headers = format!(
        "{}Content-Type: multipart/form-data; boundary={mark}\r\n",
        ana.session
    );
    let path = format!("{work}/arquivos");
    plain(&send(ana.address, "POST", &path, &headers, &body))
}

/// The address of the file called `name` on `page`.
fn file<'a>(page: &'a str, name: &str) -> &'a str {
    let before = page.split_once(&format!("\" download>{name}")).unwrap().0;
    before.rsplit_once("href=\"").unwrap().1
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one journey over one server, each step on what the one before left"
)]
fn an_author_writes_a_work_sends_it_and_takes_it_back() {
    let data = tempfile::tempdir().unwrap();
    let (server, all, ana) = opened(data.path());
    // Off, nothing answers and nothing leads there; on without the repository, neither.
    assert_status(&ana.get(WORKS), 404);
    assert_status(&all.switch_module("repository", false), 303);
    assert_status(&all.switch_module("academic_deposits", true), 303);
    assert_status(&ana.get(WORKS), 404);
    never(&ana.get("/conta"), &[WORKS]);
    assert_status(&all.switch_module("repository", true), 303);

    // No category is ticked, so the page says who decides and takes nothing.
    says(
        &ana.get(WORKS),
        &["Source: the rules of the library for your category"],
    );
    let refused = ana.post(WORKS, &form(&ana, "A+thesis", ""));
    assert_status(&refused, 422);
    says(&refused, &["for your category", "value=\"A thesis\""]);
    drop(server);
    tick(data.path());
    let (server, address) = start(data.path());
    let [all, ana] = [sign_in(address, "all"), patron_sign_in(address)]
        .map(|session| Person { address, session });
    says(&ana.get("/conta"), &[WORKS, "My works"]);

    // The first author is who writes, and a year that is not one is refused as typed.
    says(&ana.get(&format!("{WORKS}/novo")), &["Silva, Ana"]);
    let wrong = ana.post(
        WORKS,
        &form(&ana, "A+thesis", "").replace("year=2026", "year=soon"),
    );
    assert_status(&wrong, 422);
    says(
        &wrong,
        &[
            "The year is a number",
            "value=\"soon\"",
            "value=\"A thesis\"",
        ],
    );

    // Half of it is enough to save it.
    let begun = ana.post(WORKS, &format!("csrf={}&title=A+thesis", token(&ana)));
    assert_status(&begun, 303);
    let work = location(&begun).split('?').next().unwrap().to_owned();
    says(&ana.get(WORKS), &["A thesis", "Being written"]);
    let sending = format!("{work}/enviar");
    says(
        &ana.get(&sending),
        &[
            "Before you send it:",
            "Fill in: Licence.",
            "The main file is missing.",
        ],
    );
    let version = value_of(&ana.get(&work), "version");
    let page = ana.done(
        &work,
        &form(&ana, "A+thesis", &format!("&version={version}")),
    );
    says(&page, &["Saved.", "Prof. Fictional"]);
    // The same page sent again is of a work that changed.
    let stale = ana.post(
        &work,
        &form(&ana, "Another", &format!("&version={version}")),
    );
    assert_status(&stale, 422);
    says(&stale, &["changed in another window", "value=\"Another\""]);

    // The main file is a PDF and is one; a supplement may be a table.
    for (role, name, content, why) in [
        ("main", "thesis.docx", "PK", "The main file must be a PDF."),
        ("main", "thesis.pdf", "<html>", "not what its name says"),
        (
            "supplement",
            "page.html",
            "<html>",
            "This type of file is not taken.",
        ),
        ("supplement", "data.csv", "", "or it is empty"),
    ] {
        let answer = attach(&ana, &work, (role, name), content);
        assert_status(&answer, 422);
        says(&answer, &[why]);
    }
    assert_status(&attach(&ana, &work, ("main", "thesis.pdf"), PDF), 303);
    assert_status(&attach(&ana, &work, ("supplement", "data.csv"), "a;b"), 303);
    let page = ana.get(&work);
    let kept = ana.get(file(&page, "thesis.pdf"));
    assert_status(&kept, 200);
    says(&kept, &[PDF, "attachment", "no-store"]);
    ana.done(file(&page, "data.csv"), &format!("csrf={}", token(&ana)));
    never(&ana.get(&work), &["data.csv"]);

    // Nobody else sees it: neither who is not signed in, nor the search, nor the staff.
    let stranger = Person {
        address,
        session: String::new(),
    };
    for path in [&*work, file(&page, "thesis.pdf"), &sending] {
        let answer = stranger.get(path);
        assert_status(&answer, 303);
        never(&answer, &["A thesis", "%PDF"]);
    }
    never(&stranger.get("/search?q=thesis"), &["/record/"]);

    // The declaration has to be accepted as it is.
    let page = ana.get(&sending);
    says(&page, &["I declare that I am the author", "thesis.pdf"]);
    let text = page
        .split_once("name=\"declaration\" hidden aria-hidden=\"true\">")
        .unwrap()
        .1
        .split_once("</textarea>")
        .unwrap()
        .0
        .replace("&#39;", "'")
        .replace(' ', "+");
    let version = value_of(&page, "version");
    let body = format!("csrf={}&version={version}", token(&ana));
    for declared in ["", "&accepted=1", "&accepted=1&declaration=Nothing"] {
        let answer = ana.post(&sending, &format!("{body}{declared}"));
        assert_status(&answer, 422);
        says(&answer, &["the declaration was not accepted"]);
    }
    let accepted = format!("{body}&accepted=1&declaration={text}");
    says(
        &ana.done(&sending, &accepted),
        &["The work was sent.", "Waiting for the library"],
    );

    // Sent, it is read and not changed.
    let page = ana.get(&work);
    says(
        &page,
        &["What you declared", "I declare that I am the author"],
    );
    let again = ana.post(&work, &form(&ana, "Another", "&version=9"));
    assert_status(&again, 422);
    says(&again, &["Waiting for the library"]);
    assert_status(&attach(&ana, &work, ("supplement", "data.csv"), "a;b"), 422);
    // Turning the module off says what waits.
    says(
        &all.get("/equipe/admin/modulos?modulo=academic_deposits"),
        &["Works that wait: 1"],
    );
    let page = ana.done(&format!("{work}/retirar"), &format!("csrf={}", token(&ana)));
    says(&page, &["The work was taken back.", "Taken back"]);
    drop(server);
}

const RECEIVED: &str = "/equipe/repositorio/recebidos";

/// Writes a work called `title` with a main file and sends it: its address for the author.
fn sent(ana: &Person, title: &str, more: &str) -> String {
    let begun = ana.post(WORKS, &form(ana, title, more));
    assert_status(&begun, 303);
    let work = location(&begun).split('?').next().unwrap().to_owned();
    assert_status(&attach(ana, &work, ("main", "thesis.pdf"), PDF), 303);
    send_now(ana, &work);
    work
}

/// Accepts the declaration and sends the work.
fn send_now(ana: &Person, work: &str) {
    let sending = format!("{work}/enviar");
    let page = ana.get(&sending);
    let (_, text) = page
        .split_once("name=\"declaration\" hidden aria-hidden=\"true\">")
        .unwrap();
    let (text, _) = text.split_once("</textarea>").unwrap();
    let body = format!(
        "csrf={}&version={}&accepted=1&declaration={}",
        token(ana),
        value_of(&page, "version"),
        text.replace("&#39;", "'").replace(' ', "+")
    );
    says(&ana.done(&sending, &body), &["The work was sent."]);
}

/// The page of the work for who decides, and the form of what they do, over what it shows.
fn decision(all: &Person, received: &str, what: &str) -> String {
    let page = all.get(received);
    let year = value_of(&page, "year");
    format!(
        "csrf={}&version={}&kind=doctoral-thesis&title={}&authors=Silva,+Ana\
         &advisors=Prof.+Fictional&degree={}&institution=University+of+nowhere\
         &summary=About+nothing&keywords=nothing%0D%0Afiction\
         &language=por&year={year}&licence=CC+BY+4.0&{what}",
        csrf(&page),
        value_of(&page, "version"),
        value_of(&page, "title").replace(' ', "+"),
        value_of(&page, "degree").replace(' ', "+"),
    )
}

#[test]
fn the_library_corrects_approves_and_refuses_what_was_sent() {
    let data = tempfile::tempdir().unwrap();
    let (server, all, _) = opened(data.path());
    assert_status(&all.switch_module("academic_deposits", true), 303);
    drop(server);
    tick(data.path());
    let (server, address) = start(data.path());
    let [all, desk, ana] = [
        sign_in(address, "all"),
        sign_in(address, "cat"),
        patron_sign_in(address),
    ]
    .map(|session| Person { address, session });
    let work = sent(&ana, "Winds+of+nowhere", "");
    let received = work.replace(WORKS, RECEIVED);

    // Only who has the permission sees what was sent.
    for path in [RECEIVED, &*received] {
        assert_status(&desk.get(path), 403);
    }
    says(
        &all.get(RECEIVED),
        &[
            "Winds of nowhere",
            "Silva, Ana",
            "Doctoral thesis",
            "Works that wait: 1",
        ],
    );
    let page = all.get(&received);
    says(
        &page,
        &["I declare that I am the author", "000123", "A new record"],
    );
    let kept = all.get(file(&page, "thesis.pdf"));
    says(&kept, &[PDF, "attachment"]);

    // A correction needs words; the author reads them, changes the work and sends it again.
    let refused = all.post(&received, &decision(&all, &received, "acao=corrigir"));
    assert_status(&refused, 422);
    says(&refused, &["the author has to be told why"]);
    let asked = "acao=corrigir&palavras=The+year+is+wrong.";
    let page = all.done(&received, &decision(&all, &received, asked));
    says(
        &page,
        &[
            "The author was asked for a correction.",
            "Works that wait: 0",
        ],
    );
    let page = ana.get(&work);
    says(
        &page,
        &["The library asks for a correction", "The year is wrong."],
    );
    let version = value_of(&page, "version");
    let fixed = form(&ana, "Winds+of+nowhere", &format!("&version={version}"));
    assert_status(
        &ana.post(&work, &fixed.replace("year=2026", "year=2025")),
        303,
    );
    send_now(&ana, &work);
    says(&all.get(RECEIVED), &["Sent again after a correction"]);

    // Two people with the page open: the second one is told, and changes nothing.
    let approve = decision(&all, &received, "acao=aprovar&palavras=Well+done.");
    let page = all.done(&received, &approve);
    says(&page, &["in the catalog and open to the public"]);
    let late = approve.replace("acao=aprovar", "acao=recusar");
    let late = all.post(&received, &late.replace("Well+done.", "A+page+is+missing."));
    assert_status(&late, 422);
    says(&late, &["all decided before you", "Approved"]);
    says(&late, &["readonly>A page is missing.</textarea>"]);

    // The author and everybody see the record, with its people, its licence and its file.
    let page = ana.get(&work);
    says(
        &page,
        &[
            "The library approved the work",
            "Well done.",
            "See it in the catalog",
        ],
    );
    let (_, record) = page.split_once("href=\"/record/").unwrap();
    let record = format!("/record/{}", record.split_once('"').unwrap().0);
    let stranger = Person {
        address,
        session: String::new(),
    };
    says(
        &stranger.get(&record),
        &[
            "Winds of nowhere",
            "Silva, Ana",
            "Prof. Fictional",
            "creativecommons.org/licenses/by/4.0/",
            "Doctorate in winds",
            "University of nowhere",
            "/repository/",
        ],
    );
    let number = record.trim_start_matches("/record/");
    let marc = all.get(&format!("/equipe/acervo/instancia/{number}/marc"));
    says(
        &marc,
        &["502", "Doctorate in winds", "University of nowhere"],
    );
    drop(server);
}

#[test]
fn an_approved_work_under_embargo_is_seen_by_nobody_outside() {
    let data = tempfile::tempdir().unwrap();
    let (server, all, _) = opened(data.path());
    assert_status(&all.switch_module("academic_deposits", true), 303);
    drop(server);
    tick(data.path());
    let (server, address) = start(data.path());
    let [all, ana] = [sign_in(address, "all"), patron_sign_in(address)]
        .map(|session| Person { address, session });
    let work = sent(&ana, "Zefirologia", "");
    let received = work.replace(WORKS, RECEIVED);
    let approve = "acao=aprovar&embargo_until=2099-01-31&embargo_reason=publisher";
    let page = all.done(&received, &decision(&all, &received, approve));
    says(&page, &["opens to the public after the day chosen"]);

    let page = ana.get(&work);
    says(
        &page,
        &["The library approved the work", "What the library changed:"],
    );
    never(&page, &["See it in the catalog"]);
    let stranger = Person {
        address,
        session: String::new(),
    };
    for path in [
        "/search?q=zefirologia",
        "/record/1",
        "/api/v1/search?q=zefirologia",
    ] {
        never(&stranger.get(path), &["Zefirologia"]);
    }
    let another = sent(&ana, "Refused", "");
    let received = another.replace(WORKS, RECEIVED);
    let refuse = "acao=recusar&palavras=Not+of+this+school.";
    says(
        &all.done(&received, &decision(&all, &received, refuse)),
        &["The work was refused."],
    );
    says(
        &ana.get(&another),
        &["The library refused the work", "Not of this school."],
    );
    drop(server);
}
