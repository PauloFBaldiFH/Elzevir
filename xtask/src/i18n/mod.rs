// SPDX-License-Identifier: GPL-3.0-or-later
mod comments;
mod english;
mod fluent;
mod markdown;
mod ontology;
mod terms;

pub(super) use english::run as check_english;
pub(crate) use fluent::run as check_fluent;
pub(crate) use markdown::check_links;
pub(crate) use ontology::run as check_ontology_labels;
pub(crate) use terms::run as check_terms;

use std::path::{Path, PathBuf};
use std::process::Command;

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|error| format!("cannot run git: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout).map_err(|error| format!("invalid Git output: {error}"))
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn table(path: &Path) -> Result<std::collections::BTreeMap<String, String>, String> {
    let mut rows = std::collections::BTreeMap::new();
    for (index, row) in read(path)?.lines().enumerate() {
        if row.is_empty() || row.starts_with('#') {
            continue;
        }
        let (left, right) = row.split_once('\t').ok_or_else(|| {
            format!(
                "{}:{}: expected two tab-separated fields",
                path.display(),
                index + 1
            )
        })?;
        if left.trim().is_empty()
            || right.trim().is_empty()
            || right.contains('\t')
            || rows.insert(left.into(), right.into()).is_some()
        {
            return Err(format!(
                "{}:{}: empty, duplicate or extra field",
                path.display(),
                index + 1
            ));
        }
    }
    Ok(rows)
}

struct Change {
    before: Option<String>,
    after: Option<String>,
}

fn changes(root: &Path, base: &str) -> Result<Vec<Change>, String> {
    let result = git(root, &["diff", "--name-status", "-z", "-M", base, "--"])?;
    let mut fields = result.split_terminator('\0');
    let mut changes = Vec::new();
    while let Some(status) = fields.next() {
        let path = fields.next().ok_or("Git diff omitted a path")?.to_owned();
        let change = match status.as_bytes().first() {
            Some(b'R') => Change {
                before: Some(path),
                after: Some(
                    fields
                        .next()
                        .ok_or("Git diff omitted the destination")?
                        .into(),
                ),
            },
            Some(b'A') => Change {
                before: None,
                after: Some(path),
            },
            Some(b'D') => Change {
                before: Some(path),
                after: None,
            },
            _ => Change {
                before: Some(path.clone()),
                after: Some(path),
            },
        };
        changes.push(change);
    }
    for path in
        git(root, &["ls-files", "-z", "--others", "--exclude-standard"])?.split_terminator('\0')
    {
        changes.push(Change {
            before: None,
            after: Some(path.into()),
        });
    }
    Ok(changes)
}

pub(crate) fn compare(
    root: &Path,
    command: &str,
    args: impl Iterator<Item = String>,
) -> Result<(), String> {
    let mut args = args;
    let mut base = None;
    let mut map = None;
    while let Some(arg) = args.next() {
        let value = args
            .next()
            .filter(|value| !value.starts_with('-'))
            .ok_or_else(|| format!("missing value for {arg}"))?;
        match arg.as_str() {
            "--base" if base.is_none() => base = Some(value),
            "--map" if map.is_none() && command == "check-translation" => {
                map = Some(PathBuf::from(value));
            }
            _ => return Err(format!("unexpected option {arg}")),
        }
    }
    let base = base.ok_or("missing --base <ref>")?;
    let base = git(
        root,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{base}^{{commit}}"),
        ],
    )?;
    let base = base.trim();
    let changes = changes(root, base)?;
    if command == "check-comments-only" {
        comments::run(root, base, changes)
    } else {
        markdown::check_translation(
            root,
            base,
            changes,
            &root.join(map.ok_or("missing --map <rename map>")?),
        )
    }
}
