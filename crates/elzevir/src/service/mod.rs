// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicit system-service management; dry runs never call a manager.

#[cfg(target_os = "linux")]
mod openrc;
#[cfg(target_os = "linux")]
mod systemd;
#[cfg(windows)]
mod windows;

use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub(crate) struct ServiceArgs {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// Register an existing institution for automatic startup; does not start it.
    Install(Install),
    /// Stop, disable and unregister only the managed service, preserving all data.
    Uninstall(Target),
    /// Start the managed service.
    Start(Target),
    /// Request graceful shutdown of the managed service.
    Stop(Target),
    /// Stop and start the managed service.
    Restart(Target),
    /// Print manager state as JSON; this is distinct from application health.
    Status(Name),
    #[command(hide = true)]
    Run(Entry),
}

#[derive(clap::Args)]
struct Name {
    /// Managed service name: elzevir or elzevir- followed by a lowercase identifier.
    #[arg(long, default_value = "elzevir")]
    name: String,
}

#[derive(clap::Args)]
struct Target {
    #[command(flatten)]
    target: Name,
    /// Print the action without invoking the manager or changing files.
    #[arg(long)]
    dry_run: bool,
}

#[derive(clap::Args)]
struct Install {
    /// Existing institution configuration file.
    #[arg(long)]
    config: PathBuf,
    #[command(flatten)]
    target: Target,
    /// Existing non-root systemd account (default: elzevir); Windows uses a virtual account.
    #[arg(long)]
    account: Option<String>,
}

#[derive(clap::Args)]
pub(crate) struct Entry {
    #[arg(long)]
    pub(crate) config: PathBuf,
    #[arg(long)]
    pub(crate) name: String,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Role {
    Server,
}

#[derive(Serialize)]
pub(crate) struct Plan {
    pub(crate) role: Role,
    schema: u8,
    platform: &'static str,
    action: &'static str,
    pub(crate) name: String,
    pub(crate) executable: PathBuf,
    pub(crate) config: PathBuf,
    pub(crate) data_dir: PathBuf,
    pub(crate) account: String,
    pub(crate) privileged_port: bool,
    unit: Option<String>,
}

pub(crate) trait Backend {
    fn install(&self, plan: &Plan) -> Result<(), String>;
    fn action(&self, action: &str, name: &str) -> Result<(), String>;
    fn status(&self, name: &str) -> Result<serde_json::Value, String>;
}

pub(crate) fn valid_name(name: &str) -> bool {
    name == "elzevir"
        || (name.len() <= 64
            && name.strip_prefix("elzevir-").is_some_and(|suffix| {
                !suffix.is_empty()
                    && !suffix.starts_with('-')
                    && !suffix.ends_with('-')
                    && suffix
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            }))
}

fn platform() -> Result<&'static str, String> {
    if cfg!(target_os = "linux") {
        Ok(if use_openrc() { "openrc" } else { "systemd" })
    } else if cfg!(windows) {
        Ok("windows")
    } else {
        Err("service management is not implemented on this platform".to_owned())
    }
}

fn path(path: &Path) -> Result<PathBuf, String> {
    let path = path
        .canonicalize()
        .map_err(|_| "service paths must already exist")?;
    if path
        .to_str()
        .is_none_or(|s| s.chars().any(char::is_control))
    {
        return Err("service paths must be Unicode without control characters".to_owned());
    }
    Ok(path)
}

fn plan(args: &Install) -> Result<Plan, String> {
    if !valid_name(&args.target.target.name) {
        return Err("invalid managed service name".to_owned());
    }
    let metadata = std::fs::symlink_metadata(&args.config)
        .map_err(|_| "service configuration must already exist")?;
    if !metadata.is_file() || metadata.is_symlink() {
        return Err("service configuration must be a regular file without symlinks".to_owned());
    }
    let config = path(&args.config)?;
    let settings = crate::server_config::ServeArgs::for_status(Some(config.clone()), None)
        .resolve()
        .map_err(|e| e.to_string())?;
    let data_dir = path(&settings.data_dir)?;
    let db = std::fs::symlink_metadata(data_dir.join("elzevir.db"))
        .map_err(|_| "initialize the institution before installing a service")?;
    if !db.is_file() || db.is_symlink() {
        return Err("service database must be a regular file".to_owned());
    }
    crate::local_disk::check(&data_dir)?;
    let account = if cfg!(windows) {
        if args.account.is_some() {
            return Err("Windows services use a dedicated virtual account".to_owned());
        }
        format!("NT SERVICE\\{}", args.target.target.name)
    } else {
        let account = args.account.clone().unwrap_or_else(|| "elzevir".to_owned());
        if account == "root"
            || account.is_empty()
            || account.len() > 32
            || !account
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            || account.starts_with('-')
            || account.as_bytes().first().is_some_and(u8::is_ascii_digit)
        {
            return Err("service account must be an existing non-root account name".to_owned());
        }
        account
    };
    let low = |a: std::net::SocketAddr| a.port() != 0 && a.port() < 1024;
    let privileged_port = low(settings.listen)
        || matches!(settings.staff,crate::access_config::StaffMode::SeparateListener {listen,..} if low(listen));
    let plan = Plan {
        role: Role::Server,
        schema: 1,
        platform: platform()?,
        action: "install",
        name: args.target.target.name.clone(),
        executable: path(
            &std::env::current_exe().map_err(|_| "cannot locate service executable")?,
        )?,
        config,
        data_dir,
        account,
        privileged_port,
        unit: None,
    };
    #[cfg(target_os = "linux")]
    let plan = Plan {
        unit: Some(if use_openrc() {
            openrc::render(&plan)?
        } else {
            systemd::render(&plan)?
        }),
        ..plan
    };
    Ok(plan)
}

pub(crate) fn run(args: ServiceArgs) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let backend = native_backend();
    #[cfg(windows)]
    let backend: Box<dyn Backend> = Box::new(windows::Windows);
    #[cfg(any(target_os = "linux", windows))]
    {
        dispatch(&*backend, args.action)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        drop(args);
        Err("service management is not implemented on this platform".to_owned())
    }
}

fn dispatch(backend: &(impl Backend + ?Sized), action: Action) -> Result<(), String> {
    match action {
        Action::Install(args) => {
            let plan = plan(&args)?;
            if args.target.dry_run {
                println!(
                    "{}",
                    serde_json::to_string(&plan).map_err(|_| "cannot encode service plan")?
                );
            } else {
                require_operator()?;
                install(backend, &plan)?;
                println!(
                    "elzevir: service installed and enabled; start it after checking account permissions"
                );
            }
        }
        Action::Status(target) => {
            if !valid_name(&target.name) {
                return Err("invalid managed service name".to_owned());
            }
            println!("{}", explained(backend.status(&target.name)?, &target.name));
        }
        Action::Run(entry) => {
            if !valid_name(&entry.name) {
                return Err("invalid managed service name".to_owned());
            }
            #[cfg(windows)]
            return windows::dispatch(entry);
            #[cfg(not(windows))]
            {
                drop(entry);
                return Err(
                    "native service entry is only available through the Windows SCM".to_owned(),
                );
            }
        }
        Action::Start(target) => control(backend, "start", &target)?,
        Action::Stop(target) => control(backend, "stop", &target)?,
        Action::Restart(target) => control(backend, "restart", &target)?,
        Action::Uninstall(target) => control(backend, "uninstall", &target)?,
    }
    Ok(())
}

/// Binds the program to the institution, then registers the service; a failed
/// registration takes back a binding this attempt wrote.
fn install(backend: &(impl Backend + ?Sized), plan: &Plan) -> Result<(), String> {
    let _program_lock = crate::installation::lock(&plan.executable)?;
    let claimed =
        crate::installation::claim(&plan.executable, &plan.data_dir, &plan.config, &plan.name)?;
    if let Err(refusal) = backend.install(plan) {
        // A binding left behind would tie the program to a service that does not
        // exist and refuse the corrected retry as "another institution".
        if claimed == crate::installation::Claim::New {
            crate::installation::release(&plan.executable, &plan.name)?;
        }
        return Err(refusal);
    }
    Ok(())
}

fn control(backend: &(impl Backend + ?Sized), action: &str, target: &Target) -> Result<(), String> {
    if !valid_name(&target.target.name) {
        return Err("invalid managed service name".to_owned());
    }
    if target.dry_run {
        println!(
            "{}",
            serde_json::json!({"schema":1,"platform":platform()?,"action":action,"name":target.target.name})
        );
    } else {
        let starts = matches!(action, "start" | "restart");
        // Another program than the service's own cannot tell which library it serves.
        let library = if starts {
            bound(&target.target.name).unwrap_or(None)
        } else {
            None
        };
        if let Some((directory, config)) = &library {
            ready_to_start(directory, config)?;
        }
        backend.action(action, &target.target.name)?;
        if let Some((directory, _)) = &library {
            wait_until_it_answers(directory, std::time::Duration::from_mins(1))?;
        }
        if action == "uninstall" {
            crate::installation::release(
                &std::env::current_exe().map_err(|_| "program unavailable")?,
                &target.target.name,
            )?;
        }
        if starts && library.is_none() {
            println!(
                "elzevir: service {action} asked; see whether it answers with `elzevir status`"
            );
        } else {
            println!("elzevir: service {action} completed");
        }
    }
    Ok(())
}

/// The data folder and the configuration of the library `name` serves, when this program is
/// the one the service runs.
fn bound(name: &str) -> Result<Option<(PathBuf, PathBuf)>, String> {
    let program = std::env::current_exe().map_err(|_| "program unavailable")?;
    crate::installation::bound(&program, name)
}

/// Refuses what would fail at once, before a server that answers is stopped for it, and
/// takes away what an administrator's earlier command left in the service's way.
fn ready_to_start(directory: &Path, config: &Path) -> Result<(), String> {
    crate::server_config::ServeArgs::for_status(Some(config.to_owned()), None)
        .resolve()
        .map_err(|error| format!("the service was not started: {error}"))?;
    crate::as_owner::give_back(directory)?;
    crate::start_failure::forget(directory);
    Ok(())
}

/// Waits until the server in `directory` answers, or says why it does not
/// (docs/specs/operations/service.md, item 10).
fn wait_until_it_answers(directory: &Path, limit: std::time::Duration) -> Result<(), String> {
    let asked = std::time::Instant::now();
    loop {
        // The reason comes first: another program may be the one that answers.
        if let Some(reason) = crate::start_failure::reason(directory) {
            return Err(format!(
                "the service did not start: {reason}. The system tries again every 5 seconds; \
                 correct this, or stop the service"
            ));
        }
        if crate::status::inspect(directory).state == "running" {
            return Ok(());
        }
        if asked.elapsed() >= limit {
            return Err(format!(
                "the service was started and does not answer yet, after {} seconds; see it with \
                 `elzevir status`, and the system's own log for the reason",
                limit.as_secs()
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// `status` with the reason the server last did not start, when it is not running.
fn explained(mut status: serde_json::Value, name: &str) -> serde_json::Value {
    let running = status.get("state").and_then(serde_json::Value::as_str) == Some("running");
    if !running
        && let Ok(Some((directory, _))) = bound(name)
        && let Some(reason) = crate::start_failure::reason(&directory)
        && let Some(fields) = status.as_object_mut()
    {
        fields.insert("reason".to_owned(), reason.into());
    }
    status
}

/// Composition entry for a separately confirmed host operation.
pub(crate) fn native_action(action: &str, name: &str) -> Result<(), String> {
    if !valid_name(name) || !matches!(action, "start" | "stop" | "restart") {
        return Err("invalid service operation".to_owned());
    }
    #[cfg(target_os = "linux")]
    let backend = native_backend();
    #[cfg(windows)]
    let backend: Box<dyn Backend> = Box::new(windows::Windows);
    #[cfg(any(target_os = "linux", windows))]
    {
        backend.action(action, name)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        Err("service management unavailable".to_owned())
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn use_openrc() -> bool {
    !Path::new("/run/systemd/system").is_dir() && Path::new("/sbin/openrc").is_file()
}
#[cfg(target_os = "linux")]
fn native_backend() -> Box<dyn Backend> {
    if use_openrc() {
        Box::new(openrc::OpenRc::default())
    } else {
        Box::new(systemd::Systemd::default())
    }
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn use_openrc() -> bool {
    false
}

pub(crate) fn arguments(plan: &Plan) -> Result<Vec<String>, String> {
    let config = plan
        .config
        .to_str()
        .ok_or("service configuration path must be Unicode")?
        .to_owned();
    Ok(match plan.role {
        Role::Server if cfg!(windows) => vec![
            "service".to_owned(),
            "run".to_owned(),
            "--name".to_owned(),
            plan.name.clone(),
            "--config".to_owned(),
            config,
        ],
        Role::Server => vec!["serve".to_owned(), "--config".to_owned(), config],
    })
}

pub(crate) fn require_operator() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        if rustix::process::geteuid().is_root() {
            Ok(())
        } else {
            Err("Cloudflare account management requires an elevated terminal".to_owned())
        }
    }
    #[cfg(windows)]
    {
        windows::require_operator()
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        Err("Cloudflare account management unavailable on this platform".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Registration {
        refuse: bool,
        attempts: Cell<u8>,
    }
    impl Backend for Registration {
        fn install(&self, _plan: &Plan) -> Result<(), String> {
            self.attempts.set(self.attempts.get() + 1);
            if self.refuse {
                Err("system services need permanent paths outside /home and /root".to_owned())
            } else {
                Ok(())
            }
        }
        fn action(&self, _action: &str, _name: &str) -> Result<(), String> {
            Ok(())
        }
        fn status(&self, _name: &str) -> Result<serde_json::Value, String> {
            Ok(serde_json::Value::Null)
        }
    }
    fn plan(root: &Path, config: &str) -> Plan {
        let data_dir = root.join("data");
        std::fs::create_dir_all(&data_dir).unwrap();
        let config = root.join(config);
        std::fs::write(&config, b"fictional config").unwrap();
        let executable = root.join("program").join("elzevir");
        std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
        std::fs::write(&executable, b"fictional executable").unwrap();
        Plan {
            role: Role::Server,
            schema: 1,
            platform: "test",
            action: "install",
            name: "elzevir-ensaio".to_owned(),
            executable,
            config,
            data_dir,
            account: "elzevir".to_owned(),
            privileged_port: false,
            unit: None,
        }
    }

    #[test]
    fn a_service_that_fell_says_why_and_is_not_called_started() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("elzevir.lock"), "").unwrap();
        let second = std::time::Duration::from_secs(1);
        let silent = wait_until_it_answers(root.path(), second).unwrap_err();
        assert!(silent.contains("does not answer yet"), "{silent}");
        crate::start_failure::keep(root.path(), "cannot listen on 127.0.0.1:80");
        let fell = wait_until_it_answers(root.path(), second).unwrap_err();
        assert!(
            fell.contains("did not start: cannot listen on 127.0.0.1:80"),
            "{fell}"
        );
    }

    #[test]
    fn a_wrong_configuration_is_refused_before_the_service_is_touched() {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("server.toml");
        std::fs::write(&config, "listen = \"nowhere\"\n").unwrap();
        let refused = ready_to_start(root.path(), &config).unwrap_err();
        assert!(refused.contains("was not started"), "{refused}");
    }

    #[test]
    fn a_refused_registration_leaves_no_binding_and_the_corrected_retry_installs() {
        let root = tempfile::tempdir().unwrap();
        let first = plan(root.path(), "first.toml");
        let refusing = Registration {
            refuse: true,
            attempts: Cell::new(0),
        };
        assert!(
            install(&refusing, &first)
                .unwrap_err()
                .contains("outside /home")
        );
        let record = crate::installation::record_path(&first.executable).unwrap();
        assert!(!record.exists());

        // The retry names another configuration; before, the stale binding refused it.
        let corrected = plan(root.path(), "corrected.toml");
        let accepting = Registration {
            refuse: false,
            attempts: Cell::new(0),
        };
        install(&accepting, &corrected).unwrap();
        assert!(record.exists());
        assert_eq!(accepting.attempts.get(), 1);
    }

    #[test]
    fn a_refused_reinstallation_keeps_the_binding_it_found() {
        let root = tempfile::tempdir().unwrap();
        let plan = plan(root.path(), "server.toml");
        install(
            &Registration {
                refuse: false,
                attempts: Cell::new(0),
            },
            &plan,
        )
        .unwrap();
        let refusing = Registration {
            refuse: true,
            attempts: Cell::new(0),
        };
        assert!(install(&refusing, &plan).is_err());
        assert!(
            crate::installation::record_path(&plan.executable)
                .unwrap()
                .exists()
        );
    }
}
