//! Optional CPU policy scoped to the calling game thread.
use crate::FrameThreadPolicy;
use std::{io, marker::PhantomData, mem::size_of_val};
use windows_sys::Win32::System::Threading::*;

mod cpu_sets;
pub use cpu_sets::PerformanceCores;
use cpu_sets::Selection;

#[cfg(test)]
mod tests;

/// Snapshot of Sashiko's request. `System` leaves any caller policy in effect.
/// No mode guarantees a particular observed frequency or processor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct FrameThreadStatus {
    pub requested: FrameThreadPolicy,
    pub applied: FrameThreadPolicy,
    /// Present only when the CPU Sets request succeeded.
    pub cores: Option<PerformanceCores>,
    /// Why the request was left to Windows, if applicable.
    pub fallback: Option<&'static str>,
}

/// Owns a temporary change to the current thread. Keep this on the game
/// thread for the duration of the loop. Dropping it releases our selection.
/// Create one per game loop and call `set` at startup and on settings changes.
#[derive(Default)]
pub struct FrameThread {
    status: FrameThreadStatus,
    sets: Option<Selection>,
    // GetCurrentThread() is a pseudo-handle to the caller, including on drop.
    _thread: PhantomData<*mut ()>,
}

impl FrameThread {
    pub fn status(&self) -> FrameThreadStatus {
        self.status
    }

    /// Switch modes without combining overrides. An unavailable preference
    /// falls back to system scheduling. If a previous change cannot safely be
    /// released, return the OS error instead of installing a second override.
    pub fn set(&mut self, policy: FrameThreadPolicy) -> io::Result<FrameThreadStatus> {
        use FrameThreadPolicy::*;
        if self.status.requested == policy {
            return Ok(self.status);
        }
        self.release()?;
        self.status = FrameThreadStatus {
            requested: policy,
            ..Default::default()
        };
        let result = match policy {
            System => Ok(()),
            HighQos => request_high_qos(),
            CpuSets => Selection::apply().map(|sets| {
                self.status.cores = Some(sets.cores);
                self.sets = Some(sets);
            }),
        };
        match result {
            Ok(()) => self.status.applied = policy,
            Err(reason) => self.status.fallback = Some(reason),
        }
        Ok(self.status)
    }

    fn release(&mut self) -> io::Result<()> {
        if let Some(sets) = &self.sets {
            sets.release()?;
            self.sets = None;
        } else if self.status.applied == FrameThreadPolicy::HighQos {
            let current = thread_power()?;
            // Leave a subsequent external change (e.g. EcoQoS) alone.
            if current.ControlMask == THREAD_POWER_THROTTLING_EXECUTION_SPEED
                && current.StateMask == 0
            {
                set_power(0)?;
            }
        }
        Ok(())
    }
}

impl Drop for FrameThread {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

const EXTERNAL: &str = "existing-policy";
const UNAVAILABLE: &str = "windows-api-unavailable";

fn request_high_qos() -> Result<(), &'static str> {
    let mut process = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ..Default::default()
    };
    // SAFETY: the current process pseudo-handle is valid and the buffer
    // matches the information class, version and length.
    if unsafe {
        GetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&raw mut process).cast(),
            size_of_val(&process) as u32,
        )
    } == 0
    {
        return Err(UNAVAILABLE);
    }
    if process.ControlMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED != 0
        || thread_power().map_err(|_| UNAVAILABLE)?.ControlMask != 0
    {
        return Err(EXTERNAL);
    }
    set_power(THREAD_POWER_THROTTLING_EXECUTION_SPEED).map_err(|_| UNAVAILABLE)
}

fn thread_power() -> io::Result<THREAD_POWER_THROTTLING_STATE> {
    let mut state = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ..Default::default()
    };
    // SAFETY: the current thread pseudo-handle and sized power state
    // are valid for this synchronous query.
    if unsafe {
        GetThreadInformation(
            GetCurrentThread(),
            ThreadPowerThrottling,
            (&raw mut state).cast(),
            size_of_val(&state) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(state)
}

fn set_power(control: u32) -> io::Result<()> {
    let state = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: control,
        StateMask: 0,
    };
    // SAFETY: the current thread pseudo-handle and sized power state
    // are valid throughout the call. No process-wide policy is written.
    if unsafe {
        SetThreadInformation(
            GetCurrentThread(),
            ThreadPowerThrottling,
            (&raw const state).cast(),
            size_of_val(&state) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
