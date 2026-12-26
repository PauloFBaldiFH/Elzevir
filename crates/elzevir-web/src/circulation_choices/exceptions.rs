// SPDX-License-Identifier: GPL-3.0-or-later
//! The exceptions of a choice for a branch or a patron category, under the choice itself
//! (docs/specs/operations/policy-choices.md, items 109 to 113).

use elzevir_app::circulation_settings::{ChoiceException, PolicyLevel, allows};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronCategoryId;
use elzevir_web_templates::{ChoiceExceptionShown, ChoiceExceptionsShown, ExceptionLevelShown};

use super::{
    ActiveSession, AppState, Arc, Choice, ChoiceKey, ChoiceType, ChoiceValue,
    CirculationSettingsCommand, CirculationSettingsError, CirculationSettingsStore, Deserialize,
    Form, HeaderMap, I18n, Impact, IntoResponse, PAGE, Redirect, Response, Shown, State,
    StatusCode, Unasked, amount_field, anchor, choice_permission, counts, open, page, read,
    refusal_text, tokens_match, value_of, value_text,
};
use crate::circulation_rules::Names;

/// The fields of the form of the exceptions of a choice.
#[derive(Deserialize)]
pub(crate) struct ExceptionFields {
    csrf: String,
    row_version: i64,
    choice: String,
    /// `b` or `c`, for a branch or a patron category, and its id.
    #[serde(default)]
    level: String,
    #[serde(default)]
    value: String,
    #[serde(default)]
    amount: String,
    #[serde(default)]
    reason: String,
    /// The button of a line that removes its exception: the level, in place of `level`.
    #[serde(default)]
    remove: String,
    /// `preview` or `save`.
    #[serde(default)]
    action: String,
}

/// What the person typed in the form of a choice, kept when the page comes back, with the
/// preview they asked for.
pub(super) struct Tried {
    choice: ChoiceKey,
    level: Option<PolicyLevel>,
    value: Option<ChoiceValue>,
    amount: String,
    reason: String,
    impact: Option<Impact>,
}

/// The value a level has in the form.
fn level_code(level: PolicyLevel) -> String {
    match level {
        PolicyLevel::Branch(BranchId(id)) => format!("b{id}"),
        PolicyLevel::Category(PatronCategoryId(id)) => format!("c{id}"),
    }
}

/// The level of a value of the form.
fn level_of(code: &str) -> Option<PolicyLevel> {
    if let Some(id) = code.strip_prefix('b') {
        return id.parse().ok().map(|id| PolicyLevel::Branch(BranchId(id)));
    }
    let id = code.strip_prefix('c')?.parse().ok()?;
    Some(PolicyLevel::Category(PatronCategoryId(id)))
}

/// Whom an exception is for, in words.
fn level_text(t: &I18n, names: &Names, level: PolicyLevel) -> String {
    match level {
        PolicyLevel::Branch(id) => {
            t.get_with("choice-level-branch", "name", &names.branch(t, Some(id)))
        }
        PolicyLevel::Category(id) => t.get_with(
            "choice-level-category",
            "name",
            &names.category(t, Some(id)),
        ),
    }
}

/// The exceptions of `choice` and their form; `None` for a choice that has none.
pub(super) fn shown(
    t: &I18n,
    names: &Names,
    shown: &Shown,
    (choice, in_force): (ChoiceKey, ChoiceValue),
) -> Option<ChoiceExceptionsShown> {
    let branches = allows(choice, PolicyLevel::Branch(BranchId(0)));
    let categories = allows(choice, PolicyLevel::Category(PatronCategoryId(0)));
    if !branches && !categories {
        return None;
    }
    let tried = shown.tried.as_ref().filter(|tried| tried.choice == choice);
    let option = |level: PolicyLevel, name: &str| ExceptionLevelShown {
        code: level_code(level),
        name: name.to_owned(),
        picked: tried.and_then(|tried| tried.level) == Some(level),
    };
    let value = tried
        .and_then(|tried| tried.value.clone())
        .unwrap_or(in_force);
    Some(ChoiceExceptionsShown {
        hint: t.get(if categories {
            "choice-exceptions-hint-both"
        } else {
            "choice-exceptions-hint-branch"
        }),
        lines: shown
            .exceptions
            .iter()
            .filter(|one| one.choice == choice)
            .map(|one| line(t, names, one))
            .collect(),
        branches: names
            .branches
            .iter()
            .filter(|_| branches)
            .map(|branch| option(PolicyLevel::Branch(branch.id), &branch.name))
            .collect(),
        categories: names
            .categories
            .iter()
            .filter(|_| categories)
            .map(|(id, name)| option(PolicyLevel::Category(*id), name))
            .collect(),
        picked: super::picked(&value),
        amount: match (tried, value) {
            (Some(tried), _) => tried.amount.clone(),
            (None, ChoiceValue::MoneyLimit(limit)) => amount_field(t, limit),
            _ => String::new(),
        },
        reason: tried.map(|tried| tried.reason.clone()).unwrap_or_default(),
        previews: matches!(choice.info().value, ChoiceType::MoneyLimit { .. }),
        preview: tried.and_then(|tried| preview(t, names, tried)),
    })
}

fn line(t: &I18n, names: &Names, one: &ChoiceException) -> ChoiceExceptionShown {
    ChoiceExceptionShown {
        code: level_code(one.level),
        level: level_text(t, names, one.level),
        value: value_text(t, one.choice, Some(one.value.clone())),
    }
}

/// What saving the exception tried would touch (item 112).
fn preview(t: &I18n, names: &Names, tried: &Tried) -> Option<String> {
    let (Some(Impact::PatronsOverLimit { now, after }), Some(value), Some(level)) =
        (tried.impact, tried.value.clone(), tried.level)
    else {
        return None;
    };
    let value = value_text(t, tried.choice, Some(value));
    Some(format!(
        "{}: {}",
        level_text(t, names, level),
        counts(t, "choice-preview-debt-limit", now, after, &value)
    ))
}

/// What the fields ask for: the level and the value to save, or no value to remove it.
fn asked(
    fields: &ExceptionFields,
    choice: ChoiceKey,
) -> Result<(PolicyLevel, Option<ChoiceValue>), Unasked> {
    if !fields.remove.is_empty() {
        let level = level_of(&fields.remove).ok_or(Unasked::Malformed)?;
        return Ok((level, None));
    }
    let level = level_of(&fields.level).ok_or(Unasked::Malformed)?;
    value_of(choice, &fields.value, &fields.amount).map(|value| (level, Some(value)))
}

/// The page again with what the person typed, and why it was refused, if it was.
async fn again(
    state: &AppState,
    (session, store): (&ActiveSession, &Arc<dyn CirculationSettingsStore>),
    (fields, choice): (&ExceptionFields, ChoiceKey),
    (impact, refused): (Option<Impact>, Option<String>),
) -> Response {
    let mut shown = match read(store, None, crate::circulation::now(state)).await {
        Ok(shown) => shown,
        Err(response) => return *response,
    };
    shown.tried = Some(Tried {
        choice,
        level: level_of(&fields.level),
        value: value_of(choice, &fields.value, &fields.amount).ok(),
        amount: fields.amount.chars().take(32).collect(),
        reason: fields
            .reason
            .chars()
            .take(elzevir_app::circulation_settings::REASON_MAX_CHARS)
            .collect(),
        impact,
    });
    let refused = refused.map(|message| (StatusCode::UNPROCESSABLE_ENTITY, message));
    page(state, session, &shown, None, refused).await
}

/// `POST /equipe/admin/escolhas/excecao`: saves or removes the exception of a choice for a
/// branch or a patron category, over the version read, or shows what saving it would touch.
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<ExceptionFields>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(key) = ChoiceKey::from_key(&fields.choice) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    // The page offers no button for a choice the account cannot change, as `save` does.
    let needed = choice_permission(key);
    if !session.identity.can(needed) {
        return crate::refusal::lacks(&[needed]);
    }
    let t = &state.inner.i18n;
    let (who, typed) = ((&session, &store), (&fields, key));
    let (level, value) = match asked(&fields, key) {
        Ok(asked) => asked,
        Err(Unasked::Amount(_)) => {
            let message = t.get_with(
                "choices-error-amount",
                "choice",
                &t.get(key.info().question),
            );
            return Box::pin(again(&state, who, typed, (None, Some(message)))).await;
        }
        Err(Unasked::Malformed | Unasked::Number(_) | Unasked::Text(_))
            if fields.level.is_empty() =>
        {
            let message = t.get("choices-error-no-level");
            return Box::pin(again(&state, who, typed, (None, Some(message)))).await;
        }
        Err(Unasked::Malformed | Unasked::Number(_) | Unasked::Text(_)) => {
            return StatusCode::BAD_REQUEST.into_response();
        }
    };
    if let (Some(value), "preview") = (value.clone(), fields.action.as_str()) {
        let reader = Arc::clone(&store);
        let read = move || reader.exception_impact(key, level, value);
        return match tokio::task::spawn_blocking(read).await {
            Ok(Ok(impact)) => Box::pin(again(&state, who, typed, (impact, None))).await,
            _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        };
    }
    let saves = value.is_some();
    let command = command(&fields, Choice(key), level, value);
    let (writer, actor) = (Arc::clone(&store), session.identity.id);
    let result = tokio::task::spawn_blocking(move || writer.change(actor, command))
        .await
        .unwrap_or_else(|error| Err(CirculationSettingsError::Unavailable(error.to_string())));
    match result {
        Ok(()) => {
            let done = if saves { "excecao" } else { "sem-excecao" };
            Redirect::to(&format!("{PAGE}?feito={done}#{}", anchor(key))).into_response()
        }
        Err(CirculationSettingsError::Refused(refusal)) => {
            Box::pin(again(
                &state,
                who,
                typed,
                (None, Some(refusal_text(t, refusal))),
            ))
            .await
        }
        Err(CirculationSettingsError::Busy | CirculationSettingsError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The command that saves `value` for `level`, or with none removes it.
fn command(
    fields: &ExceptionFields,
    choice: Choice,
    level: PolicyLevel,
    value: Option<ChoiceValue>,
) -> CirculationSettingsCommand {
    let row_version = fields.row_version;
    let reason = Some(fields.reason.trim().to_owned()).filter(|reason| !reason.is_empty());
    match value {
        Some(value) => CirculationSettingsCommand::SaveException {
            choice,
            level,
            value,
            row_version,
            reason,
        },
        None => CirculationSettingsCommand::RemoveException {
            choice,
            level,
            row_version,
            reason,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_reads_back_from_the_form() {
        for level in [
            PolicyLevel::Branch(BranchId(3)),
            PolicyLevel::Category(PatronCategoryId(7)),
        ] {
            assert_eq!(level_of(&level_code(level)), Some(level));
        }
        for wrong in ["", "b", "x3", "3", "cx"] {
            assert_eq!(level_of(wrong), None, "{wrong:?}");
        }
    }
}
