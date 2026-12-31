// SPDX-License-Identifier: GPL-3.0-or-later
//! Whom a package is for, on its form
//! (docs/specs/acquisitions/electronic-resources.md, item 39).

use elzevir_app::online_collection::access::{Audience, AudienceList};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronCategoryId;
use elzevir_web_templates::{I18n, OnlineField, OnlineInput, OnlineOption, OnlineSection};

use super::forms::{Said as _, Typed, Unread};
use crate::AppState;

const EVERYBODY: &str = "todos";
const SOME: &str = "alguns";

/// What is kept, in the fields of the form.
pub(super) fn put(form: &mut Typed, audience: &Audience) {
    let Audience::Some(list) = audience else {
        form.put("publico", EVERYBODY);
        return;
    };
    form.put("publico", SOME);
    form.tick("publico-biblioteca", list.in_library);
    for category in &list.categories {
        form.tick(&format!("categoria-{}", category.0), true);
    }
    for branch in &list.branches {
        form.tick(&format!("unidade-{}", branch.0), true);
    }
}

/// What the form says.
pub(super) fn read(form: &Typed) -> Result<Audience, Unread> {
    match form.text("publico").as_str() {
        EVERYBODY => Ok(Audience::Everybody),
        SOME => Ok(Audience::Some(AudienceList {
            categories: form
                .numbers_after("categoria-")
                .into_iter()
                .map(PatronCategoryId)
                .collect(),
            branches: form
                .numbers_after("unidade-")
                .into_iter()
                .map(BranchId)
                .collect(),
            in_library: form.is_ticked("publico-biblioteca"),
        })),
        _ => Err(Unread("online-audience-for")),
    }
}

/// The names of the categories and of the branches, by number.
#[derive(Default)]
pub(crate) struct Names {
    pub(crate) categories: Vec<(PatronCategoryId, String)>,
    pub(crate) branches: Vec<(BranchId, String)>,
}

impl Names {
    /// Blocking. A list that cannot be read is empty: what is kept is not lost, because the
    /// form then says nobody and is refused.
    pub(crate) fn read(state: &AppState) -> Self {
        let categories = state
            .patrons
            .as_ref()
            .and_then(|patrons| patrons.categories().ok())
            .unwrap_or_default();
        let codes = state.inner.opac.catalog.codes();
        let branches = codes.map(|codes| codes.branches).unwrap_or_default();
        Self {
            categories: (categories.into_iter())
                .map(|one| (one.id, one.name))
                .collect(),
            branches: branches.into_iter().map(|one| (one.id, one.name)).collect(),
        }
    }
}

/// The part of the form.
pub(super) async fn section(state: &AppState, form: &Typed) -> OnlineSection {
    let reader = state.clone();
    let names = tokio::task::spawn_blocking(move || Names::read(&reader))
        .await
        .unwrap_or_default();
    let t = &state.inner.i18n;
    let whom = OnlineInput::Choice(
        [
            (EVERYBODY, "online-audience-for-everybody"),
            (SOME, "online-audience-for-some"),
        ]
        .map(|(value, label)| OnlineOption {
            value: value.to_owned(),
            label: t.get(label),
        })
        .to_vec(),
    );
    let mut fields = vec![
        form.field(t, "publico", "online-audience-for", whom),
        form.field(
            t,
            "publico-biblioteca",
            "online-audience-in-library",
            OnlineInput::Tick,
        )
        .helped(t, "online-audience-in-library-hint"),
    ];
    let categories = names.categories.iter().map(|(id, name)| {
        let field = format!("categoria-{}", id.0);
        tick(t, form, field, ("online-audience-category", name))
    });
    let branches = names.branches.iter().map(|(id, name)| {
        let field = format!("unidade-{}", id.0);
        tick(t, form, field, ("online-audience-branch", name))
    });
    fields.extend(categories.chain(branches));
    fields.push(
        form.field(t, "na_busca", "online-shows-loose", OnlineInput::Tick)
            .helped(t, "online-shows-loose-hint"),
    );
    OnlineSection {
        title: t.get("online-audience"),
        hint: Some(t.get("online-audience-hint")),
        fields,
        ..OnlineSection::default()
    }
}

fn tick(t: &I18n, form: &Typed, field: String, (label, name): (&str, &str)) -> OnlineField {
    OnlineField {
        label: t.get_with(label, "name", name),
        ..form.field(t, field, label, OnlineInput::Tick)
    }
}
