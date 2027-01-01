// SPDX-License-Identifier: GPL-3.0-or-later
//! Segments: the text of an interchange cut by its service characters
//! (docs/specs/acquisitions/edifact.md, items 2 and 4).

use crate::interchange::{EdifactError, MAX_SEGMENTS};

/// Elements of a segment, and components of an element. The largest of the trade has under 20.
pub const MAX_PARTS: usize = 200;

/// The characters that cut the text, which the first line of an interchange (`UNA`) may say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Marks {
    /// Between components.
    pub component: char,
    /// Between elements.
    pub element: char,
    /// Makes the next character plain text.
    pub release: char,
    /// Ends a segment.
    pub segment: char,
}

impl Default for Marks {
    fn default() -> Self {
        Self {
            component: ':',
            element: '+',
            release: '?',
            segment: '\'',
        }
    }
}

impl Marks {
    /// The marks at the start of `text`, and what follows them. Without the first line they
    /// are the usual ones. Koha refuses a file without it, or with other marks.
    ///
    /// Koha: `Koha::Edifact::service_string_advice`
    pub(crate) fn of(text: &str) -> Result<(Self, &str), EdifactError> {
        let Some(rest) = text.strip_prefix("UNA") else {
            return Ok((Self::default(), text));
        };
        let mut characters = rest.chars();
        let mut next = || characters.next().ok_or(EdifactError::BadMarks);
        // The mark of decimals is the third, and the fifth is reserved: amounts take both.
        let (component, element, _, release, _, segment) =
            (next()?, next()?, next()?, next()?, next()?, next()?);
        let marks = Self {
            component,
            element,
            release,
            segment,
        };
        let used = [component, element, release, segment];
        let twice = (used.iter().enumerate())
            .any(|(at, mark)| used.iter().skip(at + 1).any(|other| other == mark));
        if twice || used.iter().any(|mark| mark.is_alphanumeric()) {
            return Err(EdifactError::BadMarks);
        }
        Ok((marks, characters.as_str()))
    }
}

/// A segment: its tag and its elements, each with its components.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// The three letters of what it says.
    pub tag: String,
    /// The elements after the tag.
    pub elements: Vec<Vec<String>>,
}

impl Segment {
    /// A component of an element, both counted from 0; `None` when absent or empty.
    ///
    /// Koha: `Koha::Edifact::Segment::elem`
    #[must_use]
    pub fn at(&self, element: usize, component: usize) -> Option<&str> {
        self.elements
            .get(element)?
            .get(component)
            .map(String::as_str)
            .filter(|text| !text.is_empty())
    }

    /// The components of an element from `first` on, without the empty ones, joined by
    /// `between`.
    pub(crate) fn joined(&self, element: usize, first: usize, between: &str) -> String {
        let parts: Vec<&str> = (self.elements.get(element).into_iter().flatten())
            .skip(first)
            .map(String::as_str)
            .filter(|text| !text.is_empty())
            .collect();
        parts.join(between)
    }
}

/// Cuts `text` into segments. Ends of line are no part of the text: many vendors break it
/// after each segment, or every 80 characters. An escaped mark is plain text, also after
/// another escaped one, which Koha mistakes (`??+`).
///
/// Koha: `Koha::Edifact::segmentize`, `Koha::Edifact::Segment::_parse_seg`
pub(crate) fn cut(text: &str, marks: Marks) -> Result<Vec<Segment>, EdifactError> {
    let mut segments = Vec::new();
    let mut elements = vec![vec![String::new()]];
    let mut released = false;
    let mut blank = true;
    for character in text.chars() {
        if matches!(character, '\r' | '\n') {
            continue;
        }
        if !released && character == marks.release {
            released = true;
            blank = false;
            continue;
        }
        let plain = std::mem::take(&mut released);
        if !plain && character == marks.segment {
            if segments.len() == MAX_SEGMENTS {
                return Err(EdifactError::TooManySegments);
            }
            let parts = std::mem::replace(&mut elements, vec![vec![String::new()]]);
            // Two ends in a row have nothing between them.
            if !blank {
                segments.push(segment(parts));
            }
            blank = true;
        } else if !plain && character == marks.element {
            if elements.len() > MAX_PARTS {
                return Err(EdifactError::SegmentTooLong(segments.len() + 1));
            }
            elements.push(vec![String::new()]);
            blank = false;
        } else if let Some(element) = elements.last_mut() {
            if !plain && character == marks.component {
                if element.len() == MAX_PARTS {
                    return Err(EdifactError::SegmentTooLong(segments.len() + 1));
                }
                element.push(String::new());
            } else if let Some(component) = element.last_mut() {
                // Blanks before a tag, between two segments, say nothing.
                if blank && !plain && character == ' ' {
                    continue;
                }
                component.push(character);
            }
            blank = false;
        }
    }
    if blank && !released {
        Ok(segments)
    } else {
        Err(EdifactError::Truncated)
    }
}

/// The segment of `parts`, whose first element is the tag.
fn segment(mut parts: Vec<Vec<String>>) -> Segment {
    let elements = parts.split_off(1.min(parts.len()));
    Segment {
        tag: parts.into_iter().flatten().next().unwrap_or_default(),
        elements,
    }
}

#[cfg(test)]
mod tests {
    use super::{Marks, cut};
    use crate::interchange::EdifactError;

    fn elements(text: &str) -> Vec<Vec<String>> {
        cut(text, Marks::default()).unwrap().remove(0).elements
    }

    #[test]
    fn an_escaped_mark_is_text_and_an_escaped_escape_escapes_nothing() {
        assert_eq!(
            elements("IMD+L+050+:::What?'s this?: a?+b??+x'"),
            [
                vec!["L"],
                vec!["050"],
                vec!["", "", "", "What's this: a+b?"],
                vec!["x"]
            ]
        );
    }

    #[test]
    fn ends_of_line_say_nothing_wherever_they_are() {
        assert_eq!(
            cut(
                "QTY+1:1'\r\nPRI+AAE:2\r\n2.00'\n  LIN+1'\n",
                Marks::default()
            )
            .unwrap(),
            cut("QTY+1:1'PRI+AAE:22.00'LIN+1'", Marks::default()).unwrap()
        );
    }

    #[test]
    fn a_text_that_stops_midway_is_known() {
        for text in ["QTY+1:1'PRI+AAE", "QTY+1:1'PRI?", "QTY+1:1'?"] {
            assert_eq!(
                cut(text, Marks::default()),
                Err(EdifactError::Truncated),
                "{text}"
            );
        }
    }

    #[test]
    fn the_marks_of_the_first_line_are_the_ones_used() {
        let (marks, rest) = Marks::of("UNA|*.# ~QTY*1|2~").unwrap();
        assert_eq!(
            cut(rest, marks).unwrap()[0].elements,
            [vec!["1".to_owned(), "2".to_owned()]]
        );
        for wrong in ["UNA:+.?", "UNA::.? '", "UNAa+.? '"] {
            assert_eq!(Marks::of(wrong), Err(EdifactError::BadMarks), "{wrong}");
        }
    }

    #[test]
    fn a_segment_has_a_limit_of_parts() {
        for mark in ["+", ":"] {
            let long = format!("IMD+{}'", mark.repeat(500));
            assert_eq!(
                cut(&long, Marks::default()),
                Err(EdifactError::SegmentTooLong(1))
            );
        }
    }
}
