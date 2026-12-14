//! One auto-reset event per execution slot, reused across finite waits.
use super::super::{D3D12RuntimeError as Error, bindings::*};
use super::{DeviceOwner, NativeObject, object};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    time::{Duration, Instant},
};

pub(super) struct FrameFence {
    pub(super) raw: NativeObject<ID3D12Fence>,
    event: NativeObject<OwnedHandle>,
    armed: u64,
}

impl FrameFence {
    pub(super) fn new(owner: &DeviceOwner) -> Result<Self, Error> {
        let raw = object(owner, "ID3D12Device::CreateFence", || {
            // SAFETY: This slot uses increasing queue targets starting at one.
            unsafe { owner.raw.CreateFence(0, D3D12_FENCE_FLAG_NONE) }
        })?;
        let event = object(owner, "CreateEventW(frame)", || {
            // SAFETY: Unnamed, initially unsignaled, with default security.
            let handle = unsafe { CreateEventW(None, false, false, None) };
            if handle.0.is_null() {
                return Err(windows_core::Error::from_thread());
            }
            // SAFETY: The new event has a single owner and uses CloseHandle.
            Ok(unsafe { OwnedHandle::from_raw_handle(handle.0) })
        })?;
        Ok(Self {
            raw,
            event,
            armed: 0,
        })
    }

    pub(super) fn completed(&self, owner: &DeviceOwner, target: u64) -> Result<bool, Error> {
        // SAFETY: This permanently owned fence tracks only this execution slot.
        let completed = unsafe { self.raw.GetCompletedValue() };
        if completed == u64::MAX {
            return Err(owner.removed());
        }
        Ok(completed >= target)
    }

    pub(super) fn wait(
        &mut self,
        owner: &DeviceOwner,
        target: u64,
        timeout: Duration,
    ) -> Result<bool, Error> {
        if timeout.is_zero() {
            return self.completed(owner, target);
        }
        let start = Instant::now();
        let event = HANDLE(self.event.as_raw_handle());
        while !self.completed(owner, target)? {
            if start.elapsed() >= timeout {
                return Ok(false);
            }
            if self.armed != target {
                // SAFETY: The slot owns the event through retirement, including
                // timeout and detached submissions. Retrying never re-registers.
                unsafe { self.raw.SetEventOnCompletion(target, event) }
                    .ok()
                    .map_err(|e| owner.native("ID3D12Fence::SetEventOnCompletion", e))?;
                self.armed = target;
            }
            let remaining = timeout.saturating_sub(start.elapsed());
            // SAFETY: This exclusive lease cannot close the event during a wait.
            let status = unsafe { WaitForSingleObject(event, wait_ms(remaining)) };
            if status != WAIT_OBJECT_0 as u32 && status != WAIT_TIMEOUT as u32 {
                return Err(owner.native(
                    "WaitForSingleObject(frame)",
                    windows_core::Error::from_thread(),
                ));
            }
            // A poll can retire a timed-out target without consuming its event.
            // Wakeups (including device loss) are only hints to re-read the fence.
        }
        Ok(true)
    }
}

fn wait_ms(timeout: Duration) -> u32 {
    // Never convert a finite duration into Win32 INFINITE.
    timeout
        .as_nanos()
        .div_ceil(1_000_000)
        .min(u128::from(u32::MAX - 1)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finite_wait_rounds_up_and_never_requests_infinite() {
        assert_eq!(wait_ms(Duration::ZERO), 0);
        assert_eq!(wait_ms(Duration::from_nanos(1)), 1);
        assert_eq!(wait_ms(Duration::from_millis(4)), 4);
        assert_eq!(wait_ms(Duration::MAX), u32::MAX - 1);
    }

    #[test]
    #[ignore = "requires a hardware D3D12 device"]
    fn d3d12_timed_out_event_cannot_complete_a_later_target() {
        let owner = DeviceOwner::new(Default::default()).unwrap();
        let monitor = owner.monitor.clone();
        let mut fence = FrameFence::new(&owner).unwrap();
        let signal = |f: &FrameFence, value| {
            let _guard = owner.queue_gate.lock().unwrap();
            // SAFETY: Exclusive queue transaction on our own monotonic fence.
            unsafe { owner.queue.Signal(&*f.raw, value) }.ok().unwrap();
        };
        let short = Duration::from_millis(2);
        assert!(!fence.wait(&owner, 1, Duration::ZERO).unwrap());
        assert!(!fence.wait(&owner, 1, short).unwrap());
        assert!(!fence.wait(&owner, 1, short).unwrap());
        signal(&fence, 1);
        let start = Instant::now();
        while !fence.wait(&owner, 1, Duration::ZERO).unwrap() {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::yield_now();
        }
        assert!(!fence.wait(&owner, 2, short).unwrap());
        signal(&fence, 2);
        assert!(fence.wait(&owner, 2, Duration::from_secs(10)).unwrap());
        drop((fence, owner));
        let report = monitor.snapshot();
        assert!(report.is_clean(), "{report:?}");
    }
}
