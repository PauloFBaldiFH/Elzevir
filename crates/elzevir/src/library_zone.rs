// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes the library's time zone in `DATA_DIR/elzevir.toml`, keeping everything a person
//! wrote there, comments included.
use serde::Deserialize;
use std::{io::Write as _, path::Path};
use toml::Spanned;

/// Where the time zone stands in the file; the rest is not looked at.
#[derive(Deserialize)]
struct Place {
    library: Option<Library>,
}

#[derive(Deserialize)]
struct Library {
    time_zone: Option<Spanned<String>>,
}

/// The zone `name` names, spelled as the time zone database does.
pub(crate) fn named(name: &str) -> Result<String, String> {
    jiff::tz::TimeZone::get(name)
        .ok()
        .and_then(|zone| zone.iana_name().map(str::to_owned))
        .ok_or_else(|| "unknown time zone; write it as in America/Sao_Paulo".to_owned())
}

/// Saves `name` as the library's time zone. The running server applies it when it restarts.
pub(crate) fn save(directory: &Path, name: &str) -> Result<(), String> {
    let path = directory.join("elzevir.toml");
    let before = match std::fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Err("cannot read the library configuration".into()),
    };
    let after = with_zone(before.as_deref().unwrap_or_default(), name)?;
    // What the server would refuse is never written, whoever made the mistake.
    crate::config::from_text(directory, &path, Some(&after))?;
    let mut file = tempfile::NamedTempFile::new_in(directory)
        .map_err(|_| "cannot stage the library configuration")?;
    file.write_all(after.as_bytes())
        .and_then(|()| file.as_file().sync_all())
        .map_err(|_| "cannot save the library configuration")?;
    if before.is_some() {
        crate::file_owner::configuration(file.path(), &path)?;
    } else {
        let owner = crate::file_owner::institution_owner(directory);
        crate::file_owner::private_tree(file.path(), &owner)?;
    }
    file.persist(&path)
        .map_err(|_| "cannot publish the library configuration")?;
    Ok(())
}

/// `source` with `[library] time_zone` equal to `name` and nothing else changed.
fn with_zone(source: &str, name: &str) -> Result<String, String> {
    let name = named(name)?;
    let place: Place = toml::from_str(source).map_err(|_| "invalid library configuration")?;
    let value = toml::Value::from(name.as_str()).to_string();
    let line = format!("time_zone = {value}\n");
    let mut text = source.to_owned();
    if let Some(old) = place.library.as_ref().and_then(|l| l.time_zone.as_ref()) {
        text.replace_range(old.span(), &value);
    } else if let Some(end) = header_end(source) {
        text.insert_str(end, &line);
    } else {
        if !text.is_empty() {
            text.push_str(if text.ends_with('\n') { "\n" } else { "\n\n" });
        }
        text += "[library]\n";
        text += &line;
    }
    // The text was edited by hand, so its meaning is compared with the intended one.
    let mut intended: toml::Table =
        toml::from_str(source).map_err(|_| "invalid library configuration")?;
    intended
        .entry("library")
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .ok_or("invalid library configuration")?
        .insert("time_zone".into(), name.into());
    if toml::from_str::<toml::Table>(&text).ok() == Some(intended) {
        Ok(text)
    } else {
        Err("the library configuration needs to be edited by hand".into())
    }
}

/// The start of the line after `[library]`, when the file has that section.
fn header_end(source: &str) -> Option<usize> {
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        at += line.len();
        let words = line.split('#').next().unwrap_or_default().trim();
        let section = words.strip_prefix('[').and_then(|w| w.strip_suffix(']'));
        if section.is_some_and(|name| name.trim() == "library") && line.ends_with('\n') {
            return Some(at);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZONE: &str = "America/Bahia";

    #[test]
    fn the_zone_changes_and_what_a_person_wrote_stays() {
        for (before, after) in [
            ("", "[library]\ntime_zone = \"America/Bahia\"\n"),
            (
                "# Ours\n[library] # the branch\ntime_zone = 'UTC'  # rented\n\n[catalog]\n",
                "# Ours\n[library] # the branch\ntime_zone = \"America/Bahia\"  # rented\n\n[catalog]\n",
            ),
            (
                "[library]\n# no zone yet\n[catalog]\n",
                "[library]\ntime_zone = \"America/Bahia\"\n# no zone yet\n[catalog]\n",
            ),
            (
                "[catalog]\n# end",
                "[catalog]\n# end\n\n[library]\ntime_zone = \"America/Bahia\"\n",
            ),
            (
                "library.time_zone = \"UTC\"\n",
                "library.time_zone = \"America/Bahia\"\n",
            ),
        ] {
            assert_eq!(with_zone(before, ZONE).unwrap(), after);
        }
    }

    #[test]
    fn a_text_that_only_looks_like_the_section_is_not_edited() {
        let before = "note = \"\"\"\n[library]\n\"\"\"\n";
        assert!(with_zone(before, ZONE).unwrap_err().contains("by hand"));
        assert!(with_zone("library = {}\n", ZONE).is_err());
        assert!(with_zone("[library\n", ZONE).is_err());
        assert!(with_zone("", "Mars/Olympus").is_err());
        assert!(with_zone("", "UTC\"\nevil = \"1").is_err());
    }

    #[test]
    fn saving_is_read_back_and_a_broken_file_is_left_as_it_was() {
        let directory = tempfile::tempdir().unwrap();
        save(directory.path(), ZONE).unwrap();
        let loaded = crate::config::load(directory.path()).unwrap();
        assert_eq!(loaded.time_zone.iana_name(), Some(ZONE));
        assert!(loaded.zone_chosen);
        let path = directory.path().join("elzevir.toml");
        let broken = "[library]\ncolor = \"blue\"\n";
        std::fs::write(&path, broken).unwrap();
        assert!(save(directory.path(), ZONE).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
        let left = std::fs::read_dir(directory.path()).unwrap().count();
        assert_eq!(left, 1, "no staged file stays behind");
    }

    #[cfg(unix)]
    #[test]
    fn a_new_file_is_private_to_the_library() {
        use std::os::unix::fs::PermissionsExt as _;
        let directory = tempfile::tempdir().unwrap();
        save(directory.path(), ZONE).unwrap();
        let mode = std::fs::metadata(directory.path().join("elzevir.toml"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
