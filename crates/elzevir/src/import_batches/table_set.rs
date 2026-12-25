// SPDX-License-Identifier: GPL-3.0-or-later
//! Chosen tables of a dump as a source set of their own (ADR 0047; spec
//! `universal-import-v4.md`, "Tables of a dump as members (6a)").
use std::io::{self, BufRead, BufWriter, Read};

use cap_std::fs::Dir;
use elzevir_app::import::batches::{
    DumpMember, SourceInput, SourceMember, SourceReview, SourceSet,
};
use elzevir_app::import::dump_tables::{
    self, DumpReader, DumpTables, Extraction, PREFIX_BYTES, TableChoice,
};
use elzevir_app::import::preview::MAX_IMPORT_FILE_BYTES;

use super::relations::member_bytes;
use super::{Batch, Batches, SOURCE, State, create_file, io_error, scratch, source_set};

/// The member that is the dump: the one asked for, or the only one.
fn dump_member(sources: &SourceSet, position: Option<usize>) -> Result<&SourceMember, String> {
    match (position, sources.members.as_slice()) {
        (Some(position), members) => members
            .iter()
            .find(|member| member.position == position)
            .ok_or_else(|| "unknown source member".into()),
        (None, [member]) => Ok(member),
        (None, _) => Err("the set has several members; say which one is the dump".into()),
    }
}

fn reader(directory: &Dir, sources: &SourceSet, position: usize) -> Result<DumpReader, String> {
    let mut prefix = Vec::new();
    member_bytes(directory, sources, position)?
        .take(PREFIX_BYTES as u64)
        .read_to_end(&mut prefix)
        .map_err(io_error)?;
    Ok(DumpReader::of(&prefix))
}

/// Reads what is left, so that the member's digest is checked to its end.
fn drain(mut input: impl BufRead) -> Result<(), String> {
    io::copy(&mut input, &mut io::sink()).map_err(io_error)?;
    Ok(())
}

fn list(directory: &Dir, sources: &SourceSet, position: usize) -> Result<DumpTables, String> {
    let reader = reader(directory, sources, position)?;
    let mut input = member_bytes(directory, sources, position)?;
    let tables = dump_tables::list(&mut input, reader)?;
    drain(input)?;
    Ok(tables)
}

impl Batches {
    /// Lists the tables of a dump, without holding the batches meanwhile.
    pub(crate) fn dump_tables(
        self,
        batch: Batch,
        member: Option<usize>,
    ) -> Result<Box<SourceReview<DumpMember>>, String> {
        self.review_sources(batch, |directory, sources| {
            let member = dump_member(sources, member)?.position;
            Ok(DumpMember {
                member,
                dump: list(directory, sources, member)?,
            })
        })
    }

    /// Stages `choices`, in their order, as a set with the origin and the
    /// class of `parent`.
    pub(crate) fn stage_table_set(
        &self,
        parent: &Batch,
        member: Option<usize>,
        choices: &[TableChoice],
    ) -> Result<Batch, String> {
        if parent.state != State::Review {
            return Err("reviewable source set required".into());
        }
        let sources = parent.sources.as_ref().ok_or("expected a source set")?;
        if source_set::stamp(sources)? != parent.sha256 {
            return Err("source set manifest changed".into());
        }
        let directory = self.batch_dir(&parent.id)?;
        let dump = dump_member(sources, member)?;
        let listed = list(&directory, sources, dump.position)?;
        dump_tables::check(&listed, choices)?;
        self.stage_with("SourceSet", |batch, dir, available| {
            // The tables are on disk twice until the set is ready.
            let limit = available.min(self.available(dir)? / 2);
            let tables = scratch::KeyScratch::create(dir)?;
            let outputs = (0..choices.len())
                .map(|place| tables.write_table(place).map(BufWriter::new))
                .collect::<io::Result<Vec<_>>>()
                .map_err(io_error)?;
            let mut input = member_bytes(&directory, sources, dump.position)?;
            let written = dump_tables::extract(&mut input, &listed, choices, outputs, limit)?;
            drain(input)?;
            let inputs = choices
                .iter()
                .enumerate()
                .map(|(place, choice)| {
                    Ok(SourceInput {
                        name: format!("{}.csv", choice.table),
                        input: Box::new(tables.read_table(place).map_err(io_error)?),
                    })
                })
                .collect::<Vec<Result<_, String>>>();
            let mut file = create_file(dir, SOURCE)?;
            let inputs = Box::new(inputs.into_iter());
            let limit = MAX_IMPORT_FILE_BYTES as u64;
            let mut set = source_set::capture(sources.origin.clone(), inputs, &mut file, limit)?;
            file.sync_all().map_err(io_error)?;
            describe(&mut set, dump, choices, written);
            batch.sha256 = source_set::stamp(&set)?;
            batch.sources = Some(set);
            batch.class = parent.class;
            Ok(())
        })
    }
}

/// Says in the manifest which table of which dump each member is.
fn describe(
    set: &mut SourceSet,
    dump: &SourceMember,
    choices: &[TableChoice],
    written: Vec<Extraction>,
) {
    set.archive_sha256 = Some(dump.sha256.clone());
    for ((member, choice), extraction) in set.members.iter_mut().zip(choices).zip(written) {
        let mut path = dump
            .archive_path
            .clone()
            .unwrap_or_else(|| vec![dump.name.clone()]);
        path.push(choice.table.clone());
        member.archive_path = Some(path);
        member.extraction = Some(extraction);
    }
}
