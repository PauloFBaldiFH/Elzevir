// SPDX-License-Identifier: GPL-3.0-or-later
//! Repository automation for Elzevir, run as `cargo xtask <command>`.
//!
//! Commands:
//! - `check-layers`: every workspace crate depends only on the Elzevir crates that
//!   `tools/layers.json` allows.
//! - `check-file-size`: no hand-written Rust file exceeds [`file_size::MAX_LINES`] lines.
//! - `codegen [--check]`: writes (or checks) `crates/elzevir-data/src/generated/` from
//!   `koha-lock.json` and `data/koha-<series>/`.
//! - `check-deviations`: validates `docs/known-deviations.md`.
//! - `check-sysprefs`: every Koha preference has a destination in `tools/sysprefs-triage.json`.
//! - `sysprefs-rate`: counts the destinations, and lists what each roadmap card creates.
//! - `check-english`: flags likely Portuguese prose in Markdown and Rust comments.
//! - `check-entries`: the registry of staff screens and the web router agree.
//! - `check-ontology-labels`: every term of the BIBFRAME ontology has a Portuguese label.
//! - `check-terms`: the interface text uses the glossary's terms (`data/elzevir/glossary.json`).
//! - `ledger [where <name>]`: port ledger, Koha subs cited with `/// Koha:` (needs
//!   `reference/koha`).
//! - `ci`: runs every check above, with `codegen` in check mode.
#![expect(
    clippy::print_stderr,
    reason = "xtask reports failures on the terminal"
)]

mod bibframe;
mod charsets;
mod codegen;
mod conformance;
mod currencies;
mod deviations;
mod entries;
mod factory_values;
mod file_size;
mod glossary;
mod i18n;
mod layers;
mod ledger;
mod library_people;
mod library_profiles;
mod marc_framework;
mod marc_coverage;
mod modules;
mod personal_data;
mod policy_choices;
mod screens;
mod search_fields;
mod sysprefs;
mod vocabularies;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let command = std::env::args().nth(1).unwrap_or_default();
    let root = workspace_root();
    let result = match command.as_str() {
        "check-layers" => layers::run(&root),
        "check-file-size" => file_size::run(&root),
        "codegen" => codegen::run(&root, codegen_mode()),
        "check-deviations" => deviations::run(&root),
        "check-sysprefs" => sysprefs::run(&root),
        "sysprefs-rate" => sysprefs::rate(&root),
        "check-entries" => entries::run(&root),
        "ledger" => ledger::run(&root, &std::env::args().skip(2).collect::<Vec<_>>()),
        "check-links" => i18n::check_links(&root),
        "check-english" => i18n::check_english(&root),
        "check-fluent" => i18n::check_fluent(&root),
        "check-ontology-labels" => i18n::check_ontology_labels(&root),
        "check-terms" => i18n::check_terms(&root),
        "check-comments-only" | "check-translation" => {
            i18n::compare(&root, &command, std::env::args().skip(2))
        }
        "ci" => layers::run(&root)
            .and_then(|()| file_size::run(&root))
            .and_then(|()| codegen::run(&root, codegen::Mode::Check))
            .and_then(|()| deviations::run(&root))
            .and_then(|()| sysprefs::run(&root))
            .and_then(|()| entries::run(&root))
            .and_then(|()| i18n::check_links(&root))
            .and_then(|()| i18n::check_fluent(&root))
            .and_then(|()| i18n::check_english(&root))
            .and_then(|()| i18n::check_ontology_labels(&root))
            .and_then(|()| i18n::check_terms(&root)),
        _ => Err(format!(
            "unknown command `{command}`; expected one of: check-layers, check-file-size, codegen [--check], check-deviations, check-sysprefs, sysprefs-rate, check-entries, check-links, check-fluent, check-ontology-labels, check-terms, check-english, check-comments-only, check-translation, ledger, ci"
        )),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

/// `codegen --check` compares; plain `codegen` writes.
fn codegen_mode() -> codegen::Mode {
    if std::env::args().any(|arg| arg == "--check") {
        codegen::Mode::Check
    } else {
        codegen::Mode::Write
    }
}

/// The workspace root is the parent of this crate's manifest directory.
fn workspace_root() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir.parent().unwrap_or(manifest_dir).to_path_buf()
}
