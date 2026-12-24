// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Requests between copies through a socket next to the library.

use super::{MAX_REQUEST_BYTES, Request, deliver};
use std::{
    ffi::{OsStr, OsString},
    fs::{File, OpenOptions, TryLockError},
    io::{self, Read, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        net::{UnixListener, UnixStream},
    },
    path::Path,
    sync::mpsc::Sender,
    time::{Duration, Instant},
};

pub enum Claim {
    First,
    Sent,
}

/// How long to wait for a copy that is only just starting.
const PATIENCE: Duration = Duration::from_secs(3);

pub fn encode(path: &OsStr, bytes: &mut Vec<u8>) {
    bytes.extend_from_slice(path.as_bytes());
    bytes.push(0);
}

pub fn decode(bytes: &[u8]) -> Vec<OsString> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| OsString::from_vec(path.to_vec()))
        .collect()
}

pub fn claim(message: &[u8], data: &Path, requests: Sender<Request>) -> io::Result<Claim> {
    // The lock goes away with its process, unlike the socket file.
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data.join("mixdio.lock"))?;
    let socket = data.join("mixdio.sock");
    let started = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => {
                let _ = std::fs::remove_file(&socket);
                let listener = UnixListener::bind(&socket)?;
                std::thread::Builder::new()
                    .name("requests".into())
                    .spawn(move || serve(&listener, &requests, &lock))?;
                return Ok(Claim::First);
            }
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => return Err(error),
        }
        match UnixStream::connect(&socket).and_then(|mut stream| stream.write_all(message)) {
            Ok(()) => return Ok(Claim::Sent),
            Err(error) if started.elapsed() > PATIENCE => return Err(error),
            Err(_) => std::thread::sleep(Duration::from_millis(25)),
        }
    }
}

/// The lock is held for as long as this runs.
fn serve(listener: &UnixListener, requests: &Sender<Request>, _lock: &File) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut message = Vec::new();
        if stream
            .take(MAX_REQUEST_BYTES)
            .read_to_end(&mut message)
            .is_ok()
            && !deliver(&message, requests)
        {
            break;
        }
    }
}
