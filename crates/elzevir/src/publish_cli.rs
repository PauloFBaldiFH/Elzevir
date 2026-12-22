// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir publish`: the panel's publication, for scripts and remote terminals.

use crate::{
    publishing::{Settings, View},
    runtime_info::{self, RuntimeInfo},
};
use std::path::PathBuf;

/// Publish the library on the internet with its own HTTPS.
#[derive(clap::Args)]
pub(crate) struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Args)]
struct Target {
    /// Institution configuration file.
    #[arg(long)]
    config: Option<PathBuf>,
    /// Data directory, overriding the configuration file.
    #[arg(long, required_unless_present = "config")]
    data_dir: Option<PathBuf>,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Where the publication stands, as JSON.
    Status {
        #[command(flatten)]
        target: Target,
    },
    /// Open the running library to the internet under a name you own.
    Start {
        #[command(flatten)]
        target: Target,
        /// The library's name on the internet, such as library.example.org.
        #[arg(long)]
        name: String,
        /// Port of this computer that receives the visits: 443, or 1024 and above.
        #[arg(long, default_value_t = 443)]
        port: u16,
        /// Publish the staff area too, not only the catalog.
        #[arg(long)]
        staff: bool,
        /// Accept the terms of the certificate authority (Let's Encrypt:
        /// <https://letsencrypt.org/repository/>). The name becomes public.
        #[arg(long)]
        accept_terms: bool,
        /// Directory of another ACME authority, with https.
        #[arg(long)]
        authority: Option<String>,
        /// Root certificate, in PEM, of that authority.
        #[arg(long)]
        authority_root: Option<PathBuf>,
    },
    /// Stop answering on the internet. The local addresses go on.
    Stop {
        #[command(flatten)]
        target: Target,
    },
    /// Ask for the certificate again now, after fixing what was wrong.
    Retry {
        #[command(flatten)]
        target: Target,
    },
}

fn server(target: Target) -> Result<RuntimeInfo, String> {
    let settings = crate::server_config::ServeArgs::for_status(target.config, target.data_dir)
        .resolve()
        .map_err(|error| error.to_string())?;
    if crate::status::inspect(&settings.data_dir).state == "stopped" {
        return Err("start the library first: only a running server publishes".to_owned());
    }
    runtime_info::read(&settings.data_dir.join(runtime_info::NAME))
}

pub(crate) fn run(args: Args) -> Result<(), String> {
    let view = match args.command {
        Command::Status { target } => crate::admin::publication(&server(target)?)?,
        Command::Stop { target } => crate::admin::publish(&server(target)?, None)?,
        Command::Retry { target } => crate::admin::retry_publication(&server(target)?)
            .map_err(|_| "nothing is waiting, or there were too many attempts in the last hour")?,
        Command::Start {
            target,
            name,
            port,
            staff,
            accept_terms,
            authority,
            authority_root,
        } => {
            if !accept_terms {
                return Err(
                    "read the terms of the certificate authority and pass --accept-terms"
                        .to_owned(),
                );
            }
            let server = server(target)?;
            let mut settings = Settings {
                name,
                port,
                staff,
                authority,
                authority_root,
            };
            settings
                .validate(&server.staff.clone().unwrap_or_default())
                .map_err(|error| error.to_string())?;
            crate::admin::publish(&server, Some(settings))?
        }
    };
    println!("{}", render(&view));
    Ok(())
}

fn render(view: &View) -> serde_json::Value {
    let time = |seconds: Option<i64>| {
        seconds
            .and_then(|seconds| jiff::Timestamp::from_second(seconds).ok())
            .map(|at| at.to_string())
    };
    serde_json::json!({
        "schema": 1,
        "state": view.phase,
        "problem": view.problem,
        "address": view.settings.as_ref().map(|settings| format!("https://{}", settings.name)),
        "port": view.settings.as_ref().map(|settings| settings.port),
        "staff": view.settings.as_ref().map(|settings| settings.staff),
        "next_attempt": time(view.next),
        "certificate_until": time(view.until),
    })
}
