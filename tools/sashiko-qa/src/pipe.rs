//! One local controller per host. Only small control messages cross the pipe.
//! The game has no listener and never receives paths from an attached client.
use sashiko_qa_core::{Request, Result};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    thread,
    time::Duration,
};

fn path(id: &str) -> Result<String> {
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid session token".into());
    }
    Ok(format!(r"\\.\pipe\sashiko-qa-{id}"))
}

#[cfg(windows)]
mod local {
    use super::*;
    use std::{
        fs::{File, OpenOptions},
        io,
        os::windows::{
            fs::OpenOptionsExt,
            io::{AsRawHandle, FromRawHandle},
        },
        ptr,
    };
    use windows_sys::Win32::{
        Foundation::{
            ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED, INVALID_HANDLE_VALUE, LocalFree,
        },
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom},
            SECURITY_ATTRIBUTES,
        },
        Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers, PIPE_ACCESS_DUPLEX,
            SECURITY_IDENTIFICATION,
        },
        System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_REJECT_REMOTE_CLIENTS,
        },
    };

    pub fn id() -> Result<String> {
        let mut token = [0; 16];
        // SAFETY: System RNG fills exactly this stack buffer. No provider handle is used.
        let status = unsafe {
            BCryptGenRandom(
                ptr::null_mut(),
                token.as_mut_ptr(),
                16,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status < 0 {
            return Err("system random source unavailable".into());
        }
        Ok(format!("{:032x}", u128::from_le_bytes(token)))
    }

    pub fn open(id: &str) -> Result<File> {
        let name: Vec<_> = path(id)?.encode_utf16().chain([0]).collect();
        let mut sd = ptr::null_mut();
        // SAFETY: The constant SDDL grants the owner alone full access, with no
        // inherited ACEs. Windows returns a local allocation on success.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                windows_sys::core::w!("D:P(A;;GA;;;OW)"),
                SDDL_REVISION_1,
                &mut sd,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        let security = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        // SAFETY: Null-terminated name, security descriptor alive for this call.
        let raw = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_REJECT_REMOTE_CLIENTS,
                1,
                65536,
                16384,
                1000,
                &security,
            )
        };
        let error = io::Error::last_os_error();
        // SAFETY: Only releases the descriptor returned by ConvertString above.
        unsafe {
            LocalFree(sd);
        }
        if raw == INVALID_HANDLE_VALUE {
            return Err(error.into());
        }
        // SAFETY: The successful call transferred a new, uniquely owned handle.
        Ok(unsafe { File::from_raw_handle(raw) })
    }

    pub fn connect(file: &File) -> Result<()> {
        // SAFETY: The file owns a synchronous pipe handle, which remains live.
        if unsafe { ConnectNamedPipe(file.as_raw_handle(), ptr::null_mut()) } == 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() != Some(ERROR_PIPE_CONNECTED as i32) {
                return Err(e.into());
            }
        }
        Ok(())
    }

    pub fn disconnect(file: &File) -> Result<()> {
        // SAFETY: The same synchronous server handle is owned by this
        // listener throughout. Drain the response before disconnecting.
        // Retaining the first instance keeps the session name reserved
        // across clients, including when one closes its end prematurely.
        let ok = unsafe {
            FlushFileBuffers(file.as_raw_handle());
            DisconnectNamedPipe(file.as_raw_handle())
        };
        if ok == 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() != Some(ERROR_PIPE_NOT_CONNECTED as i32) {
                return Err(e.into());
            }
        }
        Ok(())
    }

    pub fn client(id: &str) -> Result<File> {
        let path = path(id)?;
        let open = || {
            OpenOptions::new()
                .read(true)
                .write(true)
                .security_qos_flags(SECURITY_IDENTIFICATION)
                .open(&path)
        };
        for _ in 0..25 {
            if let Ok(f) = open() {
                return Ok(f);
            }
            thread::sleep(Duration::from_millis(20));
        }
        Ok(open()?)
    }
}

#[cfg(not(windows))]
mod local {
    use super::*;
    type File = std::fs::File;
    pub fn id() -> Result<String> {
        use std::hash::BuildHasher;
        let rng = std::collections::hash_map::RandomState::new();
        Ok(format!("{:016x}{:016x}", rng.hash_one(0), rng.hash_one(1)))
    }
    pub fn open(_: &str) -> Result<File> {
        Err("interactive QA requires Windows".into())
    }
    pub fn connect(_: &File) -> Result<()> {
        Err("interactive QA requires Windows".into())
    }
    pub fn disconnect(_: &File) -> Result<()> {
        Ok(())
    }
    pub fn client(id: &str) -> Result<File> {
        open(&path(id)?)
    }
}
pub use local::id;
#[cfg(test)]
mod tests;

fn receive(input: &mut impl Read, max: u64) -> Result<Value> {
    let mut line = Vec::new();
    BufReader::new(input.take(max)).read_until(b'\n', &mut line)?;
    if line.last() != Some(&b'\n') {
        return Err("missing or oversized response".into());
    }
    Ok(serde_json::from_slice(&line)?)
}

pub fn client(id: &str, request: &Request) -> Result<Value> {
    let bytes = serde_json::to_vec(request)?;
    if bytes.len() > 16000 {
        return Err("command exceeds inspector limit".into());
    }
    let mut f = local::client(id)?;
    f.write_all(&bytes)?;
    f.write_all(b"\n")?;
    let response = receive(&mut f, 65536)?;
    if let Some(e) = response["error"].as_str() {
        return Err(e.to_string().into());
    }
    Ok(response)
}

/// Keep the blocking accept and pipe I/O off the game supervision thread.
pub fn serve(
    id: String,
    mut dispatch: impl FnMut(Request) -> Result<Value>,
    mut alive: impl FnMut() -> bool,
) -> Result<()> {
    use std::sync::mpsc;
    let mut listener = local::open(&id)?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("qa local client".into())
        .spawn(move || -> Result<()> {
            loop {
                local::connect(&listener)?;
                let response = match receive(&mut listener, 16384)
                    .and_then(|v| Ok(serde_json::from_value::<Request>(v)?))
                {
                    Ok(req) => {
                        let (reply, result) = mpsc::sync_channel::<Value>(1);
                        tx.send((req, reply))?;
                        result.recv()?
                    }
                    Err(e) => json!({"error":e.to_string()}),
                };
                let _ = writeln!(listener, "{response}");
                local::disconnect(&listener)?;
                if response["closed"] == true {
                    return Ok(());
                }
            }
        })?;
    let mut last = std::time::Instant::now();
    while last.elapsed() < Duration::from_secs(900) && alive() {
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok((cmd, reply)) => {
                let response = dispatch(cmd).unwrap_or_else(|e| json!({"error":e.to_string()}));
                let closed = response["closed"] == true;
                let _ = reply.send(response);
                if closed {
                    let _ = rx.recv_timeout(Duration::from_secs(3));
                    return Ok(());
                }
                last = std::time::Instant::now();
            }
            Err(mpsc::RecvTimeoutError::Timeout) => (),
            Err(_) => return Err("control pipe disconnected".into()),
        }
    }
    Err("session idle timeout or host exited".into())
}
