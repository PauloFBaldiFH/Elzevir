// SPDX-License-Identifier: GPL-3.0-or-later
//! What each Zstandard setting costs in a backup: size, time to write, time to read back
//! and peak memory. The input is the database of a synthetic catalog, the part of a
//! backup that compresses, and a file of random bytes, which stands for digital objects
//! (PDF, JPEG) that are compressed already.
//!
//! `ELZEVIR_BENCH_RECORDS` sets the catalog size (20 000 unless set) and
//! `ELZEVIR_BENCH_DIR` keeps it between runs. Linux only: peak memory comes from `/proc`.
//! Run with `cargo bench -p elzevir --bench backup_compression`.
#![expect(
    clippy::unwrap_used,
    clippy::print_stdout,
    clippy::float_arithmetic,
    clippy::cast_precision_loss,
    reason = "benchmark binary: fails loudly and prints its measurements"
)]

#[expect(dead_code, reason = "the module also serves the benches that search")]
mod catalog;

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

/// Each measure is the fastest of this many runs, the one with the least interference.
const RUNS: usize = 3;

/// The largest window a backup may ask of the program that restores it (8 MiB).
const WINDOW_LOG: u32 = 23;

/// One setting of the compressor.
#[derive(Clone, Copy)]
struct Setting {
    level: i32,
    /// Compression threads beside the one that reads. Zero compresses in that one, as
    /// the program does.
    workers: u32,
    /// Looks for repetition over the whole window instead of the one of the level.
    long: bool,
}

const fn level(level: i32) -> Setting {
    Setting {
        level,
        workers: 0,
        long: false,
    }
}

/// 1, 3 and 7 are the three profiles of the panel.
const SETTINGS: [Setting; 12] = [
    level(1),
    level(3),
    level(5),
    level(7),
    level(9),
    level(12),
    Setting {
        long: true,
        ..level(3)
    },
    Setting {
        long: true,
        ..level(7)
    },
    Setting {
        workers: 2,
        ..level(3)
    },
    Setting {
        workers: 4,
        ..level(3)
    },
    Setting {
        workers: 2,
        ..level(7)
    },
    Setting {
        workers: 4,
        ..level(7)
    },
];

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    if let [_, step, rest @ ..] = arguments.as_slice()
        && step == "measure"
    {
        return measure(rest);
    }
    // Do not build fixtures during nextest discovery.
    if !arguments.iter().any(|argument| argument == "--bench") {
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let kept = catalog::kept_directory().unwrap_or_else(|| scratch.path().join("catalog"));
    let records = if std::env::var_os("ELZEVIR_BENCH_RECORDS").is_some() {
        catalog::records_asked()
    } else {
        20_000
    };
    // A real catalog lies between the two: it repeats phrases, but not every 200 records.
    let database = |name: &str, terms| {
        let folder = kept.join(name);
        let (store, index, _) = catalog::open_or_build(&folder, records, terms);
        drop(index);
        store.shutdown().unwrap();
        folder.join("elzevir.db")
    };
    let phrases = database("phrases", catalog::Terms::Distinct);
    let words = database("words", catalog::Terms::Varied);
    let objects = scratch.path().join("objects");
    random_bytes(&objects, 256 << 20);

    println!(
        "| Input | Level | Threads | Long | Size | Ratio | Write | Read back | Memory, write | Memory, read |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|");
    for (name, input, settings) in [
        ("repeated phrases", &phrases, &SETTINGS[..]),
        ("repeated words", &words, &SETTINGS[..]),
        ("digital objects", &objects, &SETTINGS[..4]),
    ] {
        let bytes = std::fs::metadata(input).unwrap().len();
        for setting in settings {
            row(name, input, bytes, *setting, scratch.path());
        }
    }
}

/// Measures one setting in processes of its own, so that each peak is its own.
fn row(name: &str, input: &Path, bytes: u64, setting: Setting, scratch: &Path) {
    let packed = scratch.join("packed");
    let run = |step: &str| {
        (0..RUNS)
            .map(|_| {
                let output = Command::new(std::env::current_exe().unwrap())
                    .args(["measure", step])
                    .args([input, &packed])
                    .args([
                        setting.level.to_string(),
                        setting.workers.to_string(),
                        setting.long.to_string(),
                    ])
                    .output()
                    .unwrap();
                assert!(output.status.success(), "{output:?}");
                let text = String::from_utf8(output.stdout).unwrap();
                let (seconds, memory) = text.trim().split_once(' ').unwrap();
                (
                    seconds.parse::<f64>().unwrap(),
                    memory.parse::<u64>().unwrap(),
                )
            })
            .min_by(|one, other| one.0.total_cmp(&other.0))
            .unwrap()
    };
    let write = run("pack");
    let size = std::fs::metadata(&packed).unwrap().len();
    let read = run("unpack");
    let megabytes = |bytes: u64| bytes as f64 / 1e6;
    println!(
        "| {name}, {:.1} MB | {} | {} | {} | {:.1} MB | {:.2} | {:.2} s ({:.0} MB/s) | {:.2} s | {} MiB | {} MiB |",
        megabytes(bytes),
        setting.level,
        setting.workers.max(1),
        if setting.long { "yes" } else { "no" },
        megabytes(size),
        bytes as f64 / size as f64,
        write.0,
        megabytes(bytes) / write.0,
        read.0,
        write.1 / 1024,
        read.1 / 1024,
    );
}

/// One step in this process. Prints its seconds and the peak memory in KiB.
fn measure(arguments: &[String]) {
    let [step, input, packed, level, workers, long]: &[String; 6] = arguments.try_into().unwrap();
    let (input, packed) = (PathBuf::from(input), PathBuf::from(packed));
    let started = Instant::now();
    if step == "pack" {
        let output = BufWriter::new(File::create(packed).unwrap());
        let mut encoder =
            zstd::stream::write::Encoder::new(output, level.parse().unwrap()).unwrap();
        encoder.multithread(workers.parse().unwrap()).unwrap();
        if long == "true" {
            encoder.long_distance_matching(true).unwrap();
            encoder.window_log(WINDOW_LOG).unwrap();
        }
        copy(File::open(input).unwrap(), &mut encoder);
        encoder
            .finish()
            .unwrap()
            .into_inner()
            .unwrap()
            .sync_all()
            .unwrap();
    } else {
        let mut decoder =
            zstd::stream::read::Decoder::new(BufReader::new(File::open(packed).unwrap())).unwrap();
        // The limit the program restores with. A larger window would fail here.
        decoder.window_log_max(WINDOW_LOG).unwrap();
        copy(decoder, &mut std::io::sink());
    }
    println!("{} {}", started.elapsed().as_secs_f64(), peak_memory());
}

fn copy(mut from: impl Read, to: &mut impl Write) {
    let mut block = vec![0; 64 * 1024];
    loop {
        let read = from.read(&mut block).unwrap();
        if read == 0 {
            return;
        }
        to.write_all(block.get(..read).unwrap()).unwrap();
    }
}

fn peak_memory() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .and_then(|value| value.trim().strip_suffix(" kB"))
        .unwrap()
        .parse()
        .unwrap()
}

/// `length` bytes with no repetition to find, the same ones in every run.
fn random_bytes(path: &Path, length: usize) {
    let mut output = BufWriter::new(File::create(path).unwrap());
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    for _ in 0..length / 8 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        output.write_all(&state.to_le_bytes()).unwrap();
    }
    output.flush().unwrap();
}
