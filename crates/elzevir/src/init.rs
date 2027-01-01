// SPDX-License-Identifier: GPL-3.0-or-later
//! First installation only: preserve existing paths and publish config last.

use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_data::RuleKind;
use elzevir_data::library_profile::LibraryProfile;
use elzevir_domain::staff_password::{self, StaffPasswordRefusal};
use elzevir_domain::starting_rules::StartingRules;
use elzevir_panel::Messages;
use jiff::tz::TimeZone;
use std::io::{self, BufRead, IsTerminal, Read as _, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub(crate) struct InitArgs {
    /// Institution name, saved in the configuration.
    #[arg(long)]
    name: Option<String>,
    /// New configuration file; its parent directory must already exist.
    #[arg(long)]
    config: Option<PathBuf>,
    /// New data directory; its parent must already exist.
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// First administrator's login.
    #[arg(long, default_value = "admin")]
    login: String,
    /// Server IP and port.
    #[arg(long, default_value_t = crate::server_config::default_listen())]
    pub(crate) listen: SocketAddr,
    /// Allow plain-HTTP cookies for local development.
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "true")]
    insecure_cookies: Option<bool>,
    #[arg(long, value_parser = ["en", "pt-BR"])]
    lang: Option<String>,
    #[arg(long, value_parser = profile_parser())]
    profile: Option<LibraryProfile>,
    /// The library's time zone, as in `America/Sao_Paulo`; asked on a terminal without it.
    #[arg(long, value_name = "ZONE", value_parser = crate::library_zone::named)]
    time_zone: Option<String>,
    /// Read a password line from redirected stdin instead of prompting.
    #[arg(long, requires = "name")]
    password_stdin: bool,
    /// Reserve the listen address during initialization, for managed installation.
    #[arg(long)]
    check_port: bool,
}

/// Reads `--profile` by the key the registry gives each profile, so that a new one is taken
/// here without another list (docs/specs/operations/library-profiles.md, item 3).
fn profile_parser() -> impl clap::builder::TypedValueParser<Value = LibraryProfile> {
    use clap::builder::TypedValueParser as _;
    clap::builder::PossibleValuesParser::new(LibraryProfile::ALL.map(|p| p.info().key))
        .try_map(|key| LibraryProfile::from_key(&key).ok_or("unknown profile"))
}

/// The rule a new library starts with, in the numbers the setup shows
/// (docs/specs/circulation/rules.md, items 20 to 24).
fn setup_rule(profile: Option<LibraryProfile>) -> elzevir_panel::SetupLoanRule {
    let rules = StartingRules::of(profile);
    elzevir_panel::SetupLoanRule {
        loans: rules.number(RuleKind::Maxissueqty),
        days: rules.number(RuleKind::Issuelength),
        renewals: rules.number(RuleKind::Renewalsallowed),
        holds: rules.number(RuleKind::Reservesallowed),
    }
}

/// A profile as the setup screens name it.
const fn on_screen(profile: LibraryProfile) -> elzevir_panel::SetupProfile {
    match profile {
        LibraryProfile::Public => elzevir_panel::SetupProfile::Public,
        LibraryProfile::School => elzevir_panel::SetupProfile::School,
        LibraryProfile::University => elzevir_panel::SetupProfile::University,
        LibraryProfile::Specialized => elzevir_panel::SetupProfile::Specialized,
    }
}

/// The profile chosen on the setup screens; `None` for an empty library.
const fn from_screen(profile: elzevir_panel::SetupProfile) -> Option<LibraryProfile> {
    match profile {
        elzevir_panel::SetupProfile::Empty => None,
        elzevir_panel::SetupProfile::Public => Some(LibraryProfile::Public),
        elzevir_panel::SetupProfile::School => Some(LibraryProfile::School),
        elzevir_panel::SetupProfile::University => Some(LibraryProfile::University),
        elzevir_panel::SetupProfile::Specialized => Some(LibraryProfile::Specialized),
    }
}

impl InitArgs {
    pub(crate) fn review(
        &self,
        language: &str,
        ascii: bool,
    ) -> Result<Option<elzevir_panel::Setup>, String> {
        let paths = paths(self)?;
        let parent = paths
            .data_dir
            .ancestors()
            .find(|p| p.is_dir())
            .ok_or("data directory needs an existing ancestor")?;
        crate::local_disk::check(parent)?;
        let destination = elzevir_panel::SetupDestination {
            available: fs4::available_space(parent).ok(),
            config: paths.config,
            directory: paths.data_dir,
            listen: self.listen,
            password_rule: password_message,
            loan_rules: elzevir_panel::SetupProfile::ALL
                .map(|profile| setup_rule(from_screen(profile))),
            fixed_profile: self.profile.map(on_screen),
        };
        elzevir_panel::setup_at(language, &self.login, ascii, Some(destination))
            .map_err(|e| e.to_string())
    }

    pub(crate) fn first_use(
        lang: Option<String>,
        listen: Option<SocketAddr>,
        insecure: Option<bool>,
    ) -> Self {
        let listen = listen.unwrap_or_else(crate::server_config::default_listen);
        Self {
            name: None,
            config: None,
            data_dir: None,
            login: "admin".into(),
            listen,
            insecure_cookies: insecure,
            lang,
            profile: None,
            time_zone: None,
            password_stdin: false,
            check_port: true,
        }
    }
}

pub(crate) fn run(args: &InitArgs) -> Result<(), String> {
    let selected = if args.name.is_none() && crate::first_use::interactive() {
        let lang = crate::first_use::language(args.lang.as_deref());
        let messages = Messages::new(lang).map_err(|e| e.to_string())?;
        Some(
            args.review(lang, false)?
                .ok_or_else(|| messages.get("setup-cancelled"))?,
        )
    } else {
        None
    };
    initialize(args, selected)
}

pub(crate) fn initialize(
    args: &InitArgs,
    selected: Option<elzevir_panel::Setup>,
) -> Result<(), String> {
    let _listener = if args.check_port {
        Some(
            std::net::TcpListener::bind(args.listen)
                .map_err(|_| "listen address is unavailable; no institution was created")?,
        )
    } else {
        None
    };
    let selected_language = selected
        .as_ref()
        .map(|setup| setup.language)
        .or(args.lang.as_deref());
    let language = crate::first_use::language(selected_language);
    let messages = Messages::new(language).map_err(|error| error.to_string())?;
    let Paths {
        config,
        data_dir,
        using_default,
        restore_empty,
    } = paths(args)?;
    if config == data_dir {
        return Err("configuration and data directory must have different paths".to_owned());
    }
    let reviewed = selected.is_some();
    let choices = initial_choices(args, &messages, selected)?;
    let (name, login, password, profile) = choices;
    validate_login(&login)?;
    let zone = match &args.time_zone {
        None if !reviewed && !args.password_stdin && io::stdin().is_terminal() => {
            ask_zone(io::stdin().lock(), &TimeZone::system(), &messages)?
        }
        chosen => chosen.clone(),
    };
    let insecure = args
        .insecure_cookies
        .unwrap_or_else(|| using_default && args.listen.ip().is_loopback());
    let source = crate::server_config::render_init(
        &name,
        &data_dir,
        args.listen,
        insecure,
        selected_language,
    )
    .map_err(|error| error.to_string())?;
    let parent = data_dir.parent().ok_or("data directory needs a parent")?;
    let existing = parent
        .ancestors()
        .find(|path| path.is_dir())
        .ok_or("data directory needs an existing ancestor")?;
    crate::local_disk::check(existing)?;
    staff_password::check(&password, &login, &name).map_err(|refusal| refusal.to_string())?;
    let hash = hash_password(&password).map_err(|error| error.to_string())?;
    if using_default {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        crate::local_disk::check(parent)?;
    }
    let mut builder = crate::private_temp::builder();
    // No random suffix: create exactly the requested directory, exclusively.
    builder
        .prefix(data_dir.file_name().ok_or("invalid data directory")?)
        .rand_bytes(0);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    // Older installers created an empty directory. Only remove it if still empty;
    // a concurrent writer that has added any file wins and keeps its data.
    if restore_empty {
        std::fs::remove_dir(&data_dir).map_err(|error| error.to_string())?;
    }
    let result = builder
        .tempdir_in(parent)
        .map_err(|error| format!("cannot create new data directory: {error}"))
        .and_then(|directory| {
            let administrator = (login.as_str(), hash);
            let backups = zone_of(zone.as_deref());
            finish(
                directory,
                &config,
                &source,
                administrator,
                profile,
                &backups,
                &messages,
            )
        });
    if restore_empty && result.is_err() {
        match std::fs::create_dir(&data_dir) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("cannot restore previous empty directory: {error}")),
        }
    }
    result?;
    println!("elzevir: initialized {}", config.display());
    keep_zone(&data_dir, zone.as_deref(), reviewed, &messages)?;
    // The setup screens showed the rule before creating the library.
    if !reviewed {
        println!("{}", setup_rule(profile).line(&messages));
    }
    Ok(())
}

struct Paths {
    config: PathBuf,
    data_dir: PathBuf,
    using_default: bool,
    restore_empty: bool,
}

fn paths(args: &InitArgs) -> Result<Paths, String> {
    let using_default = args.data_dir.is_none();
    let data_dir = args
        .data_dir
        .clone()
        .map_or_else(crate::first_use::data_dir, Ok)?;
    let config_in_data = using_default && args.config.is_none();
    let config = if config_in_data {
        data_dir.join(crate::first_use::CONFIG)
    } else {
        new_path(
            args.config
                .as_deref()
                .unwrap_or_else(|| Path::new("elzevir.toml")),
        )?
    };
    let data_dir = if using_default {
        data_dir
    } else {
        new_path(&data_dir)?
    };
    let restore_empty = if using_default {
        match std::fs::symlink_metadata(&data_dir) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Ok(metadata)
                if metadata.is_dir()
                    && std::fs::read_dir(&data_dir)
                        .map_err(|error| error.to_string())?
                        .next()
                        .is_none() =>
            {
                true
            }
            _ => {
                return Err(format!(
                    "destination already exists: {}",
                    data_dir.display()
                ));
            }
        }
    } else {
        false
    };
    Ok(Paths {
        config,
        data_dir,
        using_default,
        restore_empty,
    })
}

fn validate_login(login: &str) -> Result<(), String> {
    if !elzevir_app::staff::valid_login(login) {
        return Err(
            "login must contain 1 to 64 ASCII letters, digits, dots, underscores or hyphens"
                .to_owned(),
        );
    }
    Ok(())
}

fn initial_choices(
    args: &InitArgs,
    messages: &Messages,
    selected: Option<elzevir_panel::Setup>,
) -> Result<
    (
        String,
        String,
        zeroize::Zeroizing<String>,
        Option<LibraryProfile>,
    ),
    String,
> {
    if let Some(name) = &args.name {
        // Reject invalid explicit names before reading a secret.
        crate::server_config::validate_name(name).map_err(|error| error.to_string())?;
        validate_login(&args.login)?;
        let secret = zeroize::Zeroizing::new(password(args.password_stdin, messages)?);
        return Ok((name.clone(), args.login.clone(), secret, args.profile));
    }
    if !crate::first_use::interactive() {
        return Err("use --name for noninteractive initialization".into());
    }
    let selected = selected.ok_or_else(|| messages.get("setup-cancelled"))?;
    let profile = from_screen(selected.profile);
    Ok((
        selected.name,
        selected.login,
        selected.password,
        args.profile.or(profile),
    ))
}

/// Writes the time zone chosen for the library, or says that the computer has none.
fn keep_zone(
    data_dir: &Path,
    zone: Option<&str>,
    reviewed: bool,
    messages: &Messages,
) -> Result<(), String> {
    if let Some(zone) = zone {
        crate::library_zone::save(data_dir, zone)?;
    } else if !reviewed && elzevir_domain::clock::follows_no_place(&TimeZone::system()) {
        // The setup screens open the panel, whose next step is this one.
        eprintln!("elzevir: {}", messages.get("setup-zone-missing"));
    }
    Ok(())
}

/// The time zone of the library just created: the one chosen for it, or the computer's.
fn zone_of(chosen: Option<&str>) -> TimeZone {
    chosen
        .and_then(|name| TimeZone::get(name).ok())
        .unwrap_or_else(TimeZone::system)
}

fn finish(
    directory: tempfile::TempDir,
    config: &Path,
    source: &str,
    administrator: (&str, String),
    profile: Option<LibraryProfile>,
    zone: &TimeZone,
    messages: &Messages,
) -> Result<(), String> {
    match populate(
        directory.path(),
        config,
        source,
        administrator,
        profile,
        zone,
        messages,
    ) {
        Ok(()) => {
            drop(directory.keep());
        }
        Err(error) => {
            directory.close().map_err(|cleanup| {
                format!("{error}; cannot remove newly created data directory: {cleanup}")
            })?;
            return Err(error);
        }
    }
    Ok(())
}

fn new_path(path: &Path) -> Result<PathBuf, String> {
    let name = path
        .file_name()
        .ok_or("destination must name a new file or directory")?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let absolute = parent
        .canonicalize()
        .map_err(|error| format!("destination parent must exist: {error}"))?
        .join(name);
    match std::fs::symlink_metadata(&absolute) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(absolute),
        Ok(_) => Err(format!(
            "destination already exists: {}",
            absolute.display()
        )),
        Err(error) => Err(format!("cannot inspect destination: {error}")),
    }
}

fn password(from_stdin: bool, messages: &Messages) -> Result<String, String> {
    if from_stdin {
        if io::stdin().is_terminal() {
            return Err("omit --password-stdin for hidden interactive input".to_owned());
        }
        return read_password_line(io::stdin().lock());
    }
    match std::env::var("ELZEVIR_STAFF_PASSWORD") {
        Ok(value) => return Ok(value),
        Err(std::env::VarError::NotUnicode(_)) => {
            return Err("password environment variable must be UTF-8".to_owned());
        }
        Err(std::env::VarError::NotPresent) => {}
    }
    if !io::stdin().is_terminal() {
        return Err(
            "use --password-stdin or ELZEVIR_STAFF_PASSWORD for noninteractive initialization"
                .to_owned(),
        );
    }
    let first = rpassword::prompt_password(messages.get("setup-password"))
        .map_err(|_| "cannot read password from terminal".to_owned())?;
    let first = zeroize::Zeroizing::new(first);
    let confirmation = rpassword::prompt_password(messages.get("setup-repeat"))
        .map_err(|_| "cannot read password confirmation".to_owned())?;
    let confirmation = zeroize::Zeroizing::new(confirmation);
    if first.as_str() != confirmation.as_str() {
        return Err("password confirmation does not match".to_owned());
    }
    Ok(first.to_string())
}

/// How many times the time zone is asked before the library is created without one.
const ZONE_TRIES: usize = 3;

/// Asks the library's time zone (docs/specs/operations/clock.md, item 11). An empty answer
/// takes the computer's, when it is that of a place; a rented server has none to offer.
fn ask_zone(
    mut answers: impl BufRead,
    computer: &TimeZone,
    messages: &Messages,
) -> Result<Option<String>, String> {
    let offered = computer
        .iana_name()
        .filter(|_| !elzevir_domain::clock::follows_no_place(computer));
    for _ in 0..ZONE_TRIES {
        match offered {
            Some(zone) => println!(
                "{}",
                messages.values("setup-zone-offer", &[("value", zone.to_owned())])
            ),
            None => println!("{}", messages.get("setup-zone-ask")),
        }
        let mut line = String::new();
        let read = (&mut answers)
            .take(256)
            .read_line(&mut line)
            .map_err(|_| "cannot read the time zone from the terminal".to_owned())?;
        if read == 0 {
            break;
        }
        match (line.trim(), offered) {
            ("", Some(zone)) => return Ok(Some(zone.to_owned())),
            ("", None) => {}
            (typed, _) => match crate::library_zone::named(typed) {
                Ok(zone) => return Ok(Some(zone)),
                Err(_) => println!("{}", messages.get("setup-zone-unknown")),
            },
        }
    }
    Ok(None)
}

pub(crate) fn read_password_line(reader: impl BufRead) -> Result<String, String> {
    let mut line = String::new();
    let count = reader
        .take(1027)
        .read_line(&mut line)
        .map_err(|_| "cannot read password from stdin".to_owned())?;
    if count == 1027 {
        return Err("password exceeds 1024 bytes".to_owned());
    }
    let without_lf = line.strip_suffix('\n').unwrap_or(&line);
    Ok(without_lf
        .strip_suffix('\r')
        .unwrap_or(without_lf)
        .to_owned())
}

/// What the panel says of a password that the rule refuses.
pub(crate) fn password_message(password: &str, login: &str, name: &str) -> Option<&'static str> {
    staff_password::check(password, login, name)
        .err()
        .map(|refusal| match refusal {
            StaffPasswordRefusal::Length => "setup-short",
            StaffPasswordRefusal::Login => "setup-password-is-login",
            StaffPasswordRefusal::Library => "setup-password-is-library",
            StaffPasswordRefusal::Common => "setup-password-common",
        })
}

pub(crate) fn create_administrator(
    store: &elzevir_store::ElzevirStore,
    login: &str,
    password: &str,
) -> Result<(), ()> {
    validate_login(login).map_err(|_| ())?;
    staff_password::check(password, login, "").map_err(|_| ())?;
    let hash = hash_password(password).map_err(|_| ())?;
    write_administrator(store, login, hash).map_err(|_| ())
}

fn write_administrator(
    store: &elzevir_store::ElzevirStore,
    login: &str,
    hash: String,
) -> Result<(), String> {
    let outcome = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash,
            permissions: elzevir_app::staff::with_split_out(
                [
                    Permission::StaffInterface,
                    Permission::System,
                    Permission::Cataloguing,
                    Permission::OperateDesk,
                    Permission::EditPatrons,
                ]
                .into(),
            ),
        }))
        .map_err(|error| error.to_string())?
        .wait()
        .map_err(|error| error.to_string())?;
    if !matches!(outcome, WriteOutput::StaffCreated(_)) {
        return Err("unexpected answer while creating administrator".to_owned());
    }
    Ok(())
}

/// Answers the policy choices as the profile the library starts from does
/// (docs/specs/operations/library-profiles.md, item 20). The rules are already written.
fn answer_as(store: &elzevir_store::ElzevirStore, profile: LibraryProfile) -> Result<(), String> {
    use elzevir_app::circulation_rules::RuleBook as _;
    use elzevir_app::circulation_settings::{
        CirculationSettingsCommand, CirculationSettingsStore as _,
    };
    use elzevir_app::library_profiles::{Applied, Proposal, Standing, answers};
    let policies = store
        .policies_in_force()
        .map_err(|error| error.to_string())?;
    let rules = store.rules().map_err(|error| error.to_string())?;
    let changes = answers(Proposal::of(profile), &policies, &rules)
        .into_iter()
        .filter(|answer| answer.standing == Standing::Open)
        .map(|answer| answer.change)
        .collect();
    let command = CirculationSettingsCommand::ApplyProfile {
        profile: Applied::Kind(profile),
        changes,
        origin: true,
        reason: String::new(),
        at: jiff::Timestamp::now(),
    };
    store
        .submit(WriteCommand::CirculationSettings(command))
        .map_err(|error| error.to_string())?
        .wait()
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// A new library starts refusing an inventory number another Item has
/// (docs/specs/catalog/quality-rules.md, item 34); one that exists keeps what it chose.
fn give_each_number_to_one_item(store: &elzevir_store::ElzevirStore) -> Result<(), String> {
    use elzevir_app::circulation_settings::{
        Choice, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
    };
    use elzevir_data::policy_choice::ChoiceKey;
    let rows = store.rows().map_err(|error| error.to_string())?;
    let command = CirculationSettingsCommand::Save {
        choice: Choice(ChoiceKey::UniqueInventoryNumber),
        value: ChoiceValue::Boolean(true),
        row_version: rows.version(ChoiceKey::UniqueInventoryNumber),
        reason: None,
    };
    store
        .submit(WriteCommand::CirculationSettings(command))
        .map_err(|error| error.to_string())?
        .wait()
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn populate(
    data_dir: &Path,
    config: &Path,
    source: &str,
    (login, hash): (&str, String),
    profile: Option<LibraryProfile>,
    zone: &TimeZone,
    messages: &Messages,
) -> Result<(), String> {
    // On errors, DataDir drops the store before releasing the single-writer lock.
    let data = crate::open_store(data_dir)?;
    write_administrator(&data.store, login, hash)?;
    data.store
        .submit(WriteCommand::Circulation(CirculationCommand::starting(
            StartingRules::of(profile),
        )))
        .map_err(|error| error.to_string())?
        .wait()
        .map_err(|error| error.to_string())?;
    give_each_number_to_one_item(&data.store)?;
    if let Some(profile) = profile {
        use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
        answer_as(&data.store, profile)?;
        let key = match profile {
            LibraryProfile::Public => "setup-public",
            LibraryProfile::School => "setup-school",
            LibraryProfile::University => "setup-university",
            LibraryProfile::Specialized => "setup-specialized",
        };
        for command in [
            CatalogCommand::CreateBranch {
                name: messages.get(key),
            },
            CatalogCommand::CreatePolicy {
                name: messages.get("setup-policy"),
            },
        ] {
            let output = data
                .store
                .submit(WriteCommand::Catalog(command))
                .map_err(|error| error.to_string())?
                .wait()
                .map_err(|error| error.to_string())?;
            // The administrator made at installation reads the individual circulation
            // records of every branch, and the first one is all there is
            // (staff-profiles.md, item 38).
            if let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = output {
                data.store
                    .submit(WriteCommand::Staff(StaffCommand::SetReportBranch {
                        login: login.to_owned(),
                        branch: branch.0,
                        grant: true,
                    }))
                    .map_err(|error| error.to_string())?
                    .wait()
                    .map_err(|error| error.to_string())?;
            }
        }
    }
    let opener = crate::indexes::Opener::of(data_dir, &data.store)?;
    drop(opener.catalog()?);
    drop(opener.subscriptions()?);
    drop(opener.lone_works()?);
    crate::operations::start_daily(data_dir, zone, jiff::Timestamp::now())?;
    // Finish the writer and checkpoint the database before publishing its config.
    data.store.shutdown().map_err(|error| error.to_string())?;
    let mut file =
        tempfile::NamedTempFile::new_in(config.parent().ok_or("configuration needs a parent")?)
            .map_err(|error| error.to_string())?;
    file.write_all(source.as_bytes())
        .map_err(|error| error.to_string())?;
    file.as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    file.persist_noclobber(config).map_err(|error| {
        format!(
            "cannot publish configuration without overwriting: {}",
            error.error
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// O-5 of the operation audit: on a rented server the day ended at nine in the evening.
    #[test]
    fn the_time_zone_is_asked_and_a_rented_server_offers_none() {
        let messages = Messages::new("pt-BR").unwrap();
        let bahia = TimeZone::get("America/Bahia").unwrap();
        let ask = |typed: &str, computer: &TimeZone| {
            ask_zone(typed.as_bytes(), computer, &messages).unwrap()
        };
        assert_eq!(ask("\n", &bahia).as_deref(), Some("America/Bahia"));
        for computer in [&bahia, &TimeZone::UTC] {
            let zone = ask("Marte\namerica/sao_paulo\n", computer);
            assert_eq!(zone.as_deref(), Some("America/Sao_Paulo"));
        }
        for given_up in ["", "\n\n\nAmerica/Bahia\n"] {
            assert_eq!(ask(given_up, &TimeZone::UTC), None);
        }
    }

    #[test]
    fn redirected_password_is_bounded_without_truncation() {
        let password = "x".repeat(1024);
        assert_eq!(
            read_password_line(format!("{password}\r\n").as_bytes()).unwrap(),
            password
        );
        assert!(read_password_line("x".repeat(1027).as_bytes()).is_err());
        assert!(read_password_line(format!("valid-pass{}", "\r".repeat(2000)).as_bytes()).is_err());
    }

    #[test]
    fn config_created_after_preflight_is_not_overwritten() {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("elzevir.toml");
        // The caller already owns the new directory; another init won config publication.
        let data = tempfile::tempdir_in(root.path()).unwrap();
        std::fs::write(&config, "preserve").unwrap();
        let hash = hash_password("fictional-password").unwrap();
        let path = data.path().to_owned();
        assert!(
            finish(
                data,
                &config,
                "replacement",
                ("admin", hash),
                None,
                &TimeZone::UTC,
                &Messages::new("en").unwrap()
            )
            .is_err()
        );
        assert_eq!(std::fs::read_to_string(&config).unwrap(), "preserve");
        assert!(!path.exists());
    }
}
