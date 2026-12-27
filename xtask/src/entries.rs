// SPDX-License-Identifier: GPL-3.0-or-later
//! `check-entries`: the registry of staff screens and the router agree (interface §22,
//! items 5 and 13; evolution roadmap item W1-5a).
//!
//! It refuses a staff page route without an entry, an entry whose route the router does not
//! have, a shortcut taken twice or reserved, and an entry whose text is missing in either
//! language. It also compares the registry of modules with the router
//! ([`crate::modules`]), and with the report of the ten interaction questions
//! ([`crate::conformance`]). The routes are read from the web crate's source with the Rust lexer: every
//! `.route(path, …)` whose method router has `get(`, with `path` a string literal or a
//! constant holding one. Whether the registry's access test is the one the route applies is
//! a question for a running server, and the entries tests answer it
//! (`crates/elzevir/tests/entries/mod.rs`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ra_ap_rustc_lexer::{FrontmatterAllowed, LiteralKind, TokenKind, tokenize};

use crate::{conformance, modules, policy_choices, screens};

/// The web crate's sources.
const WEB_SOURCES: &str = "crates/elzevir-web/src";

/// The application's sources, where every command names its kind.
const APP_SOURCES: &str = "crates/elzevir-app/src";

/// The Fluent files whose keys the registry names, English first.
pub(crate) const FLUENT: [&str; 2] = [
    "crates/elzevir-web-templates/locales/en/main.ftl",
    "crates/elzevir-web-templates/locales/pt-BR/main.ftl",
];

pub(crate) fn run(root: &Path) -> Result<(), String> {
    let json = read(&root.join(screens::JSON))?;
    let json = serde_json::from_str(&json).map_err(|e| format!("{}: {e}", screens::JSON))?;
    let registry = screens::read(&json)?;
    let routes = staff_page_routes(&root.join(WEB_SOURCES))?;
    let mut errors = compare(&registry, &routes);
    let modules = read(&root.join(modules::JSON))?;
    let modules = serde_json::from_str(&modules).map_err(|e| format!("{}: {e}", modules::JSON))?;
    let modules = modules::read(&modules)?;
    let declared = declared_routes(&root.join(WEB_SOURCES), &|file, _| {
        modules.iter().any(|module| module.declares(file))
    })?;
    errors.extend(modules::compare(&modules, &declared, &registry));
    let mut commands = String::new();
    for source in modules_of(&root.join(APP_SOURCES))? {
        commands.push_str(&read(&source.file)?);
    }
    errors.extend(modules::unknown_commands(&modules, &commands));
    let choices: serde_json::Value = serde_json::from_str(&read(&root.join(policy_choices::JSON))?)
        .map_err(|e| format!("{}: {e}", policy_choices::JSON))?;
    let choices: Vec<String> = (choices
        .get("choices")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten())
    .filter_map(|choice| choice["key"].as_str().map(str::to_owned))
    .collect();
    errors.extend(modules::unknown_choices(&modules, &choices, &commands));
    let report = read(&root.join(conformance::REPORT))?;
    let is_file = |path: &str| root.join(path).is_file();
    let screens: Vec<&str> = (registry.screens.iter())
        .map(|screen| screen.route.as_str())
        .collect();
    errors.extend(conformance::compare(&screens, &report, &is_file));
    for path in FLUENT {
        let source = read(&root.join(path))?;
        let keys = fluent_keys(&source);
        errors.extend(
            registry
                .fluent_keys()
                .into_iter()
                .filter(|key| !keys.contains(*key))
                .map(|key| format!("{path}: no message {key:?} for the registry")),
        );
    }
    if errors.is_empty() {
        println!(
            "check-entries: {} screens and {} support routes declared, {} staff page routes",
            registry.screens.len(),
            registry.support.len(),
            routes.len()
        );
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

/// The disagreements between the registry, the router's staff page routes (with the file
/// that declares each): a route without an entry, or an entry without a route.
fn compare(registry: &screens::Registry, routes: &BTreeMap<String, String>) -> Vec<String> {
    let mut errors = Vec::new();
    let entries: Vec<&String> = registry
        .screens
        .iter()
        .map(|screen| &screen.route)
        .chain(registry.support.iter().map(|support| &support.route))
        .collect();
    for (route, file) in routes {
        let declared = entries
            .iter()
            .any(|declared| closest_route(routes, declared) == Some(route));
        if !declared {
            errors.push(format!(
                "{route} ({file}) answers GET and has no entry in {}",
                screens::JSON
            ));
        }
    }
    for declared in entries {
        if closest_route(routes, declared).is_none() {
            errors.push(format!(
                "{}: the screen {declared} has no GET route in {WEB_SOURCES}",
                screens::JSON
            ));
        }
    }
    errors
}

/// The router's route that a registry entry names: the route itself, or else the route
/// with the most written-out segments that the entry fills in. A screen such as
/// `/equipe/leitores/novo` is its own route, so it does not also declare
/// `/equipe/leitores/{id}`.
fn closest_route<'a>(routes: &'a BTreeMap<String, String>, declared: &str) -> Option<&'a String> {
    routes
        .keys()
        .filter(|route| instantiates(route, declared))
        .max_by_key(|route| {
            route
                .split('/')
                .filter(|segment| !segment.starts_with('{'))
                .count()
        })
}

/// Whether `address` is `route`, or `route` with its `{…}` segments filled in: a screen may be
/// one value of a route's parameter, such as `/equipe/importar/leitores` of
/// `/equipe/importar/{classe}`.
pub(crate) fn instantiates(route: &str, address: &str) -> bool {
    let mut segments = address.split('/');
    route.split('/').all(|expected| {
        segments.next().is_some_and(|segment| {
            segment == expected
                || (expected.starts_with('{') && !segment.is_empty() && !segment.starts_with('{'))
        })
    }) && segments.next().is_none()
}

/// The message identifiers of a Fluent file.
pub(crate) fn fluent_keys(source: &str) -> BTreeSet<&str> {
    source
        .lines()
        .filter_map(|line| line.split_once(" ="))
        .map(|(key, _)| key)
        .filter(|key| {
            key.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && key
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
        .collect()
}

/// One token of Rust code, comments and whitespace left out.
#[derive(Clone, Copy)]
struct Token<'a> {
    kind: TokenKind,
    text: &'a str,
}

#[expect(
    clippy::string_slice,
    reason = "the Rust lexer reports complete UTF-8 token spans"
)]
fn tokens(source: &str) -> Vec<Token<'_>> {
    let mut offset = 0;
    tokenize(source, FrontmatterAllowed::No)
        .map(|token| {
            let end = offset + token.len as usize;
            let text = &source[offset..end];
            offset = end;
            Token {
                kind: token.kind,
                text,
            }
        })
        .filter(|token| {
            !matches!(
                token.kind,
                TokenKind::Whitespace
                    | TokenKind::LineComment { .. }
                    | TokenKind::BlockComment { .. }
            )
        })
        .collect()
}

/// The tokens of `source` outside items marked `#[cfg(test)]`.
fn production_tokens(source: &str) -> Vec<Token<'_>> {
    let all = tokens(source);
    let mut kept = Vec::with_capacity(all.len());
    let mut index = 0;
    while let Some(token) = all.get(index) {
        let test_attribute = all
            .get(index..index + 7)
            .is_some_and(|window| spells(window, &["#", "[", "cfg", "(", "test", ")", "]"]));
        if !test_attribute {
            kept.push(*token);
            index += 1;
            continue;
        }
        // Skip the item: up to its `;`, or its braces and what they hold.
        index += 7;
        let mut depth = 0_usize;
        while let Some(token) = all.get(index) {
            index += 1;
            match token.text {
                "{" => depth += 1,
                "}" => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break;
                    }
                }
                ";" if depth == 0 => break,
                _ => {}
            }
        }
    }
    kept
}

/// A plain string literal's value; `None` for anything else, such as a literal with escapes.
fn string_value(token: Token<'_>) -> Option<String> {
    if !matches!(
        token.kind,
        TokenKind::Literal {
            kind: LiteralKind::Str { .. },
            ..
        }
    ) {
        return None;
    }
    let inner = token.text.strip_prefix('"')?.strip_suffix('"')?;
    (!inner.contains('\\')).then(|| inner.to_owned())
}

/// The arguments of the call whose `(` is at `open`: each argument's tokens, and the index
/// after the closing `)`.
fn arguments<'a>(tokens: &[Token<'a>], open: usize) -> Option<(Vec<Vec<Token<'a>>>, usize)> {
    let mut depth = 0_usize;
    let mut arguments = vec![Vec::new()];
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token.text {
            "(" | "[" | "{" => {
                depth += 1;
                if depth == 1 {
                    continue;
                }
            }
            ")" | "]" | "}" => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some((arguments, index + 1));
                }
            }
            "," if depth == 1 => {
                arguments.push(Vec::new());
                continue;
            }
            _ => {}
        }
        arguments.last_mut()?.push(*token);
    }
    None
}

/// A module of the web crate: its path from the crate root and its file.
struct Module {
    path: Vec<String>,
    file: PathBuf,
}

fn modules_of(sources: &Path) -> Result<Vec<Module>, String> {
    let mut found = Vec::new();
    let mut pending = vec![sources.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let entries = std::fs::read_dir(&directory)
            .map_err(|e| format!("cannot read {}: {e}", directory.display()))?;
        for entry in entries {
            let file = entry.map_err(|e| e.to_string())?.path();
            if file.is_dir() {
                if file.file_name().is_some_and(|name| name != "generated") {
                    pending.push(file);
                }
                continue;
            }
            if file.extension().is_none_or(|extension| extension != "rs") {
                continue;
            }
            let relative = file
                .strip_prefix(sources)
                .map_err(|e| e.to_string())?
                .with_extension("");
            let mut path: Vec<String> = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect();
            if path
                .last()
                .is_some_and(|last| last == "mod" || last == "lib")
            {
                path.pop();
            }
            found.push(Module { path, file });
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

/// The value of `const NAME: &str = "…";` in `tokens`.
fn constant(tokens: &[Token<'_>], name: &str) -> Option<String> {
    let at = tokens
        .windows(3)
        .position(|window| spells(window, &["const", name, ":"]))?;
    let rest = tokens.get(at + 3..)?;
    let equals = rest
        .iter()
        .position(|token| token.text == "=" || token.text == ";")?;
    if rest.get(equals)?.text != "=" || rest.get(equals + 2)?.text != ";" {
        return None;
    }
    string_value(*rest.get(equals + 1)?)
}

/// The route a `.route(` call names: a literal, or a constant by name or path. A path is
/// read from the calling module, from the crate root after `crate::`, or, for a module
/// brought in by `use`, from the one module with that name.
fn route_path(
    argument: &[Token<'_>],
    module: &Module,
    tokens: &[Token<'_>],
    modules: &[Module],
) -> Result<String, String> {
    let at = || module.file.display().to_string();
    if let [literal] = argument
        && let Some(value) = string_value(*literal)
    {
        return Ok(value);
    }
    let segments: Vec<&str> = argument
        .iter()
        .filter(|token| token.text != ":")
        .map(|token| token.text)
        .collect();
    let plain_path = argument
        .iter()
        .all(|token| token.text == ":" || matches!(token.kind, TokenKind::Ident));
    let Some((name, parents)) = segments.split_last().filter(|_| plain_path) else {
        return Err(format!(
            "{}: cannot read the route {:?}",
            at(),
            joined(argument)
        ));
    };
    if parents.is_empty() {
        return constant(tokens, name)
            .ok_or_else(|| format!("{}: no string constant {name}", at()));
    }
    let parents: Vec<String> = parents.iter().map(|&part| part.to_owned()).collect();
    let candidates: Vec<&Module> = if let Some(("crate", rest)) = parents
        .split_first()
        .map(|(first, rest)| (first.as_str(), rest))
    {
        modules.iter().filter(|m| m.path == rest).collect()
    } else {
        let relative: Vec<String> = module.path.iter().chain(&parents).cloned().collect();
        let exact: Vec<&Module> = modules.iter().filter(|m| m.path == relative).collect();
        if exact.is_empty() {
            modules
                .iter()
                .filter(|m| m.path.ends_with(&parents))
                .collect()
        } else {
            exact
        }
    };
    let [target] = candidates.as_slice() else {
        return Err(format!(
            "{}: the module of {} is not one module of the crate",
            at(),
            joined(argument)
        ));
    };
    let source = read(&target.file)?;
    constant(&production_tokens(&source), name)
        .ok_or_else(|| format!("{}: no string constant {name}", target.file.display()))
}

/// Whether the tokens spell `expected`, one text per token.
fn spells(tokens: &[Token<'_>], expected: &[&str]) -> bool {
    tokens
        .iter()
        .map(|token| token.text)
        .eq(expected.iter().copied())
}

fn joined(tokens: &[Token<'_>]) -> String {
    tokens.iter().map(|token| token.text).collect()
}

/// The staff routes (under `/equipe`) that answer `GET`, each with the file declaring it.
fn staff_page_routes(sources: &Path) -> Result<BTreeMap<String, String>, String> {
    Ok(declared_routes(sources, &|_, answers_get| answers_get)?
        .into_iter()
        .filter(|(route, _)| route == "/equipe" || route.starts_with("/equipe/"))
        .collect())
}

/// The routes that `wanted` accepts by the file declaring them (from the sources, with
/// `/`) and whether they answer `GET`, each with that file.
fn declared_routes(
    sources: &Path,
    wanted: &dyn Fn(&str, bool) -> bool,
) -> Result<BTreeMap<String, String>, String> {
    let modules = modules_of(sources)?;
    let mut routes = BTreeMap::new();
    for module in &modules {
        let file = module
            .file
            .strip_prefix(sources)
            .unwrap_or(&module.file)
            .display()
            .to_string()
            .replace('\\', "/");
        let source = read(&module.file)?;
        let tokens = production_tokens(&source);
        let mut index = 0;
        while let Some(window) = tokens.get(index..index + 3) {
            if !spells(window, &[".", "route", "("]) {
                index += 1;
                continue;
            }
            let Some((arguments, after)) = arguments(&tokens, index + 2) else {
                return Err(format!("{}: unbalanced `.route(`", module.file.display()));
            };
            index = after;
            // A trailing comma leaves an empty last argument.
            let arguments = match arguments.split_last() {
                Some((last, rest)) if last.is_empty() => rest,
                _ => &arguments,
            };
            let [path, handler] = arguments else {
                return Err(format!(
                    "{}: `.route(` without two arguments",
                    module.file.display()
                ));
            };
            let answers_get = handler.windows(2).any(|pair| spells(pair, &["get", "("]));
            if !wanted(&file, answers_get) {
                continue;
            }
            let route = route_path(path, module, &tokens, &modules)?;
            routes.insert(route, file.clone());
        }
    }
    Ok(routes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry(routes: &[&str]) -> screens::Registry {
        let screens: Vec<String> = routes
            .iter()
            .map(|route| {
                format!(
                    r#"{{ "route": "{route}", "hub": "catalog", "kind": "worklist", "access": "staff_bar::any_staff", "name": "n" }}"#
                )
            })
            .collect();
        let json = format!(
            r#"{{ "screens": [{}], "scopes": [], "new": [] }}"#,
            screens.join(",")
        );
        screens::read(&serde_json::from_str(&json).unwrap()).unwrap()
    }

    fn routes(source: &str) -> BTreeMap<String, String> {
        let directory = tempfile_dir();
        std::fs::write(directory.join("lib.rs"), source).unwrap();
        std::fs::create_dir_all(directory.join("serials")).unwrap();
        std::fs::write(
            directory.join("serials/expiry.rs"),
            "pub(crate) const WORKLIST: &str = \"/equipe/periodicos/vencimentos\";",
        )
        .unwrap();
        let found = staff_page_routes(&directory).unwrap();
        std::fs::remove_dir_all(&directory).unwrap();
        found
    }

    /// A fresh directory under the target directory, since `xtask` has no temporary file crate.
    fn tempfile_dir() -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let directory = std::env::temp_dir().join(format!(
            "xtask-entries-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    const ROUTER: &str = r#"
        const LISTS: &str = "/equipe/listas";
        fn router() -> Router {
            Router::new()
                .route("/equipe/acervo", get(catalog::catalog))
                .route(LISTS, get(lists).post(create))
                .route(expiry::WORKLIST, get(expiry::worklist))
                .route("/equipe/acervo/obra/{id}", post(editing::edit_work))
                .route("/search", get(opac::search))
        }
        #[cfg(test)]
        mod tests {
            fn router() { Router::new().route("/equipe/teste", get(x)); }
        }
    "#;

    #[test]
    fn reads_get_routes_by_literal_and_by_constant() {
        let found: Vec<String> = routes(ROUTER).into_keys().collect();
        assert_eq!(
            found,
            [
                "/equipe/acervo",
                "/equipe/listas",
                "/equipe/periodicos/vencimentos"
            ]
        );
    }

    #[test]
    fn an_orphan_screen_fails_the_check() {
        let found = routes(ROUTER);
        let all = [
            "/equipe/acervo",
            "/equipe/listas",
            "/equipe/periodicos/vencimentos",
        ];
        assert!(compare(&registry(&all), &found).is_empty());

        // A new page without an entry.
        let orphan = routes(&ROUTER.replace(
            r#".route("/search""#,
            r#".route("/equipe/orfa", get(orphan)).route("/search""#,
        ));
        let errors = compare(&registry(&all), &orphan);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with("/equipe/orfa (lib.rs) answers GET and has no entry"));

        // An entry whose screen the router does not have.
        let errors = compare(&registry(&[&all[..], &["/equipe/nada"]].concat()), &found);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("/equipe/nada has no GET route"));
    }

    #[test]
    fn a_screen_may_be_one_value_of_a_route_parameter() {
        assert!(instantiates(
            "/equipe/importar/{classe}",
            "/equipe/importar/leitores"
        ));
        assert!(instantiates("/equipe/acervo", "/equipe/acervo"));
        assert!(!instantiates(
            "/equipe/importar/{classe}",
            "/equipe/importar"
        ));
        assert!(!instantiates(
            "/equipe/importar/{classe}",
            "/equipe/importar/leitores/7"
        ));
        assert!(!instantiates(
            "/equipe/importar/leitores",
            "/equipe/importar/{classe}"
        ));
    }

    #[test]
    fn a_screen_of_its_own_route_does_not_declare_the_route_with_a_parameter() {
        let found: BTreeMap<String, String> = [
            "/equipe/leitores/novo",
            "/equipe/leitores/{id}",
            "/equipe/importar/{classe}",
        ]
        .into_iter()
        .map(|route| (route.to_owned(), "lib.rs".to_owned()))
        .collect();
        // `novo` is its own route; the record still needs an entry.
        let errors = compare(
            &registry(&["/equipe/leitores/novo", "/equipe/importar/leitores"]),
            &found,
        );
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with("/equipe/leitores/{id} (lib.rs) answers GET"));
        let all = registry(&[
            "/equipe/leitores/novo",
            "/equipe/leitores/{id}",
            "/equipe/importar/leitores",
        ]);
        assert!(compare(&all, &found).is_empty());
    }

    #[test]
    fn an_unreadable_route_is_an_error() {
        let directory = tempfile_dir();
        std::fs::write(
            directory.join("lib.rs"),
            r#"fn r() { Router::new().route(&format!("/equipe/{x}"), get(y)); }"#,
        )
        .unwrap();
        let error = staff_page_routes(&directory).unwrap_err();
        std::fs::remove_dir_all(&directory).unwrap();
        assert!(error.contains("cannot read the route"), "{error}");
    }
}
