// SPDX-License-Identifier: GPL-3.0-or-later
//! The chart of a report as lengths and places (docs/specs/operations/reports.md, "Report
//! chart"). Its names and values are written by the headings of the table, so they are the same.

use elzevir_app::reports::definition::{Chart, Drawing, Reach, Summary};
use elzevir_app::reports::studio::Cell;
use elzevir_web_templates::{
    ChartJoint, ChartName, ChartPoint, ChartShape, ChartStrip, I18n, ReportRunChart,
};

use super::lines::Heading;

/// Names under the points of a chart at most: more would run into each other.
const NAMES: usize = 6;
/// Letters of one of them at most.
const ROOM: usize = 20;

/// A line of the report as the chart needs it.
struct Drawn {
    name: String,
    value: String,
    /// Absent when nothing was measured.
    size: Option<f64>,
}

/// The chart of the first `lines` of a report of `total`, under the headings of its table.
pub(super) fn drawn(
    t: &I18n,
    summary: &Summary<Reach>,
    chart: Chart,
    headings: &[Heading],
    lines: Vec<Vec<Option<Cell>>>,
    total: u64,
) -> Option<ReportRunChart> {
    let groups = summary.groups.len();
    let measure = headings.get(groups + chart.measure.checked_sub(1)?)?;
    let shown = lines.len();
    let drawn: Vec<_> = lines
        .into_iter()
        .map(|mut line| {
            let value = line.get_mut(groups + chart.measure - 1)?.take();
            let names = (line.into_iter().take(groups).zip(headings))
                .map(|(cell, heading)| written(t, heading, cell))
                .collect::<Vec<_>>();
            Some(Drawn {
                name: names.join(" \u{b7} "),
                size: value.as_ref().and_then(size),
                value: written(t, measure, value),
            })
        })
        .collect::<Option<_>>()?;
    if drawn.is_empty() {
        return None;
    }
    let names: Vec<_> = (headings.iter().take(groups))
        .map(|heading| heading.text.as_str())
        .collect();
    let name = t.get_texts(
        "studio-chart-name",
        &[
            ("measure", &measure.text),
            ("groups", &names.join(" \u{b7} ")),
        ],
    );
    let shape = match chart.draw {
        Drawing::Bars => bars(drawn),
        Drawing::Lines => points(drawn, measure.cell(t, Cell::Integer(0))),
        Drawing::Shares => shares(t, drawn),
    };
    let shown = u64::try_from(shown).unwrap_or(u64::MAX);
    Some(ReportRunChart {
        name,
        note: (shown < total)
            .then(|| t.get_numbers("studio-chart-first", &[("shown", shown), ("total", total)])),
        shape,
    })
}

fn written(t: &I18n, heading: &Heading, cell: Option<Cell>) -> String {
    cell.map_or_else(
        || t.get("studio-run-no-value"),
        |cell| heading.cell(t, cell),
    )
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a length on the screen; the number itself is written from the cell"
)]
const fn size(cell: &Cell) -> Option<f64> {
    match cell {
        Cell::Integer(number) => Some(*number as f64),
        Cell::Real(number) => Some(*number),
        Cell::Text(_) | Cell::Amount(_) => None,
    }
}

/// The least and the greatest of the sizes and zero, from which every bar starts.
fn ends(drawn: &[Drawn]) -> (f64, f64) {
    (drawn.iter().filter_map(|one| one.size)).fold((0.0, 0.0), |(least, greatest), size| {
        (size.min(least), size.max(greatest))
    })
}

/// How far a size is from the least to the greatest, in percent.
fn place(size: f64, (least, greatest): (f64, f64)) -> f64 {
    if greatest > least {
        (size - least) / (greatest - least) * 100.0
    } else {
        0.0
    }
}

fn percent(number: f64) -> String {
    format!("{number:.2}%")
}

fn bars(drawn: Vec<Drawn>) -> ChartShape {
    let ends = ends(&drawn);
    let zero = place(0.0, ends);
    let strips = drawn
        .into_iter()
        .map(|Drawn { name, value, size }| {
            let end = size.map_or(zero, |size| place(size, ends));
            ChartStrip {
                name,
                value,
                start: percent(end.min(zero)),
                length: percent((end - zero).abs()),
            }
        })
        .collect();
    ChartShape::Bars(strips)
}

/// Each percentage against the whole, and what they leave of it.
fn shares(t: &I18n, mut drawn: Vec<Drawn>) -> ChartShape {
    let sizes = || drawn.iter().filter_map(|one| one.size);
    if sizes().any(|size| size < 0.0) {
        return ChartShape::Nothing(t.get("studio-chart-below-zero"));
    }
    if sizes().next().is_none() {
        return ChartShape::Nothing(t.get("studio-chart-no-whole"));
    }
    let rest = 100.0 - sizes().sum::<f64>();
    // Less than what the two decimals of a percentage can say is their rounding.
    if rest >= 0.005 {
        drawn.push(Drawn {
            name: t.get("studio-chart-rest"),
            value: super::lines::decimal(t, rest),
            size: Some(rest),
        });
    }
    let strips = drawn
        .into_iter()
        .map(|Drawn { name, value, size }| ChartStrip {
            name,
            value,
            start: percent(0.0),
            length: percent(size.unwrap_or_default()),
        })
        .collect();
    ChartShape::Shares(strips)
}

fn points(drawn: Vec<Drawn>, zero: String) -> ChartShape {
    let sizes = ends(&drawn);
    let last = drawn.len() - 1;
    let across = |at: usize| {
        let place = |at: usize| u32::try_from(at).map_or(0.0, f64::from);
        // One point alone is in the middle.
        if last == 0 {
            50.0
        } else {
            place(at) / place(last) * 100.0
        }
    };
    let named = |at: usize| {
        let step = last.div_ceil(NAMES - 1).max(1);
        // The last one is always named, and the one it would run into is not.
        at == last || (at.is_multiple_of(step) && last - at >= step)
    };
    let down = |size: f64| 100.0 - place(size, sizes);
    // Zero, and then each end, unless it would be written over it.
    let mut scale = vec![(percent(down(0.0)), zero)];
    for end in [sizes.1, sizes.0] {
        let is = |one: &&Drawn| one.size.is_some_and(|size| size.total_cmp(&end).is_eq());
        if (down(end) - down(0.0)).abs() > 8.0 {
            let value = drawn.iter().find(is).map(|one| one.value.clone());
            scale.extend(value.map(|value| (percent(down(end)), value)));
        }
    }
    let mut points: Vec<ChartPoint> = Vec::new();
    let mut joints = Vec::new();
    let mut names = Vec::new();
    let mut before: Option<(String, String)> = None;
    for (at, Drawn { name, value, size }) in drawn.into_iter().enumerate() {
        let x = percent(across(at));
        if named(at) {
            let anchor = match at {
                _ if last == 0 => "middle",
                0 => "start",
                _ if at == last => "end",
                _ => "middle",
            };
            names.push(ChartName {
                x: x.clone(),
                anchor,
                text: short(&name),
            });
        }
        let place = size.map(|size| (x, percent(down(size))));
        if let Some((x, y)) = place.clone() {
            if let Some(from) = before {
                joints.push(ChartJoint {
                    from,
                    to: (x.clone(), y.clone()),
                });
            }
            points.push(ChartPoint { name, value, x, y });
        }
        before = place;
    }
    ChartShape::Lines {
        points,
        joints,
        names,
        scale,
    }
}

/// A name with room for it under its point, which says the whole of it.
fn short(name: &str) -> String {
    if name.chars().count() <= ROOM {
        return name.to_owned();
    }
    name.chars().take(ROOM - 1).chain(['\u{2026}']).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(sizes: &[Option<f64>]) -> Vec<Drawn> {
        let drawn = |(at, size): (usize, &Option<f64>)| Drawn {
            name: format!("n{at}"),
            value: size.map_or_else(String::new, |size| size.to_string()),
            size: *size,
        };
        sizes.iter().enumerate().map(drawn).collect()
    }

    #[test]
    fn bars_start_from_zero_on_the_side_of_their_sign() {
        let ChartShape::Bars(strips) = bars(line(&[Some(30.0), Some(-10.0), None, Some(0.0)]))
        else {
            panic!("not bars");
        };
        let places: Vec<_> = (strips.iter())
            .map(|strip| (strip.start.as_str(), strip.length.as_str()))
            .collect();
        let none = ("25.00%", "0.00%");
        assert_eq!(
            places,
            [("25.00%", "75.00%"), ("0.00%", "25.00%"), none, none]
        );
        let ChartShape::Bars(zeros) = bars(line(&[Some(0.0), None])) else {
            panic!("not bars");
        };
        assert!(zeros.iter().all(|strip| strip.length == "0.00%"));
    }

    #[test]
    fn nothing_is_joined_across_a_line_with_no_value() {
        let sizes = [Some(5.0), Some(10.0), None, Some(0.0), Some(2.5)];
        let ChartShape::Lines {
            points: drawn,
            joints,
            names,
            scale,
        } = points(line(&sizes), "0".to_owned())
        else {
            panic!("not points");
        };
        let places: Vec<_> = (drawn.iter())
            .map(|point| (point.x.as_str(), point.y.as_str()))
            .collect();
        assert_eq!(
            places,
            [
                ("0.00%", "50.00%"),
                ("25.00%", "0.00%"),
                ("75.00%", "100.00%"),
                ("100.00%", "75.00%")
            ]
        );
        assert_eq!((joints.len(), names.len()), (2, 5));
        let scale: Vec<_> = scale
            .iter()
            .map(|(y, text)| (y.as_str(), text.as_str()))
            .collect();
        assert_eq!(scale, [("100.00%", "0"), ("0.00%", "10")]);
    }

    #[test]
    fn a_long_line_names_a_few_points_and_always_the_last() {
        for count in 1..=200 {
            let ChartShape::Lines { names, .. } =
                points(line(&vec![Some(1.0); count]), String::new())
            else {
                panic!("not points");
            };
            assert!(
                (1..=NAMES).contains(&names.len()),
                "{count}: {}",
                names.len()
            );
            assert_eq!(names.last().unwrap().text, format!("n{}", count - 1));
        }
    }

    #[test]
    fn shares_come_to_the_whole_with_the_rest() {
        let t = I18n::english().unwrap();
        let lengths = |sizes: &[Option<f64>]| match shares(&t, line(sizes)) {
            ChartShape::Shares(strips) => Ok(strips
                .into_iter()
                .map(|one| (one.name, one.length))
                .collect::<Vec<_>>()),
            ChartShape::Nothing(why) => Err(why),
            _ => panic!("not shares"),
        };
        let some = lengths(&[Some(50.0), Some(20.5)]).unwrap();
        assert_eq!(
            some.last().unwrap(),
            &(t.get("studio-chart-rest"), "29.50%".to_owned())
        );
        // Three thirds are the whole, however they are rounded.
        assert_eq!(lengths(&[Some(100.0 / 3.0); 3]).unwrap().len(), 3);
        assert_eq!(
            lengths(&[Some(120.0), Some(-20.0)]),
            Err(t.get("studio-chart-below-zero"))
        );
        assert_eq!(lengths(&[None]), Err(t.get("studio-chart-no-whole")));
    }
}
