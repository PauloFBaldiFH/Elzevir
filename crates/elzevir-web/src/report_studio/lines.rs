// SPDX-License-Identifier: GPL-3.0-or-later
//! The lines of a report as a person reads them (docs/specs/operations/reports.md, "Report
//! questions", item 9). The query already names the coded values of the library; what is left
//! is the names of the product, amounts, and days.

use elzevir_app::accounts::LineKind;
use elzevir_app::holds::{HoldChannel, HoldStanding};
use elzevir_app::loans::{MovementKind, RenewalChannel};
use elzevir_app::material::{CarrierKind, ContentKind};
use elzevir_app::notice_center::NoticeState;
use elzevir_app::reports::definition::{
    Checked, Column, ListColumn, Measure, Measurement, Reach, ReachMany, Read, Show, Shown, Summary,
};
use elzevir_app::reports::file::FileCell;
use elzevir_app::reports::model::{DayPart, Field, FixedList, Kind, Relation};
use elzevir_app::reports::run::{Heads, ReportPage};
use elzevir_app::reports::studio::Cell;
use elzevir_app::transfers::TransferWhy;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::acquisitions::totals::Balance;
use elzevir_domain::article_copies::{COPY_STATES, CopyFormat};
use elzevir_domain::catalog::{AgentKind, IdentifierKind, Money, SubjectKind, WorkRelationKind};
use elzevir_domain::interlibrary::{Direction, RequestKind, RequestState};
use elzevir_domain::notice::Transport;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::serial::receiving::IssueState;
use elzevir_domain::suggestion::SuggestionStatus;
use elzevir_web_templates::{
    CsvOptions, I18n, ReportCell, ReportHeading, ReportRunChart, ReportRunLines,
};
use jiff::civil::{Date, DateTime};

use crate::circulation::money;
use crate::icons::{carrier_badge, content_badge};
use crate::record_fields::{agent_key, identifier_key, relation_key, subject_key};

/// Every one of `kinds`, with the number and the name a report has for it.
fn all<T: Copy>(kinds: &[T], code: fn(T) -> u8, name: impl Fn(T) -> String) -> Vec<(i64, String)> {
    kinds
        .iter()
        .map(|&kind| (code(kind).into(), name(kind)))
        .collect()
}

/// Every value of a list of the product with its name.
pub(super) fn fixed(t: &I18n, list: FixedList) -> Vec<(i64, String)> {
    match list {
        FixedList::AgentKind => all(AgentKind::ALL, AgentKind::code, |kind| {
            t.get(agent_key(kind))
        }),
        FixedList::SubjectKind => all(SubjectKind::ALL, SubjectKind::code, |kind| {
            t.get(subject_key(kind))
        }),
        FixedList::IdentifierKind => all(IdentifierKind::ALL, IdentifierKind::code, |kind| {
            t.get(identifier_key(kind))
        }),
        FixedList::WorkRelationKind => all(WorkRelationKind::ALL, WorkRelationKind::code, |kind| {
            t.get(relation_key(kind))
        }),
        // Terms of the ontology, the same in every language.
        FixedList::IdentifierClass => all(IdentifierKind::ALL, IdentifierKind::code, |kind| {
            kind.bibframe_class().to_owned()
        }),
        FixedList::WorkRelationProperty => {
            all(WorkRelationKind::ALL, WorkRelationKind::code, |kind| {
                kind.bibframe_property().to_owned()
            })
        }
        FixedList::ContentKind => all(ContentKind::all(), ContentKind::code, |kind| {
            t.get(content_badge(kind).label_key)
        }),
        FixedList::CarrierKind => all(CarrierKind::all(), CarrierKind::code, |kind| {
            t.get(carrier_badge(kind).label_key)
        }),
        FixedList::MovementKind => all(MovementKind::ALL, MovementKind::code, |kind| {
            t.get(movement_key(kind))
        }),
        FixedList::RenewalChannel => all(RenewalChannel::ALL, RenewalChannel::code, |channel| {
            t.get(renewed_by_key(channel))
        }),
        FixedList::HoldStanding => all(HoldStanding::ALL, HoldStanding::code, |standing| {
            t.get(standing_key(standing))
        }),
        FixedList::AccountLineKind => (LineKind::all())
            .map(|kind| {
                let name = t.get(&crate::patron_account::label_key(kind));
                (kind.number().into(), name)
            })
            .collect(),
        FixedList::TransferWhy => all(TransferWhy::ALL, TransferWhy::code, |why| {
            t.get(crate::transfers::why_key(why))
        }),
        FixedList::NoticeKind => (NoticeTextKind::ALL.into_iter())
            .filter(|kind| !kind.to_another())
            .map(|kind| {
                let name = crate::notice_center::kind_name(t, kind);
                (kind.code().into(), name)
            })
            .collect(),
        FixedList::NoticeChannel => all(Transport::ALL, Transport::code, |channel| {
            crate::notice_center::channel_name(t, channel)
        }),
        FixedList::NoticeState => all(&NoticeState::STORED, NoticeState::code, |state| {
            t.get(notice_state_key(state))
        }),
        FixedList::IssueState => all(&IssueState::ALL, IssueState::code, |state| {
            t.get(&format!("issue-state-{}", state.as_str()))
        }),
        FixedList::LineStatus => all(&LineStatus::ALL, LineStatus::code, |status| {
            crate::order_line_pages::status_text(t, status)
        }),
        FixedList::SuggestionStatus => {
            all(&SuggestionStatus::ALL, SuggestionStatus::code, |status| {
                t.get(&format!("suggestion-status-{}", status.as_str()))
            })
        }
        FixedList::RequestDirection => all(&Direction::ALL, Direction::code, |direction| {
            t.get(&format!("studio-ill-direction-{}", direction.as_str()))
        }),
        FixedList::RequestKind => all(&RequestKind::ALL, RequestKind::code, |kind| {
            t.get(&format!("ill-kind-{}", kind.as_str()))
        }),
        FixedList::RequestState => all(&RequestState::ALL, RequestState::code, |state| {
            t.get(&format!("studio-ill-state-{}", state.term()))
        }),
        FixedList::CopyState => all(&COPY_STATES, RequestState::code, |state| {
            t.get(crate::copies::state_key(state))
        }),
        FixedList::CopyFormat => all(&CopyFormat::ALL, CopyFormat::code, |format| {
            t.get(crate::copies::format_key(format))
        }),
        FixedList::HoldChannel => all(HoldChannel::ALL, HoldChannel::code, |channel| {
            t.get(channel_key(channel))
        }),
        FixedList::Weekday => (0..7)
            .map(|day| (day, t.get(&format!("calendar-weekday-{day}"))))
            .collect(),
        FixedList::MainClass => (0..10)
            .map(|hundred| (hundred * 100, format!("{hundred}00\u{2013}{hundred}99")))
            .collect(),
        FixedList::MonthOfYear => (1..13)
            .map(|month| (month, t.get(&format!("calendar-month-{month}"))))
            .collect(),
    }
}

const fn notice_state_key(state: NoticeState) -> &'static str {
    match state {
        NoticeState::ToSend => "notice-center-is-to-send",
        NoticeState::ToPrint => "notice-center-is-to-print",
        NoticeState::Sent => "notice-center-is-sent",
        NoticeState::Failed => "notice-center-is-failed",
        NoticeState::Settled => "notice-center-is-settled",
    }
}

const fn movement_key(kind: MovementKind) -> &'static str {
    match kind {
        MovementKind::Checkout => "studio-movement-checkout",
        MovementKind::Return => "studio-movement-return",
        MovementKind::Renewal => "studio-movement-renewal",
        MovementKind::InHouseUse => "studio-movement-in-house",
    }
}

const fn standing_key(standing: HoldStanding) -> &'static str {
    match standing {
        HoldStanding::Queued => "studio-hold-queued",
        HoldStanding::Suspended => "studio-hold-suspended",
        HoldStanding::InTransit => "studio-hold-in-transit",
        HoldStanding::Waiting => "studio-hold-waiting",
        HoldStanding::Filled => "hold-history-filled",
        HoldStanding::Cancelled => "hold-history-cancelled",
    }
}

const fn channel_key(channel: HoldChannel) -> &'static str {
    match channel {
        HoldChannel::Staff => "studio-hold-by-staff",
        HoldChannel::Patron => "studio-hold-by-patron",
        HoldChannel::RoutingList => "studio-hold-by-routing-list",
        HoldChannel::Imported => "studio-hold-imported",
        HoldChannel::Suggestion => "studio-hold-by-suggestion",
    }
}

const fn renewed_by_key(channel: RenewalChannel) -> &'static str {
    match channel {
        RenewalChannel::Staff => "studio-renewed-by-staff",
        RenewalChannel::Patron => "studio-renewed-by-patron",
        RenewalChannel::SelfCheck => "studio-renewed-by-self-check",
        RenewalChannel::Automatic => "studio-renewed-by-automatic",
        RenewalChannel::Imported => "studio-renewed-imported",
    }
}

/// Yes and no with the numbers that stand for them.
pub(super) fn yes_or_no(t: &I18n) -> Vec<(i64, String)> {
    vec![(1, t.get("choice-yes")), (0, t.get("choice-no"))]
}

/// The text for what is read of a day.
pub(super) const fn part(part: DayPart) -> &'static str {
    match part {
        DayPart::Year => "studio-part-year",
        DayPart::Month => "studio-part-month",
        DayPart::Week => "studio-part-week",
        DayPart::MonthOfYear => "studio-part-month-of-year",
        DayPart::DayOfMonth => "studio-part-day-of-month",
        DayPart::Weekday => "studio-part-weekday",
    }
}

/// The name of a field, after the relation that leads to it: an Item has two branches. Of a
/// day, what is read of it follows.
pub(super) fn heading(
    t: &I18n,
    through: Option<&Relation>,
    field: &Field,
    part: Option<DayPart>,
) -> String {
    let mut name = t.get(field.label);
    if let Some(part) = part {
        name = t.get_with(self::part(part), "field", &name);
    }
    match through {
        Some(relation) => format!("{} · {name}", t.get(relation.label)),
        None => name,
    }
}

/// The name of a field, with each one read instead of it.
fn named(t: &I18n, field: &Reach) -> String {
    field
        .each()
        .map(|field| heading(t, field.steps.last().copied(), field.field, field.part))
        .reduce(|first, second| {
            t.get_texts("studio-field-or", &[("first", &first), ("second", &second)])
        })
        .unwrap_or_default()
}

/// What a column holds, which decides how its cells are written.
enum Holds {
    AsIs,
    Money,
    Price,
    /// A number with two decimals: a mean or a percentage.
    Mean,
    Day,
    /// A month, as its first day.
    Month,
    Moment,
    YesNo,
    Named(Vec<(i64, String)>),
}

/// A column: its words, and how its cells are written.
pub(super) struct Heading {
    pub(super) text: String,
    holds: Holds,
}

/// Lines of one page: the ones to pick from, and the one nobody picked.
const SIZES: [u64; 4] = [20, 50, 100, 200];
const SIZE: u64 = 50;

/// Which lines of a report are asked for: a page, its size, and a column to sort by.
#[derive(Clone, Copy)]
pub(super) struct View {
    page: u64,
    size: u64,
    /// The column, from 0, and whether the largest comes first.
    sort: Option<(usize, bool)>,
}

impl View {
    /// As the form sends it. A value it does not offer stands for the one it starts with.
    /// The heading pressed is `sort`, and the order the lines had, which every button sends,
    /// is `sorted`: a browser sends both, so one name for the two would lose the first.
    pub(super) fn read<'a>(field: impl Fn(&'static str) -> Option<&'a str>) -> Self {
        let number = |name| field(name).and_then(|text| text.parse::<u64>().ok());
        let pressed = field("sort").filter(|sort| !sort.is_empty());
        let sort = pressed.or_else(|| field("sorted")).and_then(|sort| {
            let column = sort.strip_prefix('-');
            let place: usize = column.unwrap_or(sort).parse().ok()?;
            Some((place.checked_sub(1)?, column.is_some()))
        });
        Self {
            page: number("page").unwrap_or(1).max(1),
            size: number("size")
                .filter(|size| SIZES.contains(size))
                .unwrap_or(SIZE),
            sort,
        }
    }

    /// The report in the order asked for, or in its own.
    pub(super) fn sorted(&mut self, report: &Checked) -> Option<Checked> {
        let sorted = (self.sort).and_then(|(column, descending)| report.sorted(column, descending));
        if sorted.is_none() {
            self.sort = None;
        }
        sorted
    }

    /// Drops the order asked for, of a report that takes none.
    pub(super) const fn unsorted(&mut self) -> Option<Checked> {
        self.sort = None;
        None
    }

    /// Lines before the page, and lines of the page.
    pub(super) const fn window(self) -> (u64, u64) {
        ((self.page - 1).saturating_mul(self.size), self.size)
    }

    /// The last page, when this one is past the end of a report that has lines.
    pub(super) fn within(self, total: u64) -> Option<Self> {
        let pages = total.div_ceil(self.size);
        (pages > 0 && self.page > pages).then_some(Self {
            page: pages,
            ..self
        })
    }

    fn heading(self, column: usize, text: String, sorts: bool) -> ReportHeading {
        let sorted = (self.sort).filter(|(sorted, _)| *sorted == column);
        let place = column + 1;
        ReportHeading {
            text,
            sorts: sorts.then(|| match sorted {
                Some((_, false)) => format!("-{place}"),
                _ => place.to_string(),
            }),
            sorted: sorted.map(|(_, descending)| {
                if descending {
                    "descending"
                } else {
                    "ascending"
                }
            }),
        }
    }
}

/// The name of the field across, and of each of its values.
pub(super) type Across = (String, Vec<String>);

/// What the values across a report are called.
pub(super) fn values_across(t: &I18n, report: &Checked, heads: &Heads) -> Option<Across> {
    match &report.definition().show {
        Show::Summary(summary) => across(t, summary, heads),
        Show::Rows(_) => None,
    }
}

fn across(t: &I18n, summary: &Summary<Reach>, heads: &Heads) -> Option<Across> {
    let field = summary.across.as_ref()?;
    let holds = holds(t, field);
    let named = |head: &Option<Cell>| match head {
        Some(cell) => holds.write(t, cell.clone()),
        None => t.get("studio-run-no-value"),
    };
    Some((self::named(t, field), heads.iter().map(named).collect()))
}

/// Every column of a report, in order, with these values across.
pub(super) fn headings(t: &I18n, report: &Checked, heads: &Heads) -> Vec<Heading> {
    headings_of(t, &report.definition().show, heads)
}

/// What a report shows, by the names of the model only: a heading its author worded may say
/// anything.
pub(super) fn fields(t: &I18n, report: &Checked) -> Vec<String> {
    let mut show = report.definition().show.clone();
    let mut across = None;
    match &mut show {
        Show::Rows(rows) => {
            for column in &mut rows.columns {
                match column {
                    Shown::Field(column) => column.title = None,
                    Shown::List(column) => column.title = None,
                }
            }
        }
        Show::Summary(summary) => {
            summary.groups.iter_mut().for_each(|one| one.title = None);
            summary.measures.iter_mut().for_each(|one| one.title = None);
            across = summary.across.take().map(|field| named(t, &field));
        }
    }
    let headings = headings_of(t, &show, &Heads::default()).into_iter();
    headings.map(|one| one.text).chain(across).collect()
}

fn headings_of(t: &I18n, show: &Show<Reach, ReachMany>, heads: &Heads) -> Vec<Heading> {
    match show {
        Show::Rows(rows) => (rows.columns.iter())
            .map(|column| match column {
                Shown::Field(column) => field(t, column),
                Shown::List(column) => list(t, column),
            })
            .collect(),
        Show::Summary(summary) => {
            let measures = || summary.measures.iter().map(|of| measure(t, of));
            let mut headings: Vec<_> = (summary.groups.iter().map(|group| field(t, group)))
                .chain(measures())
                .collect();
            let Some((_, values)) = across(t, summary, heads) else {
                return headings;
            };
            for value in values {
                headings.extend(measures().map(|Heading { text, holds }| Heading {
                    // One measure needs no name over each value.
                    text: if summary.measures.len() == 1 {
                        value.clone()
                    } else {
                        format!("{value} · {text}")
                    },
                    holds,
                }));
            }
            headings
        }
    }
}

/// Columns with the names a statement gives them, and their cells as it answers them.
pub(super) fn as_written(heads: Heads) -> Vec<Heading> {
    (heads.into_iter())
        .map(|head| Heading {
            text: head.map_or_else(String::new, |name| name.to_string()),
            holds: Holds::AsIs,
        })
        .collect()
}

/// How many columns a person can sort by: those over the whole line.
pub(super) fn sortable(report: &Checked) -> usize {
    match &report.definition().show {
        _ if !report.sorts() => 0,
        Show::Rows(rows) => rows.columns.len(),
        Show::Summary(summary) => summary.groups.len() + summary.measures.len(),
    }
}

/// The chart its author asked for, over the first lines of the report.
pub(super) fn chart(
    t: &I18n,
    report: &Checked,
    headings: &[Heading],
    across: Option<Across>,
    page: &mut ReportPage,
) -> Option<ReportRunChart> {
    let Show::Summary(summary) = &report.definition().show else {
        return None;
    };
    let drawn = std::mem::take(&mut page.drawn);
    let of = super::chart::Drawn {
        summary,
        chart: summary.chart?,
        headings,
        across,
    };
    super::chart::drawn(t, of, drawn, page.total)
}

/// A page with its headings, of which the first ones can be sorted by.
pub(super) fn shown(
    t: &I18n,
    (headings, sortable): (Vec<Heading>, usize),
    view: View,
    page: ReportPage,
    answers: Vec<(String, String)>,
    file: Option<CsvOptions>,
) -> ReportRunLines {
    let pages = page.total.div_ceil(view.size).max(1);
    let count = match page.total {
        0 => t.get("studio-run-none"),
        total => t.get_numbers(
            "studio-run-lines",
            &[("total", total), ("page", view.page), ("pages", pages)],
        ),
    };
    let written = |line: Vec<Option<Cell>>| -> Vec<ReportCell> {
        line.into_iter()
            .zip(&headings)
            .map(|(cell, heading)| cell.map_or_else(String::new, |cell| heading.cell(t, cell)))
            .map(|text| ReportCell { text, opens: None })
            .collect()
    };
    let lines = page.lines.into_iter().map(written).collect();
    let mut totals = page.totals.map_or_else(Vec::new, written);
    if let Some(empty) = totals.iter_mut().find(|cell| cell.text.is_empty()) {
        empty.text = t.get("studio-run-totals");
    }
    ReportRunLines {
        count,
        chart: None,
        opens: None,
        apart: None,
        carried: Vec::new(),
        branches: page.branches.map(|names| branches(t, &names)),
        lines,
        totals,
        headings: headings
            .into_iter()
            .enumerate()
            .map(|(column, heading)| view.heading(column, heading.text, column < sortable))
            .collect(),
        answers,
        sort: view.sort.map_or_else(String::new, |(column, descending)| {
            format!("{}{}", if descending { "-" } else { "" }, column + 1)
        }),
        page: view.page,
        pages,
        sizes: SIZES.map(|size| (size, size == view.size)).to_vec(),
        file,
        keep: None,
        sends: Vec::new(),
        sends_note: None,
    }
}

/// Which branches the lines are of, and why: other branches have loans that are not here.
fn branches(t: &I18n, names: &[String]) -> String {
    if names.is_empty() {
        t.get("studio-run-no-branches")
    } else {
        t.get_with("studio-run-branches", "branches", &names.join(", "))
    }
}

fn field(t: &I18n, column: &Column<Reach>) -> Heading {
    let Column { field, title } = column;
    Heading {
        text: (title.clone()).unwrap_or_else(|| named(t, field)),
        holds: holds(t, field),
    }
}

fn holds(t: &I18n, field: &Reach) -> Holds {
    match field.kind() {
        // The query wrote the name of a coded value.
        Kind::Identifier | Kind::Number | Kind::Text | Kind::CallNumber | Kind::Coded(_) => {
            Holds::AsIs
        }
        Kind::Money => Holds::Money,
        Kind::Price => Holds::Price,
        Kind::Date if field.part == Some(DayPart::Month) => Holds::Month,
        Kind::Date => Holds::Day,
        Kind::Moment => Holds::Moment,
        Kind::YesNo => Holds::YesNo,
        Kind::Fixed(list) => Holds::Named(fixed(t, list)),
    }
}

/// A column over a list: its name comes first, because a Work has several.
fn list(t: &I18n, column: &ListColumn<Reach, ReachMany>) -> Heading {
    let ListColumn { list, read, title } = column;
    let list = t.get(list.of.many.label);
    let Heading { text, holds } = match read {
        Read::Joined(field) => Heading {
            text: format!("{list} · {}", named(t, field)),
            holds: Holds::AsIs,
        },
        // How many rows it has needs no field to say it.
        Read::Measure(of @ Measurement::Count(field))
            if field.kind() == Kind::Identifier && field.steps.is_empty() =>
        {
            measured(t, of, &list)
        }
        Read::Measure(of) => measured(t, of, &format!("{list} · {}", named(t, of.field()))),
    };
    Heading {
        text: title.clone().unwrap_or(text),
        holds,
    }
}

fn measure(t: &I18n, measure: &Measure<Reach>) -> Heading {
    let Measure { of, share, title } = measure;
    let Heading { text, holds } = measured(t, of, &named(t, of.field()));
    let (text, holds) = if *share {
        let text = t.get_with("studio-measure-share", "measure", &text);
        (text, Holds::Mean)
    } else {
        (text, holds)
    };
    Heading {
        text: title.clone().unwrap_or(text),
        holds,
    }
}

/// A measurement of what `name` says.
fn measured(t: &I18n, of: &Measurement<Reach>, name: &str) -> Heading {
    let field = of.field();
    let holds = match of {
        Measurement::Count(_) | Measurement::Distinct(_) => Holds::AsIs,
        Measurement::Average(_) if !matches!(field.kind(), Kind::Money | Kind::Price) => {
            Holds::Mean
        }
        Measurement::Sum(_)
        | Measurement::Average(_)
        | Measurement::Least(_)
        | Measurement::Greatest(_) => holds(t, field),
    };
    Heading {
        text: measuring(t, of, name),
        holds,
    }
}

/// The words of a measurement of what `name` says.
pub(super) fn measuring<F>(t: &I18n, of: &Measurement<F>, name: &str) -> String {
    let key = match of {
        Measurement::Count(_) => "studio-measure-count",
        Measurement::Distinct(_) => "studio-measure-distinct",
        Measurement::Sum(_) => "studio-measure-sum",
        Measurement::Average(_) => "studio-measure-mean",
        Measurement::Least(_) => "studio-measure-least",
        Measurement::Greatest(_) => "studio-measure-greatest",
    };
    t.get_with(key, "field", name)
}

/// An amount in millionths, or the mean of some.
fn balance(cell: &Cell) -> Option<Balance> {
    match cell {
        Cell::Integer(millionths) => Some(Balance::from_millionths((*millionths).into())),
        Cell::Real(mean) => format!("{mean:.0}")
            .parse()
            .ok()
            .map(Balance::from_millionths),
        Cell::Amount(amount) => Some(*amount),
        Cell::Text(_) => None,
    }
}

pub(super) fn decimal(t: &I18n, number: f64) -> String {
    format!("{number:.2}").replace('.', &t.decimal_separator().to_string())
}

impl Heading {
    /// A cell of this column on the page.
    pub(super) fn cell(&self, t: &I18n, cell: Cell) -> String {
        self.holds.write(t, cell)
    }

    /// A cell of this column in a file: the words of the screen, but a day and a number as a
    /// program reads them.
    pub(super) fn file_cell(&self, t: &I18n, cell: Option<Cell>) -> FileCell {
        let Some(cell) = cell else {
            return FileCell::Empty;
        };
        let number = |plain: String, shown| FileCell::Number { plain, shown };
        match (&self.holds, cell) {
            (Holds::Price, cell @ (Cell::Integer(_) | Cell::Real(_))) => {
                let plain = match balance(&cell) {
                    Some(amount) => amount.to_string(),
                    None => cell.to_string(),
                };
                number(plain, self.holds.write(t, cell))
            }
            (Holds::Money | Holds::Mean, cell @ (Cell::Integer(_) | Cell::Real(_))) => {
                let shown = self.holds.write(t, cell);
                number(
                    shown.replace(&t.decimal_separator().to_string(), "."),
                    shown,
                )
            }
            (Holds::AsIs, cell @ (Cell::Integer(_) | Cell::Real(_))) => {
                let plain = cell.to_string();
                number(plain.clone(), plain)
            }
            // The database keeps a day as `YYYY-MM-DD`.
            (Holds::Day, Cell::Text(day)) => FileCell::Text(day),
            (Holds::Month, Cell::Text(day)) => FileCell::Text(day.chars().take(7).collect()),
            (Holds::Moment, Cell::Text(moment)) => FileCell::Text(moment.replacen('T', " ", 1)),
            (_, cell) => FileCell::Text(self.holds.write(t, cell)),
        }
    }
}

impl Holds {
    fn write(&self, t: &I18n, cell: Cell) -> String {
        match (self, cell) {
            (Self::Money, Cell::Integer(cents)) => money(t, Money(cents)),
            // The mean of amounts, to the cent.
            (Self::Money, Cell::Real(cents)) => match format!("{cents:.0}").parse() {
                Ok(cents) => money(t, Money(cents)),
                Err(_) => cents.to_string(),
            },
            (Self::Price, cell) => match balance(&cell) {
                Some(amount) => crate::budgets::balance_text(t, amount),
                None => cell.to_string(),
            },
            (Self::Mean, Cell::Real(mean)) => decimal(t, mean),
            (Self::YesNo, Cell::Integer(0)) => t.get("choice-no"),
            (Self::YesNo, Cell::Integer(_)) => t.get("choice-yes"),
            (Self::Named(names), Cell::Integer(number)) => names
                .iter()
                .find(|(known, _)| *known == number)
                .map_or_else(|| number.to_string(), |(_, name)| name.clone()),
            // A day that is not one of the calendar is shown as it is written.
            (Self::Day, Cell::Text(day)) => match day.parse() {
                Ok(date) => crate::patrons::shown(t, date),
                Err(_) => day,
            },
            (Self::Month, Cell::Text(day)) => match day.parse::<Date>() {
                Ok(date) => {
                    let month = format!("calendar-month-{}", date.month());
                    let year = date.year().to_string();
                    t.get_texts(
                        "studio-month",
                        &[("month", &t.get(&month)), ("year", &year)],
                    )
                }
                Err(_) => day,
            },
            (Self::Moment, Cell::Text(moment)) => match moment.parse::<DateTime>() {
                Ok(at) => crate::patrons::moment_text(t, at),
                Err(_) => moment,
            },
            (_, cell) => cell.to_string(),
        }
    }
}
