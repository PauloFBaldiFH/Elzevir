// SPDX-License-Identifier: GPL-3.0-or-later
//! The form of a change of many patrons, and the words of what a batch changes
//! (docs/specs/circulation/patron-batches.md, items 5 to 7 and 21 to 25).

use std::collections::BTreeMap;

use elzevir_app::patron_batches::{
    CategoryValue, Choice, ChoiceRefusal, HeldValue, MAX_LIST, MAX_PATRONS, NewCategory, NewValue,
    PatronBatches, PatronChange, PatronFilter, checked_choice, checked_new_value, typed_cards,
};
use elzevir_app::patron_fields::{ExtraValue, FieldKind, PatronFieldLine};
use elzevir_app::patrons::{PatronCategory, PatronDesk, PatronDeskError, PatronRefusal};
use elzevir_app::trail::{Part, PartChange, PatronPart};
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::category_ages::AgeSide;
use elzevir_domain::category_move::{CategoryMove, Decision, Questions, Taken};
use elzevir_domain::patron::{PatronCategoryId, PatronFieldId, PatronFieldOptionId, PatronId};
use elzevir_web_templates::{
    CategoryMoveView, I18n, PatronBatchField, PatronBatchForm, PatronBatchSent,
};
use jiff::civil::Date;

use crate::patrons::shown;

/// The categories, the branches and the additional fields of the library: what the form
/// offers, and the names of what a batch changed.
#[derive(Default)]
pub(crate) struct Names {
    pub(crate) categories: Vec<PatronCategory>,
    pub(crate) branches: Vec<(i64, String)>,
    fields: Vec<PatronFieldLine>,
}

impl Names {
    /// Reads them; it blocks.
    ///
    /// # Errors
    /// When storage fails.
    pub(crate) fn read(
        desk: &dyn PatronDesk,
        catalog: &dyn elzevir_app::catalog::CatalogReader,
    ) -> Result<Self, PatronDeskError> {
        let codes = catalog
            .codes()
            .map_err(|error| PatronDeskError::Unavailable(error.to_string()))?;
        Ok(Self {
            categories: desk.categories()?,
            branches: codes
                .branches
                .into_iter()
                .map(|branch| (branch.id.0, branch.name))
                .collect(),
            fields: desk.fields()?,
        })
    }

    pub(crate) fn category(&self, t: &I18n, id: PatronCategoryId) -> String {
        let found = self.categories.iter().find(|category| category.id == id);
        found.map_or_else(|| gone(t, id.0), |category| category.name.clone())
    }

    /// What the change to a category charges each patron.
    pub(crate) fn fee(&self, id: PatronCategoryId) -> Option<Money> {
        let found = self.categories.iter().find(|category| category.id == id);
        found.and_then(|category| category.fee)
    }

    fn branch(&self, t: &I18n, id: i64) -> String {
        let found = self.branches.iter().find(|(branch, _)| *branch == id);
        found.map_or_else(|| gone(t, id), |(_, name)| name.clone())
    }

    fn field(&self, id: PatronFieldId) -> Option<&PatronFieldLine> {
        self.fields.iter().find(|field| field.id == id)
    }

    pub(crate) fn field_name(&self, t: &I18n, id: PatronFieldId) -> String {
        self.field(id)
            .map_or_else(|| gone(t, id.0), |field| field.spec.name.clone())
    }

    /// One value of a field: the label of an option, a date as the screens write it, or the
    /// text.
    fn held(&self, t: &I18n, field: PatronFieldId, value: &HeldValue) -> String {
        let kind = self.field(field).map(|field| &field.spec.kind);
        match (value, kind) {
            (HeldValue::Option(id), Some(FieldKind::List(options))) => options
                .iter()
                .find(|option| option.id == Some(*id))
                .map_or_else(|| gone(t, id.0), |option| option.label.clone()),
            (HeldValue::Option(id), _) => gone(t, id.0),
            (HeldValue::Text(text), Some(FieldKind::Date(_))) => day_text(t, text),
            (HeldValue::Text(text), _) => text.clone(),
        }
    }

    /// The values of a field in one line, or that there are none.
    fn all_held(&self, t: &I18n, field: PatronFieldId, values: &[HeldValue]) -> String {
        if values.is_empty() {
            return t.get("trail-blank");
        }
        let values: Vec<_> = values.iter().map(|v| self.held(t, field, v)).collect();
        values.join(", ")
    }

    /// A stored value as the screens write it (item 25).
    pub(crate) fn value(&self, t: &I18n, change: &PatronChange, stored: &str) -> String {
        match change {
            PatronChange::Expires(_) => day_text(t, stored),
            PatronChange::Branch(_) => match stored.parse() {
                Ok(id) => self.branch(t, id),
                Err(_) => stored.to_owned(),
            },
            PatronChange::Category(_) => match serde_json::from_str::<CategoryValue>(stored) {
                Ok(value) => {
                    let name = self.category(t, value.category);
                    match value.expires {
                        Some(day) => t.get_texts(
                            "patron-batch-value-category",
                            &[("category", &name), ("day", &shown(t, day))],
                        ),
                        None => name,
                    }
                }
                Err(_) => stored.to_owned(),
            },
            PatronChange::Field(new) => match serde_json::from_str::<Vec<HeldValue>>(stored) {
                Ok(values) => self.all_held(t, new.field, &values),
                Err(_) => stored.to_owned(),
            },
        }
    }

    /// What a batch changes, in one line.
    pub(crate) fn change(&self, t: &I18n, change: &PatronChange) -> String {
        match change {
            PatronChange::Expires(day) => {
                t.get_with("patron-batch-change-expires", "day", &shown(t, *day))
            }
            PatronChange::Branch(branch) => t.get_with(
                "patron-batch-change-branch",
                "branch",
                &self.branch(t, branch.0),
            ),
            PatronChange::Category(new) => {
                let category = self.category(t, new.category);
                let mut said = t.get_with("patron-batch-change-category", "category", &category);
                if let Some(day) = new.expires {
                    said.push_str(&t.get_with(
                        "patron-batch-change-with-expires",
                        "day",
                        &shown(t, day),
                    ));
                }
                if new.notices {
                    said.push_str(&t.get("patron-batch-change-with-notices"));
                }
                said
            }
            PatronChange::Field(new) => {
                let field = self.field_name(t, new.field);
                let held: Vec<HeldValue> = new.value.iter().map(HeldValue::from).collect();
                let value = self.all_held(t, new.field, &held);
                t.get_texts(
                    "patron-batch-change-field",
                    &[("field", &field), ("value", &value)],
                )
            }
        }
    }
}

/// What was deleted since, by its number.
fn gone(t: &I18n, id: i64) -> String {
    t.get_with("patron-batch-gone", "number", &id.to_string())
}

fn day_text(t: &I18n, stored: &str) -> String {
    stored
        .parse::<Date>()
        .map_or_else(|_| stored.to_owned(), |day| shown(t, day))
}

/// What to change when the form marks nothing.
const EXPIRES: &str = "expires";

/// The way of the patrons another page sends by the numbers of their records (item 5).
pub(crate) const SENT: &str = "patrons";

/// The posted form of a new batch; the button of the preview adds `seen`.
#[derive(Default)]
pub(crate) struct NewForm {
    pub(crate) csrf: String,
    /// How many patrons the preview said would change (item 11).
    pub(crate) seen: Option<usize>,
    way: String,
    cards: String,
    /// The numbers of the records another page sent.
    patrons: String,
    category: String,
    branch: String,
    from: String,
    to: String,
    /// `over` or `under` the ages of the category; empty for any age.
    ages: String,
    /// The option marked: `expires`, `category`, `branch`, or `field-` and the number of an
    /// additional field (item 21).
    what: String,
    expires: String,
    new_category: String,
    new_branch: String,
    /// The value given to each additional field.
    values: BTreeMap<i64, String>,
    /// The fields to leave empty.
    cleared: Vec<i64>,
    /// The category the questions were about, and the boxes ticked.
    moved_to: String,
    taken: Taken,
}

impl NewForm {
    pub(crate) fn from_pairs(pairs: Vec<(String, String)>) -> Self {
        let mut form = Self::default();
        for (name, value) in pairs {
            match name.as_str() {
                "csrf" => form.csrf = value,
                "seen" => form.seen = value.parse().ok(),
                "way" => form.way = value,
                "cards" => form.cards = value,
                "patrons" => form.patrons = value,
                "category" => form.category = value,
                "branch" => form.branch = value,
                "from" => form.from = value,
                "to" => form.to = value,
                "ages" => form.ages = value,
                "what" => form.what = value,
                "expires" => form.expires = value,
                "new_category" => form.new_category = value,
                "new_branch" => form.new_branch = value,
                "moved_to" => form.moved_to = value,
                "take_expiry" => form.taken.expiry = true,
                "take_notices" => form.taken.notices = true,
                other => {
                    let numbered = |prefix| other.strip_prefix(prefix)?.parse::<i64>().ok();
                    if let Some(field) = numbered("value-") {
                        form.values.insert(field, value);
                    } else if let Some(field) = numbered("clear-") {
                        form.cleared.push(field);
                    }
                }
            }
        }
        form
    }

    /// The patrons another page sent, when it did; empty when one is not a number.
    fn sent(&self) -> Option<Vec<PatronId>> {
        (self.way == SENT).then(|| {
            let numbers = self.patrons.split_whitespace();
            let read: Result<_, _> = numbers.map(|one| one.parse().map(PatronId)).collect();
            read.unwrap_or_default()
        })
    }

    /// Whether another page sent the patrons and nobody chose yet what to change.
    pub(crate) fn only_patrons(&self) -> bool {
        self.what.is_empty() && self.sent().is_some_and(|patrons| !patrons.is_empty())
    }

    /// The field marked, when the option marked is one.
    fn marked_field(&self) -> Option<PatronFieldId> {
        let number = self.what.strip_prefix("field-")?.parse().ok()?;
        Some(PatronFieldId(number))
    }

    /// What the button of the preview sends again: the patrons, and the option marked with
    /// what it needs.
    fn again(&self) -> Vec<(String, String)> {
        let mut sent = vec![
            ("way", &self.way),
            ("cards", &self.cards),
            ("patrons", &self.patrons),
            ("category", &self.category),
            ("branch", &self.branch),
            ("from", &self.from),
            ("to", &self.to),
            ("ages", &self.ages),
            ("what", &self.what),
            ("expires", &self.expires),
            ("new_category", &self.new_category),
            ("new_branch", &self.new_branch),
            ("moved_to", &self.moved_to),
        ]
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, value)| (name.to_owned(), value.clone()))
        .collect::<Vec<_>>();
        let ticked = |name: String| (name, "1".to_owned());
        if self.taken.expiry {
            sent.push(ticked("take_expiry".to_owned()));
        }
        if self.taken.notices {
            sent.push(ticked("take_notices".to_owned()));
        }
        if let Some(PatronFieldId(field)) = self.marked_field() {
            if let Some(value) = self.values.get(&field) {
                sent.push((format!("value-{field}"), value.clone()));
            }
            if self.cleared.contains(&field) {
                sent.push(ticked(format!("clear-{field}")));
            }
        }
        sent
    }

    /// The form as the page shows it again.
    pub(crate) fn kept(
        &self,
        t: &I18n,
        names: &Names,
        questions: Option<CategoryMoveView>,
    ) -> PatronBatchForm {
        let what = if self.what.is_empty() {
            EXPIRES.to_owned()
        } else {
            self.what.clone()
        };
        let number = |text: &str| chosen(text).ok().flatten();
        PatronBatchForm {
            by_filter: self.way == "filter",
            sent: (!self.patrons.is_empty()).then(|| {
                let count = self.patrons.split_whitespace().count();
                let numbers = [("count", crate::patron_batches::count(count))];
                PatronBatchSent {
                    label: t.get_numbers("patron-batch-by-sent", &numbers),
                    patrons: self.patrons.clone(),
                    chosen: self.way == SENT,
                }
            }),
            cards: self.cards.clone(),
            category: number(&self.category),
            branch: number(&self.branch),
            from: self.from.clone(),
            to: self.to.clone(),
            ages: [AgeSide::Over, AgeSide::Under]
                .into_iter()
                .map(|side| {
                    (
                        side_name(side),
                        side_key(side),
                        side_name(side) == self.ages,
                    )
                })
                .collect(),
            what,
            expires: self.expires.clone(),
            new_category: number(&self.new_category),
            new_branch: number(&self.new_branch),
            fields: names
                .fields
                .iter()
                // Sensitive data stays covered (patron-attributes.md, item 30).
                .filter(|field| !field.spec.sensitive())
                .filter(|field| !field.spec.unique)
                .map(|field| self.field(t, names, field))
                .collect(),
            questions,
            again: self.again(),
        }
    }

    fn field(&self, t: &I18n, names: &Names, field: &PatronFieldLine) -> PatronBatchField {
        PatronBatchField {
            id: field.id.0,
            name: field.spec.name.clone(),
            only: (!field.spec.categories.is_empty()).then(|| {
                let categories: Vec<_> = field
                    .spec
                    .categories
                    .iter()
                    .map(|category| names.category(t, *category))
                    .collect();
                t.get_with(
                    "patron-batch-field-only",
                    "category",
                    &categories.join(", "),
                )
            }),
            date: matches!(field.spec.kind, FieldKind::Date(_)),
            options: match &field.spec.kind {
                FieldKind::List(options) => Some(
                    options
                        .iter()
                        .filter_map(|option| Some((option.id?.0, option.label.clone())))
                        .collect(),
                ),
                FieldKind::Text(_) | FieldKind::Date(_) => None,
            },
            value: self.values.get(&field.id.0).cloned().unwrap_or_default(),
            may_clear: !field.spec.required,
            cleared: self.cleared.contains(&field.id.0),
        }
    }

    /// Who the batch is for, or the text of what is wrong (items 5 to 7).
    pub(crate) fn choice(
        &self,
        t: &I18n,
        waiting: Option<PatronCategoryId>,
    ) -> Result<Choice, String> {
        let plain = |key: &'static str| t.get(key);
        let choice = if self.way == "filter" {
            Choice::Filter(PatronFilter {
                category: chosen(&self.category).map_err(plain)?.map(PatronCategoryId),
                branch: chosen(&self.branch).map_err(plain)?.map(BranchId),
                expires_from: day(&self.from).map_err(plain)?,
                expires_to: day(&self.to).map_err(plain)?,
                ages: side(&self.ages).map_err(plain)?,
                waiting,
            })
        } else if let Some(patrons) = self.sent() {
            Choice::Patrons(patrons)
        } else {
            Choice::Cards(typed_cards(&self.cards))
        };
        checked_choice(choice).map_err(|refusal| refusal_text(t, refusal))
    }

    /// What the option marked changes (item 21).
    pub(crate) fn change(&self, t: &I18n, library: &Library<'_>) -> Result<Wanted, String> {
        let plain = |key: &'static str| t.get(key);
        let refused = |refusal: PatronRefusal| t.get(refusal.message_key());
        let ready = |change| Ok(Wanted::Ready(change, None));
        match self.what.as_str() {
            "" | EXPIRES => match day(&self.expires).map_err(plain)? {
                Some(expires) => ready(PatronChange::Expires(expires)),
                None => Err(plain("patron-batch-error-no-date")),
            },
            "category" => {
                let Some(id) = chosen(&self.new_category).map_err(plain)? else {
                    return Err(plain("patron-batch-error-no-category"));
                };
                library
                    .offered()
                    .find(|category| category.id.0 == id)
                    .map(|category| self.category_change(t, library, category))
                    .ok_or_else(|| refused(PatronRefusal::UnknownCategory))
            }
            "branch" => {
                let Some(id) = chosen(&self.new_branch).map_err(plain)? else {
                    return Err(plain("patron-batch-error-no-branch"));
                };
                if !library
                    .names
                    .branches
                    .iter()
                    .any(|(branch, _)| *branch == id)
                {
                    return Err(refused(PatronRefusal::UnknownBranch));
                }
                ready(PatronChange::Branch(BranchId(id)))
            }
            _ => {
                let field = self
                    .marked_field()
                    .and_then(|field| library.names.field(field))
                    .ok_or_else(|| refused(PatronRefusal::UnknownField))?;
                self.field_change(t, field)
                    .and_then(|new| ready(PatronChange::Field(new)))
            }
        }
    }

    /// The change to `category`, or the questions of the library first (item 22).
    fn category_change(
        &self,
        t: &I18n,
        library: &Library<'_>,
        category: &PatronCategory,
    ) -> Wanted {
        let ends = category.enrolment.expiry(library.today);
        let answered = (self.moved_to.parse() == Ok(category.id.0)).then_some(self.taken);
        let ask = |questions: Questions| CategoryMoveView {
            category: category.id.0,
            name: category.name.clone(),
            expiry: questions.expiry.zip(ends).map(|(proposed, day)| {
                (
                    answered.map_or(proposed, |taken| taken.expiry),
                    t.get_with("patron-move-expiry", "date", &shown(t, day)),
                )
            }),
            notices: questions
                .notices
                .map(|proposed| answered.map_or(proposed, |taken| taken.notices)),
            // A change of many patrons erases nothing.
            left: None,
        };
        // The questions stay on the page after their answer, so it can change.
        let questions = match library.moves.decide(ends.is_none(), None) {
            Decision::Ask(questions) => Some(ask(questions)),
            Decision::Save(_) => None,
        };
        match (library.moves.decide(ends.is_none(), answered), questions) {
            (Decision::Ask(_), Some(questions)) => Wanted::Ask(questions),
            (Decision::Ask(questions), None) => Wanted::Ask(ask(questions)),
            (Decision::Save(taken), questions) => Wanted::Ready(
                PatronChange::Category(NewCategory {
                    category: category.id,
                    expires: ends.filter(|_| taken.expiry),
                    notices: taken.notices,
                    waiting: library.waiting,
                }),
                questions,
            ),
        }
    }

    /// The value of the field marked, which is given or left empty, never both or neither
    /// (item 24).
    fn field_change(&self, t: &I18n, field: &PatronFieldLine) -> Result<NewValue, String> {
        let said = |key| t.get_with(key, "field", &field.spec.name);
        let typed = self.values.get(&field.id.0).map_or("", |text| text.trim());
        let cleared = self.cleared.contains(&field.id.0);
        if typed.is_empty() != cleared {
            return Err(said("patron-batch-error-no-value"));
        }
        let value = match (&field.spec.kind, typed) {
            (_, "") => None,
            (FieldKind::Text(_), typed) => Some(ExtraValue::Text(typed.to_owned())),
            (FieldKind::Date(_), typed) => Some(ExtraValue::Date(
                typed
                    .parse()
                    .map_err(|_| t.get("patron-batch-error-date"))?,
            )),
            (FieldKind::List(_), typed) => Some(ExtraValue::Option(PatronFieldOptionId(
                typed
                    .parse()
                    .map_err(|_| t.get("patron-batch-error-form"))?,
            ))),
        };
        checked_new_value(field, value).map_err(|refusal| t.get(refusal.message_key()))
    }
}

/// What the library says about a change of patrons.
pub(crate) struct Library<'a> {
    pub(crate) names: &'a Names,
    /// The category registrations wait in.
    pub(crate) waiting: Option<PatronCategoryId>,
    /// What a patron takes from a new category.
    pub(crate) moves: CategoryMove,
    pub(crate) today: Date,
}

impl Library<'_> {
    /// The categories a batch may give: not the one registrations wait in, which would turn
    /// patrons into registrations.
    pub(crate) fn offered(&self) -> impl Iterator<Item = &PatronCategory> {
        let waiting = self.waiting;
        self.names
            .categories
            .iter()
            .filter(move |category| Some(category.id) != waiting)
    }
}

/// What the form asks for.
pub(crate) enum Wanted {
    /// This change, with the questions already answered.
    Ready(PatronChange, Option<CategoryMoveView>),
    /// An answer first.
    Ask(CategoryMoveView),
}

/// A typed date: none when empty.
fn day(text: &str) -> Result<Option<Date>, &'static str> {
    match text.trim() {
        "" => Ok(None),
        typed => typed
            .parse()
            .map(Some)
            .map_err(|_| "patron-batch-error-date"),
    }
}

/// A chosen row of a list: none when empty.
fn chosen(text: &str) -> Result<Option<i64>, &'static str> {
    match text.trim() {
        "" => Ok(None),
        typed => typed
            .parse()
            .map(Some)
            .map_err(|_| "patron-batch-error-form"),
    }
}

/// A side of the ages of a category, as the form sends it.
pub(crate) const fn side_name(side: AgeSide) -> &'static str {
    match side {
        AgeSide::Over => "over",
        AgeSide::Under => "under",
    }
}

const fn side_key(side: AgeSide) -> &'static str {
    match side {
        AgeSide::Over => "patron-batch-ages-over",
        AgeSide::Under => "patron-batch-ages-under",
    }
}

/// The side of the ages chosen: none when empty.
fn side(text: &str) -> Result<Option<AgeSide>, &'static str> {
    if text.is_empty() {
        return Ok(None);
    }
    [AgeSide::Over, AgeSide::Under]
        .into_iter()
        .find(|side| side_name(*side) == text)
        .map(Some)
        .ok_or("patron-batch-error-form")
}

/// The fact, the limit and what to do.
pub(crate) fn refusal_text(t: &I18n, refusal: ChoiceRefusal) -> String {
    let count = crate::patron_batches::count;
    match refusal {
        ChoiceRefusal::Empty => t.get("patron-batch-error-empty"),
        ChoiceRefusal::ListTooLong(found) => t.get_numbers(
            "patron-batch-error-list",
            &[("count", count(found)), ("limit", count(MAX_LIST))],
        ),
        ChoiceRefusal::TooMany(found) => t.get_numbers(
            "patron-batch-error-many",
            &[("count", count(found)), ("limit", count(MAX_PATRONS))],
        ),
    }
}

/// What the batches changed in one patron, with the names to say it.
#[derive(Default)]
pub(crate) struct PatronBatchHistory {
    changes: Vec<(i64, PatronChange, String, String)>,
    names: Names,
}

impl PatronBatchHistory {
    /// Reads it; it blocks. The names are read only for a patron some batch changed.
    ///
    /// # Errors
    /// When storage fails.
    pub(crate) fn read(
        batches: &dyn PatronBatches,
        patron: PatronId,
        names: impl FnOnce() -> Result<Names, PatronDeskError>,
    ) -> Result<Self, PatronDeskError> {
        let changes: Vec<_> = batches
            .changes_of(patron)?
            .into_iter()
            .map(|(batch, change, before, after)| (batch.0, change, before, after))
            .collect();
        let names = if changes.is_empty() {
            Names::default()
        } else {
            names()?
        };
        Ok(Self { changes, names })
    }

    /// The lines of the History, by the number of the batch (items 15 and 25).
    pub(crate) fn lines(&self, t: &I18n) -> BTreeMap<i64, Vec<PartChange>> {
        self.changes
            .iter()
            .map(|(batch, change, before, after)| (*batch, self.parts(t, change, before, after)))
            .collect()
    }

    fn parts(&self, t: &I18n, change: &PatronChange, before: &str, after: &str) -> Vec<PartChange> {
        let part = |part, values| PartChange {
            part: Part::Patron(part),
            values,
        };
        let one = |of| {
            let said = |stored| self.names.value(t, change, stored);
            vec![part(of, Some((said(before), said(after))))]
        };
        match change {
            // As the rest of the History writes a date.
            PatronChange::Expires(_) => vec![part(
                PatronPart::Expires,
                Some((before.to_owned(), after.to_owned())),
            )],
            PatronChange::Branch(_) => one(PatronPart::Branch),
            PatronChange::Field(new) => {
                let field = self.names.field_name(t, new.field);
                let said = |stored| {
                    let value = self.names.value(t, change, stored);
                    t.get_texts(
                        "patron-batch-change-field",
                        &[("field", &field), ("value", &value)],
                    )
                };
                vec![part(
                    PatronPart::AdditionalFields,
                    Some((said(before), said(after))),
                )]
            }
            PatronChange::Category(_) => {
                let (Ok(was), Ok(became)) = (
                    serde_json::from_str::<CategoryValue>(before),
                    serde_json::from_str::<CategoryValue>(after),
                ) else {
                    return vec![part(PatronPart::Category, None)];
                };
                let named = |value: &CategoryValue| self.names.category(t, value.category);
                let mut parts = vec![part(
                    PatronPart::Category,
                    Some((named(&was), named(&became))),
                )];
                if let (Some(was), Some(became)) = (was.expires, became.expires)
                    && was != became
                {
                    let days = (was.to_string(), became.to_string());
                    parts.push(part(PatronPart::Expires, Some(days)));
                }
                if became.notices.is_some() {
                    parts.push(part(PatronPart::CategoryNotices, None));
                }
                parts
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_field_is_none_and_a_bad_one_is_refused() {
        assert_eq!(day(" "), Ok(None));
        assert!(day("31/12/2027").is_err());
        assert_eq!(chosen("7"), Ok(Some(7)));
        assert!(chosen("x").is_err());
    }

    #[test]
    fn the_button_of_the_preview_sends_only_the_field_marked() {
        let pairs = [
            ("csrf", "token"),
            ("way", "cards"),
            ("cards", "1\r\n2"),
            ("what", "field-3"),
            ("value-3", "8A"),
            ("value-4", "other"),
            ("clear-5", "1"),
            ("unknown", "x"),
        ];
        let pairs = pairs.map(|(name, value)| (name.to_owned(), value.to_owned()));
        let sent = NewForm::from_pairs(pairs.to_vec()).again();
        let sent: Vec<_> = sent.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
        assert_eq!(
            sent,
            [
                ("way", "cards"),
                ("cards", "1\r\n2"),
                ("what", "field-3"),
                ("value-3", "8A")
            ]
        );
    }
}
