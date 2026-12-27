// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use fluent_syntax::{ast, parser};

use super::read;

type Messages<'a> = BTreeMap<(&'a str, Option<&'a str>), BTreeSet<&'a str>>;

pub(crate) fn run(root: &Path) -> Result<(), String> {
    let mut errors = Vec::new();
    for (area, en, pt) in [
        (
            "web",
            "crates/elzevir-web-templates/locales/en/main.ftl",
            "crates/elzevir-web-templates/locales/pt-BR/main.ftl",
        ),
        (
            "panel",
            "crates/elzevir-panel/locales/en.ftl",
            "crates/elzevir-panel/locales/pt-BR.ftl",
        ),
        (
            "desktop",
            "desktop/locales/en.ftl",
            "desktop/locales/pt-BR.ftl",
        ),
        (
            "phone",
            "elzevir-mobile/locales/en.ftl",
            "elzevir-mobile/locales/pt-BR.ftl",
        ),
    ] {
        let english = read(&root.join(en))?;
        let portuguese = read(&root.join(pt))?;
        let english = messages(&english).map_err(|e| format!("{en}: {e}"))?;
        let portuguese = messages(&portuguese).map_err(|e| format!("{pt}: {e}"))?;
        for (key, variables) in &english {
            match portuguese.get(key) {
                None => errors.push(format!("{pt}: missing {key:?}")),
                Some(localized) if localized != variables => errors.push(format!(
                    "{pt}: {key:?}: variables {localized:?}, expected {variables:?}"
                )),
                Some(_) => (),
            }
        }
        for key in portuguese.keys().filter(|key| !english.contains_key(*key)) {
            errors.push(format!("{en}: missing {key:?}"));
        }
        println!(
            "check-fluent: {area}: {} keys or attributes compared",
            english.len()
        );
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

fn messages(source: &str) -> Result<Messages<'_>, String> {
    let resource = parser::parse(source).map_err(|(_, errors)| format!("{errors:?}"))?;
    let mut messages = BTreeMap::new();
    for entry in resource.body {
        let (id, value, attributes) = match entry {
            ast::Entry::Message(message) => (message.id.name, message.value, message.attributes),
            ast::Entry::Term(term) => (term.id.name, Some(term.value), term.attributes),
            _ => continue,
        };
        if messages
            .insert(
                (id, None),
                value.as_ref().map_or_else(BTreeSet::new, variables),
            )
            .is_some()
        {
            return Err(format!("duplicate key {id}"));
        }
        for attr in attributes {
            if messages
                .insert((id, Some(attr.id.name)), variables(&attr.value))
                .is_some()
            {
                return Err(format!("duplicate attribute {}.{}", id, attr.id.name));
            }
        }
    }
    Ok(messages)
}

fn variables<'a>(pattern: &ast::Pattern<&'a str>) -> BTreeSet<&'a str> {
    let mut names = BTreeSet::new();
    for element in &pattern.elements {
        if let ast::PatternElement::Placeable { expression } = element {
            collect_expression(expression, &mut names);
        }
    }
    names
}

fn collect_expression<'a>(expression: &ast::Expression<&'a str>, names: &mut BTreeSet<&'a str>) {
    match expression {
        ast::Expression::Inline(inline) => collect_inline(inline, names),
        ast::Expression::Select { selector, variants } => {
            collect_inline(selector, names);
            for variant in variants {
                names.extend(variables(&variant.value));
            }
        }
    }
}

fn collect_inline<'a>(inline: &ast::InlineExpression<&'a str>, names: &mut BTreeSet<&'a str>) {
    match inline {
        ast::InlineExpression::VariableReference { id } => {
            names.insert(id.name);
        }
        ast::InlineExpression::Placeable { expression } => collect_expression(expression, names),
        ast::InlineExpression::FunctionReference { arguments, .. }
        | ast::InlineExpression::TermReference {
            arguments: Some(arguments),
            ..
        } => {
            for argument in &arguments.positional {
                collect_inline(argument, names);
            }
            for argument in &arguments.named {
                collect_inline(&argument.value, names);
            }
        }
        _ => (),
    }
}

#[cfg(all(test, feature = "i18n-gate-tests"))]
mod tests {
    use super::messages;

    #[test]
    fn compares_variables_by_attribute_and_ignores_literal_dollars() {
        let source = "a = { $count ->\n    [one] one\n   *[other] { NUMBER($amount) }\n}\n    .label = $literal { $title }\n";
        let messages = messages(source).unwrap();
        assert_eq!(messages[&("a", None)], ["amount", "count"].into());
        assert_eq!(messages[&("a", Some("label"))], ["title"].into());
        assert!(super::messages("a = x\na = y\n").is_err());
    }
}
