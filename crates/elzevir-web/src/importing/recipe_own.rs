// SPDX-License-Identifier: GPL-3.0-or-later
//! What a person chooses for the titles' own table: the destination of each
//! column, a link by its name included, the separator of its values and the
//! column that identifies a row (spec `import-recipe.md`, "Writing links",
//! point 11). Headers and choices, never a cell.
use elzevir_app::import::recipe::own_links::{self, LOCAL, OwnLink, UNCONTROLLED};
use elzevir_app::import::recipe::ready::CopiesAt;
use elzevir_app::import::recipe::{Column, Recipe};
use elzevir_web_templates::{CopyChoiceView, OwnLinkView, RecipeKeyOption, RecipeSubjectColumn};
use std::collections::BTreeMap;

/// Takes the choices out of the form and applies the ones it has. The
/// rehearsal checks the recipe they make.
pub(super) fn choose(
    recipe: &mut Recipe,
    fields: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let invalid = || "invalid recipe form".to_owned();
    let subject = recipe.mapping.subject;
    let positions: Vec<usize> = recipe
        .mapping
        .columns
        .iter()
        .map(|decision| decision.position)
        .collect();
    let mut targets = BTreeMap::new();
    for position in positions {
        if let Some(target) = fields.remove(&format!("target-{position}")) {
            targets.insert(position, target.trim().to_owned());
        }
        if let Some(separator) = fields.remove(&format!("separator-{position}")) {
            let mut letters = separator.chars();
            let separator = letters.next();
            if letters.next().is_some() {
                return Err(invalid());
            }
            recipe
                .source
                .separate(subject, position, separator)
                .map_err(|error| error.to_string())?;
        }
    }
    recipe.choose_targets(&targets);
    if let Some(key) = fields.remove("key") {
        // The form offers it only for a table nothing else refers to.
        let [member] = recipe.source.members.as_mut_slice() else {
            return Err(invalid());
        };
        member.primary_key = if key.is_empty() {
            None
        } else {
            let positions = key.split('+').map(str::parse).collect::<Result<_, _>>();
            Some(positions.map_err(|_| invalid())?)
        };
    }
    Ok(())
}

/// Takes the branch and the policy of every copy out of the form, after every
/// column has its destination.
pub(super) fn choose_copies(recipe: &mut Recipe, fields: &mut BTreeMap<String, String>) {
    let branch = fields.remove("branch");
    let policy = fields.remove("policy");
    let shown = recipe.copy_choices().unwrap_or_default();
    // A list the page did not show is left as it is.
    let chosen = CopiesAt {
        branch: branch.or(shown.branch).unwrap_or_default(),
        policy: policy.or(shown.policy).unwrap_or_default(),
    };
    recipe.choose_copies(&chosen);
}

/// A list of names for every copy. A chosen name this library does not have
/// stays on the list, so that sending the page back does not drop it.
pub(super) fn copy_choice(
    chosen: Option<String>,
    mut names: Vec<String>,
) -> Option<CopyChoiceView> {
    let chosen = chosen?;
    if !chosen.is_empty() && !names.contains(&chosen) {
        names.push(chosen.clone());
    }
    Some(CopyChoiceView { names, chosen })
}

/// The columns of the titles' table with what is chosen for each.
pub(super) fn columns(recipe: &Recipe, headers: &[Column]) -> Vec<RecipeSubjectColumn> {
    let choices = recipe.mapping.columns.iter();
    choices
        .map(|decision| {
            let position = decision.position;
            let column = headers.iter().find(|column| column.position == position);
            RecipeSubjectColumn {
                position,
                header: column
                    .map(|column| column.header.clone())
                    .unwrap_or_default(),
                target: recipe.shown_target(position),
                link: recipe.named_link(position).as_ref().map(view),
                separator: column
                    .and_then(|column| column.separator)
                    .map(String::from)
                    .unwrap_or_default(),
            }
        })
        .collect()
}

/// Every link a column can give.
pub(super) fn offered() -> Vec<OwnLinkView> {
    own_links::offered().iter().map(view).collect()
}

/// What can identify a row; `None` when other tables refer to this one.
pub(super) fn keys(recipe: &Recipe) -> Option<Vec<RecipeKeyOption>> {
    let [member] = recipe.source.members.as_slice() else {
        return None;
    };
    let chosen = member.primary_key.as_deref().unwrap_or_default();
    let option = |columns: &[usize]| {
        let header = |position: &usize| {
            let column = member.columns.iter().find(|one| one.position == *position);
            column.map_or("?", |column| column.header.as_str())
        };
        let positions: Vec<String> = columns.iter().map(usize::to_string).collect();
        RecipeKeyOption {
            value: positions.join("+"),
            headers: columns.iter().map(header).collect::<Vec<_>>().join(" + "),
            chosen: columns == chosen,
        }
    };
    let single = member
        .columns
        .iter()
        .map(|column| option(&[column.position]));
    let several = (chosen.len() > 1).then(|| option(chosen));
    Some(several.into_iter().chain(single).collect())
}

/// A link with the words that say it.
fn view(link: &OwnLink) -> OwnLinkView {
    let mut code = None;
    let words = match link {
        OwnLink::Contribution { kind, main } => {
            let role = if *main {
                "import-recipe-own-main"
            } else {
                "import-recipe-own-contribution"
            };
            vec![role, kind_key(kind)]
        }
        OwnLink::Subject { kind, list } => {
            let mut words = vec!["import-recipe-own-subject", kind_key(kind)];
            match list.as_deref() {
                None => words.push("import-recipe-own-undecided"),
                Some(LOCAL) => words.push("import-recipe-own-local"),
                Some(UNCONTROLLED) => words.push("import-recipe-own-uncontrolled"),
                Some(other) => code = Some(other.to_owned()),
            }
            words
        }
        OwnLink::Place => vec!["import-recipe-link-place"],
        OwnLink::Publisher => vec!["import-recipe-link-publisher"],
        OwnLink::Note => vec!["import-recipe-link-note"],
    };
    OwnLinkView {
        name: link.name(),
        words,
        list: code,
    }
}

/// The word for an agent or subject kind.
fn kind_key(kind: &str) -> &'static str {
    match kind {
        "person" => "staff-agent-person",
        "organization" => "staff-agent-organization",
        "meeting" => "staff-agent-meeting",
        "family" => "staff-agent-family",
        "place" => "staff-subject-place",
        "title" => "staff-subject-title",
        "genre_form" => "staff-subject-genre-form",
        "temporal" => "staff-subject-temporal",
        // The kinds come from a closed list.
        _ => "staff-subject-topic",
    }
}
