// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};

use percent_encoding::percent_decode_str;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use super::{Change, git, read, table};

const RENAME_MAP: &str = "tools/i18n/rename-map.tsv";

pub(super) fn parse(source: &str) -> impl Iterator<Item = (Event<'_>, Range<usize>)> {
    Parser::new_ext(source, Options::ENABLE_TABLES).into_offset_iter()
}

pub(super) fn line(source: &str, byte: usize) -> usize {
    source
        .as_bytes()
        .iter()
        .take(byte)
        .copied()
        .filter(|&byte| byte == b'\n')
        .count()
        + 1
}

fn anchors(source: &str) -> Vec<String> {
    let mut slugger = github_slugger::Slugger::default();
    let mut headings = Vec::new();
    let mut heading = None;
    for (event, _) in parse(source) {
        match event {
            Event::Start(Tag::Heading { .. }) => heading = Some(String::new()),
            Event::End(TagEnd::Heading(_)) => {
                if let Some(text) = heading.take() {
                    headings.push(slugger.slug(&text));
                }
            }
            Event::Text(text) | Event::Code(text) => {
                if let Some(heading) = &mut heading {
                    heading.push_str(&text);
                }
            }
            _ => (),
        }
    }
    headings
}

fn relative(destination: &str, document: &str) -> Option<(String, Option<String>)> {
    if destination.starts_with('/') || destination.split(['/', '#']).next()?.contains(':') {
        return None;
    }
    let (path, anchor) = destination
        .split_once('#')
        .map_or((destination, None), |(p, a)| (p, Some(a)));
    let path = percent_decode_str(path.split('?').next()?)
        .decode_utf8()
        .ok()?;
    let anchor = anchor
        .filter(|value| !value.is_empty())
        .map(|value| percent_decode_str(value).decode_utf8_lossy().into_owned());
    let path = if path.is_empty() {
        PathBuf::from(document)
    } else {
        Path::new(document).parent()?.join(path.as_ref())
    };
    let mut components = Vec::new();
    for component in path.components() {
        match component {
            Component::CurDir => (),
            Component::ParentDir if components.last().is_some_and(|value| *value != "..") => {
                components.pop();
            }
            _ => components.push(component.as_os_str().to_str()?),
        }
    }
    Some((components.join("/"), anchor))
}

fn is_markdown(file: &str) -> bool {
    Path::new(file)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
}

pub(crate) fn check_links(root: &Path) -> Result<(), String> {
    let tracked = git(root, &["ls-files", "-z"])?;
    let rename_map = root.join(RENAME_MAP);
    let redirects = if rename_map.is_file() {
        table(&rename_map)?
    } else {
        BTreeMap::new()
    };
    let mut headings = BTreeMap::new();
    let mut errors = Vec::new();
    let mut links = 0;
    let mut citations = 0;
    for file in tracked
        .split_terminator('\0')
        .filter(|file| !file.starts_with("reference/") && !file.starts_with("target/"))
    {
        let path = root.join(file);
        if file == RENAME_MAP {
            for destination in redirects.values() {
                citations += 1;
                if !root.join(destination).exists() {
                    errors.push(format!("{file}: missing destination {destination}"));
                }
            }
        } else if is_markdown(file) {
            let source = read(&path)?;
            for (event, range) in parse(&source) {
                let Event::Start(Tag::Link { dest_url, .. }) = event else {
                    continue;
                };
                let Some((target, anchor)) = relative(&dest_url, file) else {
                    continue;
                };
                links += 1;
                let destination = root.join(&target);
                let valid = destination.exists()
                    && if let Some(anchor) = anchor.filter(|_| is_markdown(&target)) {
                        if !headings.contains_key(&target) {
                            headings.insert(
                                target.clone(),
                                anchors(&read(&destination)?)
                                    .into_iter()
                                    .collect::<BTreeSet<_>>(),
                            );
                        }
                        headings
                            .get(&target)
                            .is_some_and(|headings| headings.contains(&anchor))
                    } else {
                        true
                    };
                if !valid {
                    errors.push(format!(
                        "{file}:{}: missing link target {dest_url}",
                        line(&source, range.start)
                    ));
                }
            }
        } else if path.is_file() {
            let bytes = std::fs::read(&path).map_err(|e| format!("{file}: {e}"))?;
            let Ok(source) = std::str::from_utf8(&bytes) else {
                continue;
            };
            for (offset, target) in citations_in(source) {
                citations += 1;
                let manifest_relative = path.file_name().is_some_and(|name| name == "Cargo.toml")
                    && path
                        .parent()
                        .is_some_and(|folder| folder.join(target).exists());
                let protected = file.contains("/locales/pt-BR/")
                    || file.contains("/tests/data/")
                    || (file.starts_with("crates/elzevir-store/src/")
                        && path.extension().is_some_and(|ext| ext == "sql"));
                let historical = protected
                    && redirects
                        .get(target)
                        .is_some_and(|new| root.join(new).exists());
                if !root.join(target).exists() && !manifest_relative && !historical {
                    errors.push(format!(
                        "{file}:{}: missing path {target}",
                        line(source, offset)
                    ));
                }
            }
        }
    }
    println!("check-links: {links} internal links and {citations} cited paths checked");
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

#[expect(
    clippy::string_slice,
    reason = "match_indices and find return UTF-8 boundaries"
)]
fn citations_in(source: &str) -> impl Iterator<Item = (usize, &str)> {
    source.match_indices("docs/").filter_map(|(offset, _)| {
        let prefix = &source[..offset];
        if prefix.ends_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_'))
            || (prefix.ends_with('/') && !prefix.ends_with("../"))
        {
            return None;
        }
        let candidate = &source[offset..];
        let end = candidate
            .find(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '/' | '.')))
            .unwrap_or(candidate.len());
        let target = candidate[..end].trim_end_matches('.');
        (target.len() > "docs/".len()).then_some((offset, target))
    })
}

type Occurrences = BTreeMap<(&'static str, String), Vec<usize>>;

fn record(result: &mut Occurrences, kind: &'static str, value: impl Into<String>, line: usize) {
    result.entry((kind, value.into())).or_default().push(line);
}

#[expect(
    clippy::string_slice,
    reason = "CommonMark supplies UTF-8 source ranges"
)]
fn features(
    source: &str,
    file: &str,
    path_map: &BTreeMap<String, String>,
    anchor_map: &BTreeMap<String, String>,
) -> Occurrences {
    let mut result = BTreeMap::new();
    let mut lists = Vec::new();
    let mut table_rows = None;
    let mut table_index = 0;
    let mut fence_index = 0;
    for (event, range) in parse(source) {
        let row = || line(source, range.start);
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                record(&mut result, "heading", level.to_string(), row());
            }
            Event::Start(Tag::List(start)) => lists.push(start.is_some()),
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => record(
                &mut result,
                "list item",
                if lists.last() == Some(&true) {
                    "numbered"
                } else {
                    "bullet"
                },
                row(),
            ),
            Event::Start(Tag::Table(columns)) => table_rows = Some((row(), columns.len(), 0_usize)),
            Event::Start(Tag::TableHead | Tag::TableRow) => {
                if let Some((_, _, rows)) = &mut table_rows {
                    *rows += 1;
                }
            }
            Event::End(TagEnd::Table) => {
                if let Some((line, columns, rows)) = table_rows.take() {
                    table_index += 1;
                    record(
                        &mut result,
                        "table",
                        format!("#{table_index}: {rows} rows × {columns} columns"),
                        line,
                    );
                }
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) => {
                fence_index += 1;
                record(
                    &mut result,
                    "fenced code",
                    format!(
                        "#{fence_index}: {}",
                        rename_citations(&source[range.clone()], path_map)
                    ),
                    row(),
                );
            }
            Event::Code(text) => {
                let raw = &source[range.clone()];
                let mut updated = raw.to_owned();
                if let Some(new) = renamed_inline_path(&text, file, path_map)
                    && let Some(offset) = raw.find(text.as_ref())
                {
                    updated.replace_range(offset..offset + text.len(), &new);
                } else {
                    updated = rename_citations(raw, path_map);
                }
                record(&mut result, "inline code", updated, row());
            }
            Event::Text(text) => {
                for number in numbers(&text) {
                    record(&mut result, "number", number, row());
                }
            }
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                let destination = mapped_link(&dest_url, file, path_map, anchor_map);
                record(&mut result, "link target", destination, row());
            }
            _ => (),
        }
    }
    result
}

fn rename_citations(source: &str, paths: &BTreeMap<String, String>) -> String {
    let mut updated = source.to_owned();
    for (offset, cited) in citations_in(source).collect::<Vec<_>>().into_iter().rev() {
        if let Some(new) = paths
            .get(cited)
            .or_else(|| paths.get(cited.trim_end_matches('/')))
        {
            let length = cited.trim_end_matches('/').len();
            updated.replace_range(offset..offset + length, new);
        }
    }
    updated
}

fn mapped_link(
    url: &str,
    file: &str,
    paths: &BTreeMap<String, String>,
    anchors: &BTreeMap<String, String>,
) -> String {
    let Some((target, anchor)) = relative(url, file) else {
        return url.to_owned();
    };
    let mapped = paths.get(&target).unwrap_or(&target);
    let query = url
        .split('#')
        .next()
        .and_then(|url| url.split_once('?'))
        .map(|(_, query)| format!("?{query}"))
        .unwrap_or_default();
    let Some(anchor) = anchor else {
        return format!("{mapped}{query}");
    };
    let old_link = format!("{target}#{anchor}");
    let (new_path, new_anchor) = anchors
        .get(&old_link)
        .and_then(|link| link.split_once('#'))
        .unwrap_or((mapped, &anchor));
    format!("{new_path}{query}#{new_anchor}")
}

fn renamed_inline_path(path: &str, file: &str, map: &BTreeMap<String, String>) -> Option<String> {
    if path.is_empty()
        || path.starts_with(['#', '?'])
        || path
            .rsplit('/')
            .find(|part| !part.is_empty())
            .is_some_and(|part| matches!(part, "." | ".."))
    {
        return None;
    }
    if let Some(new) = map.get(path.trim_end_matches('/')) {
        return Some(if path.ends_with('/') {
            format!("{new}/")
        } else {
            new.clone()
        });
    }
    if let Some((resolved, None)) = relative(path, file)
        && let Some(new) = map.get(&resolved)
    {
        let base = map.get(file).map_or(file, String::as_str);
        let mut directory = Path::new(base).parent()?.components().peekable();
        let mut target = Path::new(new).components().peekable();
        while directory.peek().is_some() && directory.peek() == target.peek() {
            directory.next();
            target.next();
        }
        let mut relative = PathBuf::new();
        if directory.peek().is_none() && path.starts_with("./") {
            relative.push(".");
        }
        for _ in directory {
            relative.push("..");
        }
        relative.extend(target);
        return relative
            .to_str()
            .map(|path| path.replace(std::path::MAIN_SEPARATOR, "/"));
    }
    if path.contains('/') || Path::new(path).extension().is_none() {
        return None;
    }
    let mut candidates = map.iter().filter_map(|(old, new)| {
        (Path::new(old).file_name()?.to_str()? == path)
            .then(|| Path::new(new).file_name()?.to_str())
            .flatten()
    });
    let candidate = candidates.next()?;
    candidates
        .all(|name| name == candidate)
        .then(|| candidate.to_owned())
}

fn numbers(text: &str) -> impl Iterator<Item = String> {
    text.split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
        .filter_map(|token| {
            let digits: String = token.chars().filter(char::is_ascii_digit).collect();
            (!digits.is_empty()).then_some(digits)
        })
}

pub(super) fn check_translation(
    root: &Path,
    base: &str,
    changes: Vec<Change>,
    map: &Path,
) -> Result<(), String> {
    let mut path_map = table(map)?;
    if path_map.values().collect::<BTreeSet<_>>().len() != path_map.len() {
        return Err("rename map has duplicate destinations".into());
    }
    let base_paths = git(root, &["ls-tree", "-rt", "--name-only", "-z", base])?;
    let base_paths: BTreeSet<_> = base_paths.split_terminator('\0').collect();
    let current_paths = git(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
    )?;
    let mut current: BTreeSet<&str> = BTreeSet::new();
    for file in current_paths
        .split_terminator('\0')
        .filter(|file| root.join(file).is_file())
    {
        current.insert(file);
        current.extend(
            file.match_indices('/')
                .filter_map(|(index, _)| file.get(..index)),
        );
    }
    path_map.retain(|old, new| {
        old != new
            && base_paths.contains(old.as_str())
            && !current.contains(old.as_str())
            && current.contains(new.as_str())
    });
    let reverse: BTreeMap<_, _> = path_map
        .iter()
        .map(|(old, new)| (new.as_str(), old.as_str()))
        .collect();
    let mut documents = Vec::new();
    let mut errors = Vec::new();
    for Change { before, after } in changes {
        if let Some(deleted) = before
            .as_deref()
            .filter(|path| is_markdown(path) && !path.starts_with("reference/"))
            && !after.as_deref().is_some_and(is_markdown)
            && !path_map
                .get(deleted)
                .is_some_and(|new| root.join(new).is_file())
        {
            errors.push(format!("{deleted}: no translated Markdown destination"));
        }
        let Some(after) = after.filter(|path| is_markdown(path) && !path.starts_with("reference/"))
        else {
            continue;
        };
        let Some(before) = before
            .as_deref()
            .or_else(|| reverse.get(after.as_str()).copied())
        else {
            continue;
        };
        let old = git(root, &["show", &format!("{base}:{before}")])?;
        let new = read(&root.join(&after))?;
        documents.push((before.to_owned(), after, old, new));
    }
    let mut anchor_map = BTreeMap::new();
    for (before, after, old, new) in &documents {
        for (old_anchor, new_anchor) in anchors(old).into_iter().zip(anchors(new)) {
            anchor_map.insert(
                format!("{before}#{old_anchor}"),
                format!("{after}#{new_anchor}"),
            );
        }
    }
    for (before, after, old, new) in &documents {
        let old = features(old, before, &path_map, &anchor_map);
        let new = features(new, after, &BTreeMap::new(), &BTreeMap::new());
        let count = errors.len();
        for key in old.keys().chain(new.keys()).collect::<BTreeSet<_>>() {
            let old_lines = old.get(key).map_or(&[][..], Vec::as_slice);
            let new_lines = new.get(key).map_or(&[][..], Vec::as_slice);
            if old_lines.len() != new_lines.len() {
                errors.push(format!(
                    "{} {:?}: {before} lines {old_lines:?}, {after} lines {new_lines:?}",
                    key.0, key.1
                ));
            }
        }
        let occurrences: usize = new.values().map(Vec::len).sum();
        println!(
            "check-translation: {after}: {occurrences} occurrences, {} differences",
            errors.len() - count
        );
    }
    println!("check-translation: {} documents compared", documents.len());
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

#[cfg(all(test, feature = "i18n-gate-tests"))]
mod tests {
    use super::{anchors, citations_in, features, numbers, relative};
    use std::collections::BTreeMap;

    #[test]
    fn resolves_relative_and_duplicate_github_anchors() {
        assert_eq!(
            anchors("## 5. Roteiro do ensaio\n## _Ação!_\n## Ação!\n"),
            ["5-roteiro-do-ensaio", "ação", "ação-1"]
        );
        assert_eq!(
            relative("../a.md#a%C3%A7%C3%A3o", concat!("docs", "/specs/b.md")),
            Some((concat!("docs", "/a.md").into(), Some("ação".into())))
        );
        assert!(relative("https://example.org/a.md", "README.md").is_none());
        let paths: Vec<_> = citations_in(concat!(
            "\"../../docs",
            "/a.md\" https://example.org/docs/other.md"
        ))
        .map(|(_, path)| path)
        .collect();
        assert_eq!(paths, [concat!("docs", "/a.md")]);
        let renames = [
            (
                concat!("docs", "/specs/old.md").into(),
                concat!("docs", "/reference/new.md").into(),
            ),
            (
                concat!("docs", "/specs/readme.md").into(),
                concat!("docs", "/reference/readme.md").into(),
            ),
        ]
        .into();
        assert_eq!(
            super::renamed_inline_path("./old.md", concat!("docs", "/specs/readme.md"), &renames)
                .as_deref(),
            Some("./new.md")
        );
    }

    #[test]
    fn compares_structure_code_and_localized_numbers() {
        let old = "# One\n\n- 1.000 and 1.50 with `a`\n\n| A | B |\n|---|---|\n| wild | text |\n\n```rust\na();\n```\n";
        let new = "# Um\n\n- 1000 e 1,50 com `a`\n\n| À | B |\n|---|---|\n| outro | texto |\n\n```rust\na();\n```\n";
        let map = BTreeMap::new();
        assert_eq!(
            features(old, "a.md", &map, &map),
            features(new, "a.md", &map, &map)
        );
        assert_ne!(
            features(old, "a.md", &map, &map),
            features(&new.replace("a();", "b();"), "a.md", &map, &map)
        );
        let old_path = concat!("docs", "/old");
        let new_path = concat!("docs", "/new");
        let moved = [(old_path.into(), new_path.into())].into();
        let old_cmd = format!("```sh\ncp {old_path}/* ./backup/\n```\n");
        let new_cmd = old_cmd.replace(old_path, new_path);
        assert_eq!(
            features(&old_cmd, "a.md", &moved, &map),
            features(&new_cmd, "a.md", &map, &map)
        );
        assert_ne!(
            features(&old_cmd, "a.md", &moved, &map),
            features(&new_cmd.replace("cp", "mv"), "a.md", &map, &map)
        );
        assert_eq!(
            numbers("2026-11-27 / 1,000").collect::<Vec<_>>(),
            ["2026", "11", "27", "1000"]
        );
    }
}
