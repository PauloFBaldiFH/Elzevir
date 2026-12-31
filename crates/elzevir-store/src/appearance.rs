// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's name, logo, accent, background and browser icon on SQLite
//! (docs/specs/interface/appearance.md, items 1 to 8 and 15 to 21), and the home carousel (docs/specs/opac/cover-carousel.md, items 14 to
//! 16), and the languages of the OPAC (docs/specs/opac/language.md, item 15).

use elzevir_app::appearance::{
    Accent, Appearance, AppearanceCommand, AppearanceError, AppearanceOutput, AppearanceRefusal,
    AppearanceSettings, LibraryName,
};
use elzevir_app::backdrop::{Backdrop, Background, BackgroundChoice, OwnBackground};
use elzevir_app::carousel::{
    CarouselCount, CarouselModel, CarouselSettings, CarouselSource, HomeCarousel,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::content_images::{ImageBytes, ImageId};
use elzevir_app::contents::ContentRefusal;
use elzevir_app::record_lists::ListId;
use elzevir_app::staff::StaffId;
use elzevir_domain::discovery::{Discovery, LibraryDescription};
use elzevir_domain::language::{Language, LanguageSelector, OpacLanguages};
use elzevir_domain::written_forms::{AmountForm, DateForm, TimeForm, WrittenForms};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

pub(crate) fn refused(refusal: AppearanceRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Appearance(refusal))
}

/// Applies an appearance command.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &AppearanceCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let output = match command {
        AppearanceCommand::Save {
            name,
            accent,
            row_version,
        } => {
            let name = name.as_ref().map(LibraryName::as_str);
            save_name(connection, name, accent.as_str(), *row_version)?;
            AppearanceOutput::Done
        }
        AppearanceCommand::SetLogo { image, author, at } => {
            let kept = keep(connection, image.image(), *author, *at)?;
            set(connection, "logo_id = ?1", Some(kept))?;
            AppearanceOutput::Image(kept)
        }
        AppearanceCommand::RemoveLogo => {
            set(connection, "logo_id = ?1", None)?;
            AppearanceOutput::Done
        }
        AppearanceCommand::Background {
            choice,
            row_version,
        } => {
            choose_background(connection, *choice, *row_version)?;
            AppearanceOutput::Done
        }
        AppearanceCommand::SetBackgroundImage { image, author, at } => {
            let kept = keep(connection, image.image(), *author, *at)?;
            set(
                connection,
                "background_image_id = ?1, background_image_shown = 1",
                Some(kept),
            )?;
            AppearanceOutput::Image(kept)
        }
        AppearanceCommand::RemoveBackgroundImage => {
            set(
                connection,
                "background_image_id = ?1, background_image_shown = 0",
                None,
            )?;
            AppearanceOutput::Done
        }
        AppearanceCommand::SetIcon { image, author, at } => {
            let kept = keep(connection, image.image(), *author, *at)?;
            set(connection, "icon_id = ?1", Some(kept))?;
            AppearanceOutput::Image(kept)
        }
        AppearanceCommand::RemoveIcon => {
            set(connection, "icon_id = ?1", None)?;
            AppearanceOutput::Done
        }
        AppearanceCommand::Carousel {
            carousel,
            row_version,
        } => {
            save_carousel(connection, carousel, *row_version)?;
            AppearanceOutput::Done
        }
        AppearanceCommand::Languages {
            languages,
            selector,
            row_version,
        } => {
            save_languages(connection, languages, *selector, *row_version)?;
            AppearanceOutput::Done
        }
        AppearanceCommand::Forms { forms, row_version } => {
            save_forms(connection, *forms, *row_version)?;
            AppearanceOutput::Done
        }
        AppearanceCommand::Discovery {
            discovery,
            row_version,
        } => {
            save_discovery(connection, discovery, *row_version)?;
            AppearanceOutput::Done
        }
        AppearanceCommand::FullText {
            full_text,
            row_version,
        } => {
            crate::full_text::save(connection, full_text, *row_version)?;
            AppearanceOutput::Done
        }
        AppearanceCommand::Elsewhere {
            places,
            row_version,
        } => {
            crate::elsewhere::save(connection, places, *row_version)?;
            AppearanceOutput::Done
        }
        AppearanceCommand::Style(command) => crate::library_style::apply(connection, command)?,
        AppearanceCommand::MigrateKohaName(name) => {
            name_from_koha(connection, name)?;
            AppearanceOutput::Done
        }
    };
    Ok(WriteOutput::Appearance(output))
}

/// Saves the library's name and accent color, when nobody saved them since `row_version`.
fn save_name(
    connection: &Connection,
    name: Option<&str>,
    accent: &str,
    row_version: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let changed = connection
        .execute(
            "UPDATE appearance SET name = ?1, accent = ?2, row_version = row_version + 1
             WHERE id = 1 AND row_version = ?3",
            params![name, accent, row_version],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(AppearanceRefusal::Stale));
    }
    Ok(())
}

/// Names the library as Koha named it, over any version of the appearance.
fn name_from_koha(connection: &Connection, name: &LibraryName) -> Result<(), StoreError> {
    connection.execute(
        "UPDATE appearance SET name = ?1, row_version = row_version + 1 WHERE id = 1",
        params![name.as_str()],
    )?;
    Ok(())
}

/// Keeps an image sent to the appearance page with those of news and pages.
fn keep(
    connection: &Connection,
    image: &ImageBytes,
    author: StaffId,
    at: jiff::Timestamp,
) -> Result<ImageId, CommandFailed<WriteRefusal>> {
    crate::content_images::add(connection, image, Some(author), at).map_err(|failure| match failure
    {
        CommandFailed::Rejected(WriteRefusal::Content(ContentRefusal::ImagesFull)) => {
            refused(AppearanceRefusal::ImagesFull)
        }
        failure => failure,
    })
}

/// Runs `assignments`, a fixed text of this module where `?1` is `image`, on the row.
fn set(
    connection: &Connection,
    assignments: &'static str,
    image: Option<ImageId>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    connection
        .execute(
            &format!(
                "UPDATE appearance SET {assignments}, row_version = row_version + 1 WHERE id = 1"
            ),
            params![image.map(|id| id.0)],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

/// Chooses a drawing or the kept image over the version the person read (spec, item 21).
fn choose_background(
    connection: &Connection,
    choice: BackgroundChoice,
    row_version: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let drawing = match choice {
        BackgroundChoice::Drawing(drawing) => Some(drawing.as_str()),
        BackgroundChoice::Own => {
            let kept: Option<i64> = connection
                .query_row(
                    "SELECT background_image_id FROM appearance WHERE id = 1",
                    [],
                    |row| row.get(0),
                )
                .map_err(StoreError::from)?;
            if kept.is_none() {
                return Err(refused(AppearanceRefusal::NoBackgroundImage));
            }
            None
        }
    };
    let changed = connection
        .execute(
            "UPDATE appearance SET background = coalesce(?1, background),
                                   background_image_shown = ?1 IS NULL,
                                   row_version = row_version + 1
             WHERE id = 1 AND row_version = ?2",
            params![drawing, row_version],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(AppearanceRefusal::Stale));
    }
    Ok(())
}

/// Saves the home carousel over the version the person read; its list must be a published
/// library list (docs/specs/opac/cover-carousel.md, items 14 and 15).
fn save_carousel(
    connection: &Connection,
    carousel: &HomeCarousel,
    row_version: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let list = match carousel.settings.source {
        CarouselSource::NewTitles => None,
        CarouselSource::List(list) => {
            let published = connection
                .query_row(
                    "SELECT 1 FROM record_lists
                     WHERE id = ?1 AND patron_id IS NULL AND published = 1",
                    params![list.0],
                    |_| Ok(()),
                )
                .optional()
                .map_err(StoreError::from)?;
            if published.is_none() {
                return Err(refused(AppearanceRefusal::UnknownList(list)));
            }
            Some(list.0)
        }
    };
    let changed = connection
        .execute(
            "UPDATE appearance SET carousel_model = ?1, carousel_list_id = ?2,
                                   carousel_count = ?3, carousel_moves = ?4,
                                   row_version = row_version + 1
             WHERE id = 1 AND row_version = ?5",
            params![
                carousel.model.as_str(),
                list,
                carousel.settings.count.get(),
                carousel.moves,
                row_version
            ],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(AppearanceRefusal::Stale));
    }
    Ok(())
}

/// Saves the languages of the OPAC over the version the person read
/// (docs/specs/opac/language.md, item 15).
fn save_languages(
    connection: &Connection,
    languages: &OpacLanguages,
    selector: LanguageSelector,
    row_version: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let tags: Vec<&str> = languages.iter().map(Language::tag).collect();
    let changed = connection
        .execute(
            "UPDATE appearance SET opac_languages = ?1, language_selector = ?2,
                                   row_version = row_version + 1
             WHERE id = 1 AND row_version = ?3",
            params![tags.join(","), selector.as_str(), row_version],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(AppearanceRefusal::Stale));
    }
    Ok(())
}

/// Saves how dates, times and amounts are written over the version the person read
/// (docs/specs/opac/written-forms.md, item 6).
fn save_forms(
    connection: &Connection,
    forms: WrittenForms,
    row_version: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let changed = connection
        .execute(
            "UPDATE appearance SET date_form = ?1, time_form = ?2, amount_form = ?3,
                                   row_version = row_version + 1
             WHERE id = 1 AND row_version = ?4",
            params![
                forms.date.as_str(),
                forms.time.as_str(),
                forms.amount.as_str(),
                row_version
            ],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(AppearanceRefusal::Stale));
    }
    Ok(())
}

/// Saves what the library tells search engines over the version the person read
/// (docs/specs/opac/found-by-search-engines.md, item 12).
fn save_discovery(
    connection: &Connection,
    discovery: &Discovery,
    row_version: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let changed = connection
        .execute(
            "UPDATE appearance SET search_engines = ?1, description = ?2,
                                   row_version = row_version + 1
             WHERE id = 1 AND row_version = ?3",
            params![
                discovery.engines,
                discovery
                    .description
                    .as_ref()
                    .map(LibraryDescription::as_str),
                row_version
            ],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(AppearanceRefusal::Stale));
    }
    Ok(())
}

/// The languages a row keeps, or `None` for a list this program does not write.
fn stored_languages(tags: &str) -> Option<OpacLanguages> {
    let list: Option<Vec<Language>> = tags.split(',').map(Language::from_tag).collect();
    OpacLanguages::of(&list?)
}

/// The logo, the background image, the icon and those of the library's style, which the
/// hourly run keeps whatever the texts mention (spec, item 4).
pub(crate) fn images(connection: &Connection) -> rusqlite::Result<Vec<ImageId>> {
    let mut images = crate::library_style::images(connection)?;
    let own = connection.query_row(
        "SELECT logo_id, background_image_id, icon_id FROM appearance WHERE id = 1",
        [],
        |row| {
            let kept: [Option<i64>; 3] = [row.get(0)?, row.get(1)?, row.get(2)?];
            Ok(kept)
        },
    )?;
    images.extend(own.into_iter().flatten().map(ImageId));
    Ok(images)
}

/// The columns of the background and the icon, each with the step that adds it.
const BACKGROUND_COLUMNS: [(&str, &str); 4] = [
    (
        "background",
        "ALTER TABLE appearance ADD COLUMN background TEXT NOT NULL DEFAULT 'dots'
             CHECK (background IN ('dots', 'plain', 'waves', 'shelf', 'reading', 'letters',
                 'leaves', 'stars', 'hills', 'tiles', 'contours', 'aurora', 'confetti'))",
    ),
    (
        "background_image_id",
        "ALTER TABLE appearance ADD COLUMN background_image_id INTEGER
             REFERENCES content_images (id)",
    ),
    (
        "background_image_shown",
        "ALTER TABLE appearance ADD COLUMN background_image_shown INTEGER NOT NULL DEFAULT 0
             CHECK (background_image_shown = 0 OR
                    (background_image_shown = 1 AND background_image_id IS NOT NULL))",
    ),
    (
        "icon_id",
        "ALTER TABLE appearance ADD COLUMN icon_id INTEGER REFERENCES content_images (id)",
    ),
];

/// The columns of the languages of the OPAC (docs/specs/opac/language.md, item 15).
const LANGUAGE_COLUMNS: [(&str, &str); 2] = [
    (
        "opac_languages",
        "ALTER TABLE appearance ADD COLUMN opac_languages TEXT CHECK (opac_languages <> '')",
    ),
    (
        "language_selector",
        "ALTER TABLE appearance ADD COLUMN language_selector TEXT NOT NULL DEFAULT 'both'
             CHECK (language_selector IN ('hidden', 'top', 'footer', 'both'))",
    ),
];

/// The columns of how dates, times and amounts are written
/// (docs/specs/opac/written-forms.md, item 6).
const FORM_COLUMNS: [(&str, &str); 3] = [
    (
        "date_form",
        "ALTER TABLE appearance ADD COLUMN date_form TEXT NOT NULL DEFAULT 'language'
             CHECK (date_form IN ('language', 'dmy', 'dmy_dots', 'mdy', 'ymd'))",
    ),
    (
        "time_form",
        "ALTER TABLE appearance ADD COLUMN time_form TEXT NOT NULL DEFAULT '24'
             CHECK (time_form IN ('24', '12'))",
    ),
    (
        "amount_form",
        "ALTER TABLE appearance ADD COLUMN amount_form TEXT NOT NULL DEFAULT 'language'
             CHECK (amount_form IN ('language', 'comma_point', 'point_comma', 'space_comma',
                 'apostrophe_point'))",
    ),
];

/// The columns of what the library tells search engines
/// (docs/specs/opac/found-by-search-engines.md, item 12).
const DISCOVERY_COLUMNS: [(&str, &str); 2] = [
    (
        "search_engines",
        "ALTER TABLE appearance ADD COLUMN search_engines INTEGER NOT NULL DEFAULT 1
             CHECK (search_engines IN (0, 1))",
    ),
    (
        "description",
        "ALTER TABLE appearance ADD COLUMN description TEXT
             CHECK (length(description) BETWEEN 1 AND 300)",
    ),
];

/// Adds the columns of the background and the icon.
pub(crate) fn add_background_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_columns(connection, &BACKGROUND_COLUMNS)
}

/// Adds the columns of the languages of the OPAC.
pub(crate) fn add_language_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_columns(connection, &LANGUAGE_COLUMNS)
}

/// Adds the columns of how dates, times and amounts are written.
pub(crate) fn add_form_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_columns(connection, &FORM_COLUMNS)
}

/// Adds the columns of what the library tells search engines.
pub(crate) fn add_discovery_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_columns(connection, &DISCOVERY_COLUMNS)
}

/// Adds each of `columns` that the row lacks, so that a step run again on a schema that
/// already has them changes nothing.
pub(crate) fn add_columns(
    connection: &Connection,
    columns: &[(&str, &str)],
) -> rusqlite::Result<()> {
    for (column, sql) in columns {
        let present: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('appearance') WHERE name = ?1)",
            [column],
            |row| row.get(0),
        )?;
        if !present {
            connection.execute_batch(sql)?;
        }
    }
    Ok(())
}

fn appearance(row: &Row<'_>) -> rusqlite::Result<Appearance> {
    let name: Option<String> = row.get(0)?;
    let accent: String = row.get(2)?;
    let invalid = |column: usize| {
        rusqlite::Error::InvalidColumnType(column, "appearance".to_owned(), Type::Text)
    };
    Ok(Appearance {
        name: match name {
            Some(name) => LibraryName::new(&name).map_err(|_| invalid(0))?,
            None => None,
        },
        logo: row.get::<_, Option<i64>>(1)?.map(ImageId),
        accent: Accent::from_name(&accent).ok_or_else(|| invalid(2))?,
        row_version: row.get(3)?,
        carousel: HomeCarousel {
            model: CarouselModel::from_name(&row.get::<_, String>(4)?).ok_or_else(|| invalid(4))?,
            settings: CarouselSettings {
                source: row
                    .get::<_, Option<i64>>(5)?
                    .map_or(CarouselSource::NewTitles, |list| {
                        CarouselSource::List(ListId(list))
                    }),
                count: CarouselCount::new(row.get(6)?).ok_or_else(|| invalid(6))?,
            },
            moves: row.get(7)?,
        },
        background: Background {
            drawing: Backdrop::from_name(&row.get::<_, String>(8)?).ok_or_else(|| invalid(8))?,
            own: match row.get::<_, Option<i64>>(9)? {
                Some(image) => Some(OwnBackground {
                    image: ImageId(image),
                    shown: row.get(10)?,
                }),
                None => None,
            },
        },
        icon: row.get::<_, Option<i64>>(11)?.map(ImageId),
        languages: match row.get::<_, Option<String>>(12)? {
            Some(tags) => Some(stored_languages(&tags).ok_or_else(|| invalid(12))?),
            None => None,
        },
        language_selector: LanguageSelector::from_name(&row.get::<_, String>(13)?)
            .ok_or_else(|| invalid(13))?,
        forms: WrittenForms {
            date: DateForm::from_name(&row.get::<_, String>(14)?).ok_or_else(|| invalid(14))?,
            time: TimeForm::from_name(&row.get::<_, String>(15)?).ok_or_else(|| invalid(15))?,
            amount: AmountForm::from_name(&row.get::<_, String>(16)?).ok_or_else(|| invalid(16))?,
        },
        discovery: Discovery {
            engines: row.get(17)?,
            description: match row.get::<_, Option<String>>(18)? {
                Some(text) => LibraryDescription::new(&text).map_err(|_| invalid(18))?,
                None => None,
            },
        },
        full_text: crate::full_text::read(row, 19)?,
        elsewhere: crate::elsewhere::read(&row.get::<_, String>(24)?),
    })
}

impl AppearanceSettings for ElzevirStore {
    fn appearance(&self) -> Result<Appearance, AppearanceError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT name, logo_id, accent, row_version, carousel_model, carousel_list_id,
                            carousel_count, carousel_moves, background, background_image_id,
                            background_image_shown, icon_id, opac_languages, language_selector,
                            date_form, time_form, amount_form, search_engines, description,
                            proxy_address, proxy_sites, resolver_address, resolver_label,
                            resolver_kinds, elsewhere
                     FROM appearance WHERE id = 1",
                    [],
                    appearance,
                )
            })
            .map_err(|error: rusqlite::Error| AppearanceError::Unavailable(error.to_string()))
    }

    fn change(
        &self,
        actor: StaffId,
        command: AppearanceCommand,
    ) -> Result<AppearanceOutput, AppearanceError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Appearance(command))
            .map_err(|error| match error {
                SubmitError::Busy => AppearanceError::Busy,
                SubmitError::Closed => AppearanceError::Unavailable(error.to_string()),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Appearance(output)) => Ok(output),
            Ok(_) => Err(AppearanceError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Appearance(refusal))) => {
                Err(AppearanceError::Refused(refusal))
            }
            Err(failure) => Err(AppearanceError::Unavailable(failure.to_string())),
        }
    }
}
