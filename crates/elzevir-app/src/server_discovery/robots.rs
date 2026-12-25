// SPDX-License-Identifier: GPL-3.0-or-later
//! What a site lets a program read (RFC 9309; docs/specs/catalog/copy-cataloging.md, item
//! 36).

/// The name this program goes by in a `robots.txt`.
const AGENT: &str = "elzevir";

/// Whether the site whose `robots.txt` is `robots` lets Elzevir read `path`, by the rules
/// for it, or by those for every program when it has none.
#[must_use]
pub fn may_read(robots: &str, path: &str) -> bool {
    let rules = rules_for(robots, AGENT).or_else(|| rules_for(robots, "*"));
    let longest = rules
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, pattern)| !pattern.is_empty() && matches(pattern, path))
        // The longest rule wins, and of two as long the one that allows.
        .max_by_key(|(allows, pattern)| (pattern.len(), *allows));
    longest.is_none_or(|(allows, _)| allows)
}

/// The rules of every group that names `agent`, each with whether it allows; `None` when no
/// group does.
fn rules_for<'a>(robots: &'a str, agent: &str) -> Option<Vec<(bool, &'a str)>> {
    let mut rules: Option<Vec<(bool, &str)>> = None;
    let (mut ours, mut names) = (false, false);
    for line in robots.lines() {
        let line = line.split('#').next().unwrap_or_default();
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        let allows = match key.trim().to_ascii_lowercase().as_str() {
            "user-agent" => {
                // Names in a row share the rules after them.
                ours = value.eq_ignore_ascii_case(agent) || (names && ours);
                names = true;
                if ours {
                    rules.get_or_insert_default();
                }
                continue;
            }
            "allow" => true,
            "disallow" => false,
            _ => continue,
        };
        names = false;
        if ours && let Some(rules) = rules.as_mut() {
            rules.push((allows, value));
        }
    }
    rules
}

/// Whether `path` starts as `pattern` says, where `*` is any text and a last `$` the end.
fn matches(pattern: &str, path: &str) -> bool {
    let (pattern, ends) = match pattern.strip_suffix('$') {
        Some(pattern) => (pattern, true),
        None => (pattern, false),
    };
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = path.strip_prefix(first) else {
        return false;
    };
    let mut parts = parts.peekable();
    while let Some(part) = parts.next() {
        if ends && parts.peek().is_none() {
            return rest.ends_with(part);
        }
        let Some((_, after)) = rest.split_once(part) else {
            return false;
        };
        rest = after;
    }
    !ends || rest.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_says_what_may_be_read() {
        let robots = "User-agent: Greedy\nUser-agent: Greedier\nDisallow: /\n\n\
            User-agent: *\nDisallow: /private/ # not this\nAllow: /private/list\n\
            Disallow: /*.pdf$\nDisallow:\n";
        for (path, may) in [
            ("/", true),
            ("/k", true),
            ("/private/x", false),
            ("/private/list/k", true),
            ("/a/b.pdf", false),
            ("/a/b.pdf.html", true),
        ] {
            assert_eq!(may_read(robots, path), may, "{path}");
        }
        assert!(!may_read("User-agent: *\nDisallow: /", "/k"));
        assert!(may_read("", "/k"));
        // The rules for this program take the place of those for all.
        let ours = "User-agent: *\nDisallow: /\nUser-agent: Elzevir\nDisallow: /x\n";
        assert!(may_read(ours, "/k") && !may_read(ours, "/x"));
    }
}
