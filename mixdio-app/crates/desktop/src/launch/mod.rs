// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! What Mixdio is asked to do when it starts. Opening a file while it already runs starts a second
//! copy, which hands its request to the first and leaves.

#[cfg(not(windows))]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
use unix as platform;
#[cfg(windows)]
use windows as platform;

use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
};

pub const USAGE: &str = "\
Usage: mixdio [OPTIONS] [FILE | FOLDER | PLAYLIST]…

Files, folders, and playlists play right away, whether or not the library has them.

Options:
  --enqueue      Add them to the queue instead
  --toggle       Play or pause
  --next         Go to the next track
  --previous     Go to the previous track
  --stop         Stop playback
  --version      Show the version
  --help         Show this help

Playback options control the Mixdio that is already running.";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(u8)]
pub enum Action {
    /// Play what is given, or bring the window forward when nothing is.
    #[default]
    Open,
    Enqueue,
    Toggle,
    Next,
    Previous,
    Stop,
}

const ACTIONS: [Action; 6] = [
    Action::Open,
    Action::Enqueue,
    Action::Toggle,
    Action::Next,
    Action::Previous,
    Action::Stop,
];

impl Action {
    /// Whether this makes sense only while something may be playing.
    fn controls_playback(self) -> bool {
        !matches!(self, Self::Open | Self::Enqueue)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub action: Action,
    pub paths: Vec<PathBuf>,
}

/// More than any command line can hold.
const MAX_REQUEST_BYTES: u64 = 4 * 1024 * 1024;

impl Request {
    /// Paths are separated by a zero, which no path contains.
    fn encode(&self) -> Vec<u8> {
        let mut bytes = vec![self.action as u8];
        for path in &self.paths {
            platform::encode(path.as_os_str(), &mut bytes);
        }
        bytes
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let (action, paths) = bytes.split_first()?;
        Some(Self {
            action: *ACTIONS.get(usize::from(*action))?,
            paths: platform::decode(paths)
                .into_iter()
                .map(PathBuf::from)
                .collect(),
        })
    }
}

#[derive(Debug, PartialEq)]
pub enum Arguments {
    Run(Request),
    Help,
    Version,
    Unknown(String),
}

/// Read the command line. Relative paths belong to `directory`.
pub fn parse(arguments: impl IntoIterator<Item = OsString>, directory: &Path) -> Arguments {
    let mut request = Request::default();
    let mut options = true;
    for argument in arguments {
        // A dash alone is a file name.
        let option = argument
            .to_str()
            .filter(|text| options && text.len() > 1 && text.starts_with('-'));
        match option {
            Some("--") => options = false,
            Some("--enqueue") => request.action = Action::Enqueue,
            Some("--toggle") => request.action = Action::Toggle,
            Some("--next") => request.action = Action::Next,
            Some("--previous") => request.action = Action::Previous,
            Some("--stop") => request.action = Action::Stop,
            Some("--help" | "-h") => return Arguments::Help,
            Some("--version" | "-V") => return Arguments::Version,
            Some(unknown) => return Arguments::Unknown(unknown.to_owned()),
            None => request.paths.extend(location(&argument, directory)),
        }
    }
    Arguments::Run(request)
}

/// A path as given, or from the file address some file managers pass.
fn location(argument: &OsStr, directory: &Path) -> Option<PathBuf> {
    if argument.is_empty() {
        return None;
    }
    #[cfg(not(windows))]
    if let Some(text) = argument.to_str()
        && text.starts_with("file://")
    {
        return url::Url::parse(text).ok()?.to_file_path().ok();
    }
    Some(directory.join(argument))
}

pub enum Start {
    /// This is the only copy. Later ones send their requests here, unless there was a problem.
    First(Receiver<Request>, Option<std::io::Error>),
    /// A running copy took the request.
    Handed,
    /// There was nothing to control.
    NotRunning,
}

/// Become the running copy, or hand the request to it. `data` keeps separate libraries apart.
pub fn start(request: Request, data: &Path) -> Start {
    let (tx, rx) = mpsc::channel();
    let problem = match platform::claim(&request.encode(), data, tx.clone()) {
        Ok(platform::Claim::Sent) => return Start::Handed,
        Ok(platform::Claim::First) => None,
        // Without a way to talk to other copies this one still works.
        Err(error) => Some(error),
    };
    if request.action.controls_playback() {
        return Start::NotRunning;
    }
    if !request.paths.is_empty() {
        let _ = tx.send(request);
    }
    Start::First(rx, problem)
}

/// Pass on what another copy sent. Returns whether anyone still listens.
fn deliver(bytes: &[u8], requests: &Sender<Request>) -> bool {
    match Request::decode(bytes) {
        Some(request) => requests.send(request).is_ok(),
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(arguments: &[&str]) -> Arguments {
        parse(arguments.iter().map(OsString::from), Path::new("/music"))
    }

    fn request(action: Action, paths: &[&str]) -> Request {
        Request {
            action,
            paths: paths.iter().map(PathBuf::from).collect(),
        }
    }

    #[test]
    fn arguments_name_files_and_what_to_do_with_them() {
        assert_eq!(run(&[]), Arguments::Run(Request::default()));
        assert_eq!(
            run(&["--enqueue", "one.flac", "", "two.mp3"]),
            Arguments::Run(request(
                Action::Enqueue,
                &["/music/one.flac", "/music/two.mp3"]
            ))
        );
        assert_eq!(
            run(&["--", "--next", "-"]),
            Arguments::Run(request(Action::Open, &["/music/--next", "/music/-"]))
        );
        assert_eq!(run(&["--next"]), Arguments::Run(request(Action::Next, &[])));
        assert_eq!(run(&["--help"]), Arguments::Help);
        assert_eq!(run(&["-V"]), Arguments::Version);
        assert_eq!(run(&["--loud"]), Arguments::Unknown("--loud".into()));
    }

    #[cfg(not(windows))]
    #[test]
    fn file_addresses_become_paths() {
        assert_eq!(
            run(&["file:///home/me/My%20Song.flac", "/elsewhere/a.flac"]),
            Arguments::Run(request(
                Action::Open,
                &["/home/me/My Song.flac", "/elsewhere/a.flac"]
            ))
        );
    }

    #[test]
    fn requests_survive_the_trip_between_copies() {
        for action in ACTIONS {
            for paths in [&[][..], &["/music/Björk/Jóga.flac", "/b c"][..]] {
                let request = request(action, paths);
                assert_eq!(Request::decode(&request.encode()), Some(request));
            }
        }
        assert_eq!(Request::decode(&[]), None);
        assert_eq!(Request::decode(&[200]), None);
    }

    #[test]
    fn a_second_copy_hands_over_its_request() {
        let temp = std::env::temp_dir().join(format!("mixdio-launch-{}", std::process::id()));
        std::fs::create_dir_all(&temp).unwrap();
        let opened = request(Action::Open, &["/music/first.flac"]);
        let Start::First(requests, None) = start(opened.clone(), &temp) else {
            panic!("the first copy did not start");
        };
        assert_eq!(requests.recv().unwrap(), opened);
        for (action, paths) in [
            (Action::Open, &["/music/second.flac"][..]),
            (Action::Toggle, &[]),
        ] {
            let sent = request(action, paths);
            assert!(matches!(start(sent.clone(), &temp), Start::Handed));
            let wait = std::time::Duration::from_secs(5);
            assert_eq!(requests.recv_timeout(wait).unwrap(), sent);
        }
        let elsewhere = temp.join("other");
        std::fs::create_dir_all(&elsewhere).unwrap();
        assert!(matches!(
            start(request(Action::Next, &[]), &elsewhere),
            Start::NotRunning
        ));
        let _ = std::fs::remove_dir_all(&temp);
    }
}
