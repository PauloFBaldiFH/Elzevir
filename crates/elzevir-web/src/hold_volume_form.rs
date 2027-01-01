// SPDX-License-Identifier: GPL-3.0-or-later
//! The volumes of a title on the forms that hold it, for the staff and for the patron
//! (docs/specs/circulation/volume-holds.md, item 4).

use elzevir_app::loans::LoanDesk;
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_domain::hold_volume::HoldVolume;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{HoldVolumeChoice, I18n};
use jiff::civil::Date;

use crate::AppState;

/// The name of the field.
const FIELD: &str = "volume";
/// Any Item of the title, of whatever volume.
const ANY: &str = "any";
/// The Items chosen below.
const ITEMS: &str = "items";

/// What the form says of the volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VolumeAsked {
    /// Nothing: the page showed no volume, or none was chosen.
    Nothing,
    /// Any Item of the title.
    Any,
    /// The Items chosen in the list of Items.
    Items,
    /// Any Item of the volume this one is.
    OfItem(ItemId),
}

impl VolumeAsked {
    /// Reads the posted form; `None` for a value no page sends.
    pub(crate) fn read(pairs: &[(String, String)]) -> Option<Self> {
        let Some((_, value)) = pairs.iter().find(|(name, _)| name == FIELD) else {
            return Some(Self::Nothing);
        };
        Some(match value.trim() {
            "" => Self::Nothing,
            ANY => Self::Any,
            ITEMS => Self::Items,
            item => Self::OfItem(ItemId(item.parse().ok()?)),
        })
    }
}

/// The choices of the form: each volume, any of them where the title may be held as a whole,
/// and the Items listed below when there are some. None for a title without volumes.
pub(crate) fn choices(
    t: &I18n,
    volumes: &[HoldVolume],
    (any, items): (bool, bool),
    asked: VolumeAsked,
) -> Vec<HoldVolumeChoice> {
    if volumes.is_empty() {
        return Vec::new();
    }
    let choice = |value: String, label: String, of: VolumeAsked| HoldVolumeChoice {
        value,
        label,
        chosen: of == asked,
    };
    let mut choices: Vec<HoldVolumeChoice> = volumes
        .iter()
        .map(|volume| {
            let of = VolumeAsked::OfItem(volume.item);
            choice(volume.item.0.to_string(), volume.volume.clone(), of)
        })
        .collect();
    if any {
        let label = t.get("hold-volume-any");
        choices.push(choice(ANY.to_owned(), label, VolumeAsked::Any));
    }
    if items {
        let label = t.get("hold-volume-items");
        choices.push(choice(ITEMS.to_owned(), label, VolumeAsked::Items));
    }
    choices
}

/// The titles of `asked` that have volumes to choose, read at once: a page that holds several
/// titles leaves them to be held one by one.
pub(crate) async fn in_volumes(
    state: &AppState,
    patron: Option<(PatronId, Date)>,
    asked: Vec<InstanceId>,
) -> Vec<InstanceId> {
    let Some(desk) = state.loans.clone() else {
        return Vec::new();
    };
    let read = move || of_titles(&*desk, patron, asked);
    // A title that cannot be read is refused, with why, as its hold is placed.
    tokio::task::spawn_blocking(read).await.unwrap_or_default()
}

fn of_titles(
    desk: &dyn LoanDesk,
    patron: Option<(PatronId, Date)>,
    asked: Vec<InstanceId>,
) -> Vec<InstanceId> {
    asked
        .into_iter()
        .filter(|title| {
            desk.hold_volumes(*title, patron)
                .is_ok_and(|volumes| !volumes.is_empty())
        })
        .collect()
}

/// The title of a hold, with the volume it asks for.
pub(crate) fn titled(title: &str, volume: Option<&str>) -> String {
    match volume {
        Some(volume) => format!("{title} · {volume}"),
        None => title.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn posted(value: &str) -> Option<VolumeAsked> {
        VolumeAsked::read(&[(FIELD.to_owned(), value.to_owned())])
    }

    #[test]
    fn the_form_says_a_volume_any_the_items_or_nothing() {
        assert_eq!(VolumeAsked::read(&[]), Some(VolumeAsked::Nothing));
        assert_eq!(posted(""), Some(VolumeAsked::Nothing));
        assert_eq!(posted("any"), Some(VolumeAsked::Any));
        assert_eq!(posted("items"), Some(VolumeAsked::Items));
        assert_eq!(posted("7"), Some(VolumeAsked::OfItem(ItemId(7))));
        assert_eq!(posted("v. 7"), None);
    }

    #[test]
    fn the_volume_joins_the_title_when_the_hold_has_one() {
        assert_eq!(titled("Os Maias", Some("v. 2")), "Os Maias · v. 2");
        assert_eq!(titled("Os Maias", None), "Os Maias");
    }
}
