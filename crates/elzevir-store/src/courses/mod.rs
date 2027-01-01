// SPDX-License-Identifier: GPL-3.0-or-later
//! The courses, their offerings, and the Items set aside for them, on `SQLite`
//! (docs/specs/circulation/course-reserves.md, section 2).

mod aside;
pub(crate) mod end;
pub(crate) mod koha;
pub(crate) mod lists;
mod read;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::courses::{
    AsidePage, BackPage, Course, CourseCommand, CourseDesk, CourseDetails, CourseError, CourseId,
    CourseOutput, CoursePage, CourseRefusal, CourseWords, Offering, OfferingDetails, page_of,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::course_rule::{CourseDays, OfferingId};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::cached::CachedStatements;
use crate::next_id::next_id;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

const fn refused(refusal: CourseRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Courses(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// What an offering says, beside its days. A column already there is left as it is.
pub(crate) fn add_columns(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('course_offerings') WHERE name = 'is_on')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch(
        "ALTER TABLE course_offerings ADD COLUMN term TEXT NOT NULL DEFAULT '';
         ALTER TABLE course_offerings ADD COLUMN class TEXT NOT NULL DEFAULT '';
         ALTER TABLE course_offerings ADD COLUMN places INTEGER CHECK (places > 0);
         ALTER TABLE course_offerings ADD COLUMN staff_note TEXT NOT NULL DEFAULT '';
         ALTER TABLE course_offerings ADD COLUMN public_note TEXT NOT NULL DEFAULT '';
         ALTER TABLE course_offerings ADD COLUMN is_on INTEGER NOT NULL DEFAULT 1
             CHECK (is_on IN (0, 1))",
    )
}

/// Applies one command inside the writer's transaction.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &CourseCommand) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let output = match command.checked().map_err(refused)? {
        CourseCommand::AddCourse(details) => add(connection, &details)?,
        CourseCommand::ChangeCourse {
            course,
            row_version,
            details,
        } => change(connection, (course, row_version), &details)?,
        CourseCommand::DeleteCourse {
            course,
            row_version,
        } => delete(connection, (course, row_version))?,
        CourseCommand::AddOffering { course, details } => {
            CourseOutput::Offering(course, add_offering(connection, course, &details)?)
        }
        CourseCommand::ChangeOffering {
            offering,
            row_version,
            details,
        } => change_offering(connection, (offering, row_version), &details)?,
        CourseCommand::DeleteOffering {
            offering,
            row_version,
        } => delete_offering(connection, (offering, row_version))?,
        CourseCommand::SetAside {
            offering,
            barcode,
            change,
        } => aside::set_aside(tx, offering, &barcode, change)?,
        CourseCommand::ChangeRule {
            offering,
            item,
            change,
        } => aside::change_rule(tx, (offering, item), change)?,
        CourseCommand::TakeOut { offering, item } => aside::take_out(tx, (offering, item))?,
        CourseCommand::List { offering, change } => lists::apply(connection, offering, &change)?,
        CourseCommand::CopyOffering {
            from,
            details,
            list,
            items,
        } => end::copy(tx, from, &details, (list, items))?,
        CourseCommand::PutBack { which, today } => end::put_back(tx, &which, today)?,
    };
    Ok(WriteOutput::Courses(output))
}

/// A text of the course that may be left out.
fn said(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

fn add(connection: &Connection, details: &CourseDetails) -> Result<CourseOutput, Failed> {
    connection
        .execute_cached(
            concat!(
                "INSERT INTO courses (id, department, number, name) VALUES (",
                next_id!(courses),
                ", ?1, ?2, ?3)"
            ),
            params![
                said(&details.department),
                said(&details.number),
                details.name
            ],
        )
        .map_err(storage)?;
    Ok(CourseOutput::Course(CourseId(
        connection.last_insert_rowid(),
    )))
}

/// The course, as the person read it.
fn course_at(
    connection: &Connection,
    (course, row_version): (CourseId, i64),
) -> Result<Course, Failed> {
    let found = read::course(connection, course)
        .map_err(storage)?
        .ok_or_else(|| refused(CourseRefusal::UnknownCourse))?;
    if found.row_version == row_version {
        Ok(found)
    } else {
        Err(refused(CourseRefusal::Stale))
    }
}

fn change(
    connection: &Connection,
    at: (CourseId, i64),
    details: &CourseDetails,
) -> Result<CourseOutput, Failed> {
    let course = course_at(connection, at)?;
    connection
        .execute_cached(
            "UPDATE courses SET department = ?2, number = ?3, name = ?4,
                                row_version = row_version + 1 WHERE id = ?1",
            params![
                course.id.0,
                said(&details.department),
                said(&details.number),
                details.name
            ],
        )
        .map_err(storage)?;
    Ok(CourseOutput::Course(course.id))
}

fn delete(connection: &Connection, at: (CourseId, i64)) -> Result<CourseOutput, Failed> {
    let course = course_at(connection, at)?;
    if !course.offerings.is_empty() {
        let kept = u64::try_from(course.offerings.len()).unwrap_or(u64::MAX);
        return Err(refused(CourseRefusal::HasOfferings(kept)));
    }
    connection
        .execute_cached("DELETE FROM courses WHERE id = ?1", [course.id.0])
        .map_err(storage)?;
    Ok(CourseOutput::Course(course.id))
}

/// The offering, or the refusal of who names one that is not there.
fn offering(connection: &Connection, offering: OfferingId) -> Result<Offering, Failed> {
    read::offering(connection, offering)
        .map_err(storage)?
        .ok_or_else(|| refused(CourseRefusal::UnknownOffering))
}

/// The same, as the person read it.
fn offering_at(
    connection: &Connection,
    (id, row_version): (OfferingId, i64),
) -> Result<Offering, Failed> {
    let found = offering(connection, id)?;
    if found.row_version == row_version {
        Ok(found)
    } else {
        Err(refused(CourseRefusal::Stale))
    }
}

/// The days of an offering whose details were checked.
fn days(details: &OfferingDetails) -> Result<CourseDays, Failed> {
    CourseDays::new(details.first, details.last)
        .ok_or_else(|| refused(CourseRefusal::EndsBeforeItBegins))
}

fn write_instructors(
    connection: &Connection,
    offering: OfferingId,
    names: &[String],
) -> rusqlite::Result<()> {
    connection.execute_cached(
        "DELETE FROM course_instructors WHERE offering_id = ?1",
        [offering.0],
    )?;
    for (name, position) in names.iter().zip(1_i64..) {
        connection.execute_cached(
            "INSERT INTO course_instructors (offering_id, position, name) VALUES (?1, ?2, ?3)",
            params![offering.0, position, name],
        )?;
    }
    Ok(())
}

fn add_offering(
    connection: &Connection,
    course: CourseId,
    details: &OfferingDetails,
) -> Result<OfferingId, Failed> {
    let known = connection
        .prepare_cached("SELECT 1 FROM courses WHERE id = ?1")
        .and_then(|mut query| query.exists([course.0]))
        .map_err(storage)?;
    if !known {
        return Err(refused(CourseRefusal::UnknownCourse));
    }
    let write = || {
        connection.execute_cached(
            "INSERT INTO course_offerings
                 (course_id, first_day, last_day, term, class, places, staff_note, public_note,
                  is_on)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                course.0,
                details.first.to_string(),
                details.last.map(|last| last.to_string()),
                details.term,
                details.class,
                details.places,
                details.staff_note,
                details.public_note,
                details.is_on
            ],
        )?;
        let id = OfferingId(connection.last_insert_rowid());
        write_instructors(connection, id, &details.instructors)?;
        Ok(id)
    };
    write().map_err(storage)
}

fn change_offering(
    connection: &Connection,
    at: (OfferingId, i64),
    details: &OfferingDetails,
) -> Result<CourseOutput, Failed> {
    let kept = offering_at(connection, at)?;
    if details.is_on {
        aside::none_disagrees(connection, kept.id, days(details)?)?;
    }
    let write = || {
        connection.execute_cached(
            "UPDATE course_offerings
             SET first_day = ?2, last_day = ?3, term = ?4, class = ?5, places = ?6,
                 staff_note = ?7, public_note = ?8, is_on = ?9, row_version = row_version + 1
             WHERE id = ?1",
            params![
                kept.id.0,
                details.first.to_string(),
                details.last.map(|last| last.to_string()),
                details.term,
                details.class,
                details.places,
                details.staff_note,
                details.public_note,
                details.is_on
            ],
        )?;
        // Whether the days are over is asked where they are read; those of one that ended
        // again are marked again.
        end::forget(connection, kept.id)?;
        write_instructors(connection, kept.id, &details.instructors)
    };
    write().map_err(storage)?;
    Ok(CourseOutput::Offering(kept.course, kept.id))
}

/// The Items leave it with their rules, by the foreign key.
///
/// Koha: `C4::CourseReserves::DelCourse`.
fn delete_offering(connection: &Connection, at: (OfferingId, i64)) -> Result<CourseOutput, Failed> {
    let kept = offering_at(connection, at)?;
    connection
        .execute_cached("DELETE FROM course_offerings WHERE id = ?1", [kept.id.0])
        .map_err(storage)?;
    Ok(CourseOutput::Offering(kept.course, kept.id))
}

fn unavailable(error: impl std::fmt::Display) -> CourseError {
    CourseError::Unavailable(error.to_string())
}

impl CourseDesk for ElzevirStore {
    fn courses(&self, asked: &str, today: Date, offset: usize) -> Result<CoursePage, CourseError> {
        self.readers()
            .read(read::courses)
            .map(|all| page_of(all, asked, today, offset))
            .map_err(unavailable)
    }

    fn course(&self, course: CourseId) -> Result<Option<Course>, CourseError> {
        self.readers()
            .read(|connection| read::course(connection, course))
            .map_err(unavailable)
    }

    fn offering(&self, offering: OfferingId) -> Result<Option<Offering>, CourseError> {
        self.readers()
            .read(|connection| read::offering(connection, offering))
            .map_err(unavailable)
    }

    fn aside(&self, offering: OfferingId, offset: usize) -> Result<AsidePage, CourseError> {
        self.readers()
            .read(|connection| read::aside(connection, offering, offset))
            .map_err(unavailable)
    }

    fn current_offerings(&self, today: Date) -> Result<Vec<Course>, CourseError> {
        let mut courses = self.readers().read(read::courses).map_err(unavailable)?;
        for course in &mut courses {
            course
                .offerings
                .retain(|one| one.details.last.is_none_or(|last| last >= today));
        }
        courses.retain(|course| !course.offerings.is_empty());
        courses.sort_by_cached_key(|course| {
            (
                elzevir_domain::names::plain(&course.details.name),
                course.id,
            )
        });
        Ok(courses)
    }

    fn ending(&self, today: Date) -> Result<Vec<(String, Offering)>, CourseError> {
        self.readers()
            .read(|connection| {
                let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
                let days = policy.course_end_notice_days().value;
                if days == 0 {
                    return Ok(Vec::new());
                }
                let courses = read::courses(connection)?;
                Ok::<_, rusqlite::Error>(elzevir_app::courses::ending_soon(&courses, today, days))
            })
            .map_err(unavailable)
    }

    fn to_put_back(
        &self,
        today: Date,
        branch: Option<BranchId>,
        offset: usize,
    ) -> Result<BackPage, CourseError> {
        self.readers()
            .read(|connection| end::to_put_back(connection, today, branch, offset))
            .map_err(unavailable)
    }

    fn course_words(&self) -> Result<CourseWords, CourseError> {
        self.readers().read(read::words).map_err(unavailable)
    }

    fn change_course(
        &self,
        actor: StaffId,
        command: CourseCommand,
    ) -> Result<CourseOutput, CourseError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Courses(command))
            .map_err(|error| match error {
                SubmitError::Busy => CourseError::Busy,
                SubmitError::Closed => unavailable(error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Courses(output)) => Ok(output),
            Ok(_) => Err(unavailable("another command's answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Courses(refusal))) => Err(refusal.into()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => Err(CourseError::Denied),
            Err(failure) => Err(unavailable(failure)),
        }
    }
}

/// How many Items follow the rule of a course on `today`, with the courses switched on.
pub(crate) fn in_force(connection: &Connection, today: Date) -> rusqlite::Result<u64> {
    connection
        .prepare_cached(
            "SELECT count(DISTINCT r.item_id) FROM course_item_rules r
             JOIN course_offerings o ON o.id = r.offering_id
             WHERE o.is_on = 1 AND o.first_day <= ?1 AND (o.last_day IS NULL OR o.last_day >= ?1)",
        )?
        .query_row([today.to_string()], |row| row.get::<_, i64>(0))
        .map(|count| u64::try_from(count).unwrap_or(0))
}

/// The course of an offering, with its term, in one line.
pub(crate) fn named(connection: &Connection, offering: OfferingId) -> rusqlite::Result<String> {
    connection
        .prepare_cached(
            "SELECT trim(coalesce(c.number, '') || ' ' || c.name)
                    || CASE o.term WHEN '' THEN '' ELSE ' · ' || o.term END
             FROM course_offerings o JOIN courses c ON c.id = o.course_id WHERE o.id = ?1",
        )?
        .query_row([offering.0], |row| row.get(0))
        .optional()
        .map(Option::unwrap_or_default)
}
