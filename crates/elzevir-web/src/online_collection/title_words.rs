// SPDX-License-Identifier: GPL-3.0-or-later
//! What the pages of a list of titles say of a title and of a file.

use elzevir_app::online_collection::access::{Audience, HeldTitle, NoAccess};
use elzevir_app::online_collection::titles::MAX_FILE_BYTES;
use elzevir_domain::acquisitions::kbart::{
    Depth, Embargo, EmbargoSide, EmbargoUnit, Issue, ListRefusal, ListedTitle, MAX_FIELD_CHARS,
    MAX_ROWS, PartialDay, ProblemKind, RowProblem,
};
use elzevir_web_templates::I18n;
use jiff::civil::Date;

/// A day, a month, or a year.
fn partial(t: &I18n, day: PartialDay) -> String {
    match day {
        PartialDay::Year(year) => year.to_string(),
        PartialDay::Month(year, month) => t.get_texts(
            "online-month",
            &[
                ("month", &format!("{month:02}")),
                ("year", &year.to_string()),
            ],
        ),
        PartialDay::Day(day) => super::words::day(t, day),
    }
}

/// An issue: its day, its volume, and its number.
fn issue(t: &I18n, issue: &Issue) -> String {
    let mut said = Vec::new();
    said.extend(issue.day.map(|day| partial(t, day)));
    for (key, value) in [
        ("online-volume", &issue.volume),
        ("online-issue", &issue.number),
    ] {
        if !value.is_empty() {
            said.push(t.get_with(key, "value", value));
        }
    }
    said.join(", ")
}

/// From which issue to which; `None` when neither is known.
pub(crate) fn stretch(t: &I18n, first: &Issue, last: &Issue) -> Option<String> {
    let (first, last) = (issue(t, first), issue(t, last));
    match (first.is_empty(), last.is_empty()) {
        (true, true) => None,
        (false, true) => Some(t.get_with("online-covers-from", "first", &first)),
        (true, false) => Some(t.get_with("online-covers-to", "last", &last)),
        (false, false) => {
            Some(t.get_texts("online-covers-both", &[("first", &first), ("last", &last)]))
        }
    }
}

/// Whether the title can be read `today`, which issues, and for whom; or why not (item 42).
pub(super) fn today(t: &I18n, held: &HeldTitle, today: Date) -> String {
    let covers = match held.read_on(today) {
        Ok(covers) => covers,
        Err(NoAccess::PackageOutOfUse) => return t.get("online-today-out-of-use"),
        Err(NoAccess::Left(day)) => {
            return t.get_with("online-today-left", "day", &super::words::day(t, day));
        }
        Err(NoAccess::NoAgreement) => return t.get("online-today-no-agreement"),
        Err(NoAccess::NoIssues) => return t.get("online-today-no-issues"),
    };
    let whom = t.get(match held.audience {
        Audience::Everybody => "online-today-everybody",
        Audience::Some(_) => "online-today-some",
    });
    match stretch(t, &covers.first, &covers.last) {
        Some(covers) => format!(
            "{whom} {}",
            t.get_with("online-today-covers", "covers", &covers)
        ),
        None => whom,
    }
}

/// Which issues are there.
pub(super) fn covers(t: &I18n, title: &ListedTitle) -> String {
    let mut said: Vec<String> = stretch(t, &title.first, &title.last).into_iter().collect();
    said.extend(title.embargo.iter().map(|one| wall(t, *one)));
    said.join("; ")
}

/// A moving wall, in words.
fn wall(t: &I18n, wall: Embargo) -> String {
    let side = match wall.side {
        EmbargoSide::Newest => "newest",
        EmbargoSide::Oldest => "oldest",
    };
    let unit = match wall.unit {
        EmbargoUnit::Days => "days",
        EmbargoUnit::Months => "months",
        EmbargoUnit::Years => "years",
    };
    t.get_numbers(
        &format!("online-wall-{side}-{unit}"),
        &[("count", u64::from(wall.length))],
    )
}

/// What the vendor says of the title, each with its name; what it does not say is left out.
pub(super) fn facts(t: &I18n, title: &ListedTitle) -> Vec<(String, String)> {
    let depth = match title.depth {
        Depth::Unsaid => String::new(),
        Depth::FullText => t.get("online-depth-full"),
        Depth::Selected => t.get("online-depth-selected"),
        Depth::Abstracts => t.get("online-depth-abstracts"),
    };
    let free = if title.is_free {
        t.get("online-yes")
    } else {
        String::new()
    };
    let kind = t.get(if title.is_book {
        "online-kind-book"
    } else {
        "online-kind-serial"
    });
    [
        ("online-kind", kind),
        ("online-online-number", title.online_number.clone()),
        ("online-print-number", title.print_number.clone()),
        ("online-covers", covers(t, title)),
        ("online-depth", depth),
        ("online-covers-notes", title.notes.clone()),
        ("online-publisher", title.publisher.clone()),
        ("online-author", title.author.clone()),
        ("online-edition", title.edition.clone()),
        ("online-free", free),
        ("online-vendor-number", title.vendor_id.clone()),
    ]
    .into_iter()
    .filter(|(_, said)| !said.is_empty())
    .map(|(key, said)| (t.get(key), said))
    .collect()
}

/// What is not the same in the new file, or that the title comes back.
pub(super) fn differences(t: &I18n, was: &ListedTitle, comes: &ListedTitle) -> String {
    let with_all = |title: &ListedTitle| {
        let mut all = facts(t, title);
        all.push((t.get("online-name"), title.title.clone()));
        all.push((t.get("online-address"), title.address.clone()));
        all
    };
    let (was, comes) = (with_all(was), with_all(comes));
    let value = |all: &[(String, String)], name: &str| {
        all.iter()
            .find(|(one, _)| one == name)
            .map_or_else(String::new, |(_, said)| said.clone())
    };
    let mut names: Vec<&String> = comes.iter().map(|(name, _)| name).collect();
    names.extend(
        was.iter()
            .map(|(name, _)| name)
            .filter(|name| value(&comes, name).is_empty()),
    );
    let nothing = t.get("online-changed-nothing");
    let said: Vec<String> = names
        .into_iter()
        .filter_map(|name| {
            let (was, now) = (value(&was, name), value(&comes, name));
            (was != now).then(|| {
                let or_nothing = |text: String| {
                    if text.is_empty() {
                        nothing.clone()
                    } else {
                        text
                    }
                };
                t.get_texts(
                    "online-changed-one",
                    &[
                        ("what", name),
                        ("was", &or_nothing(was)),
                        ("now", &or_nothing(now)),
                    ],
                )
            })
        })
        .collect();
    if said.is_empty() {
        t.get("online-comes-back")
    } else {
        said.join("; ")
    }
}

/// Something of the file that was not read.
pub(super) fn problem(t: &I18n, problem: &RowProblem) -> String {
    let key = match problem.kind {
        ProblemKind::NoTitle => "online-problem-no-title",
        ProblemKind::FirstDay => "online-problem-first-day",
        ProblemKind::LastDay => "online-problem-last-day",
        ProblemKind::DaysInverted => "online-problem-inverted",
        ProblemKind::Embargo => "online-problem-wall",
        ProblemKind::Address => "online-problem-address",
        ProblemKind::TooLong => "online-problem-long",
    };
    let said: String = problem.said.chars().take(120).collect();
    t.get_texts(
        key,
        &[
            ("line", &problem.line.to_string()),
            ("said", &said),
            ("most", &MAX_FIELD_CHARS.to_string()),
        ],
    )
}

/// Why a file is no list of titles.
pub(super) fn unread_file(t: &I18n, refusal: ListRefusal) -> String {
    match refusal {
        ListRefusal::NoTitleColumn => t.get("online-file-no-column"),
        ListRefusal::NoTitles => t.get("online-file-no-titles"),
        ListRefusal::TooManyRows => {
            t.get_with("online-file-many-rows", "most", &MAX_ROWS.to_string())
        }
    }
}

/// Why a file was not taken in.
pub(super) fn too_large(t: &I18n) -> String {
    let most = (MAX_FILE_BYTES / (1024 * 1024)).to_string();
    t.get_with("online-file-too-large", "most", &most)
}
