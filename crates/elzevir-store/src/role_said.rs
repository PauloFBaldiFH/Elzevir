// SPDX-License-Identifier: GPL-3.0-or-later
//! The role of a contribution as it is read for the screens (docs/specs/catalog/
//! marc21-mapping.md, "An abbreviated role").

/// The SQL of what a contribution (`$link`) says of its role, with the code in `$code`: its
/// term, else the label or the code. A term of three letters comes with the period of an
/// abbreviation, so that nobody takes it for a code: the term `org` is "organizador", and
/// the code `org` "originator".
macro_rules! role_said {
    ($link:literal, $code:literal) => {
        concat!(
            "coalesce(CASE WHEN length(",
            $link,
            ".role_term) = 3 THEN ",
            $link,
            ".role_term || '.' ELSE ",
            $link,
            ".role_term END, ",
            $code,
            ".label, ",
            $code,
            ".code)"
        )
    };
}

pub(crate) use role_said;
