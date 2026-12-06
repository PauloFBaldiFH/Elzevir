// SPDX-License-Identifier: GPL-3.0-or-later
//! A branch's contact card as drawn (docs/specs/interface/page-builder.md, item 28): the
//! branch registry's free text becomes links only where it is safe to follow.

use elzevir_app::page_destination::{Destination, DestinationKind};
use elzevir_app::registries::BranchContact;
use elzevir_web_templates::{DrawnContact, I18n};

/// The lines of a branch's contact card, in a fixed order; a field the branch does not
/// have is left out.
pub(crate) fn contact_lines(t: &I18n, contact: &BranchContact) -> Vec<DrawnContact> {
    let line = |key: &str, icon: &'static str, text: &str, href: Option<String>| DrawnContact {
        label: t.get(key),
        icon,
        text: text.to_owned(),
        href,
    };
    let mut lines = Vec::new();
    if let Some(address) = &contact.address {
        lines.push(line("contents-card-address", "page-place", address, None));
    }
    if let Some(phone) = &contact.phone {
        lines.push(line(
            "contents-card-phone",
            "page-phone",
            phone,
            phone_href(phone),
        ));
    }
    if let Some(email) = &contact.email {
        lines.push(line(
            "contents-card-email",
            "page-email",
            email,
            email_href(email),
        ));
    }
    if let Some(site) = &contact.url {
        lines.push(line(
            "contents-card-site",
            "link-outside",
            site,
            site_href(site),
        ));
    }
    lines
}

/// A `tel:` address for `phone`, keeping its digits and a leading `+`; `None` when it
/// has fewer than three digits, so no link calls nothing.
fn phone_href(phone: &str) -> Option<String> {
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    if digits.len() < 3 {
        return None;
    }
    let plus = if phone.trim_start().starts_with('+') {
        "+"
    } else {
        ""
    };
    Some(format!("tel:{plus}{digits}"))
}

/// A `mailto:` address for `email` when it is one plain address: one `@` between two
/// non-empty parts of letters, digits and `.`, `_`, `%`, `+` or `-`.
fn email_href(email: &str) -> Option<String> {
    let email = email.trim();
    let (local, domain) = email.split_once('@')?;
    let plain = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-'))
    };
    (plain(local) && plain(domain) && domain.contains('.')).then(|| format!("mailto:{email}"))
}

/// The branch's website when it is an `http` or `https` address that a button could
/// take (spec, item 12); any other text is shown without a link.
fn site_href(site: &str) -> Option<String> {
    let site = site.trim();
    let web = site.starts_with("https://") || site.starts_with("http://");
    match Destination::typed(DestinationKind::Outside.as_str(), "", site) {
        Ok(Destination::Outside(address)) if web => Some(address),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_safe_contact_text_becomes_a_link() {
        assert_eq!(
            phone_href("+55 (44) 3000-0000"),
            Some("tel:+554430000000".to_owned())
        );
        assert_eq!(phone_href("ramal 12"), None);
        assert_eq!(
            email_href(" contato@biblioteca.example "),
            Some("mailto:contato@biblioteca.example".to_owned())
        );
        for odd in [
            "contato",
            "a@b",
            "a b@c.example",
            "a@b.example?subject=x",
            "@b.example",
        ] {
            assert_eq!(email_href(odd), None, "{odd}");
        }
        assert_eq!(
            site_href("https://biblioteca.example/"),
            Some("https://biblioteca.example/".to_owned())
        );
        for odd in [
            "javascript:alert(1)",
            "biblioteca.example",
            "mailto:a@b.example",
            "https://",
        ] {
            assert_eq!(site_href(odd), None, "{odd}");
        }
    }

    #[test]
    fn a_contact_card_leaves_out_what_the_branch_lacks() {
        let t = I18n::english().unwrap();
        let lines = contact_lines(
            &t,
            &BranchContact {
                address: Some("Rua das Acácias, 100".to_owned()),
                email: Some("contato@biblioteca.example".to_owned()),
                ..BranchContact::default()
            },
        );
        let labels: Vec<&str> = lines.iter().map(|line| line.label.as_str()).collect();
        assert_eq!(labels, ["Address", "E-mail"]);
        assert_eq!(lines[0].href, None);
    }
}
