// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::Path;

use ra_ap_rustc_lexer::{FrontmatterAllowed, TokenKind, tokenize};

use super::{Change, git, read, table};

pub(super) fn run(root: &Path, base: &str, changes: Vec<Change>) -> Result<(), String> {
    let allowlist = table(&root.join("tools/i18n/comments-allowlist.tsv"))?;
    let mut checked = 0;
    let mut rejected = Vec::new();
    for Change { before, after } in changes {
        let Some(path) = after.as_ref().or(before.as_ref()).filter(|_| {
            [&before, &after].iter().any(|path| {
                path.as_deref().is_some_and(|p| {
                    Path::new(p)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
                })
            })
        }) else {
            continue;
        };
        if let Some(reason) = allowlist.get(path) {
            println!("check-comments-only: allowed {path}: {reason}");
            continue;
        }
        checked += 1;
        match (before.as_deref(), after.as_deref()) {
            (Some(before), Some(after)) => {
                let old = git(root, &["show", &format!("{base}:{before}")])?;
                let new = read(&root.join(after))?;
                if without_comments(&old) != without_comments(&new)
                    || code_tokens(&old).ne(code_tokens(&new))
                {
                    rejected.push(format!("{after}: non-comment bytes changed"));
                }
            }
            _ => rejected.push(format!("{path}: Rust source added or removed")),
        }
    }
    println!("check-comments-only: {checked} Rust files checked");
    if rejected.is_empty() {
        Ok(())
    } else {
        Err(rejected.join("\n"))
    }
}

#[expect(
    clippy::string_slice,
    reason = "lexer offsets and ASCII line boundaries are UTF-8 boundaries"
)]
fn without_comments(source: &str) -> String {
    let mut result = String::new();
    let mut copied = 0;
    let mut comments = tokenize(source, FrontmatterAllowed::No)
        .scan(0, |position, token| {
            let start = *position;
            *position += token.len as usize;
            Some((token.kind, start, *position))
        })
        .filter(|(kind, _, _)| {
            matches!(
                kind,
                TokenKind::LineComment { .. } | TokenKind::BlockComment { .. }
            )
        })
        .peekable();

    while let Some((_, start, mut end)) = comments.next() {
        while let Some((_, next_start, next_end)) = comments.peek().copied() {
            if !source[end..next_start].chars().all(horizontal) {
                break;
            }
            comments.next();
            end = next_end;
        }
        let line_start = source[..start].rfind('\n').map_or(0, |i| i + 1);
        let line_end = source[end..]
            .find('\n')
            .map_or(source.len(), |i| end + i + 1);
        let left = &source[line_start..start];
        let right = &source[end..line_end];
        if left.chars().all(horizontal) && right.trim_matches([' ', '\t', '\r', '\n']).is_empty() {
            result.push_str(&source[copied..line_start]);
            copied = line_end;
        } else if left.chars().all(horizontal) {
            result.push_str(&source[copied..start]);
            copied = end + right.len() - right.trim_start_matches(horizontal).len();
        } else {
            let left_end = if right.is_empty() || right.starts_with(char::is_whitespace) {
                line_start + left.trim_end_matches(horizontal).len()
            } else {
                start
            };
            result.push_str(&source[copied..left_end.max(copied)]);
            copied = end;
        }
    }
    result.push_str(&source[copied..]);
    result
}

fn horizontal(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

#[expect(
    clippy::string_slice,
    reason = "the Rust lexer reports complete UTF-8 token spans"
)]
fn code_tokens(source: &str) -> impl Iterator<Item = &str> {
    tokenize(source, FrontmatterAllowed::No)
        .scan(0, |offset, token| {
            let end = *offset + token.len as usize;
            let text = &source[*offset..end];
            *offset = end;
            Some((token.kind, text))
        })
        .filter_map(|(kind, text)| {
            (!matches!(
                kind,
                TokenKind::Whitespace
                    | TokenKind::LineComment { .. }
                    | TokenKind::BlockComment { .. }
            ))
            .then_some(text)
        })
}

#[cfg(all(test, feature = "i18n-gate-tests"))]
mod tests {
    use super::without_comments;

    #[test]
    fn rust_lexer_preserves_literals_and_lifetimes() {
        let code = r##"fn f<'a>(s: &'a str) {
    let values = ("//", r#"/*!"#, b"//", br#"/*"#, '/', b'/');
}"##;
        let commented =
            format!("//! Module docs\n/// Function docs\n{code} /* outer /* inner */ */");
        assert_eq!(without_comments(&commented), code);
        assert_eq!(without_comments("let x = /* words */ 1;"), "let x = 1;");
        assert_eq!(without_comments("ab/* words */cd"), "abcd");
        assert_eq!(without_comments("    /* words */ f();"), "    f();");
        assert!(super::code_tokens("ab/* words */cd").ne(super::code_tokens("abcd")));
        assert_ne!(without_comments("let x=1;"), without_comments("let x = 1;"));
        assert_ne!(
            without_comments("let x=\"//a\";"),
            without_comments("let x=\"//b\";")
        );
    }
}
