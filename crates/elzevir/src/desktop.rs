// SPDX-License-Identifier: GPL-3.0-or-later
//! Desktop launcher for the panel, so daily use needs no typed command.
//!
//! Linux follows the freedesktop.org specifications: an application entry
//! with `Terminal=true` lets the desktop open its own terminal, whichever it
//! is. An autostart entry runs the tray at login, which starts the server.
//! Windows shortcuts are created by `install.ps1`; here Windows only learns to open a backup.
//!
//! A backup ends in `.elzevir.zst`, and `.zst` belongs to other programs too. Linux names the
//! whole ending in its own file type. Windows sees only the last extension, so Elzevir adds
//! one command to the menu of a file whose name has the whole ending, and changes neither the
//! default program nor the icon of `.zst`.

use std::path::{Path, PathBuf};

// Generated from elzevir_backup_icon::svg_unencrypted in the Rust asset collection.
const BACKUP_ICON: &str = include_str!("backup-unencrypted.svg");
const BACKUP_MIME: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-elzevir-backup">
    <comment>Elzevir backup</comment>
    <sub-class-of type="application/zstd"/>
    <glob pattern="*.elzevir.zst" weight="90"/>
  </mime-type>
</mime-info>"#;
const ENTRY: &str = "elzevir.desktop";
const OPENER: &str = "elzevir-backup.desktop";
const AUTOSTART: &str = "elzevir-background.desktop";
const ICON: &str = include_str!("../../elzevir-web/assets/elzevir-mark.svg");

/// Arguments of `elzevir desktop`.
#[derive(clap::Args)]
pub(crate) struct Args {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// Add the launcher to the menu and the desktop, start the server at login and open
    /// backups from the file manager. On Windows, only the last one.
    Install,
    /// Remove what install added.
    Remove,
}

/// Where the launcher files live for the current user.
struct Places {
    entry: PathBuf,
    opener: PathBuf,
    icon: PathBuf,
    backup_icon: PathBuf,
    backup_mime: PathBuf,
    autostart: PathBuf,
    desktop: Option<PathBuf>,
}

pub(crate) fn run(args: &Args) -> Result<(), String> {
    if cfg!(windows) {
        return windows_menu(&args.action);
    }
    if !cfg!(target_os = "linux") {
        return Err("desktop launchers are created by the installer on this system".into());
    }
    let home = absolute_env("HOME").ok_or("HOME unavailable")?;
    let data = absolute_env("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
    let config = absolute_env("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
    let user_dirs = std::fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
    let places = Places {
        entry: data.join("applications").join(ENTRY),
        opener: data.join("applications").join(OPENER),
        backup_icon: data.join("icons/hicolor/scalable/mimetypes/application-x-elzevir-backup.svg"),
        backup_mime: data.join("mime/packages/elzevir-backup.xml"),
        icon: data.join("icons/hicolor/scalable/apps/elzevir.svg"),
        autostart: config.join("autostart").join(AUTOSTART),
        desktop: Some(desktop_dir(&user_dirs, &home)).filter(|path| path.is_dir()),
    };
    match args.action {
        Action::Install => {
            let executable = crate::installation::program()
                .map_err(|_| "cannot locate the elzevir executable")?;
            install(
                &places,
                &entry(&executable)?,
                &opener_entry(&executable)?,
                &autostart_entry(&executable)?,
            )
        }
        Action::Remove => remove(&places),
    }
}

fn absolute_env(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// The desktop folder from `user-dirs.dirs`, which localized systems rename
/// (for example "Área de Trabalho"); `~/Desktop` otherwise.
fn desktop_dir(user_dirs: &str, home: &Path) -> PathBuf {
    user_dirs
        .lines()
        .filter_map(|line| line.trim().strip_prefix("XDG_DESKTOP_DIR="))
        .filter_map(|value| value.strip_prefix('"')?.strip_suffix('"'))
        .find_map(|value| match value.strip_prefix("$HOME") {
            Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
            None => Some(PathBuf::from(value)).filter(|path| path.is_absolute()),
        })
        .unwrap_or_else(|| home.join("Desktop"))
}

/// Quotes one Exec argument as the Desktop Entry Specification requires.
fn exec_argument(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for character in value.chars() {
        match character {
            '"' | '`' | '$' | '\\' => {
                quoted.push_str("\\\\");
                quoted.push(character);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(character),
        }
    }
    quoted.push('"');
    quoted
}

fn exec_path(executable: &Path) -> Result<String, String> {
    executable
        .to_str()
        .filter(|path| !path.chars().any(char::is_control))
        .map(exec_argument)
        .ok_or_else(|| "the executable path cannot be written in a launcher".to_owned())
}

/// Login entry: the tray starts the server and shows its state (Paulo, 2026-11-20).
fn autostart_entry(executable: &Path) -> Result<String, String> {
    let english = elzevir_panel::Messages::new("en").map_err(|error| error.to_string())?;
    Ok(format!(
        "[Desktop Entry]\nType=Application\nVersion=1.5\nName=Elzevir\n\
         Comment={}\nExec={} tray\nIcon=elzevir\nTerminal=false\n\
         NoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
        english.get("desktop-autostart"),
        exec_path(executable)?,
    ))
}

fn entry(executable: &Path) -> Result<String, String> {
    let path = exec_path(executable)?;
    let english = elzevir_panel::Messages::new("en").map_err(|error| error.to_string())?;
    let portuguese = elzevir_panel::Messages::new("pt-BR").map_err(|error| error.to_string())?;
    Ok(format!(
        "[Desktop Entry]\nType=Application\nVersion=1.5\nName=Elzevir\n\
         Comment={}\nComment[pt_BR]={}\nExec={} start\nIcon=elzevir\n\
         Terminal=true\nCategories=Office;Education;\nStartupNotify=false\n",
        english.get("desktop-comment"),
        portuguese.get("desktop-comment"),
        path,
    ))
}

/// Opens a backup from the file manager. It stays out of the menu, where it has no file.
fn opener_entry(executable: &Path) -> Result<String, String> {
    Ok(format!(
        "[Desktop Entry]\nType=Application\nVersion=1.5\nName=Elzevir\n\
         Exec={} open %f\nIcon=elzevir\nTerminal=true\nNoDisplay=true\n\
         MimeType=application/x-elzevir-backup;\nStartupNotify=false\n",
        exec_path(executable)?,
    ))
}

/// The menu command of files whose name ends in `.elzevir.zst`, for this account only.
/// `SystemFileAssociations` adds to a file type without becoming its program, and
/// `AppliesTo` hides the command on every other `.zst`.
const MENU: &str = r"HKCU\Software\Classes\SystemFileAssociations\.zst\shell\Elzevir.OpenBackup";

/// Arguments of `reg.exe` that write the menu command.
fn menu_values(executable: &str, label: &str) -> Vec<Vec<String>> {
    let value = |key: String, name: Option<&str>, data: String| {
        let mut args = vec!["add".to_owned(), key];
        match name {
            Some(name) => args.extend(["/v".to_owned(), name.to_owned()]),
            None => args.push("/ve".to_owned()),
        }
        args.extend(["/d".to_owned(), data, "/f".to_owned()]);
        args
    };
    vec![
        // The condition comes first: without it the command would show on every `.zst`.
        value(
            MENU.to_owned(),
            Some("AppliesTo"),
            r#"System.FileName:~>".elzevir.zst""#.to_owned(),
        ),
        value(MENU.to_owned(), Some("MUIVerb"), label.to_owned()),
        value(MENU.to_owned(), Some("Icon"), format!("\"{executable}\"")),
        value(
            format!(r"{MENU}\command"),
            None,
            format!("\"{executable}\" open \"%1\""),
        ),
    ]
}

fn windows_menu(action: &Action) -> Result<(), String> {
    match action {
        Action::Install => {
            let executable = crate::installation::program()
                .map_err(|_| "cannot locate the elzevir executable")?;
            let executable = executable
                .to_str()
                .ok_or("the executable path cannot be written in the registry")?;
            let messages = elzevir_panel::Messages::new(crate::first_use::language(None))
                .map_err(|error| error.to_string())?;
            for args in menu_values(executable, &messages.get("desktop-open-backup")) {
                if !registry(&args)? {
                    // Half a command is worse than none.
                    registry(&removal())?;
                    return Err("cannot register the backup file command".into());
                }
            }
            Ok(())
        }
        // An absent key is what remove is for, so its refusal is not an error.
        Action::Remove => registry(&removal()).map(drop),
    }
}

fn removal() -> Vec<String> {
    ["delete", MENU, "/f"].map(str::to_owned).into()
}

fn registry(args: &[String]) -> Result<bool, String> {
    let root = std::env::var_os("SystemRoot").ok_or("SystemRoot unavailable")?;
    std::process::Command::new(Path::new(&root).join(r"System32\reg.exe"))
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|status| status.success())
        .map_err(|_| "cannot run reg.exe".to_owned())
}

fn install(places: &Places, entry: &str, opener: &str, autostart: &str) -> Result<(), String> {
    write(&places.backup_icon, BACKUP_ICON, 0o644)?;
    write(&places.backup_mime, BACKUP_MIME, 0o644)?;
    refresh_mime(&places.backup_mime);
    write(&places.icon, ICON, 0o644)?;
    write(&places.entry, entry, 0o644)?;
    write(&places.opener, opener, 0o644)?;
    refresh_applications(&places.opener);
    write(&places.autostart, autostart, 0o644)?;
    if let Some(desktop) = &places.desktop {
        let launcher = desktop.join(ENTRY);
        // Desktops only run launchers on the desktop folder when executable.
        write(&launcher, entry, 0o755)?;
        trust(&launcher);
    }
    Ok(())
}

fn write(path: &Path, text: &str, mode: u32) -> Result<(), String> {
    let parent = path.parent().ok_or("launcher folder unavailable")?;
    std::fs::create_dir_all(parent).map_err(|_| "cannot create launcher folder")?;
    let mut file =
        tempfile::NamedTempFile::new_in(parent).map_err(|_| "cannot stage launcher file")?;
    std::io::Write::write_all(&mut file, text.as_bytes())
        .map_err(|_| "cannot write launcher file")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(file.path(), std::fs::Permissions::from_mode(mode))
            .map_err(|_| "cannot set launcher permissions")?;
    }
    #[cfg(not(unix))]
    let _ = mode; // Permission bits only exist on Unix.
    file.persist(path)
        .map_err(|_| "cannot publish launcher file")?;
    Ok(())
}

/// GNOME asks before running an untrusted desktop launcher; mark ours trusted.
fn trust(launcher: &Path) {
    // Optional: without `gio` (or outside GNOME) the launcher still works
    // after the desktop's own "Allow launching" confirmation.
    drop(
        std::process::Command::new("gio")
            .args(["set", "--type=string"])
            .arg(launcher)
            .args(["metadata::trusted", "true"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status(),
    );
}

/// Desktops read the file types of applications from a cache of the folder.
fn refresh_applications(entry: &Path) {
    if let Some(folder) = entry.parent() {
        // Optional: without the tool the desktop reads the folder at the next login.
        drop(
            std::process::Command::new("update-desktop-database")
                .arg(folder)
                .output(),
        );
    }
}

fn refresh_mime(package: &Path) {
    if let Some(directory) = package.parent().and_then(Path::parent) {
        drop(
            std::process::Command::new("update-mime-database")
                .arg(directory)
                .output(),
        );
    }
}

fn remove(places: &Places) -> Result<(), String> {
    let desktop = places.desktop.as_ref().map(|folder| folder.join(ENTRY));
    for path in [
        Some(&places.entry),
        Some(&places.opener),
        Some(&places.icon),
        Some(&places.backup_icon),
        Some(&places.backup_mime),
        Some(&places.autostart),
        desktop.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(format!("cannot remove {}", path.display())),
        }
    }
    refresh_mime(&places.backup_mime);
    refresh_applications(&places.opener);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_desktop_folders_are_followed() {
        let home = Path::new("/home/reader");
        let dirs = "# comment\nXDG_DESKTOP_DIR=\"$HOME/Área de Trabalho\"\n";
        assert_eq!(
            desktop_dir(dirs, home),
            PathBuf::from("/home/reader/Área de Trabalho")
        );
        // An absolute path in this platform's own form.
        let absolute = std::env::temp_dir().join("desk");
        let line = format!("XDG_DESKTOP_DIR=\"{}\"", absolute.display());
        assert_eq!(desktop_dir(&line, home), absolute);
        assert_eq!(desktop_dir("", home), PathBuf::from("/home/reader/Desktop"));
        assert_eq!(
            desktop_dir("XDG_DESKTOP_DIR=\"relative\"", home),
            PathBuf::from("/home/reader/Desktop")
        );
    }

    #[test]
    fn exec_paths_are_quoted_for_the_desktop_specification() {
        assert_eq!(
            exec_argument("/home/a b/.local/bin/elzevir"),
            "\"/home/a b/.local/bin/elzevir\""
        );
        assert_eq!(exec_argument("/x/$y%z"), "\"/x/\\\\$y%%z\"");
    }

    #[test]
    fn the_entry_opens_the_panel_in_a_terminal() {
        let text = entry(Path::new("/opt/elzevir/elzevir")).unwrap();
        assert!(text.contains("Exec=\"/opt/elzevir/elzevir\" start\n"));
        assert!(text.contains("Terminal=true\n"));
        assert!(text.contains("Comment[pt_BR]=Abrir o painel do Elzevir\n"));
        assert!(entry(Path::new("/bad\npath")).is_err());
        let login = autostart_entry(Path::new("/opt/elzevir/elzevir")).unwrap();
        assert!(login.contains("Exec=\"/opt/elzevir/elzevir\" tray\n"));
        assert!(login.contains("Terminal=false\n"));
    }

    #[test]
    fn a_backup_opens_for_review_and_other_zstandard_files_are_left_alone() {
        let text = opener_entry(Path::new("/opt/elzevir/elzevir")).unwrap();
        assert!(text.contains("Exec=\"/opt/elzevir/elzevir\" open %f\n"));
        // Only the type of the whole ending. `application/zstd` stays with its program.
        assert!(text.contains("MimeType=application/x-elzevir-backup;\n"));
        assert!(!text.contains("application/zstd"));

        let values = menu_values(r"C:\Program Files\elzevir.exe", "Open in Elzevir");
        assert_eq!(
            values[0][2..],
            [
                "/v",
                "AppliesTo",
                "/d",
                r#"System.FileName:~>".elzevir.zst""#,
                "/f"
            ]
        );
        let command = values.last().unwrap();
        assert!(command[1].ends_with(r"\Elzevir.OpenBackup\command"));
        assert_eq!(command[4], r#""C:\Program Files\elzevir.exe" open "%1""#);
        for args in values.iter().chain([&removal()]) {
            assert!(args[1].starts_with(MENU));
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_registers_and_removes_only_its_own_command() {
        let query = |key: &str| registry(&["query".to_owned(), key.to_owned()]).unwrap();
        // The test account may have an installed Elzevir. Leave what is there.
        if query(MENU) {
            return;
        }
        windows_menu(&Action::Install).unwrap();
        assert!(query(&format!(r"{MENU}\command")));
        windows_menu(&Action::Remove).unwrap();
        assert!(!query(MENU));
        windows_menu(&Action::Remove).unwrap();
    }

    #[test]
    fn install_and_remove_manage_only_the_launcher_files() {
        let root = tempfile::tempdir().unwrap();
        let desktop = root.path().join("Desktop");
        std::fs::create_dir(&desktop).unwrap();
        let places = Places {
            entry: root.path().join("share/applications/elzevir.desktop"),
            opener: root
                .path()
                .join("share/applications/elzevir-backup.desktop"),
            backup_icon: root.path().join("icons/application-x-elzevir-backup.svg"),
            backup_mime: root.path().join("mime/packages/elzevir-backup.xml"),
            icon: root.path().join("share/icons/elzevir.svg"),
            autostart: root
                .path()
                .join("config/autostart/elzevir-background.desktop"),
            desktop: Some(desktop.clone()),
        };
        install(
            &places,
            "[Desktop Entry]\n",
            "[Desktop Entry]\n",
            "[Desktop Entry]\n",
        )
        .unwrap();
        assert!(places.entry.is_file() && places.icon.is_file() && places.autostart.is_file());
        let launcher = desktop.join(ENTRY);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&launcher).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        remove(&places).unwrap();
        assert!(!places.entry.exists() && !launcher.exists() && desktop.is_dir());
        assert!(!places.autostart.exists() && !places.opener.exists());
        remove(&places).unwrap();
    }
}
