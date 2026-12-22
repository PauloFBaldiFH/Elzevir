// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir publish`: the panel's publication, for scripts and remote terminals.

use crate::{
    managed_tools::{self, Tool},
    publishing::{Settings, Token, Via, View},
    runtime_info::{self, RuntimeInfo},
};
use std::path::PathBuf;

/// Publish the library on the internet, with its own HTTPS or through its own tunnel.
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
        /// Arrive through a tunnel in the library's own Cloudflare account, without touching
        /// the router. The code of the tunnel, or the whole command that Cloudflare shows,
        /// is read from the standard input; without it, the one in use goes on.
        #[arg(long, conflicts_with_all = ["authority", "authority_root", "accept_terms"])]
        tunnel: bool,
        /// Port of this computer that receives the visits: 443, or 1024 and above. Through a
        /// tunnel, 7480 unless another one is chosen.
        #[arg(long)]
        port: Option<u16>,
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
    /// Try again now, after fixing what was wrong.
    Retry {
        #[command(flatten)]
        target: Target,
    },
    /// Replace Cloudflare's program with its latest version, stopping the tunnel meanwhile.
    UpdateTunnel {
        #[command(flatten)]
        target: Target,
    },
}

/// The code of the tunnel that came through the standard input, never through an argument,
/// which other accounts of the computer could read.
fn code() -> Result<Option<Token>, String> {
    use std::io::{BufRead as _, IsTerminal as _, Read as _};
    let input = std::io::stdin();
    if input.is_terminal() {
        eprintln!("Paste the command that Cloudflare shows, or leave it empty, and press Enter:");
        let mut line = zeroize::Zeroizing::new(String::new());
        input
            .lock()
            .take(4096)
            .read_line(&mut line)
            .map_err(|_| "cannot read the code of the tunnel")?;
        return found(&line);
    }
    let mut text = zeroize::Zeroizing::new(String::new());
    input
        .take(4096)
        .read_to_string(&mut text)
        .map_err(|_| "cannot read the code of the tunnel")?;
    found(&text)
}

fn found(text: &str) -> Result<Option<Token>, String> {
    match Token::find(text) {
        None if !text.trim().is_empty() => {
            Err("this is not the code of a tunnel; paste the whole command".to_owned())
        }
        token => Ok(token),
    }
}

fn server(target: Target) -> Result<(RuntimeInfo, PathBuf), String> {
    let settings = crate::server_config::ServeArgs::for_status(target.config, target.data_dir)
        .resolve()
        .map_err(|error| error.to_string())?;
    if crate::status::inspect(&settings.data_dir).state == "stopped" {
        return Err("start the library first: only a running server publishes".to_owned());
    }
    let info = runtime_info::read(&settings.data_dir.join(runtime_info::NAME))?;
    Ok((info, settings.data_dir))
}

pub(crate) fn run(args: Args) -> Result<(), String> {
    let view = match args.command {
        Command::Status { target } => crate::admin::publication(&server(target)?.0)?,
        Command::Stop { target } => crate::admin::publish(&server(target)?.0, None, None)?,
        Command::Retry { target } => crate::admin::retry_publication(&server(target)?.0)
            .map_err(|_| "nothing is waiting, or there were too many attempts in the last hour")?,
        Command::UpdateTunnel { target } => {
            let (server, data) = server(target)?;
            crate::panel_cli::update_connector(&server, &data)?;
            crate::admin::publication(&server)?
        }
        Command::Start {
            target,
            name,
            tunnel,
            port,
            staff,
            accept_terms,
            authority,
            authority_root,
        } => {
            if !accept_terms && !tunnel {
                return Err(
                    "read the terms of the certificate authority and pass --accept-terms"
                        .to_owned(),
                );
            }
            let (server, data) = server(target)?;
            let mut settings = Settings {
                name,
                port: port.unwrap_or(if tunnel { 7480 } else { 443 }),
                via: if tunnel { Via::Tunnel } else { Via::Direct },
                staff,
                authority,
                authority_root,
            };
            settings
                .validate(&server.staff.clone().unwrap_or_default())
                .map_err(|error| error.to_string())?;
            let mut token = None;
            if tunnel {
                token = code()?;
                if !managed_tools::present_for_server(Tool::Cloudflared, &data) {
                    managed_tools::install_for_server(Tool::Cloudflared, &data)?;
                }
            }
            crate::admin::publish(&server, Some(settings), token)?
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
        "via": view.settings.as_ref().map(|settings| settings.via),
        "tunnel_program": view.connector,
    })
}
