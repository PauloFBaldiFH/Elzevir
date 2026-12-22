// SPDX-License-Identifier: GPL-3.0-or-later
//! The connector of the library's own tunnel: Cloudflare's program, run by this server
//! while the library is published (docs/specs/operations/tunnel.md).

use super::{Phase, Problem, View, visitor::Proof};
use crate::managed_tools::{self, Lease, Tool};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt as _, AsyncWriteExt as _},
    net::TcpStream,
    process::{Child, Command},
    task::JoinHandle,
};

/// Waits after the connector fails, in seconds; the last one repeats.
const WAITS: [i64; 5] = [5, 15, 60, 5 * 60, 15 * 60];
/// How long the connector may take to reach Cloudflare before the operator is told.
const PATIENCE: i64 = 30;
/// Between two visits to the public address: after a failure, and once it works.
const CHECKS: [i64; 4] = [10, 30, 60, 5 * 60];
const CHECK_AGAIN: i64 = 30 * 60;
/// How long the program stays stopped for an update that nobody finished.
const RELEASED: i64 = 5 * 60;
/// Visits in progress have this long to end when the connector stops.
const GRACE: Duration = Duration::from_secs(5);
const TOKEN_LIMIT: u64 = 2048;

/// The code that lets this computer answer for one tunnel. Whoever has it can do the same.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct Token(String);

impl fmt::Debug for Token {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Token(..)")
    }
}

impl Drop for Token {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.0);
    }
}

impl From<Token> for String {
    fn from(token: Token) -> Self {
        token.0.clone()
    }
}

impl TryFrom<String> for Token {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::find(&zeroize::Zeroizing::new(text)).ok_or("not the code of a tunnel")
    }
}

impl Token {
    /// Finds the code in what the operator copied, which is usually the whole command that
    /// Cloudflare shows.
    pub(crate) fn find(text: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct Parts {
            a: String,
            t: String,
            s: String,
        }
        text.split_whitespace()
            .filter(|word| u64::try_from(word.len()).is_ok_and(|length| length <= TOKEN_LIMIT))
            .find(|word| {
                STANDARD
                    .decode(word)
                    .map(zeroize::Zeroizing::new)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<Parts>(&bytes).ok())
                    .is_some_and(|mut parts| {
                        let whole =
                            !parts.a.is_empty() && !parts.t.is_empty() && !parts.s.is_empty();
                        zeroize::Zeroize::zeroize(&mut parts.s);
                        whole
                    })
            })
            .map(|word| Self(word.to_owned()))
    }
}

/// The private folder of the connector, never part of a backup.
#[derive(Clone)]
pub(super) struct Folder {
    data: PathBuf,
    path: PathBuf,
}

impl Folder {
    pub(super) fn new(data: &Path) -> Self {
        Self {
            data: data.to_owned(),
            path: data.join("tunnel"),
        }
    }

    fn token(&self) -> PathBuf {
        self.path.join("token")
    }

    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        crate::backup_cli::make_directory(&self.path)?;
        crate::file_owner::private_tree(&self.path, &self.data)?;
        crate::private_record::publish(&self.data, &self.path.join(name), bytes)
    }

    /// Keeps a new code, or confirms that there is one from before.
    pub(super) fn keep(&self, token: Option<&Token>) -> Result<(), String> {
        match token {
            Some(token) => self.write("token", token.0.as_bytes()),
            None if self.has_token() => Ok(()),
            None => Err("the code of the tunnel is missing".to_owned()),
        }
    }

    fn has_token(&self) -> bool {
        super::store::read(&self.token(), TOKEN_LIMIT)
            .ok()
            .and_then(|bytes| Token::find(std::str::from_utf8(&bytes).ok()?))
            .is_some()
    }

    /// Forgets the code; without a tunnel in use it would only be a key left behind.
    pub(super) fn forget(&self) -> Result<(), String> {
        match std::fs::remove_file(self.token()) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err("cannot remove the code of the tunnel".to_owned())
            }
            _ => Ok(()),
        }
    }

    /// Ends the connector of this library that a server killed by force left behind. The
    /// command names this folder, so no other program can be taken for it.
    #[cfg(target_os = "linux")]
    fn end_orphan(&self) {
        use std::os::unix::ffi::OsStrExt as _;
        let orphan = super::store::read(&self.path.join("process"), 32)
            .ok()
            .and_then(|bytes| std::str::from_utf8(&bytes).ok()?.parse::<i32>().ok())
            .filter(|process| {
                std::fs::read(format!("/proc/{process}/cmdline")).is_ok_and(|command| {
                    command
                        .split(|byte| *byte == 0)
                        .any(|word| word == self.token().as_os_str().as_bytes())
                })
            })
            .and_then(rustix::process::Pid::from_raw);
        if let Some(orphan) = orphan {
            end(orphan);
        }
    }

    #[cfg(not(target_os = "linux"))]
    #[expect(
        clippy::unused_self,
        reason = "only Linux tells the command of a process"
    )]
    const fn end_orphan(&self) {}
}

/// Asks a program to end; it may have ended meanwhile.
#[cfg(unix)]
fn end(process: rustix::process::Pid) {
    if let Err(error) = rustix::process::kill_process(process, rustix::process::Signal::TERM) {
        tracing::debug!(%error, "the tunnel's program had already ended");
    }
}

/// The program at work.
struct Running {
    child: Child,
    ready: u16,
    /// Cloudflare refused the code since the last connection.
    refused: Arc<AtomicBool>,
    _output: JoinHandle<()>,
    // Keeps the program from being replaced while it runs.
    lease: Lease,
}

impl Running {
    /// Asks the program to end, and ends it when it does not.
    async fn stop(mut self) {
        #[cfg(unix)]
        if let Some(process) = self
            .child
            .id()
            .and_then(|id| rustix::process::Pid::from_raw(i32::try_from(id).ok()?))
        {
            end(process);
            if tokio::time::timeout(GRACE + Duration::from_secs(1), self.child.wait())
                .await
                .is_ok()
            {
                return;
            }
        }
        // Already ended when this fails.
        drop(self.child.kill().await);
    }

    /// Whether the program has a connection to Cloudflare now.
    async fn connected(&self) -> bool {
        let question = async {
            let mut stream = TcpStream::connect(("127.0.0.1", self.ready)).await?;
            stream
                .write_all(b"GET /ready HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .await?;
            let mut answer = Vec::new();
            stream.take(4096).read_to_end(&mut answer).await?;
            Ok::<_, std::io::Error>(answer)
        };
        matches!(
            tokio::time::timeout(Duration::from_secs(1), question).await,
            Ok(Ok(answer)) if answer.starts_with(b"HTTP/1.1 200 ")
        )
    }
}

/// Reads what the program says, only to know whether the code was refused. Nothing is kept
/// or logged: it names the tunnel, the library's address and its visitors' ones.
async fn listen(mut output: impl AsyncRead + Unpin, refused: Arc<AtomicBool>) {
    const REFUSAL: &[u8] = b"Unauthorized";
    let mut buffer = [0_u8; 4096];
    let mut kept = 0;
    while let Some(free) = buffer.get_mut(kept..)
        && let Ok(read) = output.read(free).await
        && read > 0
    {
        let end = kept + read;
        let text = buffer.get(..end).unwrap_or_default();
        if text.windows(REFUSAL.len()).any(|part| part == REFUSAL) {
            refused.store(true, Ordering::Relaxed);
        }
        // The word may be split between two reads.
        let start = end.saturating_sub(REFUSAL.len() - 1);
        buffer.copy_within(start..end, 0);
        kept = end - start;
    }
}

/// A port of this computer that is free now, where the program tells whether it is connected.
fn free_port() -> Result<u16, Problem> {
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .map_err(|_| Problem::NoTunnel)
}

fn command(program: &Path, folder: &Folder, ready: u16) -> Command {
    let mut command = Command::new(program);
    command
        .arg("tunnel")
        // Without it the program would read a configuration of the computer's own.
        .arg("--config")
        .arg(folder.path.join("config.yml"))
        .args(["--no-autoupdate", "--loglevel", "info"])
        .arg("--metrics")
        .arg(format!("127.0.0.1:{ready}"))
        .arg("--grace-period")
        .arg(format!("{}s", GRACE.as_secs()))
        .args(["run", "--token-file"])
        .arg(folder.token())
        // Its own variables could change what is published.
        .env_clear()
        .env("TUNNEL_EDGE_IP_VERSION", "auto")
        // The company's panel does not look inside this computer.
        .env("TUNNEL_MANAGEMENT_DIAGNOSTICS", "false")
        .envs(
            ["SystemRoot", "SystemDrive", "TEMP", "TMP", "TMPDIR"]
                .iter()
                .filter_map(|name| Some((*name, std::env::var_os(name)?))),
        )
        .current_dir(&folder.path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    command
}

async fn start(folder: &Folder) -> Result<Running, Problem> {
    let data = folder.data.clone();
    let lease = tokio::task::spawn_blocking(move || {
        managed_tools::lease_for_server(Tool::Cloudflared, &data)
    })
    .await
    .map_err(|_| Problem::NoConnector)?
    .map_err(|_| Problem::NoConnector)?;
    if !folder.has_token() {
        return Err(Problem::TokenRefused);
    }
    folder.end_orphan();
    folder
        .write("config.yml", b"# Written by Elzevir at each start.\n{}\n")
        .map_err(|_| Problem::CannotSave)?;
    let ready = free_port()?;
    let mut child = command(&lease.path, folder, ready)
        .spawn()
        .map_err(|_| Problem::NoConnector)?;
    if let Some(process) = child.id() {
        // Without it, only a server killed by force leaves the program running.
        drop(folder.write("process", process.to_string().as_bytes()));
    }
    let refused = Arc::new(AtomicBool::new(false));
    let output = child.stderr.take().ok_or(Problem::NoConnector)?;
    Ok(Running {
        ready,
        _output: tokio::spawn(listen(output, Arc::clone(&refused))),
        refused,
        child,
        lease,
    })
}

fn pause(waits: &[i64], failures: usize) -> i64 {
    waits.get(failures).or(waits.last()).copied().unwrap_or(60)
}

/// The connector, from one step to the next.
pub(super) struct Link {
    folder: Folder,
    name: String,
    proof: Proof,
    running: Option<Running>,
    version: Option<String>,
    /// Failures of the program in a row, and when it starts again.
    failures: usize,
    next: i64,
    /// Since when it runs without a connection.
    waiting: Option<i64>,
    /// The visit to the public address in progress, and the ones that failed in a row.
    checking: Option<JoinHandle<Result<(), Problem>>>,
    unproven: usize,
    check: i64,
    proven: bool,
    problem: Option<Problem>,
}

impl Link {
    pub(super) fn new(folder: Folder, name: String, proof: Proof) -> Self {
        Self {
            folder,
            name,
            proof,
            running: None,
            version: None,
            failures: 0,
            next: 0,
            waiting: None,
            checking: None,
            unproven: 0,
            check: 0,
            proven: false,
            problem: None,
        }
    }

    pub(super) fn describe(&self, view: &mut View, now: i64) {
        view.phase = match (self.proven, self.problem) {
            (true, None) => Phase::Published,
            (_, Some(_)) => Phase::Waiting,
            (false, None) => Phase::Obtaining,
        };
        view.problem = self.problem;
        view.next = (self.problem.is_some() && self.running.is_none() && self.next > now)
            .then_some(self.next);
        view.connector.clone_from(&self.version);
    }

    /// Starts from nothing, at the operator's request.
    pub(super) async fn restart(&mut self) {
        self.stop().await;
        self.failures = 0;
        self.next = 0;
        self.problem = None;
    }

    /// Frees the program so that it can be replaced; it comes back by itself.
    pub(super) async fn release(&mut self, now: i64) {
        self.restart().await;
        self.next = now.saturating_add(RELEASED);
    }

    pub(super) async fn stop(&mut self) {
        if let Some(checking) = self.checking.take() {
            checking.abort();
        }
        if let Some(running) = self.running.take() {
            running.stop().await;
        }
        self.proven = false;
        self.unproven = 0;
        self.check = 0;
        self.waiting = None;
    }

    async fn failed(&mut self, problem: Problem, now: i64) {
        self.stop().await;
        self.problem = Some(problem);
        self.next = now.saturating_add(pause(&WAITS, self.failures));
        self.failures = self.failures.saturating_add(1);
    }

    /// One step: starts the program, watches its connection and visits the public address.
    pub(super) async fn step(&mut self, now: i64) {
        let Some(running) = &mut self.running else {
            // A clock that went back does not hold it longer than its own wait.
            if now >= self.next || self.next - now > 2 * CHECK_AGAIN {
                match start(&self.folder).await {
                    Ok(running) => {
                        self.waiting = Some(now);
                        self.version = Some(running.lease.version.clone());
                        self.running = Some(running);
                    }
                    Err(problem) => self.failed(problem, now).await,
                }
            }
            return;
        };
        let refused = running.refused.load(Ordering::Relaxed);
        if !matches!(running.child.try_wait(), Ok(None)) {
            let problem = if refused {
                Problem::TokenRefused
            } else {
                Problem::NoTunnel
            };
            return self.failed(problem, now).await;
        }
        if !running.connected().await {
            let since = *self.waiting.get_or_insert(now);
            if refused {
                self.unlinked(Problem::TokenRefused);
            } else if !(0..PATIENCE).contains(&now.saturating_sub(since)) {
                self.unlinked(Problem::NoTunnel);
            }
            return;
        }
        running.refused.store(false, Ordering::Relaxed);
        self.waiting = None;
        self.failures = 0;
        if matches!(
            self.problem,
            Some(Problem::TokenRefused | Problem::NoTunnel)
        ) {
            self.problem = None;
            self.check = 0;
        }
        self.visit(now).await;
    }

    /// The program goes on trying by itself.
    fn unlinked(&mut self, problem: Problem) {
        self.problem = Some(problem);
        self.proven = false;
    }

    /// Visits the public address from time to time, without holding the other steps.
    async fn visit(&mut self, now: i64) {
        if self.checking.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(checking) = self.checking.take()
        {
            let answer = checking.await.unwrap_or(Err(Problem::NotConfirmed));
            self.judge(answer, now);
        }
        let due = now >= self.check || self.check - now > CHECK_AGAIN;
        if self.checking.is_none() && due {
            let (proof, name) = (self.proof.clone(), self.name.clone());
            self.checking = Some(tokio::task::spawn_blocking(move || proof.ask(&name)));
        }
    }

    fn judge(&mut self, answer: Result<(), Problem>, now: i64) {
        match answer {
            Ok(()) => {
                self.proven = true;
                self.unproven = 0;
                self.problem = None;
                self.check = now.saturating_add(CHECK_AGAIN);
            }
            Err(problem) => {
                self.check = now.saturating_add(pause(&CHECKS, self.unproven));
                self.unproven = self.unproven.saturating_add(1);
                // An address that worked is not in doubt for one visit that failed.
                if !self.proven || self.unproven > 2 {
                    self.proven = false;
                    self.problem = Some(problem);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code() -> String {
        STANDARD.encode(r#"{"a":"account","t":"tunnel","s":"c2VjcmV0"}"#)
    }

    #[test]
    fn the_code_is_found_in_the_command_that_was_copied() {
        let code = code();
        for text in [
            code.clone(),
            format!("  {code}\n"),
            format!("sudo cloudflared service install {code}"),
            format!("cloudflared.exe service install {code}\r\n"),
            format!("cloudflared tunnel run --token {code}"),
        ] {
            assert_eq!(Token::find(&text), Some(Token(code.clone())), "{text}");
        }
        for text in [
            "",
            "cloudflared service install",
            "eyJhIjoiYWNjb3VudCJ9",
            &"A".repeat(5000),
        ] {
            assert_eq!(Token::find(text), None, "{text}");
        }
        let token = Token(code.clone());
        assert!(!format!("{token:?}").contains(&code));
        assert!(serde_json::from_str::<Token>("\"nothing\"").is_err());
    }

    #[test]
    fn the_code_is_private_and_leaves_with_the_publication() {
        let data = tempfile::tempdir().unwrap();
        let folder = Folder::new(data.path());
        assert!(folder.keep(None).is_err());
        folder.keep(Some(&Token(code()))).unwrap();
        folder.keep(None).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(folder.token()).unwrap().permissions();
            assert_eq!(mode.mode() & 0o777, 0o600);
        }
        folder.forget().unwrap();
        folder.forget().unwrap();
        assert!(folder.keep(None).is_err());
    }

    #[tokio::test]
    async fn a_refusal_is_noticed_even_when_it_arrives_in_pieces() {
        for (pieces, expected) in [
            (vec!["ERR Unauth", "orized: Invalid tunnel secret"], true),
            (vec!["INF Registered tunnel connection\n", "INF ok"], false),
        ] {
            let refused = Arc::new(AtomicBool::new(false));
            let (mut writer, reader) = tokio::io::duplex(64);
            let reading = tokio::spawn(listen(reader, Arc::clone(&refused)));
            for piece in pieces {
                writer.write_all(piece.as_bytes()).await.unwrap();
                tokio::task::yield_now().await;
            }
            writer.write_all(&[b'.'; 9000]).await.unwrap();
            drop(writer);
            reading.await.unwrap();
            assert_eq!(refused.load(Ordering::Relaxed), expected);
        }
    }

    fn link(data: &Path) -> Link {
        Link::new(
            Folder::new(data),
            "library.example.org".to_owned(),
            Proof::new().unwrap(),
        )
    }

    #[tokio::test]
    async fn a_missing_program_is_told_and_tried_again_later_each_time() {
        let data = tempfile::tempdir().unwrap();
        let mut link = link(data.path());
        let mut now = 1_000;
        for wait in [5, 15, 60, 300, 900, 900] {
            link.step(now).await;
            let mut view = View::default();
            link.describe(&mut view, now);
            assert_eq!(view.phase, Phase::Waiting);
            assert_eq!(view.problem, Some(Problem::NoConnector));
            assert_eq!(view.next, Some(now + wait));
            link.step(now + wait - 1).await;
            assert_eq!(link.next, now + wait, "it did not wait");
            now += wait;
        }
        link.release(now).await;
        assert_eq!((link.next, link.problem), (now + RELEASED, None));
    }

    #[test]
    fn an_address_that_worked_is_in_doubt_only_after_three_failures() {
        let data = tempfile::tempdir().unwrap();
        let mut link = link(data.path());
        link.judge(Err(Problem::WrongRoute), 0);
        assert_eq!((link.problem, link.check), (Some(Problem::WrongRoute), 10));
        link.judge(Ok(()), 10);
        assert_eq!((link.problem, link.check), (None, 10 + CHECK_AGAIN));
        for expected in [None, None, Some(Problem::NotConfirmed)] {
            link.judge(Err(Problem::NotConfirmed), 2_000);
            assert_eq!(link.problem, expected);
        }
        assert!(!link.proven);
    }
}
