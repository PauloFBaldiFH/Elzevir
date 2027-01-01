// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own style for the public pages: what it writes, read with a CSS parser and
//! written again from a closed list of parts, properties, and values
//! (docs/specs/interface/library-style.md; ADR 0046, items 7 and 9).

mod keeping;
mod parts;
mod reading;
#[cfg(test)]
mod tests;
mod values;

use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, ParseError, ParseErrorKind, Parser, ParserState,
    QualifiedRuleParser, RuleBodyItemParser, RuleBodyParser, SourceLocation, StyleSheetParser,
    Token,
};

pub use keeping::{
    FormerStyle, LibraryStyle, MAX_FORMER_STYLES, StyleBook, StyleCommand, StyleId, StyleSource,
};
pub use parts::{PARTS, Part, Takes};
pub use reading::{Colors, Faint, Palette, Theme};
pub use values::{Rgb, said_contrast};

use crate::content_images::ImageId;
use values::{Means, Set, refused};

/// Most bytes of a style.
pub const MAX_STYLE_BYTES: usize = 64 * 1024;

/// Most lines of what was left out that are told; the rest is counted.
const MAX_TOLD: usize = 100;

/// Most characters of a piece that was left out, shown to who wrote it.
const MAX_PIECE_CHARS: usize = 80;

/// Why a piece of a style is left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Why {
    /// No part of the page has the name.
    Part,
    /// The part does not take the property.
    NotThere,
    /// The property is not one a style sets.
    Property,
    /// The value is not one the property takes, or it is past its limits.
    Value,
    /// A color that something shows through where the text has to be read.
    SeeThrough,
    /// An address that is not of an image the library sent.
    Address,
    /// A rule with `@` that a style does not have.
    AtRule,
    /// It is not written as a style.
    Broken,
}

impl Why {
    /// Every reason, for the texts of the interface.
    pub const ALL: [Self; 8] = [
        Self::Part,
        Self::NotThere,
        Self::Property,
        Self::Value,
        Self::SeeThrough,
        Self::Address,
        Self::AtRule,
        Self::Broken,
    ];

    /// The end of the key of its text.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Part => "part",
            Self::NotThere => "not-there",
            Self::Property => "property",
            Self::Value => "value",
            Self::SeeThrough => "see-through",
            Self::Address => "address",
            Self::AtRule => "at-rule",
            Self::Broken => "broken",
        }
    }
}

/// A piece of a style that did not enter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    /// Its line, counted from 1.
    pub line: u32,
    /// What was written, cut when it is long.
    pub piece: String,
    /// Why.
    pub why: Why,
}

/// A style as the server read it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Style {
    rules: Vec<Rule>,
    left_out: Vec<LeftOut>,
    untold: usize,
}

/// The style is longer than [`MAX_STYLE_BYTES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the style is longer than {MAX_STYLE_BYTES} bytes")]
pub struct StyleTooLong;

/// The parts one rule names, when it holds, and what it sets on them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Rule {
    parts: Vec<(&'static Part, bool)>,
    when: When,
    sets: Vec<Set>,
}

/// When a rule holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct When {
    theme: Option<Theme>,
    /// Conditions on the width of the page, already written.
    widths: Vec<String>,
}

impl Style {
    /// Reads `source`. Whatever is not in the closed lists is left out and told; the rest
    /// enters.
    ///
    /// # Errors
    /// [`StyleTooLong`] past [`MAX_STYLE_BYTES`].
    pub fn read(source: &str) -> Result<Self, StyleTooLong> {
        if source.len() > MAX_STYLE_BYTES {
            return Err(StyleTooLong);
        }
        let mut sheet = Sheet::default();
        let mut input = Parser::new(source);
        read_rules(&mut input, &mut sheet);
        Ok(Self {
            rules: sheet.rules,
            left_out: sheet.left_out,
            untold: sheet.untold,
        })
    }

    /// Whether it sets nothing.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// What did not enter, in the order it was written, and how many more there are.
    #[must_use]
    pub fn left_out(&self) -> (&[LeftOut], usize) {
        (&self.left_out, self.untold)
    }

    /// The images it shows.
    #[must_use]
    pub fn images(&self) -> Vec<ImageId> {
        let mut images: Vec<ImageId> = self
            .rules
            .iter()
            .flat_map(|rule| &rule.sets)
            .filter_map(|set| match set.means {
                Means::GroundImage(image) => Some(image),
                Means::TextColor(_) | Means::GroundColor(_) | Means::Nothing => None,
            })
            .collect();
        images.sort_unstable_by_key(|image| image.0);
        images.dedup();
        images
    }

    /// The style sheet the public pages load.
    #[must_use]
    pub fn css(&self) -> String {
        let mut css = String::new();
        for rule in &self.rules {
            rule.write(&mut css);
        }
        if !css.is_empty() {
            css.push_str(KEPT_READABLE);
        }
        css
    }
}

/// What a style cannot reach keeps its own colors and size, whatever the part it is drawn on
/// was given: the availability and the warnings (item 6).
const KEPT_READABLE: &str = "\
:root:root .availability, :root:root .opac-hit-branches, :root:root .opac-hit-online, \
:root:root .opac-hit-save, :root:root .opac-hit-warning, :root:root .content-warning, \
:root:root .opac-list-pick { font-family: var(--elzevir-font); font-style: normal; \
letter-spacing: normal; line-height: 1.5; text-align: start; text-transform: none; }
:root:root .opac-hit-branches, :root:root .opac-hit-warning, :root:root .content-warning, \
:root:root .content-warning > *, :root:root .opac-hit-save, :root:root .opac-hit-online \
{ color: var(--elzevir-color-text); }
:root:root .opac-hit-branches, :root:root .opac-hit-warning, :root:root .content-warning, \
:root:root .opac-hit-save, :root:root .opac-hit-online { padding: 2px 6px; border-radius: 6px; \
background: var(--elzevir-color-surface); }
";

impl Rule {
    fn write(&self, css: &mut String) {
        let sets: Vec<String> = (self.sets.iter())
            .map(|set| format!("{}: {};", set.property, set.value))
            .collect();
        let sets = sets.join(" ");
        // The root named twice puts the style over the page's own rules, without
        // `!important`, which would also win over who asked for forced colors.
        let selectors = |root: &str| {
            let one = |(part, hover): &(&'static Part, bool)| {
                let hover = if *hover { ":hover" } else { "" };
                part.selector
                    .split(", ")
                    .map(|selector| format!("{root} {selector}{hover}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            self.parts.iter().map(one).collect::<Vec<_>>().join(", ")
        };
        let mut wrote = |conditions: &[String], root: &str| {
            let rule = format!("{} {{ {sets} }}", selectors(root));
            if conditions.is_empty() {
                css.push_str(&rule);
            } else {
                css.extend(["@media ", &conditions.join(" and "), " { ", &rule, " }"]);
            }
            css.push('\n');
        };
        // The reader's choice of theme goes over the one the system asks for, as in the
        // style of the pages themselves.
        let Some(theme) = self.when.theme else {
            return wrote(&self.when.widths, ":root:root");
        };
        let (asked, other) = theme.names();
        let mut conditions = vec![format!("(prefers-color-scheme: {asked})")];
        conditions.extend_from_slice(&self.when.widths);
        wrote(
            &conditions,
            &format!(":root:root:not([data-theme=\"{other}\"])"),
        );
        wrote(
            &self.when.widths,
            &format!(":root:root[data-theme=\"{asked}\"]"),
        );
    }
}

/// What was read so far.
#[derive(Default)]
struct Sheet {
    rules: Vec<Rule>,
    left_out: Vec<LeftOut>,
    untold: usize,
    when: When,
    inside: bool,
}

impl Sheet {
    fn leave_out(&mut self, at: SourceLocation, piece: &str, why: Why) {
        if self.left_out.len() == MAX_TOLD {
            self.untold += 1;
            return;
        }
        let line = piece.trim().lines().next().unwrap_or_default();
        let line = line.trim_end_matches(|c: char| c == ';' || c.is_whitespace());
        let mut piece: String = line.chars().take(MAX_PIECE_CHARS).collect();
        if line.chars().count() > MAX_PIECE_CHARS {
            piece.push('…');
        }
        self.left_out.push(LeftOut {
            line: at.line + 1,
            piece,
            why,
        });
    }
}

/// The rules of a sheet, or of the inside of an `@media`.
fn read_rules(input: &mut Parser<'_>, sheet: &mut Sheet) {
    let mut wrong = Vec::new();
    for read in StyleSheetParser::new(input, sheet) {
        if let Err((error, piece, at)) = read {
            wrong.push((at, piece.to_owned(), why(&error)));
        }
    }
    for (at, piece, why) in wrong {
        sheet.leave_out(at, &piece, why);
    }
    sheet.left_out.sort_by_key(|one| one.line);
}

fn why(error: &ParseError<Why>) -> Why {
    match &error.kind {
        ParseErrorKind::Custom(why) => *why,
        ParseErrorKind::Basic(_) => Why::Broken,
    }
}

impl<'i> QualifiedRuleParser<'i> for Sheet {
    type Prelude = Vec<(&'static Part, bool)>;
    type QualifiedRule = ();
    type Error = Why;

    fn parse_prelude(&mut self, input: &mut Parser<'i>) -> Result<Self::Prelude, ParseError<Why>> {
        let mut parts = Vec::new();
        loop {
            let at = input.current_source_location();
            let start = input.position();
            let one = input.parse_until_before(cssparser::Delimiter::Comma, named_part);
            match one {
                Ok(part) => parts.push(part),
                Err(_) => self.leave_out(at, input.slice_from(start), Why::Part),
            }
            if input.next().is_err() {
                break;
            }
        }
        // With no part left, each name was told already and the body goes with them.
        Ok(parts)
    }

    fn parse_block(
        &mut self,
        parts: Self::Prelude,
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<(), ParseError<Why>> {
        if parts.is_empty() {
            while input.next().is_ok() {}
            return Ok(());
        }
        let mut body = Body { parts: &parts };
        let mut sets = Vec::new();
        for read in RuleBodyParser::new(input, &mut body) {
            match read {
                Ok(set) => sets.push(set),
                Err((error, piece, at)) => self.leave_out(at, piece, why(&error)),
            }
        }
        if !sets.is_empty() {
            self.rules.push(Rule {
                parts,
                when: self.when.clone(),
                sets,
            });
        }
        Ok(())
    }
}

/// A part by its name, alone or with `:hover`.
fn named_part(input: &mut Parser<'_>) -> Result<(&'static Part, bool), ParseError<Why>> {
    let unknown = || refused(Why::Part);
    let part = Part::named(input.expect_ident().map_err(|_| unknown())?).ok_or_else(unknown)?;
    let hover = match input.next_including_whitespace() {
        Err(_) => false,
        Ok(Token::WhiteSpace(_)) => {
            input.expect_exhausted().map_err(|_| unknown())?;
            false
        }
        Ok(Token::Colon) => {
            match input.next_including_whitespace() {
                Ok(Token::Ident(state)) if state.eq_ignore_ascii_case("hover") => {}
                _ => return Err(unknown()),
            }
            input.expect_exhausted().map_err(|_| unknown())?;
            true
        }
        Ok(_) => return Err(unknown()),
    };
    Ok((part, hover))
}

impl<'i> AtRuleParser<'i> for Sheet {
    type Prelude = When;
    type AtRule = ();
    type Error = Why;

    fn parse_prelude(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
    ) -> Result<When, ParseError<Why>> {
        if self.inside || !name.eq_ignore_ascii_case("media") {
            return Err(refused(Why::AtRule));
        }
        let mut when = When::default();
        loop {
            input
                .expect_parenthesis_block()
                .map_err(|_| refused(Why::AtRule))?;
            input.parse_nested_block(|input| condition(input, &mut when))?;
            if input.is_exhausted() {
                return Ok(when);
            }
            input
                .expect_ident_matching("and")
                .map_err(|_| refused(Why::AtRule))?;
        }
    }

    fn parse_block(
        &mut self,
        when: When,
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<(), ParseError<Why>> {
        self.when = when;
        self.inside = true;
        read_rules(input, self);
        self.when = When::default();
        self.inside = false;
        Ok(())
    }
}

/// A condition of `@media`: the theme, or the width of the page.
fn condition(input: &mut Parser<'_>, when: &mut When) -> Result<(), ParseError<Why>> {
    let unknown = || refused(Why::AtRule);
    let name = input.expect_ident_cloned().map_err(|_| unknown())?;
    input.expect_colon().map_err(|_| unknown())?;
    if name.eq_ignore_ascii_case("prefers-color-scheme") {
        let theme = input.expect_ident().map_err(|_| unknown())?;
        when.theme = Some(Theme::named(theme).ok_or_else(unknown)?);
        return Ok(());
    }
    let name = ["min-width", "max-width"]
        .into_iter()
        .find(|one| name.eq_ignore_ascii_case(one))
        .ok_or_else(unknown)?;
    let Ok(Token::Dimension { value, unit, .. }) = input.next() else {
        return Err(unknown());
    };
    let unit = ["px", "rem", "em"]
        .into_iter()
        .find(|one| unit.eq_ignore_ascii_case(one))
        .ok_or_else(unknown)?;
    if !(0.0..=10_000.0).contains(value) {
        return Err(unknown());
    }
    when.widths.push(format!("({name}: {value}{unit})"));
    Ok(())
}

/// The inside of a rule.
struct Body<'a> {
    parts: &'a [(&'static Part, bool)],
}

impl<'i> DeclarationParser<'i> for Body<'_> {
    type Declaration = Set;
    type Error = Why;

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
        _start: &ParserState,
    ) -> Result<Set, ParseError<Why>> {
        let name = name.to_ascii_lowercase();
        let kind = values::kind_of(&name).ok_or_else(|| refused(Why::Property))?;
        if !self
            .parts
            .iter()
            .all(|(part, _)| part.takes.contains(&kind))
        {
            return Err(refused(Why::NotThere));
        }
        let set = values::read(&name, input)?;
        input.expect_exhausted().map_err(|_| refused(Why::Value))?;
        Ok(set)
    }
}

impl AtRuleParser<'_> for Body<'_> {
    type Prelude = ();
    type AtRule = Set;
    type Error = Why;
}

impl QualifiedRuleParser<'_> for Body<'_> {
    type Prelude = ();
    type QualifiedRule = Set;
    type Error = Why;
}

impl RuleBodyItemParser<'_, Set, Why> for Body<'_> {
    fn parse_declarations(&self) -> bool {
        true
    }

    fn parse_qualified(&self) -> bool {
        false
    }
}
