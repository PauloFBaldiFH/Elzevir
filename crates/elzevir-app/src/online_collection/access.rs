// SPDX-License-Identifier: GPL-3.0-or-later
//! Who reads a subscribed title today, where, and which issues
//! (docs/specs/acquisitions/electronic-resources.md, section 8). Pure: the day and the
//! reader are arguments.

use elzevir_domain::acquisitions::access::{Coverage, Grant, Right, coverage, right};
use elzevir_domain::acquisitions::kbart::{Issue, ListedTitle, PartialDay};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronCategoryId;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::packages::PackageId;
use super::platforms::PlatformId;
use super::titles::TitleId;

/// Whom a package is for (item 39).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Audience {
    /// Everybody.
    #[default]
    Everybody,
    /// Who fits one of these.
    Some(AudienceList),
}

/// Who may read a package that is not for everybody.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudienceList {
    /// The patrons of these categories.
    pub categories: Vec<PatronCategoryId>,
    /// The patrons enrolled at these branches.
    pub branches: Vec<BranchId>,
    /// Whoever is at a computer of the library.
    pub in_library: bool,
}

impl AudienceList {
    /// Whether nobody fits it.
    #[must_use]
    pub const fn is_nobody(&self) -> bool {
        self.categories.is_empty() && self.branches.is_empty() && !self.in_library
    }
}

/// Who asks for the record.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reader {
    /// The category and the branch of the patron signed in.
    pub patron: Option<(PatronCategoryId, BranchId)>,
    /// Whether they are at a computer of the library.
    pub in_library: bool,
}

impl Audience {
    /// Whether `reader` is one of them.
    #[must_use]
    pub fn takes(&self, reader: Reader) -> bool {
        match self {
            Self::Everybody => true,
            Self::Some(list) => {
                (list.in_library && reader.in_library)
                    || reader.patron.is_some_and(|(category, branch)| {
                        list.categories.contains(&category) || list.branches.contains(&branch)
                    })
            }
        }
    }
}

/// A title of a package tied to an Instance, with all that decides who reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldTitle {
    /// Which.
    pub id: TitleId,
    /// The package.
    pub package: PackageId,
    /// Its name.
    pub package_name: String,
    /// Whether it is in use.
    pub is_in_use: bool,
    /// Whom it is for.
    pub audience: Audience,
    /// The platform, when the package names one.
    pub platform: Option<HeldPlatform>,
    /// What its agreements give.
    pub grants: Vec<Grant>,
    /// What the vendor says of the title.
    pub title: ListedTitle,
    /// The day it left the package.
    pub left_on: Option<Date>,
}

/// The platform of a [`HeldTitle`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldPlatform {
    /// Which.
    pub id: PlatformId,
    /// The name patrons read.
    pub name: String,
    /// Its address.
    pub address: String,
    /// Whether its links go through the proxy of the institution.
    pub needs_proxy: bool,
}

/// Why a title of a package is not read today (item 42).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoAccess {
    /// The package is out of use.
    PackageOutOfUse,
    /// The title left the package.
    Left(Date),
    /// No agreement of the package holds the day.
    NoAgreement,
    /// The moving wall leaves no issue, or none of it was paid for ever.
    NoIssues,
}

impl HeldTitle {
    /// The issues that can be read `today`, or why none can (items 36 to 38).
    ///
    /// # Errors
    /// [`NoAccess`] when the title is not read today.
    pub fn read_on(&self, today: Date) -> Result<Coverage, NoAccess> {
        let left = self.left_on.filter(|day| *day <= today);
        let is_there = self.is_in_use && left.is_none();
        let Some(right) = self.right(is_there, today) else {
            return Err(match left {
                _ if !self.is_in_use => NoAccess::PackageOutOfUse,
                Some(day) => NoAccess::Left(day),
                None => NoAccess::NoAgreement,
            });
        };
        coverage(&self.title, right, today).ok_or(NoAccess::NoIssues)
    }

    fn right(&self, is_there: bool, today: Date) -> Option<Right> {
        right(is_there, &self.grants, today)
    }

    /// Where it is read: its own address, or that of the platform.
    fn address(&self) -> Option<&str> {
        let own = Some(self.title.address.as_str()).filter(|address| !address.is_empty());
        own.or_else(|| self.platform.as_ref().map(|one| one.address.as_str()))
    }
}

/// A line of the online access of a record (item 35).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessLine {
    /// The platform, or the package when it names none.
    pub name: String,
    /// The issues, in order, each stretch once.
    pub covers: Vec<Coverage>,
    /// The link, or whom it is for.
    pub way: Way,
}

/// What the reader gets of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Way {
    /// The link.
    Open {
        /// Its address, before the proxy.
        address: String,
        /// Whether it goes through the proxy of the institution.
        needs_proxy: bool,
    },
    /// Whom it is for. The address stays here (item 39).
    For(AudienceList),
}

/// The lines of the online access that `reader` sees `today`: one for each platform, those
/// they can open first, each kind by name (items 35 to 40).
#[must_use]
pub fn lines(held: &[HeldTitle], reader: Reader, today: Date) -> Vec<AccessLine> {
    let mut places: Vec<(Place, Vec<(&HeldTitle, Coverage)>)> = Vec::new();
    for one in held {
        let (Ok(covers), Some(_)) = (one.read_on(today), one.address()) else {
            continue;
        };
        let place = Place::of(one);
        match places.iter_mut().find(|(other, _)| *other == place) {
            Some((_, there)) => there.push((one, covers)),
            None => places.push((place, vec![(one, covers)])),
        }
    }
    let mut lines: Vec<AccessLine> = places
        .into_iter()
        .map(|(_, there)| line(there, reader))
        .collect();
    lines.sort_by_cached_key(|one| {
        (
            matches!(one.way, Way::For(_)),
            crate::authority_duplicates::folded(&one.name),
        )
    });
    lines
}

/// Whether anybody can open the title `today` (item 41).
#[must_use]
pub fn is_read_today(held: &[HeldTitle], today: Date) -> bool {
    held.iter().any(|one| {
        let is_for_nobody = matches!(&one.audience, Audience::Some(list) if list.is_nobody());
        !is_for_nobody && one.address().is_some() && one.read_on(today).is_ok()
    })
}

/// What makes one line.
#[derive(PartialEq, Eq)]
enum Place {
    Platform(PlatformId),
    Package(PackageId),
}

impl Place {
    fn of(held: &HeldTitle) -> Self {
        let platform = held.platform.as_ref();
        platform.map_or(Self::Package(held.package), |one| Self::Platform(one.id))
    }
}

/// The line of one platform, by what `reader` can open there or, without any, by whom the
/// rest is for.
fn line(there: Vec<(&HeldTitle, Coverage)>, reader: Reader) -> AccessLine {
    let (open, closed): (Vec<_>, Vec<_>) =
        (there.into_iter()).partition(|(held, _)| held.audience.takes(reader));
    let name = |held: &HeldTitle| {
        let platform = held.platform.as_ref();
        platform.map_or_else(|| held.package_name.clone(), |one| one.name.clone())
    };
    let way = match open.first() {
        Some((held, _)) => Way::Open {
            address: held.address().unwrap_or_default().to_owned(),
            needs_proxy: held.platform.as_ref().is_some_and(|one| one.needs_proxy),
        },
        None => Way::For(all_of(closed.iter().map(|(held, _)| &held.audience))),
    };
    let shown = if open.is_empty() { closed } else { open };
    AccessLine {
        name: shown
            .first()
            .map(|(held, _)| name(held))
            .unwrap_or_default(),
        covers: stretches(shown.into_iter().map(|(_, covers)| covers).collect()),
        way,
    }
}

/// Whoever fits one of `audiences`.
fn all_of<'a>(audiences: impl Iterator<Item = &'a Audience>) -> AudienceList {
    let mut all = AudienceList::default();
    for audience in audiences {
        let Audience::Some(list) = audience else {
            continue;
        };
        all.in_library |= list.in_library;
        all.categories.extend(&list.categories);
        all.branches.extend(&list.branches);
    }
    all.categories.sort_unstable();
    all.categories.dedup();
    all.branches.sort_unstable();
    all.branches.dedup();
    all
}

/// The stretches in the order of their first day, each once. One without days says nothing
/// beside one that has them.
fn stretches(mut covers: Vec<Coverage>) -> Vec<Coverage> {
    let first = |issue: &Issue| issue.day.and_then(PartialDay::first);
    covers.retain(|one| *one != Coverage::default());
    covers.sort_by_key(|one| (first(&one.first), first(&one.last).unwrap_or(Date::MAX)));
    covers.dedup();
    covers
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    const TODAY: Date = date(2027, 3, 10);
    const ANYBODY: Reader = Reader {
        patron: None,
        in_library: false,
    };

    fn held(package: i64, audience: Audience) -> HeldTitle {
        HeldTitle {
            id: TitleId(package),
            package: PackageId(package),
            package_name: format!("Pacote {package}"),
            is_in_use: true,
            audience,
            platform: None,
            grants: Vec::new(),
            title: ListedTitle {
                address: format!("https://pacote{package}.example.org/r"),
                ..ListedTitle::default()
            },
            left_on: None,
        }
    }

    fn on(platform: i64, name: &str, held: HeldTitle) -> HeldTitle {
        HeldTitle {
            platform: Some(HeldPlatform {
                id: PlatformId(platform),
                name: name.to_owned(),
                address: format!("https://{platform}.example.org/"),
                needs_proxy: true,
            }),
            ..held
        }
    }

    fn students() -> Audience {
        Audience::Some(AudienceList {
            categories: vec![PatronCategoryId(3)],
            ..AudienceList::default()
        })
    }

    #[test]
    fn who_is_not_of_the_audience_never_gets_the_address() {
        let title = on(1, "Revistas", held(1, students()));
        let seen = lines(std::slice::from_ref(&title), ANYBODY, TODAY);
        assert!(!format!("{seen:?}").contains("https://"));
        let teacher = Reader {
            patron: Some((PatronCategoryId(4), BranchId(1))),
            in_library: true,
        };
        let seen = lines(std::slice::from_ref(&title), teacher, TODAY);
        assert!(!format!("{seen:?}").contains("https://"));
        let student = Reader {
            patron: Some((PatronCategoryId(3), BranchId(1))),
            ..ANYBODY
        };
        let seen = lines(&[title], student, TODAY);
        let [line] = seen.as_slice() else {
            panic!("one line, not {seen:?}")
        };
        assert_eq!(
            line.way,
            Way::Open {
                address: "https://pacote1.example.org/r".to_owned(),
                needs_proxy: true
            }
        );
    }

    #[test]
    fn two_packages_of_a_platform_are_one_line_and_what_opens_comes_first() {
        let closed = on(1, "Acervo", held(1, students()));
        let open = on(2, "Revistas", held(2, Audience::Everybody));
        let also = on(2, "Revistas", held(3, students()));
        let alone = held(4, Audience::Everybody);
        let seen = lines(&[closed, also, open, alone], ANYBODY, TODAY);
        let said: Vec<_> = seen
            .iter()
            .map(|line| (line.name.as_str(), matches!(line.way, Way::Open { .. })))
            .collect();
        let expected = [("Pacote 4", true), ("Revistas", true), ("Acervo", false)];
        assert_eq!(said, expected);
    }

    #[test]
    fn a_title_that_left_or_whose_agreement_ended_is_not_there() {
        let left = HeldTitle {
            left_on: Some(TODAY),
            ..held(1, Audience::Everybody)
        };
        assert_eq!(left.read_on(TODAY), Err(NoAccess::Left(TODAY)));
        assert!(left.read_on(date(2027, 3, 9)).is_ok());
        let ended = HeldTitle {
            grants: vec![Grant {
                is_active: true,
                is_perpetual: false,
                periods: vec![(None, Some(date(2027, 3, 9)))],
            }],
            ..held(1, Audience::Everybody)
        };
        assert_eq!(ended.read_on(TODAY), Err(NoAccess::NoAgreement));
        let unused = HeldTitle {
            is_in_use: false,
            ..held(1, Audience::Everybody)
        };
        assert_eq!(unused.read_on(TODAY), Err(NoAccess::PackageOutOfUse));
        let all = [left, ended, unused];
        assert!(!is_read_today(&all, TODAY));
        assert!(lines(&all, ANYBODY, TODAY).is_empty());
    }

    #[test]
    fn a_list_with_nobody_in_it_opens_nothing() {
        let nobody = held(1, Audience::Some(AudienceList::default()));
        assert!(!is_read_today(std::slice::from_ref(&nobody), TODAY));
        assert!(is_read_today(&[held(1, students())], TODAY));
    }
}
