// SPDX-License-Identifier: GPL-3.0-or-later
//! Any report the model allows, drawn from a list of choices, for the property tests of the
//! compiler here and of what it emits in `elzevir-store`, which includes this file.

use serde_json::{Map, Value, json};

use super::reports::compiler::Given;
use super::reports::definition::Answer;
use super::reports::model::{DayPart, EntityId, Kind};

/// A report and answers to its questions.
#[derive(Debug)]
pub(super) struct Drawn {
    pub(super) body: Value,
    pub(super) answers: Vec<Vec<Given>>,
}

/// The report these choices draw. `other` changes every value, heading, and answer in it,
/// and nothing else.
pub(super) fn draw(choices: &[u16], other: bool) -> Drawn {
    let mut draw = Draw {
        choices: choices.iter(),
        other,
        parts: 0,
        questions: Vec::new(),
        answers: Vec::new(),
    };
    let entity = draw.one_of(&EntityId::ALL);
    let show = if draw.below(3) == 0 {
        draw.summary(entity)
    } else {
        draw.rows(entity)
    };
    let mut body = json!({"version": 2, "entity": entity, "show": show});
    if draw.below(4) > 0 {
        body["filter"] = draw.filter(entity, 1);
    }
    if draw.below(3) == 0 {
        body["limit"] = json!(if other { 7 } else { 3 });
    }
    body["questions"] = json!(draw.questions);
    Drawn {
        body,
        answers: draw.answers,
    }
}

struct Draw<'a> {
    choices: std::slice::Iter<'a, u16>,
    other: bool,
    parts: usize,
    questions: Vec<Value>,
    answers: Vec<Vec<Given>>,
}

impl Draw<'_> {
    /// The next choice among `count`, the first one when they run out.
    fn below(&mut self, count: usize) -> usize {
        usize::from(self.choices.next().copied().unwrap_or(0)) % count
    }

    fn one_of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }

    /// A field, by its path, its type, and whether it can be missing.
    fn field(&mut self, mut entity: EntityId) -> (String, Kind, bool) {
        let mut path = String::new();
        let mut optional = false;
        while path.matches('.').count() < 3 && self.below(2) == 1 {
            let relations = entity.entity().relations;
            if relations.is_empty() {
                break;
            }
            let relation = &relations[self.below(relations.len())];
            path += relation.name;
            path.push('.');
            optional |= relation.optional;
            entity = relation.target;
        }
        let fields = entity.entity().fields;
        let field = &fields[self.below(fields.len())];
        let own = format!("{path}{}", field.name);
        let far = optional;
        optional |= field.optional;
        if field.kind == Kind::Date && self.below(2) == 1 {
            let part = self.one_of(&DayPart::ALL);
            return (format!("{own}.{}", part.name()), part.kind(), optional);
        }
        // What is read instead, from the same row.
        let alike: Vec<_> = (fields.iter())
            .filter(|other| other.kind == field.kind && other.name != field.name)
            .collect();
        if optional && !alike.is_empty() && self.below(3) == 1 {
            let next = self.one_of(&alike);
            return (
                format!("{own}|{path}{}", next.name),
                field.kind,
                far || next.optional,
            );
        }
        (own, field.kind, optional)
    }

    fn heading(&self) -> &'static str {
        if self.other { "\"'; -- ?9" } else { "Heading" }
    }

    fn fields(&mut self, entity: EntityId, least: usize) -> Vec<String> {
        let mut fields = Vec::new();
        for _ in 0..least + self.below(4) {
            let (path, ..) = self.field(entity);
            if !fields.contains(&path) {
                fields.push(path);
            }
        }
        fields
    }

    fn columns(&mut self, entity: EntityId, least: usize) -> Vec<Value> {
        let fields = self.fields(entity, least);
        let title = self.heading();
        fields
            .into_iter()
            .map(|field| json!({"field": field, "title": title}))
            .collect()
    }

    fn rows(&mut self, entity: EntityId) -> Value {
        let mut columns = self.columns(entity, 1);
        let mut order: Vec<_> = self.fields(entity, 0);
        if self.below(2) == 1
            && let Some(column) = columns[0]["field"].as_str()
            && !order.iter().any(|field| field == column)
        {
            order.push(column.to_owned());
        }
        let mut order: Vec<_> = order
            .into_iter()
            .map(|by| json!({"by": by, "descending": self.below(2) == 1}))
            .collect();
        if self.below(3) == 1
            && let Some(column) = self.list(entity)
        {
            columns.push(column);
            if self.below(2) == 1 {
                let by = json!({"column": columns.len()});
                order.insert(0, json!({"by": by, "descending": self.below(2) == 1}));
            }
        }
        let last = &columns[columns.len() - 1];
        let adds = last["read"]["measure"]["count"].is_string()
            || last["read"]["measure"]["sum"].is_string();
        let totals: Vec<_> = (adds && self.below(2) == 1)
            .then_some(columns.len())
            .into_iter()
            .collect();
        json!({"rows": {"columns": columns, "order": order, "totals": totals}})
    }

    fn summary(&mut self, entity: EntityId) -> Value {
        let groups = self.columns(entity, 0);
        let mut measures = Vec::<Value>::new();
        for _ in 0..=self.below(4) {
            let (path, kind, _) = self.field(entity);
            let of = self.measure(&path, kind);
            let adds = of["count"].is_string() || of["sum"].is_string();
            let share = adds && self.below(3) == 1;
            let measure = json!({"of": of, "share": share, "title": self.heading()});
            if !measures.contains(&measure) {
                measures.push(measure);
            }
        }
        let mut order = Vec::new();
        for (kind, by) in (measures.iter().map(|measure| ("measure", &measure["of"])))
            .chain(groups.iter().map(|group| ("group", &group["field"])))
        {
            // A measure and its percentage are one level.
            let level = json!({kind: by});
            let again = order.iter().any(|one: &Value| one["by"] == level);
            if order.len() < 8 && !again && self.below(3) == 1 {
                order.push(json!({"by": level, "descending": self.below(2) == 1}));
            }
        }
        let mut summary = json!({"groups": groups, "measures": measures, "order": order});
        summary["totals"] = json!(self.below(2) == 1);
        if self.below(3) == 1 {
            let (path, _, _) = self.field(entity);
            if groups.iter().all(|group| group["field"] != path.as_str()) {
                summary["across"] = json!(path);
            }
        }
        if self.below(3) == 1 {
            summary["keep"] = self.keep(entity, 1);
        }
        if !groups.is_empty() && self.below(3) == 1 {
            // A count has a size to draw, and what is a percentage has shares too.
            let drawn = measures
                .iter()
                .position(|one| one["of"]["count"].is_string());
            if let Some(at) = drawn {
                let share = measures[at]["share"] == true;
                let draw = ["bars", "lines", "shares"][self.below(if share { 3 } else { 2 })];
                summary["chart"] = json!({"draw": draw, "measure": at + 1});
                let series = [
                    (summary["across"].is_string(), "across"),
                    (groups.len() > 1, "group"),
                ];
                for (given, from) in series {
                    if given && self.below(2) == 1 {
                        summary["chart"]["series"] = json!(from);
                    }
                }
            }
        }
        json!({ "summary": summary })
    }

    /// Which lines of a summary stay.
    fn keep(&mut self, entity: EntityId, depth: usize) -> Value {
        if depth < 3 {
            match self.below(4) {
                kind @ (0 | 1) => {
                    let parts: Vec<_> = (0..=self.below(2))
                        .map(|_| self.keep(entity, depth + 1))
                        .collect();
                    return json!({(if kind == 0 { "all" } else { "any" }): parts});
                }
                2 => return json!({"not": self.keep(entity, depth + 1)}),
                _ => {}
            }
        }
        let (measure, is) = self.measured(entity);
        json!({"where": {"field": measure, "is": is}})
    }

    /// A measure of rows of an entity, and a test of it.
    fn measured(&mut self, entity: EntityId) -> (Value, Value) {
        let (path, kind, _) = self.field(entity);
        let measure = self.measure(&path, kind);
        let counts = measure.get("count").or(measure.get("distinct")).is_some();
        let answer = if counts {
            Answer::Number
        } else {
            kind.answer()
        };
        let is = self.test(answer, !counts, false);
        (measure, is)
    }

    fn measure(&mut self, path: &str, kind: Kind) -> Value {
        let of: &[&str] = match kind {
            Kind::Number | Kind::Money | Kind::Price => {
                &["count", "distinct", "sum", "average", "least", "greatest"]
            }
            Kind::Date | Kind::Moment => &["count", "distinct", "least", "greatest"],
            _ => &["count", "distinct"],
        };
        json!({self.one_of(of): path})
    }

    /// A column over a list of the entity, when it has one.
    fn list(&mut self, entity: EntityId) -> Option<Value> {
        let many = entity.entity().many;
        if many.is_empty() {
            return None;
        }
        let many = &many[self.below(many.len())];
        let (path, kind, _) = self.field(many.target);
        let joined = matches!(
            kind,
            Kind::Text | Kind::CallNumber | Kind::Coded(_) | Kind::Number | Kind::Identifier
        );
        let read = if joined && self.below(2) == 1 {
            json!({ "joined": path })
        } else {
            json!({"measure": self.measure(&path, kind)})
        };
        let mut list = json!({"of": many.name});
        if self.below(2) == 1 {
            list["where"] = self.filter(many.target, 3);
        }
        Some(json!({"list": list, "read": read, "title": self.heading()}))
    }

    fn filter(&mut self, entity: EntityId, depth: usize) -> Value {
        self.parts += 1;
        let many = entity.entity().many;
        if depth < 5 && self.parts < 12 {
            match self.below(7) {
                kind @ (0 | 1) => {
                    let parts: Vec<_> = (0..=self.below(3))
                        .map(|_| self.filter(entity, depth + 1))
                        .collect();
                    return json!({(if kind == 0 { "all" } else { "any" }): parts});
                }
                2 => return json!({"not": self.filter(entity, depth + 1)}),
                3 if !many.is_empty() => {
                    let many = &many[self.below(many.len())];
                    let mut some = json!({"of": many.name});
                    if self.below(3) > 0 {
                        some["where"] = self.filter(many.target, depth + 1);
                    }
                    return json!({ "some": some });
                }
                4 if !many.is_empty() => {
                    let many = &many[self.below(many.len())];
                    let mut list = json!({"of": many.name});
                    if self.below(3) > 0 {
                        list["where"] = self.filter(many.target, depth + 1);
                    }
                    let (measure, is) = self.measured(many.target);
                    return json!({"measured": {"list": list, "measure": measure, "is": is}});
                }
                _ => {}
            }
        }
        let (path, kind, optional) = self.field(entity);
        let is = self.test(kind.answer(), optional, kind == Kind::YesNo);
        json!({"where": {"field": path, "is": is}})
    }

    fn test(&mut self, answer: Answer, optional: bool, yes_no: bool) -> Value {
        let mut tests = vec![
            "equal",
            "not_equal",
            "less",
            "at_most",
            "more",
            "at_least",
            "one_of",
            "one_of_answers",
        ];
        if answer == Answer::Text {
            tests.extend(["starts_with", "contains"]);
        }
        if optional {
            tests.extend(["missing", "present"]);
        }
        if yes_no {
            tests.extend(["yes", "no"]);
        }
        let test = self.one_of(&tests);
        let operand = match test {
            "missing" | "present" | "yes" | "no" => return test.into(),
            "one_of" => json!([self.literal(answer), self.literal(answer)]),
            "one_of_answers" => {
                let several = if self.other { 0 } else { 3 };
                self.ask(answer, several)
            }
            _ if self.below(2) == 1 => json!({"question": self.ask(answer, 1)}),
            _ => self.literal(answer),
        };
        Value::Object(Map::from_iter([(test.to_owned(), operand)]))
    }

    fn ask(&mut self, answer: Answer, count: usize) -> Value {
        let name = format!("q{}", self.questions.len());
        let title = self.heading();
        self.questions.push(json!({"name": name, "title": title}));
        self.answers.push(vec![self.given(answer); count]);
        name.into()
    }

    fn given(&self, answer: Answer) -> Given {
        let (text, number, day) = if self.other {
            ("'); DROP TABLE items; -- ?1", i64::MIN, "9999-12-31")
        } else {
            ("Rivers", 1, "2024-02-29")
        };
        match answer {
            Answer::Text => Given::Text(text.to_owned()),
            Answer::Number => Given::Number(number),
            Answer::Day => Given::Day(day.parse().unwrap()),
            Answer::Amount => Given::Amount(elzevir_domain::catalog::Money(number)),
        }
    }

    fn literal(&mut self, answer: Answer) -> Value {
        if answer == Answer::Day && self.below(2) == 1 {
            return if self.other {
                json!({"month": -3})
            } else {
                json!({"today": 1})
            };
        }
        match self.given(answer) {
            Given::Text(text) => json!({ "text": text }),
            Given::Number(number) => json!({ "number": number }),
            Given::Day(day) => json!({ "day": day }),
            Given::Amount(amount) => json!({ "amount": amount.0 }),
        }
    }
}
