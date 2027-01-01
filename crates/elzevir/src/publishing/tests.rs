// SPDX-License-Identifier: GPL-3.0-or-later
//! The choice, the pace of the attempts and what survives a restart. The exchange with an
//! authority is proven by `e2e/publish-pebble.py`.

use super::{settings::Refusal, *};

fn choice(name: &str) -> Settings {
    Settings {
        name: name.to_owned(),
        port: 443,
        via: Via::Direct,
        staff: false,
        authority: None,
        authority_root: None,
    }
}

fn hosts() -> StaffMode {
    StaffMode::Hostname {
        catalog_host: "library.example.org".to_owned(),
        staff_host: "desk.example.org".to_owned(),
    }
}

#[test]
fn only_a_full_internet_name_can_be_published() {
    let mut good = choice(" Library.Example.ORG. ");
    good.validate(&StaffMode::default()).unwrap();
    assert_eq!(good.name, "library.example.org");
    for bad in [
        "",
        "library",
        "192.0.2.7",
        "1.2.3",
        "*.example.org",
        "https://library.example.org",
        "library.example.org:443",
        "library.example.org/catalog",
        "biblioteca.são-paulo.example",
    ] {
        let refused = choice(bad).validate(&StaffMode::default());
        assert_eq!(refused, Err(Refusal::Name), "{bad}");
    }
}

#[test]
fn port_and_authority_have_bounds() {
    for (port, accepted) in [
        (443, true),
        (80, false),
        (0, false),
        (1023, false),
        (7443, true),
    ] {
        let mut settings = choice("library.example.org");
        settings.port = port;
        let result = settings.validate(&StaffMode::default());
        assert_eq!(result.is_ok(), accepted, "{port}");
    }
    for authority in [
        "http://ca.example.org/dir",
        "ca.example.org",
        "https://a:b@ca.example.org/",
    ] {
        let mut settings = choice("library.example.org");
        settings.authority = Some(authority.to_owned());
        let result = settings.validate(&StaffMode::default());
        assert_eq!(result, Err(Refusal::Authority), "{authority}");
    }
}

#[test]
fn the_staff_area_is_published_only_when_asked_and_only_where_it_can_be() {
    let mut settings = choice("library.example.org");
    settings.validate(&hosts()).unwrap();
    assert_eq!(settings.names(&hosts()), ["library.example.org"]);
    settings.staff = true;
    settings.validate(&hosts()).unwrap();
    assert_eq!(
        settings.names(&hosts()),
        ["library.example.org", "desk.example.org"]
    );
    assert_eq!(
        choice("other.example.org").validate(&hosts()),
        Err(Refusal::CatalogName)
    );
    let separate = StaffMode::SeparateListener {
        listen: "127.0.0.1:7391".parse().unwrap(),
        allow_ips: Vec::new(),
    };
    assert_eq!(settings.validate(&separate), Err(Refusal::StaffListener));
}

#[test]
fn a_damaged_choice_is_an_error_and_a_missing_one_is_not_published() {
    let data = tempfile::tempdir().unwrap();
    let mode = StaffMode::default();
    assert_eq!(settings::load(data.path(), &mode), Ok(None));
    let chosen = choice("library.example.org");
    settings::save(data.path(), Some(&chosen)).unwrap();
    assert_eq!(settings::load(data.path(), &mode), Ok(Some(chosen)));
    std::fs::write(data.path().join("publication.toml"), "name = 'library'").unwrap();
    assert!(settings::load(data.path(), &mode).is_err());
    settings::save(data.path(), None).unwrap();
    settings::save(data.path(), None).unwrap();
    assert_eq!(settings::load(data.path(), &mode), Ok(None));
}

fn progress() -> Progress {
    Progress {
        attempts: Attempts::default(),
        validity: None,
        renewal: None,
        asked: None,
    }
}

#[test]
fn each_failure_waits_longer_and_too_many_requests_wait_hours() {
    let mut progress = progress();
    assert!(progress.due(1_000));
    let mut waits = Vec::new();
    for _ in 0..6 {
        progress.failed(1_000, Problem::NotReached);
        waits.push(progress.attempts.next.unwrap() - 1_000);
    }
    assert_eq!(waits, [300, 1_200, 3_600, 14_400, 43_200, 43_200]);
    assert!(!progress.due(1_000 + 43_199));
    assert!(progress.due(1_000 + 43_200));
    // A clock that went back years does not hold the next attempt for years.
    assert!(progress.due(-1_000_000));

    let mut refused = self::progress();
    refused.failed(1_000, Problem::TooMany);
    assert_eq!(refused.attempts.next, Some(1_000 + 14_400));
}

#[test]
fn the_operator_can_hurry_until_the_authority_would_refuse() {
    let mut progress = progress();
    progress.attempts.recent = vec![1_000, 1_100, 1_200];
    progress.failed(1_200, Problem::NotReached);
    assert!(progress.hurry(1_300).is_ok());
    assert!(progress.due(1_300));
    progress.attempts.recent.push(1_300);
    progress.failed(1_300, Problem::NotReached);
    assert!(progress.hurry(1_400).is_err());
    assert!(!progress.due(1_400), "the wait goes on");
    assert!(
        progress.hurry(1_000 + HOUR).is_ok(),
        "an hour later there is room"
    );
}

#[test]
fn renewal_comes_before_the_end_whatever_the_length_of_the_validity() {
    let day = 24 * HOUR;
    for days in [90, 64, 45, 6] {
        let validity = Validity {
            from: 0,
            until: days * day,
            identifier: None,
        };
        assert_eq!(validity.default_renewal(), days * day / 3 * 2);
        assert!(validity.latest_renewal() > validity.default_renewal());
        assert!(validity.until - validity.latest_renewal() >= day, "{days}");
    }
}

#[test]
fn neither_the_choice_nor_the_certificate_goes_into_a_backup() {
    let data = tempfile::tempdir().unwrap();
    let opened = crate::open_store(data.path()).unwrap();
    settings::save(data.path(), Some(&choice("library.example.org"))).unwrap();
    let store = Store::new(data.path());
    store
        .save_certificate(&store::Certificate {
            directory: "https://ca.example.org/".into(),
            names: vec!["library.example.org".into()],
            chain: String::new(),
            key: "fictional".into(),
        })
        .unwrap();
    assert!(store.certificate().is_some());
    assert!(
        data.path().join("publication.toml").is_file()
            && data.path().join("https/certificate.json").is_file()
    );
    let manifest = crate::backup_archive::create(
        data.path(),
        "config",
        &data.path().join("backup.age"),
        Some(opened.store.readers()),
    )
    .unwrap();
    assert!(
        !manifest
            .entries
            .iter()
            .any(|entry| entry.name.contains("publication") || entry.name.contains("https")),
        "a restore on another computer would publish"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |name: &str| {
            let path = data.path().join(name);
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777
        };
        assert_eq!(mode("https"), 0o700);
        assert_eq!(mode("https/certificate.json"), 0o600);
        assert_eq!(mode("publication.toml"), 0o600);
    }
}

#[tokio::test]
async fn a_choice_is_kept_before_it_takes_effect_and_a_refused_one_changes_nothing() {
    let data = tempfile::tempdir().unwrap();
    let (publisher, client) = prepare(
        data.path().to_owned(),
        StaffMode::default(),
        axum::Router::new(),
        "0".repeat(32),
    );
    let control = shutdown::Control::default();
    let running = tokio::spawn(publisher.run(control.receiver()));
    assert!(client.change(Some(choice("library")), None).await.is_err());
    assert!(client.retry().await.is_err());
    assert_eq!(client.view(), View::default());
    let mut chosen = choice("library.invalid");
    chosen.port = std::net::TcpListener::bind("0.0.0.0:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let view = client.change(Some(chosen.clone()), None).await.unwrap();
    assert_eq!(view.settings, Some(chosen));
    assert!(data.path().join("publication.toml").exists());
    let view = client.change(None, None).await.unwrap();
    assert_eq!((view.phase, view.settings), (Phase::Off, None));
    assert!(!data.path().join("publication.toml").exists());
    control.request();
    running.await.unwrap();
}

#[tokio::test]
async fn the_browser_is_asked_to_use_https_alone_on_the_published_name() {
    use tower::ServiceExt as _;
    let site = axum::Router::new()
        .route("/", axum::routing::get(|| async { "ok" }))
        .layer(axum::middleware::map_response(only_https));
    for path in ["/", "/nothing"] {
        let request = axum::http::Request::get(path).body(axum::body::Body::empty());
        let answer = site.clone().oneshot(request.unwrap()).await.unwrap();
        let header = answer.headers().get("strict-transport-security");
        assert_eq!(header.unwrap(), "max-age=2592000");
    }
}
