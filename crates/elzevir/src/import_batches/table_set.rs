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
use elzevir_app::import::isis::{self, IsisFiles, MAX_FDT_BYTES, MAX_XRF_BYTES};
use elzevir_app::import::isis_text::TextCode;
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

/// A dump, with the files that are read with it.
struct Dump<'s> {
    member: &'s SourceMember,
    reader: DumpReader,
    companions: Vec<&'s SourceMember>,
    xrf: Vec<u8>,
    fdt: Option<Vec<u8>>,
}

impl<'s> Dump<'s> {
    fn open(
        directory: &Dir,
        sources: &'s SourceSet,
        position: Option<usize>,
    ) -> Result<Self, String> {
        let member = dump_member(sources, position)?;
        let mut prefix = Vec::new();
        member_bytes(directory, sources, member.position)?
            .take(PREFIX_BYTES as u64)
            .read_to_end(&mut prefix)
            .map_err(io_error)?;
        let mut dump = Self {
            member,
            reader: DumpReader::of_member(&member.name, &prefix),
            companions: Vec::new(),
            xrf: Vec::new(),
            fdt: None,
        };
        if dump.reader == DumpReader::Isis {
            dump.xrf = dump
                .companion(directory, sources, "xrf", MAX_XRF_BYTES)?
                .ok_or_else(|| {
                    format!(
                        "ISIS base {0}: the file {0}.xrf is not in this set; bring the .mst and \
                         the .xrf together",
                        dump.name()
                    )
                })?;
            dump.fdt = dump.companion(directory, sources, "fdt", MAX_FDT_BYTES)?;
        }
        Ok(dump)
    }

    /// The name of the base, for ISIS.
    fn name(&self) -> &'s str {
        isis::base_name(&self.member.name).unwrap_or(&self.member.name)
    }

    /// The file of the same base that ends in `kind`, when the set has it.
    fn companion(
        &mut self,
        directory: &Dir,
        sources: &'s SourceSet,
        kind: &str,
        limit: usize,
    ) -> Result<Option<Vec<u8>>, String> {
        let name = format!("{}.{kind}", self.name());
        let mut found = sources
            .members
            .iter()
            .filter(|member| member.name.eq_ignore_ascii_case(&name));
        let Some(member) = found.next() else {
            return Ok(None);
        };
        if found.next().is_some() {
            return Err(format!("the set has more than one file {name}"));
        }
        if member.bytes > limit as u64 {
            return Err(format!("the file {name} is larger than ISIS makes it"));
        }
        let mut bytes = Vec::new();
        member_bytes(directory, sources, member.position)?
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        self.companions.push(member);
        Ok(Some(bytes))
    }

    fn files(&self) -> Option<IsisFiles<'_>> {
        (self.reader == DumpReader::Isis).then(|| IsisFiles {
            // A base in a folder of an archive is called by its own name.
            name: self.name().rsplit(['/', '\\']).next().unwrap_or_default(),
            xrf: &self.xrf,
            fdt: self.fdt.as_deref(),
        })
    }

    fn list(&self, directory: &Dir, sources: &SourceSet) -> Result<DumpTables, String> {
        let mut input = member_bytes(directory, sources, self.member.position)?;
        let tables = dump_tables::list(&mut input, self.reader, self.files().as_ref())?;
        drain(input)?;
        Ok(tables)
    }
}

/// Reads what is left, so that the member's digest is checked to its end.
fn drain(mut input: impl BufRead) -> Result<(), String> {
    io::copy(&mut input, &mut io::sink()).map_err(io_error)?;
    Ok(())
}

impl Batches {
    /// Lists the tables of a dump, without holding the batches meanwhile.
    pub(crate) fn dump_tables(
        self,
        batch: Batch,
        member: Option<usize>,
    ) -> Result<Box<SourceReview<DumpMember>>, String> {
        self.review_sources(batch, |directory, sources| {
            let dump = Dump::open(directory, sources, member)?;
            Ok(DumpMember {
                member: dump.member.position,
                dump: dump.list(directory, sources)?,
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
        text: Option<TextCode>,
    ) -> Result<Batch, String> {
        if parent.state != State::Review {
            return Err("reviewable source set required".into());
        }
        let sources = parent.sources.as_ref().ok_or("expected a source set")?;
        if source_set::stamp(sources)? != parent.sha256 {
            return Err("source set manifest changed".into());
        }
        let directory = self.batch_dir(&parent.id)?;
        let dump = Dump::open(&directory, sources, member)?;
        let mut listed = dump.list(&directory, sources)?;
        match (&mut listed.text, text) {
            (Some(read_as), Some(code)) => read_as.code = code,
            (None, Some(_)) => {
                return Err("only a base of ISIS takes a way to read its text".into());
            }
            (_, None) => {}
        }
        dump_tables::check(&listed, choices)?;
        self.stage_with("SourceSet", |batch, dir, available| {
            // The tables are on disk twice until the set is ready.
            let limit = available.min(self.available(dir)? / 2);
            let tables = scratch::KeyScratch::create(dir)?;
            let outputs = (0..choices.len())
                .map(|place| tables.write_table(place).map(BufWriter::new))
                .collect::<io::Result<Vec<_>>>()
                .map_err(io_error)?;
            let mut input = member_bytes(&directory, sources, dump.member.position)?;
            let written = dump_tables::extract(
                &mut input,
                (&listed, dump.files().as_ref()),
                choices,
                outputs,
                limit,
            )?;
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
            describe(&mut set, &dump, choices, written);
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
    dump: &Dump<'_>,
    choices: &[TableChoice],
    written: Vec<Extraction>,
) {
    let companions: Vec<_> = dump.companions.iter().map(|m| m.sha256.clone()).collect();
    let dump = dump.member;
    set.archive_sha256 = Some(dump.sha256.clone());
    for ((member, choice), mut extraction) in set.members.iter_mut().zip(choices).zip(written) {
        let mut path = dump
            .archive_path
            .clone()
            .unwrap_or_else(|| vec![dump.name.clone()]);
        path.push(choice.table.clone());
        member.archive_path = Some(path);
        extraction.companions.clone_from(&companions);
        member.extraction = Some(extraction);
    }
}
