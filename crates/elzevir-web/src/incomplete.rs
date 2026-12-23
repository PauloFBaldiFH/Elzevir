// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the staff see what a record misses (docs/specs/catalog/quality-rules.md, items 16
//! to 22): the mark on each block, the fields its form names, and the filter of the staff
//! search.

use std::collections::BTreeMap;

use elzevir_app::quality_rules::{Incomplete, QualityRules, QualityRulesError};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::quality::QualityRule;
use elzevir_domain::statement::EntityKind;
use elzevir_web_templates::{
    ActiveFilter, FacetStrip, FamilyLine, FormField, FormSection, I18n, IncompleteMenu,
    IncompleteOption, MissingMark, url_encode,
};

use crate::AppState;
use crate::facets::{Asked, STAFF_LISTING};
use crate::quality_rules::{label, posted, rule_of};

/// The query parameter of the filter (item 19).
pub(crate) const PARAM: &str = "incomplete";
/// Its value for any expected property.
const ANY: &str = "any";

/// What the filter asks for: the records that miss an expected property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Missing {
    /// Any property expected.
    Any,
    /// This one.
    Rule(QualityRule),
}

impl Missing {
    /// Reads the parameter; a value that names no rule is no filter (item 21).
    pub(crate) fn parse(value: &str) -> Option<Self> {
        if value == ANY {
            Some(Self::Any)
        } else {
            rule_of(value).map(Self::Rule)
        }
    }

    /// The parameter's value.
    pub(crate) fn written(&self) -> String {
        match self {
            Self::Any => ANY.to_owned(),
            Self::Rule(rule) => posted(rule),
        }
    }

    const fn rule(&self) -> Option<&QualityRule> {
        match self {
            Self::Any => None,
            Self::Rule(rule) => Some(rule),
        }
    }

    /// The filter as its chip and its menu name it.
    pub(crate) fn label(&self, t: &I18n) -> String {
        match self {
            Self::Any => t.get("quality-filter-any"),
            Self::Rule(rule) => named(t, rule),
        }
    }
}

/// The staff listing of the records that miss any expected property.
pub(crate) fn any_url() -> String {
    format!("{STAFF_LISTING}?{PARAM}={ANY}")
}

/// The staff listing of the records that miss `rule`.
pub(crate) fn listing_url(rule: &QualityRule) -> String {
    format!("{STAFF_LISTING}?{PARAM}={}", url_encode(&posted(rule)))
}

/// A rule out of its page: the entity and the property.
pub(crate) fn named(t: &I18n, rule: &QualityRule) -> String {
    let entity = match rule.entity() {
        EntityKind::Hub => "staff-badge-hub",
        EntityKind::Work => "staff-badge-work",
        EntityKind::Instance => "staff-badge-instance",
        EntityKind::Item => "record-item",
    };
    format!("{}: {}", t.get(entity), label(t, rule))
}

/// The records `asked` keeps, by the database (item 20); `None` when the library expects
/// no such thing, and the filter is then left out (item 21). Blocking.
pub(crate) fn kept(
    state: &AppState,
    asked: Option<&Missing>,
) -> Result<Option<Incomplete>, QualityRulesError> {
    match (&state.quality_rules, asked) {
        (Some(rules), Some(asked)) => rules.incomplete(asked.rule()),
        _ => Ok(None),
    }
}

/// The rules in force, for the menu; none when they cannot be read, which only costs the
/// menu. Blocking.
pub(crate) fn in_force(state: &AppState) -> QualityRules {
    let rules = state.quality_rules.as_ref();
    rules
        .and_then(|rules| rules.quality_rules().ok())
        .unwrap_or_default()
}

/// `strip` with the menu "To fill in" while the library expects something of a record.
pub(crate) fn with_menu(strip: &mut FacetStrip, rules: &QualityRules, asked: Asked<'_>, t: &I18n) {
    if rules.rules.is_empty() {
        return;
    }
    let option = |missing: Missing| IncompleteOption {
        label: missing.label(t),
        add_url: (asked.incomplete != Some(&missing)).then(|| {
            Asked {
                incomplete: Some(&missing),
                ..asked
            }
            .url()
        }),
    };
    let measuring = rules
        .rules
        .iter()
        .filter(|kept| {
            let rule = asked.incomplete.and_then(Missing::rule);
            rule.is_none_or(|rule| *rule == kept.rule)
        })
        .any(|kept| !kept.measured);
    strip.incomplete = Some(IncompleteMenu {
        options: std::iter::once(option(Missing::Any))
            .chain(
                rules
                    .rules
                    .iter()
                    .map(|kept| option(Missing::Rule(kept.rule.clone()))),
            )
            .collect(),
        measuring: asked.incomplete.is_some() && measuring,
    });
}

/// The chip of the filter in force, with the address that drops it.
pub(crate) fn chip(asked: Asked<'_>, t: &I18n) -> Option<ActiveFilter> {
    asked.incomplete.map(|missing| ActiveFilter {
        facet_key: "quality-filter",
        label: missing.label(t),
        remove_url: Asked {
            incomplete: None,
            ..asked
        }
        .url(),
    })
}

/// The rules each record of a page misses, for who may fill them.
pub(crate) type PageMisses = BTreeMap<InstanceId, Vec<QualityRule>>;

/// What each of `instances` misses, for who catalogs. Marks that cannot be read leave the
/// blocks without them. Blocking.
pub(crate) fn page_misses(
    state: &AppState,
    catalogues: bool,
    instances: &[InstanceId],
) -> PageMisses {
    let Some(rules) = state.quality_rules.as_ref().filter(|_| catalogues) else {
        return PageMisses::new();
    };
    rules.missing_of(instances).unwrap_or_default()
}

/// The block a rule is filled in: a copy is asked for where the copies are (item 16).
fn block_of(rule: &QualityRule) -> EntityKind {
    if rule.entity() == EntityKind::Instance && rule.property() == "hasItem" {
        EntityKind::Item
    } else {
        rule.entity()
    }
}

/// The rules of `missed` that the block of `entity` fills.
pub(crate) fn filled_here(missed: &[QualityRule], entity: EntityKind) -> Vec<QualityRule> {
    let here = missed.iter().filter(|rule| block_of(rule) == entity);
    here.cloned().collect()
}

/// The mark of the block of `entity` for what its record misses; `None` when nothing.
pub(crate) fn mark(t: &I18n, missed: &[QualityRule], entity: EntityKind) -> Option<MissingMark> {
    let names: Vec<_> = filled_here(missed, entity)
        .iter()
        .map(|rule| label(t, rule))
        .collect();
    (!names.is_empty()).then(|| MissingMark {
        text: count_text(t, names.len()),
        names: names.join(", "),
    })
}

fn count_text(t: &I18n, count: usize) -> String {
    let count = u64::try_from(count).unwrap_or(u64::MAX);
    t.get_numbers("quality-mark", &[("count", count)])
}

/// `line` with the marks of its blocks.
pub(crate) fn with_marks(mut line: FamilyLine, marks: &PageMisses, t: &I18n) -> FamilyLine {
    if marks.is_empty() {
        return line;
    }
    let of = |instance: i64| marks.get(&InstanceId(instance)).map_or(&[][..], |m| m);
    for work in &mut line.works {
        // A rule about the Work marks every one of its Instances (item 6): the first says it.
        let first = work.instances.first().map(|first| first.id);
        work.missing = first.and_then(|first| mark(t, of(first), EntityKind::Work));
        for instance in &mut work.instances {
            let missed = of(instance.id);
            instance.missing = mark(t, missed, EntityKind::Instance);
            instance.items_missing = mark(t, missed, EntityKind::Item);
            instance.missing_in_all = (!missed.is_empty()).then(|| count_text(t, missed.len()));
        }
    }
    line
}

/// Marks, in the form of a block, each field of a property of `missed` (item 17).
pub(crate) fn mark_fields(sections: &mut [FormSection], missed: &[QualityRule]) {
    for rule in missed {
        let field = sections
            .iter_mut()
            .flat_map(|section| section.fields.iter_mut())
            .find(|field| holds(field, rule));
        if let Some(field) = field {
            field.expected = true;
        }
    }
}

/// Whether `field` is where the form fills the property of `rule`: by its term, by the part
/// of the publication it holds, or, for the relations between Works, the one field with all
/// of them.
fn holds(field: &FormField, rule: &QualityRule) -> bool {
    match rule.property() {
        "provisionActivity.place" => field.error == "place",
        "provisionActivity.agent" => field.error == "publisher",
        "provisionActivity.date" => field.error == "date",
        "translationOf" | "derivativeOf" | "partOf" | "supplementTo" | "continues"
            if rule.entity() == EntityKind::Work =>
        {
            field.change == "Relations"
        }
        property => field.term == property,
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::quality::offered;

    use super::*;
    use crate::form_sections::{instance_sections, work_sections};

    fn rule(entity: EntityKind, property: &str) -> QualityRule {
        QualityRule::new(entity, property).unwrap()
    }

    #[test]
    fn every_property_a_block_may_miss_has_a_field_in_its_form() {
        let t = I18n::english().unwrap();
        let record = crate::new_record::blank();
        for (entity, sections) in [
            (EntityKind::Work, work_sections(&t, &record)),
            (EntityKind::Instance, instance_sections(&t, &record)),
        ] {
            for rule in offered(entity) {
                if block_of(&rule) != entity {
                    continue;
                }
                let mut sections = sections.clone();
                mark_fields(&mut sections, std::slice::from_ref(&rule));
                let marked = sections
                    .iter()
                    .flat_map(|section| &section.fields)
                    .filter(|field| field.expected)
                    .count();
                assert_eq!(marked, 1, "{rule:?}");
            }
        }
    }

    #[test]
    fn a_block_counts_the_rules_about_itself() {
        let t = I18n::english().unwrap();
        let missed = [
            rule(EntityKind::Work, "subject"),
            rule(EntityKind::Work, "language"),
            rule(EntityKind::Instance, "hasItem"),
        ];
        let work = mark(&t, &missed, EntityKind::Work).unwrap();
        assert_eq!(work.text, "2 missing");
        assert!(mark(&t, &missed, EntityKind::Instance).is_none());
        // An Instance without copies says so where the copies are.
        assert!(mark(&t, &missed, EntityKind::Item).is_some());
    }

    #[test]
    fn the_filter_is_written_as_it_is_read() {
        for missing in [
            Missing::Any,
            Missing::Rule(rule(EntityKind::Instance, "provisionActivity.date")),
        ] {
            assert_eq!(Missing::parse(&missing.written()), Some(missing));
        }
        assert_eq!(Missing::parse("obra:numberOfPages"), None);
        assert_eq!(Missing::parse(""), None);
    }
}
