// SPDX-License-Identifier: GPL-3.0-or-later
//! An invented FTP server with its files in memory, on this computer alone.

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use super::{PASSWORD, USER};

/// The files by their whole path, and how the server behaves.
#[derive(Default)]
pub(crate) struct Drawer {
    pub(crate) files: BTreeMap<String, Vec<u8>>,
    /// Lists in a way of its own.
    pub(crate) odd: bool,
    /// Does not rename over a file that is there.
    pub(crate) careful: bool,
    /// Every line it was told.
    pub(crate) told: Vec<String>,
}

/// A server that answers each line until the end of the test.
pub(crate) struct FtpServer {
    pub(crate) port: u16,
    pub(crate) drawer: Arc<Mutex<Drawer>>,
}

impl FtpServer {
    pub(crate) fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let drawer = Arc::new(Mutex::new(Drawer::default()));
        let kept = Arc::clone(&drawer);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let drawer = Arc::clone(&kept);
                std::thread::spawn(move || serve(&stream.unwrap(), &drawer));
            }
        });
        Self { port, drawer }
    }

    pub(crate) fn put(&self, path: &str, bytes: &[u8]) {
        let mut drawer = self.drawer.lock().unwrap();
        drawer.files.insert(path.into(), bytes.into());
    }

    pub(crate) fn names(&self) -> Vec<String> {
        self.drawer.lock().unwrap().files.keys().cloned().collect()
    }
}

/// How the channel of the files is opened.
enum Way {
    Passive(TcpListener),
    Active(String),
}

impl Way {
    fn channel(&self) -> TcpStream {
        match self {
            Self::Passive(listener) => listener.accept().unwrap().0,
            Self::Active(address) => TcpStream::connect(address).unwrap(),
        }
    }
}

/// The address said as `h,h,h,h,p,p`.
fn address(text: &str) -> String {
    let parts: Vec<u16> = text.split(',').map(|one| one.parse().unwrap()).collect();
    let &[a, b, c, d, high, low] = &*parts else {
        panic!("{text}")
    };
    format!("{a}.{b}.{c}.{d}:{}", high * 256 + low)
}

/// What the server answers to a list.
fn listed(drawer: &Drawer, at: &str, names_only: bool) -> String {
    use std::fmt::Write as _;
    let inside = format!("{}/", at.trim_end_matches('/'));
    let mut text = String::new();
    for (path, bytes) in &drawer.files {
        let Some(name) = path.strip_prefix(&inside).filter(|one| !one.contains('/')) else {
            continue;
        };
        if names_only {
            writeln!(text, "{name}\r").unwrap();
        } else if drawer.odd {
            writeln!(text, "* {name} *\r").unwrap();
        } else {
            let size = bytes.len();
            writeln!(text, "-rw-r--r-- 1 a a {size} Jan 05 10:00 {name}\r").unwrap();
        }
    }
    if !names_only && !drawer.odd {
        text.push_str("drwxr-xr-x 2 a a 4096 Jan 05 10:00 antigos\r\n");
    }
    text
}

fn serve(stream: &TcpStream, drawer: &Mutex<Drawer>) {
    let mut out = stream;
    let mut says = |text: &str| out.write_all(format!("{text}\r\n").as_bytes()).unwrap();
    says("220 hello");
    let (mut at, mut from, mut way) = (String::from("/"), String::new(), None::<Way>);
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { return };
        drawer.lock().unwrap().told.push(line.clone());
        let (word, rest) = line.split_once(' ').unwrap_or((&line, ""));
        let path = if rest.starts_with('/') {
            rest.to_owned()
        } else {
            format!("{}/{rest}", at.trim_end_matches('/'))
        };
        let mut kept = drawer.lock().unwrap();
        match word {
            "USER" => says(if rest == USER {
                "331 password"
            } else {
                "530 no"
            }),
            "PASS" => says(if rest == PASSWORD { "230 in" } else { "530 no" }),
            "TYPE" => says("200 ok"),
            "PWD" => says("257 \"/\" is here"),
            "CWD" if ["/", "/entrada", "/saida"].contains(&path.as_str()) => {
                at = path;
                says("250 ok");
            }
            "PASV" => {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let port = listener.local_addr().unwrap().port();
                // An address nobody is at, as a server behind a router says.
                let (high, low) = (port / 256, port % 256);
                says(&format!("227 passive (192,0,2,1,{high},{low})"));
                way = Some(Way::Passive(listener));
            }
            "PORT" => {
                way = Some(Way::Active(address(rest)));
                says("200 ok");
            }
            "LIST" | "NLST" => {
                says("150 here");
                let text = listed(&kept, &at, word == "NLST");
                let mut channel = way.take().unwrap().channel();
                channel.write_all(text.as_bytes()).unwrap();
                drop(channel);
                says("226 done");
            }
            "RETR" if kept.files.contains_key(&path) => {
                says("150 here");
                let mut channel = way.take().unwrap().channel();
                // Who stops halfway is not waited for.
                channel
                    .write_all(kept.files.get(&path).unwrap())
                    .unwrap_or_default();
                drop(channel);
                says("226 done");
            }
            "STOR" => {
                says("150 go");
                let mut bytes = Vec::new();
                let mut channel = way.take().unwrap().channel();
                channel.read_to_end(&mut bytes).unwrap();
                kept.files.insert(path, bytes);
                says("226 done");
            }
            "RNFR" if kept.files.contains_key(&path) => {
                from = path;
                says("350 and to");
            }
            "RNTO" if !(kept.careful && kept.files.contains_key(&path)) => {
                let bytes = kept.files.remove(&from).unwrap();
                kept.files.insert(path, bytes);
                says("250 ok");
            }
            "DELE" if kept.files.remove(&path).is_some() => says("250 ok"),
            "QUIT" => {
                says("221 bye");
                return;
            }
            _ => says("550 no"),
        }
    }
}
