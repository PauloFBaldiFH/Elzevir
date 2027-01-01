// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the export commands write (docs/specs/catalog/command-line.md, items 9d and 9e).

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The exit code of an export that left records out: the file is whole, without them.
const LEFT_SOME_OUT: u8 = 3;

/// How an export ended, for whoever called it: `left_out` records are not in the file.
pub(crate) fn ending(left_out: usize) -> ExitCode {
    if left_out == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(LEFT_SOME_OUT)
    }
}

/// What `write` writes, in the file `output` or, without one, in the standard output.
///
/// A file is replaced only once the new one is whole and on the disk: when `write` fails,
/// or the disk fills, the previous file stays as it was. `write` flushes what it wrote.
pub(crate) fn write_to<T>(
    output: Option<&Path>,
    write: impl FnOnce(&mut dyn Write) -> Result<T, String>,
) -> Result<T, String> {
    let Some(path) = output else {
        return write(&mut BufWriter::new(io::stdout().lock()));
    };
    let failed = |error: io::Error| format!("cannot write {}: {error}", path.display());
    let (target, replaced) = match target(path).map_err(failed)? {
        Target::File(target, replaced) => (target, replaced),
        Target::Stream => {
            return write(&mut BufWriter::new(File::create(path).map_err(failed)?));
        }
    };
    let mut written = None;
    let published = elzevir_marc::publish_atomically(&target, |out| {
        if let Some(replaced) = &replaced {
            keep_access(out.get_ref(), replaced)?;
        }
        let result = write(out);
        let ended = match &result {
            Ok(_) => Ok(()),
            Err(error) => Err(io::Error::other(error.clone())),
        };
        written = Some(result);
        ended
    });
    match (published, written) {
        // What `write` said comes first: the other error only repeats it.
        (_, Some(Err(error))) => Err(error),
        (Err(error), _) => Err(failed(error)),
        (Ok(()), Some(Ok(done))) => Ok(done),
        (Ok(()), None) => Err(failed(io::Error::other("nothing was written"))),
    }
}

/// What a path names.
enum Target {
    /// A file, where it really is, and what it replaces.
    File(PathBuf, Option<fs::Metadata>),
    /// A pipe or a device, such as `/dev/stdout`, which nothing may replace.
    Stream,
}

fn target(path: &Path) -> io::Result<Target> {
    match fs::metadata(path) {
        Ok(found) if found.is_file() => Ok(Target::File(fs::canonicalize(path)?, Some(found))),
        Ok(_) => Ok(Target::Stream),
        // A link to a file that is not there yet makes that file, as before.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Ok(if fs::symlink_metadata(path).is_ok() {
                Target::Stream
            } else {
                Target::File(path.to_owned(), None)
            })
        }
        Err(error) => Err(error),
    }
}

/// Gives `file` the permissions of the file it replaces, and its owner when this process
/// may.
fn keep_access(file: &File, replaced: &fs::Metadata) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt as _, fchown};
        // Only the administrator gives a file away; anyone else already owns what they
        // make, and a refusal changes nothing in what is exported.
        fchown(file, Some(replaced.uid()), Some(replaced.gid())).ok();
    }
    file.set_permissions(replaced.permissions())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_text(out: &mut dyn Write, text: &str) -> Result<(), String> {
        out.write_all(text.as_bytes())
            .and_then(|()| out.flush())
            .map_err(|error| error.to_string())
    }

    /// The names in `directory`, to see that nothing is left behind.
    fn names(directory: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_failed_export_keeps_the_file_that_was_there() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("catalog.mrc");
        fs::write(&path, "the good one").unwrap();
        let failed = write_to::<()>(Some(&path), |out| {
            write_text(out, "half of")?;
            Err("the disk is full".to_owned())
        });
        assert_eq!(failed, Err("the disk is full".to_owned()));
        assert_eq!(fs::read_to_string(&path).unwrap(), "the good one");
        assert_eq!(names(directory.path()), ["catalog.mrc"]);

        write_to(Some(&path), |out| write_text(out, "the new one")).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "the new one");
        assert_eq!(names(directory.path()), ["catalog.mrc"]);
    }

    #[test]
    fn a_folder_that_is_not_there_is_an_error_with_the_path() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("missing").join("catalog.mrc");
        let error = write_to(Some(&path), |out| write_text(out, "a")).unwrap_err();
        assert!(error.contains("catalog.mrc"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_and_the_permissions_stay() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        let directory = tempfile::tempdir().unwrap();
        let (file, link) = (
            directory.path().join("catalog.mrc"),
            directory.path().join("latest.mrc"),
        );
        fs::write(&file, "old").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
        symlink(&file, &link).unwrap();
        write_to(Some(&link), |out| write_text(out, "new")).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&file).unwrap(), "new");
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
    }

    #[cfg(unix)]
    #[test]
    fn a_device_is_written_and_not_replaced() {
        write_to(Some(Path::new("/dev/null")), |out| write_text(out, "a")).unwrap();
        assert!(!fs::metadata("/dev/null").unwrap().is_file());
    }
}
