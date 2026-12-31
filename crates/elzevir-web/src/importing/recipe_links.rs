// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Links" parts of the recipe screens (spec `import-recipe.md`,
//! Writing links, point 9): each link mapping with where its headings are
//! read, and why a page's title or link row is refused.

use elzevir_app::import::recipe::Recipe;
use elzevir_app::import::recipe::link_values::LinkRefusal;
use elzevir_app::import::recipe::links::{
    KindColumn, LinkKind, LinkMapping, LinkRelator, LinkRole, LinkShape, shape,
};
use elzevir_app::import::recipe::rehearse::{LinkCount, RefusedLink};
use elzevir_app::import::recipe::write::{Listed, PageLinks, Refusal};
use elzevir_web_templates::{RecipeLinkView, RefusedLinkRow, RefusedTitle};

/// Each link mapping of `recipe` with what the rehearsal counted for it.
pub(super) fn links_view(recipe: &Recipe, counted: &[LinkCount]) -> Vec<RecipeLinkView> {
    recipe
        .mapping
        .links
        .iter()
        .flatten()
        .zip(1..)
        .map(|(mapping, index)| {
            let count = counted.iter().find(|count| count.index == index);
            RecipeLinkView {
                index,
                role: role_key(mapping.role),
                shape: match shape(recipe.mapping.subject, mapping) {
                    LinkShape::Subject => "import-recipe-link-on-subject",
                    LinkShape::ToOne => "import-recipe-link-to-one",
                    LinkShape::Junction { .. } => "import-recipe-link-junction",
                },
                member: mapping.member,
                via: mapping.via,
                columns: columns(recipe, mapping),
                counts: count.map(|count| (count.links, count.blank, count.refused)),
                first_refused: count
                    .and_then(|count| count.first_refused.as_ref())
                    .map(refused_link),
            }
        })
        .collect()
}

/// The role of each link mapping of `recipe`, in order.
pub(super) fn link_roles(recipe: &Recipe) -> Vec<LinkRole> {
    recipe
        .mapping
        .links
        .iter()
        .flatten()
        .map(|mapping| mapping.role)
        .collect()
}

/// The links a page's titles carry, per mapping, with the mapping's role.
pub(super) fn page_links(
    roles: &[LinkRole],
    tallies: &[PageLinks],
) -> Vec<(usize, &'static str, u64, u64)> {
    tallies
        .iter()
        .filter_map(|tally| {
            let role = roles.get(tally.index.checked_sub(1)?)?;
            Some((tally.index, role_key(*role), tally.links, tally.left_out))
        })
        .collect()
}

/// A refused title of a page review, with its reason and refused link row.
pub(super) fn refused_title(listed: &Listed) -> RefusedTitle {
    let reason = listed.reason.map(|reason| match reason {
        Refusal::Ambiguous => "import-recipe-refused-ambiguous",
        Refusal::TooManyCopies => "import-recipe-refused-too-many-copies",
        Refusal::Link => "import-recipe-refused-link",
    });
    (listed.row, reason, listed.link.as_ref().map(refused_link))
}

fn refused_link(refused: &RefusedLink) -> RefusedLinkRow {
    let reason = match refused.reason {
        LinkRefusal::UnknownKind => "import-recipe-link-refused-unknown-kind",
        LinkRefusal::DanglingReference => "import-recipe-link-refused-dangling",
        LinkRefusal::BadIdentifier => "import-recipe-link-refused-identifier",
        LinkRefusal::Unpaired => "import-recipe-link-refused-unpaired",
        LinkRefusal::TooManyLinks => "import-recipe-link-refused-too-many",
        LinkRefusal::Heading => "import-recipe-link-refused-heading",
    };
    (refused.member, refused.row, reason)
}

fn role_key(role: LinkRole) -> &'static str {
    match role {
        LinkRole::Contribution => "import-recipe-link-contribution",
        LinkRole::Subject => "import-recipe-link-subject",
        LinkRole::Place => "import-recipe-link-place",
        LinkRole::Publisher => "import-recipe-link-publisher",
        LinkRole::Note => "import-recipe-link-note",
    }
}

/// The columns a mapping reads, each with its use and header.
fn columns(recipe: &Recipe, mapping: &LinkMapping) -> Vec<(&'static str, usize, usize, String)> {
    let mut read = vec![(
        "import-recipe-link-heading",
        mapping.member,
        mapping.heading,
    )];
    if let Some(LinkKind::Column(KindColumn { member, column, .. })) = &mapping.kind {
        read.push(("import-recipe-link-kind", *member, *column));
    }
    if let Some(LinkRelator::Column(at)) = &mapping.relator {
        read.push(("import-recipe-link-relator", at.member, at.column));
    }
    if let Some(at) = &mapping.identifier {
        read.push(("import-recipe-link-identifier", at.member, at.column));
    }
    read.into_iter()
        .map(|(key, member, column)| (key, member, column, header(recipe, member, column)))
        .collect()
}

/// The header of a member's column, or an empty string when the recipe
/// does not describe it.
fn header(recipe: &Recipe, member: usize, column: usize) -> String {
    member
        .checked_sub(1)
        .and_then(|index| recipe.source.members.get(index))
        .and_then(|member| {
            member
                .columns
                .iter()
                .find(|described| described.position == column)
        })
        .map(|described| described.header.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_refused_for_a_link_names_the_link_row_and_its_reason() {
        let listed = Listed {
            row: 4,
            properties: Vec::new(),
            change: None,
            reason: Some(Refusal::Link),
            link: Some(RefusedLink {
                member: 2,
                row: 9,
                reason: LinkRefusal::Heading,
            }),
        };
        assert_eq!(
            refused_title(&listed),
            (
                4,
                Some("import-recipe-refused-link"),
                Some((2, 9, "import-recipe-link-refused-heading"))
            )
        );
        let ambiguous = Listed {
            reason: Some(Refusal::Ambiguous),
            link: None,
            ..listed
        };
        assert_eq!(
            refused_title(&ambiguous),
            (4, Some("import-recipe-refused-ambiguous"), None)
        );
    }
}
