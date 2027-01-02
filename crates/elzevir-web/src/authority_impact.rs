// SPDX-License-Identifier: GPL-3.0-or-later
//! The reach of an authority as its block and the merge dialog say it
//! (docs/specs/catalog/authorities.md, items 42 to 45 and 48).

use elzevir_app::authority_impact::{AuthorityImpact, ImpactRoleName, ImpactWork};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::search::Facet;
use elzevir_web_templates::{I18n, ImpactLine, ImpactNote, url_encode};

use crate::concepts;

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// The catalog filtered by the heading of `authority`.
pub(crate) fn catalog_of(authority: LinkedAuthority, heading: &str) -> String {
    let facet = match authority {
        LinkedAuthority::Agent(_) => Facet::Author,
        LinkedAuthority::Subject(_) => Facet::Subject,
    };
    format!(
        "/equipe/acervo?f={}",
        url_encode(&format!("{}:{heading}", facet.name()))
    )
}

/// The roles, what else shows the name, and the sample.
pub(crate) fn note(
    t: &I18n,
    authority: LinkedAuthority,
    heading: &str,
    impact: &AuthorityImpact,
) -> ImpactNote {
    let roles: Vec<String> = impact
        .roles
        .iter()
        .map(|role| {
            let works = ("works", count(role.works));
            match &role.role {
                ImpactRoleName::Contributor(name) => {
                    let name = concepts::relator(t, name);
                    t.get_numbers_and_texts("impact-role", &[works], &[("role", &name)])
                }
                ImpactRoleName::ContributorWithoutRole => t.get_numbers("impact-no-role", &[works]),
                ImpactRoleName::Subject => t.get_numbers("impact-subject", &[works]),
                ImpactRoleName::PlaceOfPublication => t.get_numbers("impact-place", &[works]),
            }
        })
        .collect();
    let elsewhere: Vec<String> = [
        ("impact-subscriptions", impact.subscriptions),
        ("impact-orders", impact.orders),
        ("impact-lists", impact.lists),
    ]
    .into_iter()
    .filter(|(_, n)| *n > 0)
    .map(|(key, n)| t.get_numbers(key, &[("count", count(n))]))
    .collect();
    ImpactNote {
        roles: roles.join(" · "),
        elsewhere: (!elsewhere.is_empty())
            .then(|| format!("{}: {}", t.get("impact-elsewhere"), elsewhere.join(" · "))),
        same_name: (impact.same_name > 0).then(|| {
            let key = match authority {
                LinkedAuthority::Agent(_) => "impact-same-name-subject",
                LinkedAuthority::Subject(_) => "impact-same-name",
            };
            t.get_numbers(key, &[("works", count(impact.same_name))])
        }),
        sample: impact.sample.iter().map(|work| line(t, work)).collect(),
        more: (impact.works > impact.sample.len()).then(|| {
            (
                catalog_of(authority, heading),
                t.get_numbers("impact-more", &[("works", count(impact.works))]),
            )
        }),
    }
}

fn line(t: &I18n, work: &ImpactWork) -> ImpactLine {
    let roles = work.roles.iter().map(|role| match role {
        ImpactRoleName::Contributor(name) => concepts::relator(t, name),
        ImpactRoleName::ContributorWithoutRole => t.get("unlink-as-contributor"),
        ImpactRoleName::Subject => t.get("unlink-as-subject"),
        ImpactRoleName::PlaceOfPublication => t.get("link-role-place"),
    });
    ImpactLine {
        title: work.title.clone(),
        detail: work
            .date
            .clone()
            .into_iter()
            .chain(roles)
            .collect::<Vec<_>>()
            .join(" · "),
    }
}
