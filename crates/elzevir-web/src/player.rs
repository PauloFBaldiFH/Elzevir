// SPDX-License-Identifier: GPL-3.0-or-later
//! How a file of a deposit is shown on a page, and the parts of the player of a recording
//! (docs/specs/repository/deposit.md, stage 5, item 13, and "Audio and video on the
//! record").

use std::collections::{BTreeMap, BTreeSet};

use axum::http::{HeaderValue, header};
use axum::response::Response;
use elzevir_app::repository::{FileId, Showing, TextKind, TextOf, plays_by_name, shown_inline};
use elzevir_domain::player_sites::PlayerSites;
use elzevir_web_templates::{FileView, OnlineAccess, Player};

use crate::AppState;

/// A file as a page knows it.
pub(crate) struct Shelved<'a> {
    pub(crate) id: FileId,
    pub(crate) label: &'a str,
    /// The name and the media type its current version was sent with.
    pub(crate) name: &'a str,
    pub(crate) media_type: &'a str,
    /// Where it is downloaded, and where the browser shows it.
    pub(crate) download: String,
    pub(crate) view: String,
}

impl Shelved<'_> {
    fn showing(&self) -> Option<Showing> {
        shown_inline(self.media_type, self.name).map(|(_, showing)| showing)
    }
}

/// How each of `files` is shown, for those a browser shows; captions show only over their
/// recording.
pub(crate) fn views(
    files: &[Shelved<'_>],
    texts: &BTreeMap<FileId, TextOf>,
) -> BTreeMap<FileId, FileView> {
    files
        .iter()
        .filter_map(|file| {
            let (viewer, key, video) = match file.showing()? {
                Showing::Document => ("document", "file-view", None),
                Showing::Image => ("image", "file-view", None),
                Showing::Audio => ("player", "file-listen", Some(false)),
                Showing::Video => ("player", "file-watch", Some(true)),
                Showing::Captions => return None,
            };
            let view = FileView {
                url: file.view.clone(),
                viewer,
                key,
                player: video.map(|video| player(file, video, files, texts)),
            };
            Some((file.id, view))
        })
        .collect()
}

/// The player of a recording at `address`, when it is of one of the library's own `sites`
/// ("Audio and video on the record", item 6).
pub(crate) fn of_site(sites: &PlayerSites, address: &str) -> Option<FileView> {
    sites.of(address)?;
    let path = address.split(['?', '#']).next().unwrap_or_default();
    let name = path.rsplit('/').next().unwrap_or_default();
    let video = plays_by_name(name)? == Showing::Video;
    Some(FileView {
        url: address.to_owned(),
        viewer: "player",
        key: if video { "file-watch" } else { "file-listen" },
        player: Some(Player {
            video,
            url: address.to_owned(),
            label: name.to_owned(),
            captions: Vec::new(),
            transcripts: Vec::new(),
        }),
    })
}

/// The policy of the page of a record whose addresses `online` lists, when one of them plays.
pub(crate) fn policy_of(state: &AppState, online: &OnlineAccess) -> Option<HeaderValue> {
    let playing = online.addresses.iter().filter(|one| one.view.is_some());
    policy(
        &state.policy,
        &state.technical().player_sites().value,
        playing.map(|one| one.address.as_str()),
    )
}

/// `page` with its own policy, when it has one.
pub(crate) fn under(policy: Option<HeaderValue>, mut page: Response) -> Response {
    if let Some(policy) = policy {
        page.headers_mut()
            .insert(header::CONTENT_SECURITY_POLICY, policy);
    }
    page
}

/// The policy of a page that plays recordings of `sites`: `policy`, with those sites let in
/// for recordings alone. `None` when it plays none from outside.
fn policy<'a>(
    policy: &HeaderValue,
    sites: &PlayerSites,
    addresses: impl Iterator<Item = &'a str>,
) -> Option<HeaderValue> {
    let played: BTreeSet<&str> = addresses.filter_map(|address| sites.of(address)).collect();
    if played.is_empty() {
        return None;
    }
    let mut text = format!("{}; media-src 'self'", policy.to_str().ok()?);
    for site in played {
        // A name of a server, checked by [`PlayerSites`].
        text.push_str(" https://");
        text.push_str(site);
    }
    HeaderValue::from_str(&text).ok()
}

fn player(
    recording: &Shelved<'_>,
    video: bool,
    files: &[Shelved<'_>],
    texts: &BTreeMap<FileId, TextOf>,
) -> Player {
    let of = |kind| {
        let text = TextOf {
            recording: recording.id,
            kind,
        };
        files
            .iter()
            .filter(move |file| texts.get(&file.id) == Some(&text))
    };
    let captions: Vec<_> = of(TextKind::Captions)
        .filter(|file| file.showing() == Some(Showing::Captions))
        .map(|file| (file.label.to_owned(), file.view.clone()))
        .collect();
    Player {
        // A browser draws captions over a video alone, so a sound with captions plays there.
        video: video || !captions.is_empty(),
        url: recording.view.clone(),
        label: recording.label.to_owned(),
        captions,
        transcripts: of(TextKind::Transcript)
            .map(|file| {
                let read = file.showing() == Some(Showing::Document);
                let url = if read { &file.view } else { &file.download };
                (file.label.to_owned(), url.clone())
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(id: u128, name: &'static str, media_type: &'static str) -> Shelved<'static> {
        Shelved {
            id: FileId(id),
            label: name,
            name,
            media_type,
            download: format!("/{id}"),
            view: format!("/{id}?view=1"),
        }
    }

    #[test]
    fn a_recording_plays_with_its_captions_and_offers_its_transcript() {
        let files = [
            file(1, "interview.mp3", "audio/mpeg"),
            // Sent by a system that does not know the type.
            file(2, "interview.vtt", "application/octet-stream"),
            file(3, "interview.pdf", "application/pdf"),
            file(4, "interview.txt", "text/plain"),
            file(5, "other.mp3", "audio/mpeg"),
            file(6, "other.srt", "application/x-subrip"),
        ];
        let text = |recording, kind| TextOf {
            recording: FileId(recording),
            kind,
        };
        let texts = BTreeMap::from([
            (FileId(2), text(1, TextKind::Captions)),
            (FileId(3), text(1, TextKind::Transcript)),
            (FileId(4), text(1, TextKind::Transcript)),
            (FileId(6), text(5, TextKind::Captions)),
        ]);
        let views = views(&files, &texts);
        let shown: Vec<_> = views
            .iter()
            .map(|(id, view)| (id.0, view.viewer, view.key))
            .collect();
        assert_eq!(
            shown,
            [
                (1, "player", "file-listen"),
                (3, "document", "file-view"),
                (5, "player", "file-listen")
            ]
        );
        let player = views[&FileId(1)].player.as_ref().unwrap();
        assert!(player.video, "captions are drawn over a video alone");
        let link = |label: &str, url: &str| (label.to_owned(), url.to_owned());
        assert_eq!(player.captions, [link("interview.vtt", "/2?view=1")]);
        assert_eq!(
            player.transcripts,
            [
                link("interview.pdf", "/3?view=1"),
                link("interview.txt", "/4")
            ]
        );
        let other = views[&FileId(5)].player.as_ref().unwrap();
        assert!(!other.video && other.captions.is_empty());
    }

    #[test]
    fn an_address_plays_only_from_a_site_of_the_library() {
        let sites = PlayerSites::parse("audio.example media.example").unwrap();
        let of = |address: &str| {
            of_site(&sites, address).map(|view| (view.key, view.player.unwrap().label))
        };
        let listen = |name: &str| Some(("file-listen", name.to_owned()));
        assert_eq!(
            of("https://audio.example/h/part-1.mp3"),
            listen("part-1.mp3")
        );
        assert_eq!(of("https://audio.example/a.ogg?v=2#t=9"), listen("a.ogg"));
        assert_eq!(
            of("https://media.example/a.mp4"),
            Some(("file-watch", "a.mp4".to_owned()))
        );
        for address in [
            "https://other.example/a.mp3",
            "http://audio.example/a.mp3",
            "https://audio.example/a.html",
            "https://audio.example/?file=a.mp3",
        ] {
            assert_eq!(of(address), None, "{address}");
        }
        let page = HeaderValue::from_static("default-src 'self'");
        let with = |addresses: &[&str]| policy(&page, &sites, addresses.iter().copied());
        assert_eq!(
            with(&["https://audio.example/a.mp3", "https://audio.example/b.mp3"]).unwrap(),
            "default-src 'self'; media-src 'self' https://audio.example"
        );
        assert_eq!(with(&["https://other.example/a.mp3"]), None);
    }
}
