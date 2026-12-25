// SPDX-License-Identifier: GPL-3.0-or-later
//! Fuzz target: an RDF/XML document of another catalog must be read or refused within its
//! limits, and what it gives must be a record the catalog could store.
#![no_main]

use elzevir_app::rdf::{foreign_record, read_rdf_xml};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(nodes) = read_rdf_xml(data) {
        std::hint::black_box(foreign_record(&nodes));
    }
});
