// SPDX-License-Identifier: GPL-3.0-or-later
//! The registry of modules a library can switch off (docs/specs/operations/modules.md,
//! ADR 0038): its table in `elzevir-data`, and its comparison with the router, which
//! `check-entries` runs.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde_json::Value;

use crate::{entries::instantiates, screens};

/// The registry.
pub(crate) const JSON: &str = "data/elzevir/modules.json";

/// The fields of an entry, all required.
const FIELDS: [&str; 8] = [
    "key",
    "starts_on",
    "hub",
    "sources",
    "routes",
    "commands",
    "choices",
    "permissions",
];

/// One module of the registry.
#[derive(Debug)]
pub(crate) struct Module {
    key: String,
    starts_on: bool,
    /// The hub that is the module's alone; `null` when its screens are on another's.
    hub: Option<String>,
    /// Files, or folders ending in `/`, of the web crate's sources.
    sources: Vec<String>,
    routes: Vec<String>,
    /// How the kinds of its commands in the audit log start, each ending in `.`.
    commands: Vec<String>,
    /// How the keys of its policy choices start, each ending in `.`.
    choices: Vec<String>,
    /// The permissions that are the module's alone.
    permissions: Vec<String>,
}

impl Module {
    /// Whether `file` is one of the module's sources.
    pub(crate) fn declares(&self, file: &str) -> bool {
        self.sources.iter().any(|source| {
            file == source || (source.ends_with('/') && file.starts_with(source.as_str()))
        })
    }

    /// The name of the module in Rust.
    fn variant(&self) -> String {
        self.key
            .split('_')
            .filter_map(|word| {
                let mut letters = word.chars();
                let first = letters.next()?.to_ascii_uppercase();
                Some(std::iter::once(first).chain(letters).collect::<String>())
            })
            .collect()
    }
}

/// Reads and validates the registry.
pub(crate) fn read(json: &Value) -> Result<Vec<Module>, String> {
    let entries = json
        .get("modules")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{JSON}: /modules is missing"))?;
    let modules = entries.iter().map(module).collect::<Result<Vec<_>, _>>()?;
    let (mut keys, mut hubs, mut routes) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for module in &modules {
        let twice = (module.hub.as_ref()).is_some_and(|hub| !hubs.insert(hub));
        if !keys.insert(&module.key) || twice {
            return Err(format!("{JSON}: {} or its hub is there twice", module.key));
        }
        if let Some(twice) = module.routes.iter().find(|route| !routes.insert(*route)) {
            return Err(format!("{JSON}: {twice} is there twice"));
        }
    }
    if let Some(start) = (modules.iter().flat_map(|module| &module.choices))
        .find(|start| !start.ends_with('.') || start.len() < 2)
    {
        return Err(format!(
            "{JSON}: {start:?} does not end a group of choices with a dot"
        ));
    }
    let commands: Vec<&String> = modules.iter().flat_map(|module| &module.commands).collect();
    for (at, start) in commands.iter().enumerate() {
        if !start.ends_with('.') || start.len() < 2 {
            return Err(format!(
                "{JSON}: {start:?} does not end a domain with a dot"
            ));
        }
        let others = commands
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != at);
        if let Some((_, other)) = others
            .into_iter()
            .find(|(_, o)| o.starts_with(start.as_str()))
        {
            return Err(format!("{JSON}: the commands {other:?} are there twice"));
        }
    }
    Ok(modules)
}

fn module(entry: &Value) -> Result<Module, String> {
    let fields = entry
        .as_object()
        .ok_or_else(|| format!("{JSON}: a module is not an object"))?;
    if let Some(unknown) = fields.keys().find(|key| !FIELDS.contains(&key.as_str())) {
        return Err(format!("{JSON}: unknown field {unknown:?}"));
    }
    let lacks = |name: &str| format!("{JSON}: a module lacks {name}, or it is wrong: {entry}");
    let text = |name: &str| {
        fields
            .get(name)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| lacks(name))
    };
    let maybe_empty = |name: &str| {
        fields
            .get(name)
            .and_then(Value::as_array)
            .and_then(|values| {
                values
                    .iter()
                    .map(|value| value.as_str().map(str::to_owned))
                    .collect::<Option<Vec<_>>>()
            })
            .ok_or_else(|| lacks(name))
    };
    let list = |name: &str| {
        maybe_empty(name).and_then(|values| {
            if values.is_empty() {
                Err(lacks(name))
            } else {
                Ok(values)
            }
        })
    };
    let key = text("key")?;
    if !key.starts_with(|c: char| c.is_ascii_lowercase())
        || !key.chars().all(|c| c.is_ascii_lowercase() || c == '_')
    {
        return Err(format!("{JSON}: odd key {key:?}"));
    }
    Ok(Module {
        key,
        starts_on: fields
            .get("starts_on")
            .and_then(Value::as_bool)
            .ok_or_else(|| lacks("starts_on"))?,
        hub: match fields.get("hub") {
            Some(Value::Null) => None,
            _ => Some(text("hub")?),
        },
        sources: list("sources")?,
        routes: list("routes")?,
        commands: list("commands")?,
        choices: maybe_empty("choices")?,
        permissions: maybe_empty("permissions")?,
    })
}

/// `modules.rs`: the enumeration and the table, in the order of the registry.
pub(crate) fn generate(modules: &[Module], header: &str) -> Result<String, String> {
    let mut out = header.to_owned();
    out.push_str(
        "//! The modules a library can switch off.\n\n\
         use crate::module::ModuleInfo;\n\n\
         /// A module of the registry.\n\
         #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\n\
         pub enum Module {\n",
    );
    for module in modules {
        writeln!(out, "    /// `{}`.\n    {},", module.key, module.variant())
            .map_err(|e| e.to_string())?;
    }
    out.push_str(
        "}\n\nimpl Module {\n    /// What the registry declares of it.\n    #[must_use]\n    \
         #[expect(clippy::too_many_lines, reason = \"a few lines for each module\")]\n    \
         pub const fn info(self) -> &'static ModuleInfo {\n        match self {\n",
    );
    for module in modules {
        writeln!(
            out,
            "            Self::{variant} => &ModuleInfo {{ module: Self::{variant}, key: {:?}, starts_on: {}, hub: {:?}, routes: &{:?}, commands: &{:?}, choices: &{:?}, permissions: &{:?} }},",
            module.key,
            module.starts_on,
            module.hub,
            module.routes,
            module.commands,
            module.choices,
            module.permissions,
            variant = module.variant(),
        )
        .map_err(|e| e.to_string())?;
    }
    out.push_str(
        "        }\n    }\n}\n\n/// Every module, in the order of the registry.\n\
         pub static MODULES: &[ModuleInfo] = &[\n",
    );
    for module in modules {
        writeln!(out, "    *Module::{}.info(),", module.variant()).map_err(|e| e.to_string())?;
    }
    out.push_str("];\n");
    Ok(out)
}

/// The commands of the registry that no command of the application, whose `sources` these
/// are, starts with (item 6).
pub(crate) fn unknown_commands(modules: &[Module], sources: &str) -> Vec<String> {
    modules
        .iter()
        .flat_map(|module| module.commands.iter().map(move |start| (module, start)))
        .filter(|(_, start)| !sources.contains(&format!("=> \"{start}")))
        .map(|(module, start)| {
            format!("{JSON}: no command of {} starts with {start:?}", module.key)
        })
        .collect()
}

/// The starts of choices and the permissions of the registry that none of the `choices` of the
/// library and of the permissions in `sources` has (item 6).
pub(crate) fn unknown_choices(
    modules: &[Module],
    choices: &[String],
    sources: &str,
) -> Vec<String> {
    let mut errors = Vec::new();
    for module in modules {
        let key = &module.key;
        errors.extend(
            (module.choices.iter())
                .filter(|start| !choices.iter().any(|choice| choice.starts_with(*start)))
                .map(|start| format!("{JSON}: no choice of {key} starts with {start:?}")),
        );
        errors.extend(
            (module.permissions.iter())
                .filter(|name| !sources.contains(&format!("=> {name:?},")))
                .map(|name| format!("{JSON}: {key} has no permission {name:?}")),
        );
    }
    errors
}

/// The disagreements between the registry, the routes `declared` in the modules' sources
/// (with the file of each), and the registry of staff screens (item 6).
pub(crate) fn compare(
    modules: &[Module],
    declared: &BTreeMap<String, String>,
    screens: &screens::Registry,
) -> Vec<String> {
    let mut errors = Vec::new();
    for module in modules {
        let key = &module.key;
        errors.extend(
            declared
                .iter()
                .filter(|(route, file)| module.declares(file) && !module.routes.contains(route))
                .map(|(route, file)| format!("{route} ({file}) is not a route of {key} in {JSON}")),
        );
        errors.extend(
            module
                .routes
                .iter()
                .filter(|route| {
                    !declared
                        .get(*route)
                        .is_some_and(|file| module.declares(file))
                })
                .map(|route| format!("{JSON}: no source of {key} declares {route}")),
        );
        if let Some(own) = &module.hub
            && !screens.hubs.iter().any(|hub| hub.key == *own)
        {
            errors.push(format!("{JSON}: {key} names no hub: {own:?}"));
        }
        errors.extend(
            screens
                .screens
                .iter()
                .filter(|screen| module.hub.as_ref() == Some(&screen.hub) && screen.kind != "hub")
                // One of another module follows that module's switch (item 6).
                .filter(|screen| {
                    !modules
                        .iter()
                        .flat_map(|module| &module.routes)
                        .any(|route| instantiates(route, &screen.route) || *route == screen.route)
                })
                .map(|screen| {
                    format!(
                        "{}: the screen {} is on the hub of {key} and is not a route of it or of another module",
                        screens::JSON,
                        screen.route
                    )
                }),
        );
    }
    errors
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn registry() -> Value {
        json!({ "modules": [{
            "key": "home_delivery", "starts_on": false, "hub": "portal",
            "sources": ["delivery.rs", "trips/"], "routes": ["/equipe/entregas", "/entregas/{id}"],
            "commands": ["delivery."], "choices": ["trips."], "permissions": ["deliver"],
        }] })
    }

    fn screens(route: &str) -> screens::Registry {
        let mut screens = screens::read(&json!({
            "screens": [{ "route": route, "hub": "portal", "kind": "worklist",
                "access": "staff_bar::any_staff", "name": "n" }],
            "scopes": [], "new": [],
        }))
        .unwrap();
        screens.hubs.push(screens::Hub {
            key: "portal".to_owned(),
            route: "/equipe/modulo/entregas".to_owned(),
            name: "n".to_owned(),
            icon: "i".to_owned(),
            tone: "t".to_owned(),
            scope: None,
            access: "a".to_owned(),
        });
        screens
    }

    fn declared(routes: &[(&str, &str)]) -> BTreeMap<String, String> {
        routes
            .iter()
            .map(|(route, file)| ((*route).to_owned(), (*file).to_owned()))
            .collect()
    }

    const ROUTES: [(&str, &str); 2] = [
        ("/equipe/entregas", "delivery.rs"),
        ("/entregas/{id}", "trips/mod.rs"),
    ];

    #[test]
    fn a_registry_that_agrees_passes_and_becomes_a_table() {
        let modules = read(&registry()).unwrap();
        let found = compare(&modules, &declared(&ROUTES), &screens("/equipe/entregas"));
        assert!(found.is_empty(), "{found:?}");
        let table = generate(&modules, "").unwrap();
        assert!(
            table.contains("module: Self::HomeDelivery, key: \"home_delivery\", starts_on: false")
        );
    }

    #[test]
    fn each_disagreement_is_refused() {
        let modules = read(&registry()).unwrap();
        let one = |routes: &[(&str, &str)], screens: &screens::Registry, text: &str| {
            let found = compare(&modules, &declared(routes), screens);
            assert_eq!(found.len(), 1, "{found:?}");
            assert!(found.concat().contains(text), "{found:?}");
        };
        let good = screens("/equipe/entregas");
        let more = [ROUTES[0], ROUTES[1], ("/equipe/rotas", "trips/map.rs")];
        one(&more, &good, "/equipe/rotas (trips/map.rs) is not a route");
        one(&ROUTES[..1], &good, "declares /entregas/{id}");
        one(
            &ROUTES,
            &screens("/equipe/outra"),
            "/equipe/outra is on the hub",
        );
        // A screen of another module may be on this hub.
        let mut both = registry();
        let mut trips = both["modules"][0].clone();
        trips["key"] = "trips".into();
        trips["hub"] = Value::Null;
        trips["commands"] = json!(["trips."]);
        trips["choices"] = json!([]);
        trips["permissions"] = json!([]);
        trips["sources"] = json!(["map.rs"]);
        trips["routes"] = json!(["/equipe/outra"]);
        both["modules"].as_array_mut().unwrap().push(trips);
        let found = compare(
            &read(&both).unwrap(),
            &declared(&[ROUTES[0], ROUTES[1], ("/equipe/outra", "map.rs")]),
            &screens("/equipe/outra"),
        );
        assert!(found.is_empty(), "{found:?}");
        let mut no_hub = screens("/equipe/entregas");
        no_hub.hubs.clear();
        one(&ROUTES, &no_hub, "names no hub");
        assert!(unknown_commands(&modules, "Self::Go => \"delivery.go\"").is_empty());
        let unknown = unknown_commands(&modules, "Self::Go => \"deliveries.go\"");
        assert!(unknown.concat().contains("starts with \"delivery.\""));
        let permissions = "Self::Deliver => \"deliver\",";
        let trips = ["trips.by_bicycle".to_owned()];
        assert!(unknown_choices(&modules, &trips, permissions).is_empty());
        assert_eq!(unknown_choices(&modules, &[], "").len(), 2);
    }

    #[test]
    fn a_registry_that_repeats_or_lacks_something_is_refused() {
        let with = |pointer: &str, value: Value| {
            let mut json = registry();
            *json.pointer_mut(pointer).unwrap() = value;
            read(&json).unwrap_err()
        };
        assert!(with("/modules/0/key", json!("Home")).contains("odd key"));
        assert!(with("/modules/0/routes", json!([])).contains("lacks routes"));
        assert!(with("/modules/0/routes", json!(["/a", "/a"])).contains("/a is there twice"));
        assert!(with("/modules/0/commands", json!(["delivery"])).contains("with a dot"));
        assert!(with("/modules/0/choices", json!(["trips"])).contains("with a dot"));
        assert!(with("/modules/0/commands", json!(["a.", "a.b."])).contains("are there twice"));
        let entry = registry().pointer("/modules/0").unwrap().clone();
        assert!(with("/modules", json!([entry, entry])).contains("is there twice"));
        let mut odd = entry;
        odd.as_object_mut()
            .unwrap()
            .insert("tone".to_owned(), json!("x"));
        assert!(with("/modules", json!([odd])).contains("unknown field"));
    }
}
