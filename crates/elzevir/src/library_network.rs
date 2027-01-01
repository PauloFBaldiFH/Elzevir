// SPDX-License-Identifier: GPL-3.0-or-later
//! Who opens the library from other computers of its network, saved from the panel.
use crate::server_config::{NetworkRefusal, ServeArgs};
use std::path::Path;

/// Saves the choice in the server configuration. The running server applies it when it
/// restarts; the firewall of the computer is never touched. The error is a panel message.
pub(crate) fn save(
    config: Option<&Path>,
    directory: &Path,
    reach: &str,
) -> Result<(), &'static str> {
    const FAILED: &str = "network-not-saved";
    let config = config.ok_or(FAILED)?;
    let source = std::fs::read_to_string(config).map_err(|_| FAILED)?;
    let text = crate::server_config::with_reach(&source, reach, crate::listen_port::next_free)
        .map_err(|refusal| match refusal {
            NetworkRefusal::Protected => "network-needs-protection",
            NetworkRefusal::Custom => "network-by-hand",
            NetworkRefusal::Port | NetworkRefusal::Invalid => FAILED,
        })?;
    if text == source {
        return Ok(());
    }
    let staff = crate::server_config::staff(&text).map_err(|_| FAILED)?;
    if !crate::publishing::allows(directory, &staff) {
        return Err("network-published");
    }
    crate::listen_port::rewrite(config, |_| Ok(text)).map_err(|_| FAILED)?;
    // What was written is what the server will read.
    ServeArgs::for_status(Some(config.to_owned()), None)
        .resolve()
        .map(drop)
        .map_err(|_| FAILED)
}

/// The panel message of an error of [`save`].
pub(crate) fn refusal(error: &str) -> &'static str {
    [
        "network-needs-protection",
        "network-by-hand",
        "network-published",
    ]
    .into_iter()
    .find(|known| *known == error)
    .unwrap_or("network-not-saved")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access_config::StaffMode;

    fn library(extra: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let config = folder.path().join("server.toml");
        let text = format!(
            "[institution]\nname = \"Horizonte\"\n[server]\ndata_dir = \"data\"\nlisten = \"127.0.0.1:7390\"\n{extra}"
        );
        std::fs::write(&config, text).unwrap();
        (folder, config)
    }

    fn read(config: &Path) -> (String, StaffMode) {
        let settings = ServeArgs::for_status(Some(config.to_owned()), None)
            .resolve()
            .unwrap();
        assert_eq!(settings.institution_name.as_deref(), Some("Horizonte"));
        (settings.listen.to_string(), settings.staff)
    }

    #[test]
    fn each_choice_opens_only_what_it_says_and_can_be_undone() {
        let (folder, config) = library("insecure_cookies = true\n");
        let choose = |reach| save(Some(&config), folder.path(), reach).unwrap();
        choose("catalog");
        let (listen, staff) = read(&config);
        assert_eq!(listen, "0.0.0.0:7390");
        let StaffMode::SeparateListener { listen, allow_ips } = staff else {
            panic!("the staff area leaves the open address")
        };
        assert!(listen.ip().is_loopback() && listen.port() > 7390 && allow_ips.is_empty());
        choose("protected");
        let (listen, staff) = read(&config);
        assert_eq!(listen, "0.0.0.0:7390");
        let StaffMode::EncryptedNetwork { listen } = staff else {
            panic!("the staff area enters by a protected address")
        };
        assert!(listen.ip().is_unspecified() && listen.port() > 7390);
        choose("all");
        assert_eq!(read(&config), ("0.0.0.0:7390".into(), StaffMode::default()));
        choose("here");
        assert_eq!(
            read(&config),
            ("127.0.0.1:7390".into(), StaffMode::default())
        );
        let before = std::fs::read(&config).unwrap();
        choose("here");
        assert_eq!(std::fs::read(&config).unwrap(), before);
    }

    #[test]
    fn staff_is_not_opened_where_a_protected_connection_is_required() {
        let (folder, config) = library("");
        let before = std::fs::read(&config).unwrap();
        assert_eq!(
            save(Some(&config), folder.path(), "all"),
            Err("network-needs-protection")
        );
        assert_eq!(std::fs::read(&config).unwrap(), before);
        assert_eq!(save(Some(&config), folder.path(), "catalog"), Ok(()));
        assert_eq!(
            save(Some(&config), folder.path(), "all"),
            Err("network-needs-protection")
        );
        assert_eq!(save(Some(&config), folder.path(), "protected"), Ok(()));
        assert!(read(&config).1.is_protected());
    }

    #[test]
    fn a_choice_made_by_hand_is_left_alone() {
        for staff in [
            "[staff]\nmode = \"hostname\"\ncatalog_host = \"a.example\"\nstaff_host = \"b.example\"\n",
            "[staff]\nmode = \"separate_listener\"\nlisten = \"127.0.0.1:7500\"\nallow_ips = [\"192.0.2.1\"]\n",
            "[staff]\nmode = \"separate_listener\"\nlisten = \"0.0.0.0:7500\"\n",
        ] {
            let (folder, config) = library(staff);
            let before = std::fs::read(&config).unwrap();
            assert_eq!(
                save(Some(&config), folder.path(), "here"),
                Err("network-by-hand")
            );
            assert_eq!(std::fs::read(&config).unwrap(), before);
        }
        let (folder, config) = library("");
        assert!(save(Some(&config), folder.path(), "everyone").is_err());
        assert!(save(None, folder.path(), "here").is_err());
    }

    #[test]
    fn a_staff_area_on_the_internet_is_not_moved_behind_its_back() {
        let (folder, config) = library("insecure_cookies = true\n");
        let published = crate::publishing::Settings {
            name: "library.example.org".into(),
            port: 7443,
            via: crate::publishing::Via::Direct,
            staff: true,
            authority: None,
            authority_root: None,
        };
        crate::publishing::publish_for_test(folder.path(), &published);
        assert_eq!(
            save(Some(&config), folder.path(), "catalog"),
            Err("network-published")
        );
        assert_eq!(save(Some(&config), folder.path(), "protected"), Ok(()));
        assert_eq!(save(Some(&config), folder.path(), "all"), Ok(()));
    }
}
