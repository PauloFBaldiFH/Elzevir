// SPDX-License-Identifier: GPL-3.0-or-later
//! The focused block as a form, every field in its section (docs/specs/catalog/editing.md,
//! items 25 to 32; bibframe-completo.md, items 24 to 26).

use askama::Template;

use crate::{
    ComparedValue, DetailCell, DetailValue, FieldValue, I18n, MissingMark, StationSources,
    TemplateChoice,
};

/// The form of one Work or one Instance.
#[derive(Template)]
#[template(path = "staff_record_form.html")]
pub struct RecordForm<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Where the edit is sent.
    pub endpoint: String,
    /// The version the form was read at.
    pub version: i64,
    /// Every field, by section, filled or not.
    pub sections: Vec<FormSection>,
    /// Where the block's history is read, for a Work or an Instance
    /// (docs/specs/catalog/history.md).
    pub history: Option<String>,
    /// For an authority's block, what saving changes and where else it is identified
    /// (docs/specs/catalog/authorities.md).
    pub authority: Option<AuthorityNote>,
    /// For the record of a book a partner library lent, whose it is
    /// (docs/specs/circulation/interlibrary-loan.md, item 33).
    pub borrowed: Option<String>,
    /// The record template the form is drawn by, and the choice of another
    /// (docs/specs/catalog/record-templates.md, items 1b and 4).
    pub lens: Option<FormLensBar>,
    /// What the block misses, for the mark on its heading, read again with the form
    /// (docs/specs/catalog/quality-rules.md, item 18).
    pub missing: Option<MissingMark>,
}

/// The names of the fields of `sections` that have a value and are out of sight
/// (docs/specs/catalog/record-templates.md, item 6).
fn outside<'a>(t: &I18n, sections: impl IntoIterator<Item = &'a FormSection>) -> Vec<String> {
    sections
        .into_iter()
        .filter(|section| section.out)
        .flat_map(|section| &section.fields)
        .filter(|field| field.filled())
        .map(|field| field.label(t))
        .collect()
}

impl RecordForm<'_> {
    fn outside(&self) -> Vec<String> {
        outside(self.t, &self.sections)
    }

    /// Whether the form is long enough to have an index of its groups.
    fn indexed(&self) -> bool {
        self.sections.len() > 1
    }
}

/// What an authority's block says before its field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityNote {
    /// How many Works and records saving changes, in the screen's language.
    pub reach: String,
    /// Its identifiers in other datasets.
    pub identifiers: Vec<IdentifierChip>,
    /// The authorities it leads to, by relation, those there are
    /// (docs/specs/catalog/authorities.md, items 77 and 78).
    pub relatives: Vec<RelativesLine>,
    /// Whether it leads to more than those lines hold.
    pub more_relatives: bool,
    /// Its own page, with its notes (docs/specs/catalog/authorities.md, item 106).
    pub page: String,
    /// Its History page (docs/specs/catalog/history.md, section 8).
    pub history: String,
    /// How many Works saving changes, sent back with the edit (item 47).
    pub works: usize,
    /// How the Works name it and what else shows it (items 42 to 44).
    pub impact: ImpactNote,
    /// Where the dialog that corrects the name in one Work only is, when more than one
    /// Work names it (docs/specs/catalog/authorities.md, item 49).
    pub in_work: Option<String>,
    /// What the button says, with the reach (item 45).
    pub submit: String,
}

/// Other authorities that one leads to, on one line of its block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelativesLine {
    /// The Fluent key of what they are to it.
    pub label_key: &'static str,
    /// Whether each leads to the next, as in a way down the tree.
    pub path: bool,
    /// The heading of each and the address of its records.
    pub links: Vec<(String, String)>,
}

/// The reach of an authority in the screen's language, in its block and in the merge
/// dialog (docs/specs/catalog/authorities.md, items 42 to 44 and 48).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImpactNote {
    /// How many Works have it in each role; empty when none names it.
    pub roles: String,
    /// The subscriptions, order lines and library lists that show the name, if any.
    pub elsewhere: Option<String>,
    /// In how many Works the same name is an authority apart on the other side, if any.
    pub same_name: Option<String>,
    /// Some of the Works.
    pub sample: Vec<ImpactLine>,
    /// Where the other Works are, with what the link says, when there are more.
    pub more: Option<(String, String)>,
}

/// A Work of the sample.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImpactLine {
    /// Its title.
    pub title: String,
    /// Its date, when catalogued, and its roles.
    pub detail: String,
}

/// An identifier of an authority in another dataset, shown as a chip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentifierChip {
    /// The dataset, such as `VIAF`, or the identifier itself when no dataset is known.
    pub label: String,
    /// The identifier as stored.
    pub value: String,
    /// Where it opens, for an identifier that is a web address.
    pub href: Option<String>,
}

/// The LC relators offered by the form's relator cells (docs/specs/catalog/editing.md,
/// item 45).
#[derive(Template)]
#[template(path = "staff_relators.html")]
pub struct RelatorList {
    /// The id the form's relator cells name.
    pub id: &'static str,
    /// Each relator: its code as the value, its term as the label.
    pub options: Vec<FormOption>,
}

/// The history of a Work or an Instance (docs/specs/catalog/history.md).
#[derive(Template)]
#[template(path = "staff_history.html")]
pub struct History<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Its lines, newest first.
    pub lines: Vec<HistoryLine>,
}

/// The source rows an import kept for an Instance (docs/specs/catalog/import-recipe.md,
/// Keeping preserved cells and lineage, point 7).
#[derive(Template)]
#[template(path = "staff_import_origin.html")]
pub struct ImportOriginPanel<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Its rows, newest import first.
    pub rows: Vec<OriginLine>,
}

/// One source row of the "Import origin" panel, as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginLine {
    /// When the import started, as stored (`YYYY-MM-DDTHH:MM:SSZ`).
    pub at: String,
    /// When, as shown.
    pub when: String,
    /// The staff member who ran it.
    pub who: String,
    /// The origin named when the batch was staged.
    pub origin: String,
    /// The row identity, each key header with its value.
    pub identity: Vec<(String, String)>,
    /// The preserved cells, each header with its value.
    pub preserved: Vec<(String, String)>,
}

/// One line of a history, its texts already in the screen's language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryLine {
    /// When, as stored (`YYYY-MM-DDTHH:MM:SSZ`); empty when not kept.
    pub at: String,
    /// When, as shown.
    pub when: String,
    /// Who.
    pub who: String,
    /// What.
    pub what: String,
    /// Where to undo it, for the last change of the block (undo.md, item 25).
    pub undo: Option<String>,
}

/// The choice of the record template above the fields of a form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormLensBar {
    /// By the kind of record, every field, and each template that is on.
    pub choices: Vec<TemplateChoice>,
    /// Where the choice is remembered, for a stored record.
    pub remember: Option<String>,
    /// The Instance of that record, which an edit of its Work names too.
    pub instance: Option<i64>,
    /// Which templates are for the record equally, when that is why every field shows.
    pub tied: Option<String>,
    /// What the button that shows the other fields says; none when all show.
    pub show_all: Option<String>,
}

/// One section of a form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormSection {
    /// Message key of its heading; `None` for a form of one section, and for one that the
    /// library named.
    pub heading_key: Option<&'static str>,
    /// Its name, when a record template gave it.
    pub name: Option<String>,
    /// Whether it starts folded.
    pub folded: bool,
    /// Whether the record template leaves its fields out of sight.
    pub out: bool,
    /// Its fields, in order.
    pub fields: Vec<FormField>,
}

/// One field of the form: one change of the edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormField {
    /// The change's name in the edit (`Title`, `Identifiers`).
    pub change: &'static str,
    /// The field name refusals use (`title`, `identifiers`).
    pub error: &'static str,
    /// Message key of the label.
    pub label_key: &'static str,
    /// The input.
    pub input: FormInput,
    /// The BIBFRAME property whose statements the field holds; empty for a typed part.
    pub property: &'static str,
    /// The property's label in the ontology, shown in the interface's language in place of
    /// `label_key`'s message.
    pub ontology_label: &'static str,
    /// The ontology's term, shown beside the label; empty for what is no property.
    pub term: &'static str,
    /// Whether the value came from the previous record and is not confirmed yet
    /// (docs/specs/catalog/record-creation.md, item 17).
    pub inherited: Option<&'static str>,
    /// Whether the library expects a value here and there is none
    /// (docs/specs/catalog/quality-rules.md, item 17).
    pub expected: bool,
    /// Whether the record template keeps it under "More fields" of its section.
    pub tucked: bool,
    /// What the record template says of it.
    pub asked: FieldAsked,
}

/// What the record template says of a field (docs/specs/catalog/record-templates.md, items
/// 9b, 18 and 18c).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FieldAsked {
    /// The library's own name.
    pub name: Option<String>,
    /// The library's help, under the field.
    pub help: Option<String>,
    /// Message key of how much it is asked for, when it is.
    pub demand: Option<&'static str>,
    /// Whether the value it has is the template's starting one.
    pub started: bool,
    /// Where its value comes from, when the template says: `official`, `list:3`, or
    /// `kinds:person,family`.
    pub source: Option<String>,
    /// Whether it takes one value only.
    pub single: bool,
}

impl FormSection {
    /// What its heading says; empty for a section without one.
    #[must_use]
    pub fn heading(&self, t: &I18n) -> String {
        match (&self.name, self.heading_key) {
            (Some(name), _) => name.clone(),
            (None, Some(key)) => t.get(key),
            (None, None) => String::new(),
        }
    }

    /// Its fields that show at once.
    fn at_hand(&self) -> impl Iterator<Item = &FormField> {
        self.fields.iter().filter(|field| !field.tucked)
    }

    /// What the heading of its `count` tucked fields says.
    fn more(t: &I18n, count: usize) -> String {
        t.get_numbers(
            "form-lens-more",
            &[("count", count.try_into().unwrap_or(u64::MAX))],
        )
    }

    /// Its fields under "More fields".
    fn tucked(&self) -> Vec<&FormField> {
        self.fields.iter().filter(|field| field.tucked).collect()
    }

    /// Whether one of its fields holds a value, which the form's index marks
    /// (docs/specs/catalog/editing.md, item 65).
    #[must_use]
    pub fn filled(&self) -> bool {
        self.fields.iter().any(FormField::filled)
    }
}

impl FormField {
    /// Whether it has a value. A Work without a classification shows one row to fill, with
    /// its scheme chosen.
    fn filled(&self) -> bool {
        match &self.input {
            FormInput::Rows { rows, .. } if self.change == "Classifications" => rows
                .iter()
                .flatten()
                .any(|cell| cell.column.name != "scheme" && !cell.value.is_empty()),
            input => input.filled(),
        }
    }

    /// The label shown: the library's own, when the record template has one.
    #[must_use]
    pub fn label(&self, t: &I18n) -> String {
        (self.asked.name.clone()).unwrap_or_else(|| self.official(t))
    }

    /// The label without the library's: the ontology's for a property, the interface's for a
    /// typed part.
    #[must_use]
    pub fn official(&self, t: &I18n) -> String {
        if self.ontology_label.is_empty() {
            t.get(self.label_key)
        } else {
            t.ontology(self.property, self.ontology_label)
        }
    }
}

/// A form that creates: a new family (Work and Instance) or a new Instance of a Work
/// (docs/specs/catalog/record-creation.md, items 13 to 18).
#[derive(Template)]
#[template(path = "staff_new_record.html")]
pub struct NewRecordForm<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Where the new record is sent.
    pub endpoint: String,
    /// `family` or `instance`: how the script shapes the body.
    pub create: &'static str,
    /// Message key of the form's heading.
    pub heading_key: &'static str,
    /// Message key of the button that sends it.
    pub submit_key: &'static str,
    /// The blocks being created, in order.
    pub parts: Vec<FormPart>,
    /// The capture station, when sources or photo intake are configured
    /// (docs/specs/catalog/capture-station.md, items 1 to 6).
    pub station: Option<DraftStation>,
    /// The approved draft the form was filled from (items 11 and 12).
    pub draft: Option<DraftNote>,
    /// The search of authority sources in the "+ Authority" form, when authority sources
    /// are configured (docs/specs/catalog/authority-sources.md, items 16 to 19).
    pub authority_station: Option<AuthorityStation>,
    /// How the new Work stands to a stored one, in the "+ Work" form
    /// (docs/specs/catalog/record-creation.md, item 24).
    pub relation: Option<RelationChoice>,
    /// The content types the form may start with, for a new family of a library that
    /// keeps default values (docs/specs/catalog/record-creation.md, item 41).
    pub starts: Vec<StartOption>,
    /// The record template the form is drawn by, and the choice of another
    /// (docs/specs/catalog/record-templates.md, items 1b and 4).
    pub lens: Option<FormLensBar>,
    /// Whether the operator may keep the form's values as defaults (item 38).
    pub keeps_defaults: bool,
}

/// A content type a new family may start with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartOption {
    /// Its code in the official list.
    pub content: String,
    /// Its name.
    pub label: String,
    /// Whether the form shown started with it.
    pub chosen: bool,
}

impl NewRecordForm<'_> {
    fn outside(&self) -> Vec<String> {
        outside(self.t, self.parts.iter().flat_map(|part| &part.sections))
    }

    /// Whether the form is long enough to have an index of its groups.
    fn indexed(&self) -> bool {
        self.parts
            .iter()
            .map(|part| part.sections.len())
            .sum::<usize>()
            > 1
    }
}

/// The choice of how a new Work stands to the stored Work it was opened from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationChoice {
    /// The stored Work's title.
    pub work_title: String,
    /// The choices, the first checked.
    pub options: Vec<RelationOption>,
}

/// One way a new Work can stand to a stored one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelationOption {
    /// The BIBFRAME property, which the form sends.
    pub property: &'static str,
    /// Message key of its name.
    pub label_key: &'static str,
    /// Message key of what choosing it does.
    pub hint_key: &'static str,
}

/// The search of authority sources under the "+ Authority" form's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityStation {
    /// The authority servers the operator's search asks, and their choice.
    pub sources: StationSources,
}

/// What "Approve" puts in the "+ Authority" form's row (fontes-de-autoridade.md, item 19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityApproval {
    /// The class, as the row's select names it.
    pub kind: &'static str,
    /// The heading.
    pub heading: String,
    /// The kinds of its subdivisions, as the row's pieces name them, separated by spaces
    /// (editing.md, item 53).
    pub subdivisions: String,
    /// The control number, possibly empty.
    pub identifier: String,
    /// The source's name.
    pub source: String,
    /// Localized prompts displayed separately from the source's own text.
    pub review: String,
}

/// The capture station of a new family's form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftStation {
    /// The institution has enabled reading title and cataloging pages.
    pub photos: bool,
    /// The servers the operator's search asks, and their choice; `None` when the library
    /// has none.
    pub sources: Option<StationSources>,
    /// The ISBN the search starts with.
    pub isbn: String,
    /// Whether the station opens and searches at once (a scanned ISBN, item 6).
    pub auto: bool,
}

/// The approved draft behind a new family's form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftNote {
    /// The key the creation sends back.
    pub key: String,
    /// The source's name.
    pub source: String,
    /// ISBNs of the draft the catalog already has, as 13 digits.
    pub duplicates: Vec<String>,
    /// The title of the stored Work the new Instance goes under.
    pub work: Option<String>,
    /// Whether it is a basic record, which no library catalogued (item 35c there).
    pub basic: bool,
    /// What the record says and this catalog has no place for, by the names of the
    /// properties (docs/specs/catalog/copy-cataloging.md, item 33c).
    pub left_out: Option<String>,
}

/// One source's answer in the capture station (item 5).
#[derive(Template)]
#[template(path = "staff_draft_answer.html")]
pub struct DraftAnswer<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What the source answered.
    pub outcome: DraftOutcome,
    /// Its drafts, joined with those of the other sources of the search.
    pub joined: Option<JoinedLines>,
}

/// What one source answered, as the station shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftOutcome {
    /// Drafts found.
    Found {
        /// "N found", in the interface's language.
        total: String,
        /// The page's drafts.
        drafts: Vec<DraftLine>,
        /// Records of the page that could not be read.
        skipped: u32,
        /// Records of the page the server announced and did not send.
        missing: u32,
        /// When it came, for an answer kept from an earlier search.
        kept: Option<String>,
        /// The fields the server does not search by, in words.
        loosened: Option<String>,
        /// The next page, when there is one.
        next_page: Option<u32>,
    },
    /// The source has nothing for the query.
    Nothing {
        /// When it said so, for an answer kept from an earlier search.
        kept: Option<String>,
        /// The fields the server does not search by, in words.
        loosened: Option<String>,
    },
    /// No answer in time.
    NoResponse(String),
    /// The source refused, with its message.
    Refused(String),
}

/// The lines of a search that an answer changed (copy-cataloging.md, items 23 to 24b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinedLines {
    /// The search, which the next pages name.
    pub search: String,
    /// The new lines and the ones with other records now.
    pub lines: Vec<JoinedLine>,
    /// The lines that went away.
    pub gone: Vec<String>,
}

/// The records of one edition, from one source or more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinedLine {
    /// Its identifier in the page.
    pub id: String,
    /// The sum of its completeness, which puts it in order.
    pub points: u32,
    /// The most complete record.
    pub best: JoinedRecord,
    /// The others.
    pub others: Vec<JoinedRecord>,
    /// What the library already has of it.
    pub library: Vec<LibraryNote>,
    /// "N records from N sources", in the interface's language.
    pub sources: String,
}

/// A stored record that a line may be, or belong to (copy-cataloging.md, items 26 to 28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryNote {
    /// Fluent key of why it is here.
    pub why_key: &'static str,
    /// The title of the stored Instance.
    pub title: String,
    /// Its main contributor and date.
    pub details: String,
    /// The page of its family.
    pub page: String,
    /// What can be done with it.
    pub offer: Option<LibraryOffer>,
    /// The address of the comparison with it.
    pub comparison: Option<String>,
}

/// A record found beside the stored one (copy-cataloging.md, items 25 and 25a).
#[derive(Template)]
#[template(path = "staff_draft_comparison.html")]
pub struct DraftComparison<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Where the marked parts are sent.
    pub endpoint: String,
    /// The key of the draft.
    pub draft: String,
    /// The title of the stored Instance.
    pub title: String,
    /// The Work, and the Instance when it is the same one.
    pub blocks: Vec<ComparedBlock>,
}

/// One block of the two records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComparedBlock {
    /// `work` or `instance`.
    pub name: &'static str,
    /// The version of the stored block, which the command names.
    pub version: i64,
    /// Its parts that either record says.
    pub rows: Vec<BesideRow>,
}

impl ComparedBlock {
    /// Whether the record found has something to add.
    #[must_use]
    pub fn gains(&self) -> bool {
        self.rows.iter().any(BesideRow::gains)
    }
}

/// One part of the two records, side by side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BesideRow {
    /// The part's name in the command.
    pub name: String,
    /// Its label.
    pub label: String,
    /// Fluent key of how the two stand.
    pub standing_key: &'static str,
    /// What the stored record says.
    pub here: Vec<FieldValue>,
    /// What the record found says, and what of it completing adds.
    pub there: Vec<ComparedValue>,
}

impl BesideRow {
    /// Whether completing adds something here.
    #[must_use]
    pub fn gains(&self) -> bool {
        self.there.iter().any(|said| said.added)
    }
}

/// Where a record can go in the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryOffer {
    /// Its Instance under a stored Work.
    Instance {
        /// The Work.
        work: i64,
        /// Whether title, contributor and language are the same, so that a key brings it.
        likely: bool,
    },
    /// Another Work of the same family.
    Expression {
        /// An Instance of the stored Work.
        beside: i64,
    },
}

/// One record of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinedRecord {
    /// What the list shows and approves.
    pub draft: DraftLine,
    /// The name of its source.
    pub source: String,
    /// The sum of its completeness and what it counts, in words.
    pub completeness: String,
}

/// One draft in the station's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftLine {
    /// The key "Approve" sends.
    pub key: String,
    /// Title and statement of responsibility.
    pub title: String,
    /// Author, edition and publication, joined.
    pub details: String,
    /// ISBNs, joined.
    pub isbns: String,
    /// For an authority draft, what "Approve" fills the row with instead of a key.
    pub authority: Option<AuthorityApproval>,
}

/// The fields of one block of a new record: every field of the entity, by section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormPart {
    /// `work` or `instance`: the key of the block in the body.
    pub name: &'static str,
    /// Message key of the block's heading.
    pub heading_key: &'static str,
    /// The fields, by section.
    pub sections: Vec<FormSection>,
}

/// How a field is entered, and how the script turns it into JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormInput {
    /// One line; `required` sends a string, otherwise an empty line clears the field.
    Text {
        /// The stored value.
        value: String,
        /// Whether it cannot be cleared.
        required: bool,
    },
    /// Several lines; empty clears the field.
    LongText {
        /// The stored value.
        value: String,
    },
    /// One choice.
    Select {
        /// The stored choice, empty when none.
        value: String,
        /// The choices.
        options: Vec<FormOption>,
    },
    /// A list of rows, each sent as one object.
    Rows {
        /// The stored rows.
        rows: Vec<Vec<FormCell>>,
        /// A new row.
        blank: Vec<FormCell>,
    },
    /// A list of single values, sent as an array of strings.
    Values {
        /// The stored values.
        values: Vec<String>,
        /// What each value can be, one of an official list (complete-bibframe.md, item 13).
        options: Vec<FormOption>,
    },
    /// Zero or more values the cataloguer types, one per line.
    Texts {
        /// The stored values.
        values: Vec<String>,
        /// Most characters of one value.
        max_length: usize,
    },
    /// A yes or no, sent as `true` or `false`.
    Check {
        /// The stored value.
        checked: bool,
    },
    /// Several values sent together as one object.
    Group {
        /// Its parts, with their stored values.
        cells: Vec<FormCell>,
    },
}

impl FormInput {
    /// Whether it holds a value.
    #[must_use]
    pub fn filled(&self) -> bool {
        match self {
            Self::Text { value, .. } | Self::LongText { value } | Self::Select { value, .. } => {
                !value.is_empty()
            }
            Self::Rows { rows, .. } => !rows.is_empty(),
            Self::Values { values, .. } | Self::Texts { values, .. } => !values.is_empty(),
            Self::Check { checked } => *checked,
            Self::Group { cells } => cells.iter().any(|cell| !cell.value.is_empty()),
        }
    }
}

/// One column of a row or part of a group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormColumn {
    /// Its name in the JSON object.
    pub name: &'static str,
    /// Message key of its label.
    pub label_key: &'static str,
    /// How it is entered.
    pub kind: ColumnKind,
    /// Whether an empty value is sent as `null`.
    pub optional: bool,
}

/// One column of one row, with its value (`true` or `false` for a check).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormCell {
    /// The column.
    pub column: FormColumn,
    /// Its value in this row.
    pub value: String,
    /// For the column of a nested resource's statements, its lines (editing.md, item 57).
    pub details: DetailCell,
}

impl FormCell {
    /// Whether its column is a select whose options have icons.
    #[must_use]
    pub fn has_icons(&self) -> bool {
        matches!(&self.column.kind, ColumnKind::Select(options)
            if options.iter().any(|option| option.icon.is_some()))
    }

    /// The subdivisions of a subject row, each its kind's form name and its text, read
    /// from the value [`FormCell::pieces_value`] wrote.
    #[must_use]
    pub fn pieces(&self) -> Vec<(&str, &str)> {
        self.value
            .split(PIECE_SEPARATOR)
            .filter(|piece| !piece.is_empty())
            .map(|piece| piece.split_once(KIND_SEPARATOR).unwrap_or(("topic", piece)))
            .collect()
    }

    /// The value of a subject row's subdivisions cell: each kind's form name and text.
    #[must_use]
    pub fn pieces_value<'a>(pieces: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
        pieces
            .into_iter()
            .map(|(kind, text)| format!("{kind}{KIND_SEPARATOR}{text}"))
            .collect::<Vec<_>>()
            .join(&PIECE_SEPARATOR.to_string())
    }

    /// The option a coded cell shows: its value when the list has it, else `*` ("Other…").
    #[must_use]
    pub fn coded_choice(&self) -> &str {
        match &self.column.kind {
            ColumnKind::Coded(options)
                if !options.iter().any(|option| option.value == self.value) =>
            {
                "*"
            }
            _ => &self.value,
        }
    }

    /// The icon of the chosen option, empty when it has none.
    #[must_use]
    pub fn icon(&self) -> &'static str {
        match &self.column.kind {
            ColumnKind::Select(options) => options
                .iter()
                .find(|option| option.value == self.value)
                .and_then(|option| option.icon)
                .unwrap_or_default(),
            _ => "",
        }
    }
}

/// Between two subdivisions in a subdivisions cell's value: a character no heading holds.
const PIECE_SEPARATOR: char = '\u{1e}';
/// Between a subdivision's kind and its text.
const KIND_SEPARATOR: char = '\u{1f}';

/// How a column is entered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnKind {
    /// Free text.
    Text,
    /// One of `options`.
    Select(Vec<FormOption>),
    /// Yes or no.
    Check,
    /// A whole number, sent as a number (`null` when empty).
    Number,
    /// The statements of a nested resource, as named lines (editing.md, item 57).
    Details,
    /// Not shown: what the row was drawn from, sent back as it is.
    Hidden,
    /// Not shown: the number of the stored entity chosen from the suggestions, sent as a
    /// number (`null` when none was chosen; editing.md, item 43).
    Chosen,
    /// Free text offered the values of the page's `<datalist>` with this id, such as the
    /// LC relators (editing.md, item 45).
    Listed(&'static str),
    /// A subject's subdivisions as typed pieces, each with one of these kinds
    /// (editing.md, item 46).
    Subdivisions(Vec<FormOption>),
    /// Not shown: the control number of an authority record approved from a source,
    /// sent as the heading's one link, nothing when empty (editing.md, item 54).
    Approved,
    /// Free text with its label shown beside it, and this message as the example
    /// inside, for a short value that means nothing alone, such as an edition `23`
    /// (editing.md, item 50).
    Labelled(&'static str),
    /// One of `options`, or "Other…" with a code typed, such as the source code of a
    /// classification scheme (editing.md, item 49). The value sent is the code.
    Coded(Vec<FormOption>),
    /// The host a kept "Contained in" row names, shown as the value's text and sent as
    /// nothing (parts-and-host.md, item 21).
    HostKept,
    /// The button that chooses a record as the host of a new "Contained in" row, and the
    /// title of the one chosen (parts-and-host.md, item 21).
    HostChooser,
}

/// One choice of a select.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormOption {
    /// The value sent.
    pub value: String,
    /// The label shown, in the interface language.
    pub label: String,
    /// The symbol of its icon in `/static/elzevir-icons.svg`, shown beside the select
    /// while it is chosen (docs/specs/catalog/complete-bibframe.md, item 14).
    pub icon: Option<&'static str>,
}
