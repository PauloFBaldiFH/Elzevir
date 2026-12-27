// SPDX-License-Identifier: GPL-3.0-or-later
//! The `export-authorities` role (docs/specs/catalog/authority-export.md, items 1 to 6 and 18).

use std::fs::File;
use std::io::{BufWriter, Write};
use std::num::NonZeroUsize;
use std::path::PathBuf;

use clap::{Args, ValueEnum};
use elzevir_app::authority_export::{
    AuthorityExportOptions, AuthorityFormat, AuthorityRecordSource, AuthoritySelection,
    export_authorities, valid_agency,
};
use elzevir_app::rdf::{IriBase, RdfFormat};
use elzevir_domain::catalog::SubjectKind;

use crate::open_store;

/// Authorities read from the database at a time (item 5).
const BATCH: NonZeroUsize = NonZeroUsize::new(1024).unwrap();

/// `elzevir export-authorities`.
#[derive(Args)]
pub(crate) struct ExportAuthoritiesArgs {
    /// Institution data directory.
    #[arg(long)]
    data_dir: PathBuf,
    /// Where to write the file; standard output when absent.
    #[arg(long)]
    output: Option<PathBuf>,
    /// What to write: MARC21 as ISO 2709 or as a MARCXML collection, or MADS/RDF as Turtle
    /// or RDF/XML.
    #[arg(long, value_enum, default_value_t = Format::Marc21)]
    format: Format,
    /// Only the authorities of this class; may be repeated.
    #[arg(long = "class", value_enum)]
    classes: Vec<Class>,
    /// Where the IRIs of the library's resources start, such as
    /// `https://biblioteca.example/bibframe`; needed for RDF.
    #[arg(long, value_name = "URL")]
    iri_base: Option<String>,
    /// The MARC organization code that numbers the authorities made in Elzevir (MARC21);
    /// without it, the one the library chose, else `Elzevir`.
    #[arg(long)]
    agency: Option<String>,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Marc21,
    Marcxml,
    Turtle,
    Rdfxml,
}

#[derive(Clone, Copy, ValueEnum)]
enum Class {
    Person,
    Family,
    Organization,
    Meeting,
    Title,
    Period,
    Topic,
    Place,
    GenreForm,
}

impl From<Class> for SubjectKind {
    fn from(class: Class) -> Self {
        match class {
            Class::Person => Self::Person,
            Class::Family => Self::Family,
            Class::Organization => Self::Organization,
            Class::Meeting => Self::Meeting,
            Class::Title => Self::Title,
            Class::Period => Self::Temporal,
            Class::Topic => Self::Topic,
            Class::Place => Self::Place,
            Class::GenreForm => Self::GenreForm,
        }
    }
}

pub(crate) fn run(args: &ExportAuthoritiesArgs) -> Result<(), String> {
    if args
        .agency
        .as_deref()
        .is_some_and(|code| !valid_agency(code))
    {
        return Err(
            "--agency must be an organization code of up to 256 bytes, without parentheses, \
             control characters or spaces around it"
                .to_owned(),
        );
    }
    let rdf = |syntax| match &args.iri_base {
        Some(base) => Ok(AuthorityFormat::Rdf {
            syntax,
            base: IriBase::new(base),
        }),
        None => Err("--iri-base is needed for an RDF export".to_owned()),
    };
    let format = match args.format {
        Format::Marc21 => AuthorityFormat::Iso2709,
        Format::Marcxml => AuthorityFormat::MarcXml,
        Format::Turtle => rdf(RdfFormat::Turtle)?,
        Format::Rdfxml => rdf(RdfFormat::RdfXml)?,
    };
    let data = open_store(&args.data_dir)?;
    let agency = match &args.agency {
        Some(code) => code.clone(),
        None => data.store.agency().map_err(|e| e.to_string())?,
    };
    let mut out: BufWriter<Box<dyn Write>> = BufWriter::new(match &args.output {
        Some(path) => Box::new(
            File::create(path).map_err(|e| format!("cannot create {}: {e}", path.display()))?,
        ),
        None => Box::new(std::io::stdout().lock()),
    });
    let options = AuthorityExportOptions {
        selection: AuthoritySelection {
            kinds: args.classes.iter().map(|class| (*class).into()).collect(),
            agency,
        },
        only: None,
        format,
        today: jiff::Zoned::now().date(),
        batch: BATCH,
    };
    // The export flushes what it wrote, so nothing is left in the buffer.
    let report = export_authorities(&data.store, &mut out, &options).map_err(|e| e.to_string())?;
    for (key, failure) in &report.failures {
        eprintln!(
            "elzevir: authority ({}){} not exported: {failure}",
            key.agency, key.number
        );
    }
    eprintln!(
        "elzevir: {} authorities exported, {} failed",
        report.written,
        report.failures.len()
    );
    Ok(())
}
