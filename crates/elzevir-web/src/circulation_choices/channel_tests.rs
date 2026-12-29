// SPDX-License-Identifier: GPL-3.0-or-later
//! What the registry says of where a choice decides, against who reads it in the code
//! (docs/specs/operations/policy-choices.md, item 5).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use elzevir_data::policy_choice::{Channel, ChoiceInfo, ChoiceKey};

/// The Rust files under `folder` whose name passes `named`, those of its folders too.
fn sources(folder: &Path, named: &dyn Fn(&str) -> bool, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if path.is_dir() {
            // What passes of a folder is the folder's name.
            let all = named(name);
            sources(&path, &|inner| all || named(inner), found);
        } else if Path::new(name).extension().is_some_and(|kind| kind == "rs") && named(name) {
            found.push(path);
        }
    }
}

/// The names `text` reads as `.name()` with its value.
fn values_read(text: &str) -> impl Iterator<Item = &str> {
    text.split("()")
        .zip(text.split("()").skip(1))
        .filter_map(|(before, after)| {
            let read = after.trim_start().strip_prefix(".value")?;
            let whole = !read.starts_with(|next: char| next.is_alphanumeric() || next == '_');
            let start = before.rfind(|c: char| !c.is_alphanumeric() && c != '_')?;
            let name = before.get(start..)?.strip_prefix('.')?;
            whole.then_some(name)
        })
}

/// The names `text` reads of what the portal offers.
fn offers_read(text: &str) -> impl Iterator<Item = &str> {
    text.split("portal()").skip(1).filter_map(|after| {
        let name = after.trim_start().strip_prefix('.')?;
        name.split(|c: char| !c.is_alphanumeric() && c != '_')
            .next()
    })
}

/// Which choice each field of the portal's offers comes from, from the lines that fill them.
fn offers(gate: &str) -> BTreeMap<&str, &str> {
    gate.lines()
        .filter_map(|line| {
            let (field, value) = line.trim().split_once(": ")?;
            let choice = value.split_once("policy.")?.1.split_once("()")?.0;
            Some((field, choice))
        })
        .collect()
}

#[test]
fn the_registry_names_every_channel_that_reads_a_choice() {
    let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let gate = std::fs::read_to_string(web.join("opac_closed.rs")).unwrap();
    let offers = offers(&gate);
    assert_eq!(offers.get("holds"), Some(&"hold_requests"));
    let choices: BTreeMap<&str, &ChoiceInfo> = ChoiceKey::ALL
        .into_iter()
        .map(|choice| (choice.info().column, choice.info()))
        .collect();
    let terminals = web.join("../../elzevir-sip2/src");
    let mut missing = Vec::new();
    let mut read = 0;
    for (channel, folder, names) in [
        (Channel::Api, web.join("api"), ""),
        (Channel::Opac, web, "opac"),
        (Channel::Sip2, terminals, ""),
    ] {
        let mut files = Vec::new();
        sources(&folder, &|name| name.starts_with(names), &mut files);
        assert!(!files.is_empty(), "{channel:?}");
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let text = text.split("#[cfg(test)]\nmod ").next().unwrap();
            let offered = offers_read(text).filter_map(|name| offers.get(name).copied());
            for name in values_read(text).chain(offered) {
                let Some(info) = choices.get(name) else {
                    continue;
                };
                read += 1;
                if !info.consumers.contains(&channel) {
                    missing.push((channel, info.key, file.clone()));
                }
            }
        }
    }
    assert!(read > 40, "the reading found only {read}");
    assert!(missing.is_empty(), "consumers lack: {missing:#?}");
}
