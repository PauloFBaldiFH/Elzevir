// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pulldown_cmark::{Event, Tag, TagEnd};
use ra_ap_rustc_lexer::{FrontmatterAllowed, TokenKind, tokenize};

use super::{git, markdown, read, table};

const ALLOWLIST: &str = "tools/i18n/english-allowlist.tsv";

pub(crate) fn run(root: &Path) -> Result<(), String> {
    let allowlist = table(&root.join(ALLOWLIST))?;
    let files = git(
        root,
        &[
            "ls-files",
            "-z",
            "--deduplicate",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
    )?;
    let mut checked = 0;
    let mut findings = Vec::new();
    for file in files.split_terminator('\0') {
        let extension = Path::new(file).extension().and_then(|ext| ext.to_str());
        let path = root.join(file);
        let is_rust = extension.is_some_and(|ext| ext.eq_ignore_ascii_case("rs"));
        let is_markdown = extension.is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
        if !(is_rust || is_markdown) || exempt(file, &allowlist) || !path.is_file() {
            continue;
        }
        checked += 1;
        let source = read(&path)?;
        let matches = if is_rust {
            rust_prose(&source)
        } else {
            prose(&source, 1)
        };
        findings.extend(matches.into_iter().map(|(line, word)| {
            format!("{file}:{line}: possible Portuguese prose (matched {word:?})")
        }));
    }
    println!("check-english: {checked} Markdown and Rust files checked");
    if findings.is_empty() {
        Ok(())
    } else {
        Err(findings.join("\n"))
    }
}

fn exempt(path: &str, allowlist: &BTreeMap<String, String>) -> bool {
    allowlist
        .keys()
        .any(|entry| path == entry || (entry.ends_with('/') && path.starts_with(entry)))
}

/// Keep visible text together across inline formatting, with one entry per source line.
fn prose(source: &str, first_line: usize) -> Vec<(usize, String)> {
    let mut code_block = false;
    let mut lines = BTreeMap::<usize, String>::new();
    for (event, range) in markdown::parse(source) {
        match event {
            Event::Start(Tag::CodeBlock(_)) => code_block = true,
            Event::End(TagEnd::CodeBlock) => code_block = false,
            Event::Text(text) if !code_block => {
                let start = first_line + markdown::line(source, range.start) - 1;
                for (index, line) in text.lines().enumerate() {
                    let visible = lines.entry(start + index).or_default();
                    visible.push(' ');
                    visible.push_str(line);
                }
            }
            _ => (),
        }
    }
    lines
        .into_iter()
        .filter_map(|(number, text)| portuguese(&text).map(|word| (number, word)))
        .collect()
}

fn portuguese(text: &str) -> Option<String> {
    let mut clues = BTreeSet::new();
    let mut primary = None;
    for word in text.split_whitespace() {
        if word.contains(['/', '_', '@', '=']) || word.trim_matches('.').contains('.') {
            continue;
        }
        for word in word.split(|c: char| !c.is_alphabetic()) {
            let word = word.to_lowercase();
            match word.as_str() {
                "não" | "também" | "você" | "vocês" | "olá" => return Some(word),
                "arquivo" | "arquivos" | "ainda" | "após" | "deve" | "isso" | "português"
                | "depois" | "neste" | "nesta" | "pela" | "pelo" | "quando" | "sempre" | "será"
                | "usuário" | "usuários" => {
                    clues.insert(word.clone());
                    primary.get_or_insert(word);
                }
                "cada" | "com" | "das" | "dos" | "esta" | "este" | "mais" | "mesmo" | "para"
                | "pode" | "sem" | "sobre" | "uma" | "texto" => {
                    clues.insert(word);
                }
                _ if word.contains(['ã', 'õ', 'ç', 'ê']) && word != "são" => {
                    clues.insert(word.clone());
                    primary.get_or_insert(word);
                }
                _ => (),
            }
        }
    }
    primary.filter(|_| clues.len() >= 2)
}

/// Parse Rust comments as Markdown, preserving consecutive lines for rustdoc fences.
fn rust_prose(source: &str) -> Vec<(usize, String)> {
    let mut groups: Vec<(usize, String)> = Vec::new();
    let mut offset = 0;
    let mut previous_line_end = None;
    let mut line = 1;
    for token in tokenize(source, FrontmatterAllowed::No) {
        let end = offset + token.len as usize;
        let Some(text) = source.get(offset..end) else {
            break;
        };
        let line_breaks = text.bytes().filter(|byte| *byte == b'\n').count();
        match token.kind {
            TokenKind::LineComment { .. } => {
                let body = text.trim_start_matches('/').trim_start_matches('!');
                let body = body.strip_prefix(' ').unwrap_or(body);
                let contiguous = previous_line_end.is_some_and(|previous| {
                    source.get(previous..offset).is_some_and(|gap| {
                        gap.trim().is_empty()
                            && gap.bytes().filter(|byte| *byte == b'\n').count() == 1
                    })
                });
                if let Some((_, previous)) = groups.last_mut().filter(|_| contiguous) {
                    previous.push('\n');
                    previous.push_str(body);
                } else {
                    groups.push((line, body.to_owned()));
                }
                previous_line_end = Some(end);
            }
            TokenKind::BlockComment { .. } => {
                let body = text
                    .strip_prefix("/*")
                    .unwrap_or(text)
                    .strip_suffix("*/")
                    .unwrap_or(text);
                let body = body
                    .split('\n')
                    .map(|line| {
                        line.trim_start()
                            .trim_start_matches(['*', '!'])
                            .trim_start()
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                groups.push((line, body));
                previous_line_end = None;
            }
            TokenKind::Whitespace => (),
            _ => previous_line_end = None,
        }
        line += line_breaks;
        offset = end;
    }
    groups
        .into_iter()
        .flat_map(|(line, block)| prose(&block, line))
        .collect()
}

#[cfg(all(test, feature = "i18n-gate-tests"))]
mod tests {
    use super::{exempt, portuguese, prose, rust_prose};
    use std::collections::BTreeMap;

    #[test]
    fn uses_context_for_unaccented_words_and_names() {
        assert!(portuguese("O arquivo pode ser lido depois.").is_some());
        assert!(portuguese("As configurações usam uma chave.").is_some());
        assert!(portuguese("Não.").is_some());
        assert!(portuguese("Updates from São Paulo and François.").is_none());
        assert!(portuguese("See para. 4 of the legal brief.").is_none());
    }

    #[test]
    fn markdown_checks_visible_prose_with_line_numbers() {
        let md = concat!(
            "# English heading\n\n",
            "Use `arquivo para configuração`. [English](https://host/não \"Não\")\n\n",
            "```txt\nNão alterar o arquivo.\n```\n\n",
            "**Este arquivo** pode ser lido.\n",
            "<!-- Não alterar o arquivo. -->\n",
        );
        let result = prose(md, 1);
        assert_eq!(result.len(), 1);
        assert_eq!(result.first().map(|entry| entry.0), Some(9));
    }

    #[test]
    fn rust_lexer_checks_only_comments_and_retains_doc_code_examples() {
        let rust = r##"const LABEL: &str = r#"// Não alterar o arquivo."#;
/// Python example:
///
/// ```text
/// Não alterar o arquivo.
/// ```
///
///     Não alterar o arquivo.
fn f() {} // Este arquivo pode ser lido.
/*
 * Não alterar o registro.
 */
"##;
        let lines: Vec<_> = rust_prose(rust).into_iter().map(|(line, _)| line).collect();
        assert_eq!(lines, [9, 11]);
    }

    #[test]
    fn directory_exemptions_use_component_boundaries() {
        let paths = BTreeMap::from([("test/data/".to_owned(), "Fictional test data.".to_owned())]);
        assert!(exempt("test/data/sample.md", &paths));
        assert!(!exempt("test/database.md", &paths));
        assert!(!exempt("crates/test/data/sample.md", &paths));
    }
}
