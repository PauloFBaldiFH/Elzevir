// SPDX-License-Identifier: GPL-3.0-or-later
//! The course reserves in `switch-from-koha` (docs/specs/circulation/course-reserves.md,
//! section 3b): the courses come after the Items and the records they name, and the module
//! is turned on when Koha had it on, or has Items under the rule of a course.

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaCourse, KohaCourseMigrated, KohaPlan};
use elzevir_app::modules::Module;
use elzevir_store::ElzevirStore;

/// Brings the courses and tells what came.
pub(crate) fn run(store: &ElzevirStore, plan: &KohaPlan) -> Result<String, String> {
    let mut done = KohaCourseMigrated::default();
    for course in &plan.courses.courses {
        let answer = store
            .submit(WriteCommand::BringKohaCourse(Box::new(course.clone())))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::KohaCourseBrought(write) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        done.add(write);
    }
    if plan.courses.used {
        crate::koha_cash_cli::turn_on(store, Module::CourseReserves)?;
    }
    Ok(report(plan, &done))
}

/// The course and its period, in one line. A course says nothing of a patron.
fn line(course: &KohaCourse) -> String {
    let period = [&course.offering.term, &course.offering.class];
    let mut line = course.course.title();
    for part in period.into_iter().filter(|part| !part.is_empty()) {
        line.push_str(", ");
        line.push_str(part);
    }
    line
}

fn report(plan: &KohaPlan, done: &KohaCourseMigrated) -> String {
    let read = &plan.courses;
    let mut text = format!(
        "courses: {} brought; titles of their reading lists: {}; items set aside: {}\n\
         the module of the course reserves is {}\n",
        read.courses.len(),
        done.entries,
        done.items,
        if read.used { "on" } else { "off, as in Koha" }
    );
    let counts = [
        (
            read.courses_left,
            "courses without a number in Koha, left out",
        ),
        (
            read.given_back,
            "items a course was changing in Koha, which have their own values again and the \
             course's as a rule",
        ),
        (
            read.other_branch,
            "items a course sent to another branch: the home branch is their own one again, and \
             no course changes the branch here",
        ),
        (
            read.emptied,
            "items a course left without a type, a location or a collection, which no course \
             does here",
        ),
        (
            done.records_left,
            "titles whose record did not come, left out",
        ),
        (
            done.items_left,
            "items that did not come, or whose type did not, left out of their course",
        ),
        (
            read.reserves_left,
            "reserves of a course or of a title that is not in Koha, left out",
        ),
        (
            read.without_instructor,
            "courses with no instructor, who is asked for when the period is edited",
        ),
        (
            read.places_left,
            "numbers of students that are not a number, left out",
        ),
        (read.cut, "names, notes or instructors past the limit, cut"),
    ];
    // Writing to a String cannot fail.
    for (count, what) in counts {
        if count > 0 {
            writeln!(text, "{what}: {count}").unwrap_or_default();
        }
    }
    let on: Vec<&KohaCourse> = (read.courses.iter())
        .filter(|course| course.offering.is_on)
        .collect();
    if !on.is_empty() {
        writeln!(
            text,
            "courses that go on until somebody gives them a last day, which Koha does not \
             have: {}",
            on.len()
        )
        .unwrap_or_default();
        for course in on {
            writeln!(text, "  {}", line(course)).unwrap_or_default();
        }
    }
    text
}
