// SPDX-License-Identifier: GPL-3.0-or-later
//! The chart of a report as lengths and places (docs/specs/operations/reports.md, "Report
//! chart"). Its names and values are written by the headings of the table, so they are the same.

use elzevir_app::reports::definition::{Chart, Drawing, Reach, Series, Summary};
use elzevir_app::reports::studio::Cell;
use elzevir_web_templates::{
    ChartJoint, ChartLine, ChartName, ChartPoint, ChartShape, ChartStrip, I18n, ReportRunChart,
};

use jiff::civil::{Date, date};

use super::lines::Heading;

/// How much of the chart the name of a point takes, in percent.
const NAMED: f64 = 18.0;
/// Letters of one of them at most.
const ROOM: usize = 20;

/// Series with a shape and a color of their own, so points of more would be taken for others.
const SERIES: usize = 6;

/// The lines of the report as the chart needs them: a mark for each value it draws, by the
/// group it stands over and the series it is of.
#[derive(Default)]
struct Table {
    groups: Vec<Group>,
    /// Their names. Empty for a single one.
    series: Vec<String>,
    marks: Vec<Mark>,
}

struct Group {
    name: String,
    /// Its day or its number, when that is what it is.
    place: Option<f64>,
}

struct Mark {
    group: usize,
    series: usize,
    value: String,
    /// Absent when nothing was measured.
    size: Option<f64>,
}

/// What the chart is of, and how its columns are named.
pub(super) struct Drawn<'a> {
    pub(super) summary: &'a Summary<Reach>,
    pub(super) chart: Chart,
    pub(super) headings: &'a [Heading],
    /// The name of the field across, and of each of its values.
    pub(super) across: Option<(String, Vec<String>)>,
}

/// The chart of the first `lines` of a report of `total`, under the headings of its table.
pub(super) fn drawn(
    t: &I18n,
    of: Drawn<'_>,
    mut lines: Vec<Vec<Option<Cell>>>,
    total: u64,
) -> Option<ReportRunChart> {
    let Drawn {
        summary,
        chart,
        headings,
        across,
    } = of;
    let groups = headings.get(..summary.groups.len())?;
    let measures = summary.measures.len();
    let column = groups.len() + chart.measure.checked_sub(1)?;
    let measure = headings.get(column)?;
    let (grouped, by) = match chart.series {
        Some(Series::Group) => groups.split_last().map(|(by, over)| (over, Some(by)))?,
        _ => (groups, None),
    };
    // Each value across is a series, in the column of its own measure.
    let (field, values) = match (chart.series, across) {
        (Some(Series::Across), Some((field, values))) => (Some(field), values),
        _ => (by.map(|by| by.text.clone()), Vec::new()),
    };
    if !values.is_empty() && chart.draw != Drawing::Lines {
        let most = usize::try_from(chart.draw.most()).unwrap_or(usize::MAX);
        lines.truncate((most / values.len()).max(1));
    }
    let shown = u64::try_from(lines.len()).unwrap_or(u64::MAX);
    let mut table = Table::default();
    for mut line in lines {
        let place = match line.get(..grouped.len())? {
            [Some(one)] => day(one).or_else(|| size(one)),
            _ => None,
        };
        let mut take = |at: usize| line.get_mut(at).and_then(Option::take);
        let names: Vec<_> = (grouped.iter().enumerate())
            .map(|(at, heading)| written(t, heading, take(at)))
            .collect();
        let group = Group {
            name: names.join(" \u{b7} "),
            place,
        };
        let split = by.map(|by| written(t, by, take(grouped.len())));
        let columns: Vec<_> = if values.is_empty() {
            vec![(split, column)]
        } else {
            (values.iter().enumerate())
                .map(|(at, value)| (Some(value.clone()), column + (at + 1) * measures))
                .collect()
        };
        let cells = columns.into_iter().map(|(name, at)| (name, take(at)));
        let cells: Vec<_> = cells
            .map(|(name, cell)| {
                let size = cell.as_ref().and_then(size);
                (name, size, written(t, measure, cell))
            })
            .collect();
        table.add(&group, cells);
    }
    if table.marks.is_empty() {
        return None;
    }
    let texts: Vec<_> = grouped
        .iter()
        .map(|heading| heading.text.as_str())
        .collect();
    let groups = texts.join(" \u{b7} ");
    let mut name = t.get_texts(
        "studio-chart-name",
        &[("measure", &measure.text), ("groups", &groups)],
    );
    if let Some(field) = &field {
        name = t.get_texts("studio-chart-series", &[("chart", &name), ("field", field)]);
    }
    let mut notes = Vec::new();
    if shown < total {
        let numbers = [("shown", shown), ("total", total)];
        notes.push(t.get_numbers("studio-chart-first", &numbers));
    }
    if chart.draw == Drawing::Lines && table.series.len() > SERIES {
        table.series.truncate(SERIES);
        table.marks.retain(|mark| mark.series < SERIES);
        let count = SERIES.to_string();
        let field = field.unwrap_or_default();
        let names = [("count", count.as_str()), ("field", field.as_str())];
        notes.push(t.get_texts("studio-chart-first-series", &names));
    }
    let shape = match chart.draw {
        Drawing::Bars => ChartShape::Bars(bars(table)),
        Drawing::Lines => points(&table, measure.cell(t, Cell::Integer(0))),
        Drawing::Shares => shares(t, table),
    };
    Some(ReportRunChart { name, notes, shape })
}

impl Table {
    /// Adds what a line of the report has, each value with the name of its series.
    fn add(&mut self, group: &Group, cells: Vec<(Option<String>, Option<f64>, String)>) {
        // Without series each line is a group, whatever its name.
        let mut at = None;
        for (name, size, value) in cells {
            let series = name.as_ref().map_or(0, |name| self.series_of(name));
            let place = at.unwrap_or_else(|| {
                let known = name.is_some().then(|| self.known(group, series)).flatten();
                known.unwrap_or_else(|| {
                    self.groups.push(Group {
                        name: group.name.clone(),
                        place: group.place,
                    });
                    self.groups.len() - 1
                })
            });
            at = Some(place);
            self.marks.push(Mark {
                group: place,
                series,
                value,
                size,
            });
        }
    }

    /// The group of this name with nothing of the series yet. Two values the library named
    /// alike are two lines of the table, and stay two here.
    fn known(&self, group: &Group, series: usize) -> Option<usize> {
        (self.groups.iter().enumerate())
            .filter(|(_, one)| one.name == group.name)
            .map(|(at, _)| at)
            .find(|at| {
                let taken = |mark: &Mark| (mark.group, mark.series) == (*at, series);
                !self.marks.iter().any(taken)
            })
    }

    fn series_of(&mut self, name: &str) -> usize {
        let known = self.series.iter().position(|one| one == name);
        known.unwrap_or_else(|| {
            self.series.push(name.to_owned());
            self.series.len() - 1
        })
    }

    /// The least and the greatest of the sizes and zero, from which every bar starts.
    fn ends(&self) -> (f64, f64) {
        (self.sizes()).fold((0.0, 0.0), |(least, greatest), size| {
            (size.min(least), size.max(greatest))
        })
    }

    fn sizes(&self) -> impl Iterator<Item = f64> {
        self.marks.iter().filter_map(|mark| mark.size)
    }

    /// The number of a series for its color and its shape: none for a single one, or for more
    /// than there are.
    fn number(&self, series: usize) -> usize {
        if self.series.is_empty() || self.series.len() > SERIES {
            0
        } else {
            series + 1
        }
    }

    /// The marks of each group one after the other, with their names and their lengths.
    fn strips(mut self, along: impl Fn(Option<f64>) -> (f64, f64)) -> Vec<ChartStrip> {
        // The marks of one group keep the order of the series.
        self.marks.sort_by_key(|mark| (mark.group, mark.series));
        let mut last = None;
        let strip = |mark: &Mark| {
            let (start, length) = along(mark.size);
            let group = (self.groups.get(mark.group)).map_or("", |group| group.name.as_str());
            let series = self.series.get(mark.series);
            let first = last.replace(mark.group) != Some(mark.group);
            ChartStrip {
                heading: (series.is_some() && first).then(|| group.to_owned()),
                name: series.map_or(group, String::as_str).to_owned(),
                mark: self.number(mark.series),
                value: mark.value.clone(),
                start: percent(start),
                length: percent(length),
            }
        };
        self.marks.iter().map(strip).collect()
    }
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

/// How many days a day is from the first of 1970.
fn day(cell: &Cell) -> Option<f64> {
    let Cell::Text(day) = cell else { return None };
    let day: Date = day.parse().ok()?;
    Some(f64::from((day - date(1970, 1, 1)).get_days()))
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

fn bars(table: Table) -> Vec<ChartStrip> {
    let ends = table.ends();
    let zero = place(0.0, ends);
    table.strips(|size| {
        let end = size.map_or(zero, |size| place(size, ends));
        (end.min(zero), (end - zero).abs())
    })
}

/// Each percentage against the whole, and what they leave of it.
fn shares(t: &I18n, table: Table) -> ChartShape {
    if table.sizes().any(|size| size < 0.0) {
        return ChartShape::Nothing(t.get("studio-chart-below-zero"));
    }
    if table.sizes().next().is_none() {
        return ChartShape::Nothing(t.get("studio-chart-no-whole"));
    }
    let rest = 100.0 - table.sizes().sum::<f64>();
    let series = !table.series.is_empty();
    let mut strips = table.strips(|size| (0.0, size.unwrap_or_default()));
    // Less than what the two decimals of a percentage can say is their rounding.
    if rest >= 0.005 {
        let name = t.get("studio-chart-rest");
        // It is of no group and of no series.
        let (heading, name) = if series {
            (Some(name), String::new())
        } else {
            (None, name)
        };
        strips.push(ChartStrip {
            heading,
            name,
            mark: 0,
            value: super::lines::decimal(t, rest),
            start: percent(0.0),
            length: percent(rest),
        });
    }
    ChartShape::Shares(strips)
}

fn points(table: &Table, zero: String) -> ChartShape {
    let ends = table.ends();
    let places = places(&table.groups);
    let down = |size: f64| 100.0 - place(size, ends);
    // Zero, and then each end, unless it would be written over it.
    let mut scale = vec![(percent(down(0.0)), zero)];
    for end in [ends.1, ends.0] {
        let is = |mark: &&Mark| mark.size.is_some_and(|size| size.total_cmp(&end).is_eq());
        if (down(end) - down(0.0)).abs() > 8.0 {
            let value = table.marks.iter().find(is).map(|mark| mark.value.clone());
            scale.extend(value.map(|value| (percent(down(end)), value)));
        }
    }
    let last = places.len().saturating_sub(1);
    let names = (named(&places).into_iter())
        .filter_map(|at| {
            let anchor = match at {
                _ if last == 0 => "middle",
                0 => "start",
                _ if at == last => "end",
                _ => "middle",
            };
            Some(ChartName {
                x: percent(*places.get(at)?),
                anchor,
                text: short(&table.groups.get(at)?.name),
            })
        })
        .collect();
    let series = (0..table.series.len().max(1))
        .map(|series| line(table, series, &places, down))
        .collect();
    ChartShape::Lines {
        series,
        names,
        scale,
    }
}

/// The points of one series over each group, and what joins those that follow each other.
fn line(table: &Table, series: usize, places: &[f64], down: impl Fn(f64) -> f64) -> ChartLine {
    let name = table.series.get(series).cloned().unwrap_or_default();
    let mut points = Vec::new();
    let mut joints = Vec::new();
    let mut before: Option<(usize, (String, String))> = None;
    let mut marks: Vec<_> = (table.marks.iter())
        .filter(|mark| mark.series == series)
        .collect();
    marks.sort_by_key(|mark| mark.group);
    for mark in marks {
        let (Some(size), Some(&across), Some(group)) = (
            mark.size,
            places.get(mark.group),
            table.groups.get(mark.group),
        ) else {
            continue;
        };
        let to = (percent(across), percent(down(size)));
        if let Some((_, from)) = before.filter(|(at, _)| at + 1 == mark.group) {
            joints.push(ChartJoint {
                from,
                to: to.clone(),
            });
        }
        points.push(ChartPoint {
            name: if name.is_empty() {
                group.name.clone()
            } else {
                format!("{} \u{b7} {name}", group.name)
            },
            value: mark.value.clone(),
            x: to.0.clone(),
            y: to.1.clone(),
        });
        before = Some((mark.group, to));
    }
    ChartLine {
        mark: table.number(series),
        name,
        points,
        joints,
    }
}

/// Where each group goes, from one side to the other: as far apart as their days or numbers are
/// when they follow them, and otherwise at equal distances.
fn places(groups: &[Group]) -> Vec<f64> {
    let equal = || {
        (0..groups.len())
            .map(|at| u32::try_from(at).map_or(0.0, f64::from))
            .collect()
    };
    let given: Option<Vec<f64>> = groups.iter().map(|one| one.place).collect();
    let follow = |given: &Vec<f64>| {
        given.is_sorted_by(|one, next| one < next) || given.is_sorted_by(|one, next| one > next)
    };
    let places: Vec<f64> = given.filter(follow).unwrap_or_else(equal);
    match (places.first(), places.last()) {
        (Some(&first), Some(&last)) if places.len() > 1 => (places.iter())
            .map(|place| (place - first) / (last - first) * 100.0)
            .collect(),
        // One point alone is in the middle.
        _ => vec![50.0; places.len()],
    }
}

/// Which points have their names under them: the last one, and before it those with room.
fn named(places: &[f64]) -> Vec<usize> {
    let end = places.last().copied().unwrap_or_default();
    let mut named = Vec::new();
    let mut free = 0.0;
    for (at, &place) in places.iter().enumerate() {
        if at + 1 == places.len() || (place >= free && end - place >= NAMED) {
            named.push(at);
            free = place + NAMED;
        }
    }
    named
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

    fn one(sizes: &[Option<f64>]) -> Table {
        let mut table = Table::default();
        for (at, size) in sizes.iter().enumerate() {
            let group = Group {
                name: format!("n{at}"),
                place: None,
            };
            let value = size.map_or_else(String::new, |size| size.to_string());
            table.add(&group, vec![(None, *size, value)]);
        }
        table
    }

    #[test]
    fn bars_start_from_zero_on_the_side_of_their_sign() {
        let strips = bars(one(&[Some(30.0), Some(-10.0), None, Some(0.0)]));
        let places: Vec<_> = (strips.iter())
            .map(|strip| (strip.start.as_str(), strip.length.as_str()))
            .collect();
        let none = ("25.00%", "0.00%");
        assert_eq!(
            places,
            [("25.00%", "75.00%"), ("0.00%", "25.00%"), none, none]
        );
        let zeros = bars(one(&[Some(0.0), None]));
        assert!(zeros.iter().all(|strip| strip.length == "0.00%"));
    }

    #[test]
    fn nothing_is_joined_across_a_line_with_no_value() {
        let sizes = [Some(5.0), Some(10.0), None, Some(0.0), Some(2.5)];
        let ChartShape::Lines {
            series,
            names,
            scale,
        } = points(&one(&sizes), "0".to_owned())
        else {
            panic!("not points");
        };
        let [line] = series.as_slice() else {
            panic!("not one series");
        };
        let places: Vec<_> = (line.points.iter())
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
        assert_eq!((line.joints.len(), names.len()), (2, 5));
        let scale: Vec<_> = scale
            .iter()
            .map(|(y, text)| (y.as_str(), text.as_str()))
            .collect();
        assert_eq!(scale, [("100.00%", "0"), ("0.00%", "10")]);
    }

    #[test]
    fn a_series_keeps_its_place_its_number_and_its_gaps() {
        let mut table = Table::default();
        // In the order of a table sorted by its measure.
        for (group, series, size) in [
            ("March", "East", 9.0),
            ("January", "West", 8.0),
            ("January", "East", 7.0),
            ("May", "East", 6.0),
            ("May", "West", 5.0),
            ("May", "West", 4.0),
        ] {
            let group = Group {
                name: group.to_owned(),
                place: None,
            };
            table.add(
                &group,
                vec![(Some(series.to_owned()), Some(size), size.to_string())],
            );
        }
        let ChartShape::Lines { series, .. } = points(&table, "0".to_owned()) else {
            panic!("not points");
        };
        let seen: Vec<_> = (series.iter())
            .map(|line| {
                (
                    line.name.as_str(),
                    line.mark,
                    line.points.len(),
                    line.joints.len(),
                )
            })
            .collect();
        // West has nothing over March, and the two of its lines that read the same are two.
        assert_eq!(seen, [("East", 1, 3, 2), ("West", 2, 3, 2)]);

        let strips = bars(table);
        let seen: Vec<_> = (strips.iter())
            .map(|strip| {
                (
                    strip.heading.as_deref(),
                    strip.name.as_str(),
                    strip.value.as_str(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                (Some("March"), "East", "9"),
                (Some("January"), "East", "7"),
                (None, "West", "8"),
                (Some("May"), "East", "6"),
                (None, "West", "5"),
                (Some("May"), "West", "4"),
            ]
        );
    }

    #[test]
    fn a_long_line_names_a_few_points_and_always_the_last() {
        for count in 1..=200_usize {
            let ChartShape::Lines { names, .. } =
                points(&one(&vec![Some(1.0); count]), String::new())
            else {
                panic!("not points");
            };
            assert!((1..=6).contains(&names.len()), "{count}: {}", names.len());
            assert_eq!(names.last().unwrap().text, format!("n{}", count - 1));
        }
    }

    #[test]
    fn shares_come_to_the_whole_with_the_rest() {
        let t = I18n::english().unwrap();
        let lengths = |sizes: &[Option<f64>]| match shares(&t, one(sizes)) {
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

    #[test]
    fn days_are_as_far_apart_as_in_the_calendar_whichever_comes_first() {
        let placed = |days: &[&str]| {
            let mut drawn = one(&vec![Some(1.0); days.len()]).groups;
            for (one, day) in drawn.iter_mut().zip(days) {
                one.place = super::day(&Cell::Text((*day).to_owned()));
            }
            places(&drawn)
        };
        let near = |places: Vec<f64>, wanted: &[f64]| {
            assert_eq!(places.len(), wanted.len());
            for (place, wanted) in places.iter().zip(wanted) {
                assert!((place - wanted).abs() < 0.01, "{places:?}");
            }
        };
        near(
            placed(&["2026-01-01", "2026-01-11", "2026-01-31"]),
            &[0.0, 33.33, 100.0],
        );
        near(
            placed(&["2026-01-31", "2026-01-11", "2026-01-01"]),
            &[0.0, 66.67, 100.0],
        );
        // Sorted by something else, or with one that is not a day, they are only one after the other.
        near(
            placed(&["2026-01-11", "2026-01-31", "2026-01-01"]),
            &[0.0, 50.0, 100.0],
        );
        near(
            placed(&["2026-01-01", "2026-01-11", "unknown"]),
            &[0.0, 50.0, 100.0],
        );
        near(placed(&["2026-01-01"]), &[50.0]);
    }
}
