// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Requests between copies through a named pipe.

use super::{MAX_REQUEST_BYTES, Request, deliver};
use std::{
    ffi::{OsStr, OsString},
    fs::{File, OpenOptions},
    hash::{Hash, Hasher},
    io::{self, Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::Path,
    sync::mpsc::Sender,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_NO_DATA, ERROR_PIPE_BUSY,
        ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE,
    },
    Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND, SECURITY_IDENTIFICATION,
    },
    System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
    },
    UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
};

pub enum Claim {
    First,
    Sent,
}

/// How long to wait while other copies are being served.
const PATIENCE: Duration = Duration::from_secs(5);

pub fn encode(path: &OsStr, bytes: &mut Vec<u8>) {
    bytes.extend(path.encode_wide().chain([0]).flat_map(u16::to_le_bytes));
}

pub fn decode(bytes: &[u8]) -> Vec<OsString> {
    let units: Vec<u16> = bytes
        .as_chunks()
        .0
        .iter()
        .map(|unit| u16::from_le_bytes(*unit))
        .collect();
    units
        .split(|unit| *unit == 0)
        .filter(|path| !path.is_empty())
        .map(OsString::from_wide)
        .collect()
}

pub fn claim(message: &[u8], data: &Path, requests: Sender<Request>) -> io::Result<Claim> {
    // The library lives in the user's profile, so its path also keeps accounts apart.
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut hash);
    let name = format!(r"\\.\pipe\Mixdio-{:016x}", hash.finish());
    let started = Instant::now();
    loop {
        match send(message, &name) {
            Ok(()) => return Ok(Claim::Sent),
            Err(error) if is(&error, ERROR_FILE_NOT_FOUND) => match create(&name) {
                Ok(pipe) => {
                    std::thread::Builder::new()
                        .name("requests".into())
                        .spawn(move || serve(pipe, &requests))?;
                    return Ok(Claim::First);
                }
                // Another copy was a moment faster.
                Err(error) if is(&error, ERROR_ACCESS_DENIED) && started.elapsed() < PATIENCE => {}
                Err(error) => return Err(error),
            },
            Err(error) if is(&error, ERROR_PIPE_BUSY) && started.elapsed() < PATIENCE => {}
            Err(error) => return Err(error),
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn is(error: &io::Error, code: u32) -> bool {
    error.raw_os_error() == Some(code as i32)
}

fn send(message: &[u8], name: &str) -> io::Result<()> {
    let mut pipe = OpenOptions::new()
        .write(true)
        // The other end may know who sent this, but not act in their name.
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(name)?;
    // Windows lets this copy pass on its right to come forward, because it was just opened.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    pipe.write_all(message)
}

fn create(name: &str) -> io::Result<File> {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: the name ends with a zero and outlives the call, and the handle is checked before
    // the file takes ownership of it.
    unsafe {
        let pipe = CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            64 * 1024,
            0,
            std::ptr::null(),
        );
        if pipe == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(File::from_raw_handle(pipe))
    }
}

fn serve(pipe: File, requests: &Sender<Request>) {
    loop {
        // SAFETY: `pipe` owns the handle for the whole loop.
        let connected = unsafe { ConnectNamedPipe(pipe.as_raw_handle(), std::ptr::null_mut()) };
        if connected == 0 {
            let error = io::Error::last_os_error();
            // A quick sender has connected already, or even left. Its message is still there.
            if !is(&error, ERROR_PIPE_CONNECTED) && !is(&error, ERROR_NO_DATA) {
                log::warn!("Stopped listening for other copies of Mixdio: {error}");
                return;
            }
        }
        let mut message = Vec::new();
        // Reading ends when the other copy closes its side.
        let read = (&pipe).take(MAX_REQUEST_BYTES).read_to_end(&mut message);
        let listening = read.is_err() || deliver(&message, requests);
        // SAFETY: as above.
        unsafe { DisconnectNamedPipe(pipe.as_raw_handle()) };
        if !listening {
            return;
        }
    }
}
