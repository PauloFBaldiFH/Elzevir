// SPDX-License-Identifier: GPL-3.0-or-later
//! The latest list of public servers (docs/specs/catalog/copy-cataloging.md, item 40f).

use std::collections::BTreeMap;

use elzevir_app::server_discovery::{
    LatestList, LatestProblem, StartingList, read_starting_list, starting_list,
};
use elzevir_app::source_servers::{
    ServerCommand, ServerError, ServerOutput, SourceServer, SourceServers,
};

use super::*;

const PAGE: &str = "/equipe/admin/servidores/lista-inicial";

/// A library with no server yet.
struct NoServers;

impl SourceServers for NoServers {
    fn servers(&self) -> Result<Vec<SourceServer>, ServerError> {
        Ok(Vec::new())
    }

    fn marks(&self, _: StaffId) -> Result<BTreeMap<ServerId, bool>, ServerError> {
        Ok(BTreeMap::new())
    }

    fn change_server(
        &self,
        _: Option<StaffId>,
        _: ServerCommand,
    ) -> Result<ServerOutput, ServerError> {
        Err(ServerError::Unavailable)
    }
}

/// What the project publishes: a list, or why it was not read.
struct Published(Result<&'static str, LatestProblem>);

impl LatestList for Published {
    fn latest(&self) -> Result<StartingList, LatestProblem> {
        self.0.map(|list| read_starting_list(list).unwrap())
    }
}

fn library(published: Published) -> Router {
    let editor = Arc::new(common::Editor::default());
    let state = state(editor)
        .with_source_servers(Arc::new(NoServers))
        .with_latest_servers(Arc::new(published));
    router(state)
}

/// The page that offers the button, and what the button answers.
async fn pressed(app: &Router, session: &str) -> (StatusCode, String) {
    let page = body(send(app, get(PAGE, Some(session), None)).await).await;
    let (_, token) = page.split_once(r#"name="csrf" value=""#).unwrap();
    let token = token.split('"').next().unwrap();
    let answer = send(
        app,
        post_form(PAGE, Some(session), &format!("csrf={token}")),
    )
    .await;
    (answer.status(), body(answer).await)
}

/// Whether a box of a server of `page` comes ticked.
fn ticked(page: &str) -> bool {
    let mut boxes = page.split(r#"name="servidor""#).skip(1);
    boxes.any(|rest| rest.split('>').next().unwrap().contains(" checked"))
}

#[tokio::test]
async fn the_latest_list_comes_unticked_with_the_new_ones_first() {
    let app = library(Published(Ok(r#"{"servers": [
        {"name": "Alfa", "kind": "z3950", "host": "alfa.example.br", "database": "books",
         "published": "https://a.example/list", "checked": "2026-12-05"},
        {"name": "Beta", "kind": "z3950", "host": "beta.example.br", "database": "books",
         "published": "https://a.example/list", "checked": "2026-12-05", "added": "2026-12-05"}
    ]}"#)));
    let elis = signed_in_as(&app, "elis").await;
    let (status, page) = pressed(&app, &elis).await;
    assert_eq!(status, StatusCode::OK);
    let (alfa, beta) = (page.find(">Alfa<").unwrap(), page.find(">Beta<").unwrap());
    assert!(beta < alfa, "the new one is first: {page}");
    assert_eq!(page.matches("New: entered this list on").count(), 1);
    assert_eq!(page.matches(r#"name="servidor""#).count(), 2);
    assert!(!ticked(&page), "{page}");

    // Confirming with none chosen ticks nothing either.
    let field = |name: &str| {
        let (_, rest) = page
            .split_once(&format!(r#"name="{name}" value=""#))
            .unwrap();
        rest.split('"').next().unwrap()
    };
    let list = field("lista")
        .replace("&#34;", "%22")
        .replace("&quot;", "%22");
    let form = format!(
        "csrf={}&marcados={}&lista={list}",
        field("csrf"),
        field("marcados")
    );
    let confirm = "/equipe/admin/servidores/importar/confirmar";
    let again = body(send(&app, post_form(confirm, Some(&elis), &form)).await).await;
    assert_eq!(again.matches(r#"name="servidor""#).count(), 2, "{again}");
    assert!(!ticked(&again), "{again}");
}

#[tokio::test]
async fn a_list_that_does_not_come_leaves_the_one_of_this_version() {
    let own = starting_list().unwrap().read.lines.len();
    for (why, said) in [
        (LatestProblem::NoResponse, "GitHub did not answer"),
        (LatestProblem::Status(503), "answered with HTTP 503"),
        (LatestProblem::Unreadable, "is not a list this version"),
    ] {
        let app = library(Published(Err(why)));
        let elis = signed_in_as(&app, "elis").await;
        let (status, page) = pressed(&app, &elis).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(page.contains(said), "{said}: {page}");
        assert_eq!(page.matches(r#"name="servidor""#).count(), own);
    }
}

#[tokio::test]
async fn the_latest_list_needs_the_permission_and_the_token() {
    let app = library(Published(Err(LatestProblem::NoResponse)));
    let elis = signed_in_as(&app, "elis").await;
    let forged = send(&app, post_form(PAGE, Some(&elis), "csrf=other")).await;
    assert_eq!(forged.status(), StatusCode::FORBIDDEN);
    let ana = signed_in(&app).await;
    let refused = send(&app, post_form(PAGE, Some(&ana), "csrf=other")).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}
