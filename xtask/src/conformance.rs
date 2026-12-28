// SPDX-License-Identifier: GPL-3.0-or-later
//! The report of the ten interaction questions, `data/elzevir/screen-conformance.tsv`
//! (`docs/specs/interface/screen-conformance.md`, evolution roadmap item T-CONF-01), as
//! `check-entries` reads it: one line for each staff screen of the registry, each with its ten
//! answers. Whether an answer is true is a question for a browser, and
//! `e2e/screen-conformance.mjs` asks it.

use std::collections::BTreeMap;

/// The report, one line per screen.
pub(crate) const REPORT: &str = "data/elzevir/screen-conformance.tsv";

/// How many answers are "no" today. The number only falls: a change that corrects screens lowers
/// it here, and no change raises it.
const LEFT: usize = 0;

/// The questions of `CLAUDE.md`, "The ten interaction questions".
const QUESTIONS: usize = 10;

/// How a new line is written, for the messages.
const WRITE: &str = "run `node e2e/screen-conformance.mjs <elzevir binary> --write`";

/// What is wrong with `report` for the registry's screens, given by `routes`. `is_file` says whether a path of the repository is
/// a file, for the answers that name their proof.
pub(crate) fn compare(
    routes: &[&str],
    report: &str,
    is_file: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let mut errors = Vec::new();
    let mut lines: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for line in report.lines().filter(|line| !line.starts_with('#')) {
        let mut cells = line.split('\t');
        let route = cells.next().unwrap_or_default();
        if lines.insert(route, cells.collect()).is_some() {
            errors.push(format!("{REPORT}: the screen {route} has two lines"));
        }
    }
    for route in routes {
        if !lines.contains_key(route) {
            errors.push(format!(
                "{REPORT}: the screen {route} does not answer the ten questions; {WRITE}"
            ));
        }
    }
    for (route, answers) in &lines {
        if !routes.contains(route) {
            errors.push(format!("{REPORT}: {route} is no screen of the registry"));
        }
        if answers.len() != QUESTIONS {
            errors.push(format!(
                "{REPORT}: {route} has {} answers, not {QUESTIONS}",
                answers.len()
            ));
        }
        for (at, answer) in answers.iter().enumerate() {
            if let Err(why) = check(answer, is_file) {
                errors.push(format!("{REPORT}: {route}, question {}: {why}", at + 1));
            }
        }
    }
    errors.extend(
        left(
            (lines.values().flatten())
                .filter(|answer| **answer == "no")
                .count(),
            LEFT,
        )
        .err(),
    );
    errors
}

/// Whether `answer` is one the report may hold.
fn check(answer: &str, is_file: &dyn Fn(&str) -> bool) -> Result<(), String> {
    match answer.split_once(':') {
        None if ["yes", "no", "n/a", "?"].contains(&answer) => Ok(()),
        Some(("yes", proof)) if is_file(proof) => Ok(()),
        Some(("yes", proof)) => Err(format!("the proof {proof:?} is not a file")),
        Some(("n/a", reason)) if !reason.trim().is_empty() => Ok(()),
        _ => Err(format!("{answer:?} is no answer")),
    }
}

/// Whether the number of "no" is `kept`, the one written in [`LEFT`].
fn left(no: usize, kept: usize) -> Result<(), String> {
    match no.cmp(&kept) {
        std::cmp::Ordering::Equal => Ok(()),
        std::cmp::Ordering::Less => Err(format!(
            "{REPORT}: {no} answers are \"no\", fewer than the {kept} of xtask/src/conformance.rs; lower LEFT to {no}"
        )),
        std::cmp::Ordering::Greater => Err(format!(
            "{REPORT}: {no} answers are \"no\", more than the {kept} there were; correct the screens"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn errors(report: &str) -> Vec<String> {
        let mut errors = compare(&["/equipe"], report, &|path| path == "e2e/kept.mjs");
        // The number of "no" has a test of its own.
        errors.retain(|error| !error.contains("answers are \"no\""));
        errors
    }

    fn line(route: &str, answers: [&str; QUESTIONS]) -> String {
        format!("{route}\t{}\n", answers.join("\t"))
    }

    #[test]
    fn every_screen_has_one_line_with_ten_answers() {
        let good = line("/equipe", ["yes"; QUESTIONS]);
        assert_eq!(errors(&format!("# heading\n{good}")), [""; 0]);
        assert!(errors("")[0].contains("/equipe does not answer"));
        assert!(errors(&format!("{good}{good}"))[0].contains("two lines"));
        let gone = line("/equipe/gone", ["yes"; QUESTIONS]);
        assert!(errors(&format!("{good}{gone}"))[0].contains("no screen of the registry"));
        assert!(errors("/equipe\tyes\n")[0].contains("has 1 answers"));
    }

    #[test]
    fn an_answer_written_by_hand_names_its_proof_or_its_reason() {
        let with = |answer| {
            let mut answers = ["n/a"; QUESTIONS];
            answers[3] = answer;
            errors(&line("/equipe", answers))
        };
        for good in ["?", "no", "yes:e2e/kept.mjs", "n/a:answers with a file"] {
            assert_eq!(with(good), [""; 0], "{good}");
        }
        for wrong in ["yes:e2e/gone.mjs", "n/a:", "maybe", "no:later", ""] {
            assert!(with(wrong)[0].contains("question 4"), "{wrong}");
        }
    }

    #[test]
    fn the_number_of_no_is_the_one_written_down() {
        assert_eq!(left(2, 2), Ok(()));
        assert!(left(3, 2).unwrap_err().contains("correct the screens"));
        assert!(left(1, 2).unwrap_err().contains("lower LEFT"));
    }
}
