//! The broker outlives the CLI and the Cargo process which started it.
//! No inherited handles: otherwise an ancestor's redirected PowerShell pipe
//! can keep the caller waiting for EOF until the entire session closes.
use super::{Host, Request, Result, Run, pipe};
use serde_json::{Value, json};
use std::{
    env, io,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateProcessW, GetExitCodeProcess, PROCESS_INFORMATION, STARTUPINFOW,
};

/// Paths cannot contain quotes or NUL. A final backslash immediately before
/// a closing quote must be doubled for the Windows argument parser.
fn append_path(line: &mut Vec<u16>, path: &Path) -> Result<()> {
    let quote = u16::from(b'"');
    let slash = u16::from(b'\\');
    line.push(quote);
    let mut trailing = 0;
    for unit in path.as_os_str().encode_wide() {
        if unit == 0 || unit == quote {
            return Err("invalid character in QA path".into());
        }
        trailing = if unit == slash { trailing + 1 } else { 0 };
        line.push(unit);
    }
    line.extend(std::iter::repeat_n(slash, trailing));
    line.push(quote);
    Ok(())
}

fn spawn(host: &Host, root: &Path, run: &Run) -> Result<OwnedHandle> {
    let mut line: Vec<_> = "sashiko-qa serve ".encode_utf16().collect();
    append_path(&mut line, root)?;
    line.extend(" --exe ".encode_utf16());
    append_path(&mut line, &host.exe)?;
    line.extend(" --assets ".encode_utf16());
    append_path(&mut line, &host.assets)?;
    // Generated locally by pipe::id. The application path is supplied
    // separately so no part of this command line can select another program.
    line.extend(" --session ".encode_utf16());
    line.extend(run.session.encode_utf16());
    line.push(0);
    let exe: Vec<_> = env::current_exe()?
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: Both strings are NUL terminated and live throughout the call.
    // The mutable command line is uniquely owned. No handles are inherited.
    // Default security, environment and working directory are requested.
    if unsafe {
        CreateProcessW(
            exe.as_ptr(),
            line.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            CREATE_NO_WINDOW,
            ptr::null(),
            ptr::null(),
            &startup,
            &mut info,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: Successful creation transferred both handles to this process.
    // Each ownership transfer occurs once. Closing our handles does not stop
    // the broker, which manages its own session lifetime.
    let (process, _thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(info.hProcess),
            OwnedHandle::from_raw_handle(info.hThread),
        )
    };
    Ok(process)
}

pub(super) fn open(host: &Host, root: &Path, run: &Run) -> Result<Value> {
    let process = spawn(host, root, run)?;
    let start = Instant::now();
    loop {
        if let Ok(mut status) = pipe::client(&run.session, &Request::Status) {
            status["session"] = json!(run.session);
            status["run"] = json!(root);
            return Ok(status);
        }
        let mut code = 0;
        // SAFETY: The process handle remains owned throughout this query.
        if unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut code) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        if code != windows_sys::Win32::Foundation::STILL_ACTIVE as u32 {
            return Err(format!("broker exited ({code}), see broker.json").into());
        }
        if start.elapsed() > Duration::from_secs(600) {
            return Err(format!("startup timeout, check status --session {}", run.session).into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaced_paths_and_trailing_separators_are_one_argument() {
        let mut line = Vec::new();
        append_path(&mut line, Path::new("C:\\QA 入力\\")).unwrap();
        assert_eq!(String::from_utf16(&line).unwrap(), "\"C:\\QA 入力\\\\\"");
        assert!(append_path(&mut line, Path::new("a\"b")).is_err());
        assert!(append_path(&mut line, Path::new("a\0b")).is_err());
    }
}
