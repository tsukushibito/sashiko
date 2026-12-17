use super::{EXTERNAL, UNAVAILABLE};
use std::{io, mem::size_of_val, ptr::null};
use windows_sys::Win32::System::{SystemInformation::*, Threading::*};

// One Windows processor group. Large or unrecognized topologies stay automatic.
const LIMIT: usize = 64;
const UNSUITABLE: &str = "no-suitable-performance-group";

/// Processors selected for the game thread in Windows processor group zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct PerformanceCores {
    pub efficiency_class: u8,
    pub physical_cores: u32,
    /// One bit per logical processor, independent of the opaque CPU Set IDs.
    pub logical_mask: u64,
}

pub(super) struct Selection {
    pub(super) cores: PerformanceCores,
    ids: [u32; LIMIT],
}

impl Selection {
    fn ids(&self) -> &[u32] {
        &self.ids[..self.cores.logical_mask.count_ones() as usize]
    }

    pub(super) fn apply() -> Result<Self, &'static str> {
        let mut process_mask = 0;
        let mut system_mask = 0;
        let mut thread_mask = GROUP_AFFINITY::default();
        let mut defaults = [0; LIMIT];
        let mut count = 0;
        // SAFETY: only current-process/thread pseudo-handles are used. The
        // output pointers refer to live locals with the declared capacities.
        unsafe {
            if GetActiveProcessorGroupCount() != 1 {
                return Err(UNSUITABLE);
            }
            if GetProcessAffinityMask(GetCurrentProcess(), &mut process_mask, &mut system_mask) == 0
                || GetThreadGroupAffinity(GetCurrentThread(), &mut thread_mask) == 0
                || GetProcessDefaultCpuSets(
                    GetCurrentProcess(),
                    defaults.as_mut_ptr(),
                    LIMIT as u32,
                    &mut count,
                ) == 0
            {
                return Err(UNAVAILABLE);
            }
        }
        if count != 0
            || process_mask != system_mask
            || thread_mask.Group != 0
            || thread_mask.Mask != system_mask
            || !selected(&mut defaults).map_err(|_| UNAVAILABLE)?.is_empty()
        {
            return Err(EXTERNAL);
        }

        let mut records = [SYSTEM_CPU_SET_INFORMATION::default(); LIMIT];
        let mut bytes = 0;
        // SAFETY: the aligned array is writable for the full byte count. The
        // returned byte count and every record's size are checked before use.
        if unsafe {
            GetSystemCpuSetInformation(
                records.as_mut_ptr(),
                size_of_val(&records) as u32,
                &mut bytes,
                GetCurrentProcess(),
                0,
            )
        } == 0
        {
            return Err(UNAVAILABLE);
        }
        let bytes = bytes as usize;
        let stride = size_of::<SYSTEM_CPU_SET_INFORMATION>();
        if !bytes.is_multiple_of(stride) || bytes > size_of_val(&records) {
            return Err(UNSUITABLE);
        }
        let sets = choose(&records[..bytes / stride], system_mask as u64).ok_or(UNSUITABLE)?;
        let ids = sets.ids();
        // SAFETY: the IDs came from this system and remain live through the call.
        if unsafe { SetThreadSelectedCpuSets(GetCurrentThread(), ids.as_ptr(), ids.len() as u32) }
            == 0
        {
            return Err(UNAVAILABLE);
        }
        Ok(sets)
    }

    pub(super) fn release(&self) -> io::Result<()> {
        let mut buffer = [0; LIMIT];
        if selected(&mut buffer)? == self.ids() {
            // SAFETY: null with count zero clears the current thread selection.
            if unsafe { SetThreadSelectedCpuSets(GetCurrentThread(), null(), 0) } == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
}

pub(super) fn selected(buffer: &mut [u32; LIMIT]) -> io::Result<&[u32]> {
    let mut count = 0;
    // SAFETY: the local buffer contains LIMIT writable IDs. On success the
    // documented returned count fits this buffer.
    if unsafe {
        GetThreadSelectedCpuSets(
            GetCurrentThread(),
            buffer.as_mut_ptr(),
            LIMIT as u32,
            &mut count,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let ids = &mut buffer[..count as usize];
    ids.sort_unstable();
    Ok(ids)
}

fn choose(records: &[SYSTEM_CPU_SET_INFORMATION], allowed: u64) -> Option<Selection> {
    let mut ids = [0; LIMIT];
    let mut logical = 0u64;
    let mut physical = 0u64;
    let mut lowest = u8::MAX;
    let mut highest = 0;
    for record in records {
        // A future, variable-sized layout cannot be traversed at this stride.
        if record.Size as usize != size_of_val(record) || record.Type != CpuSetInformation {
            return None;
        }
        // SAFETY: size and tag identify the CpuSet union member. AllFlags
        // is the byte representation of its packed flag fields.
        let set = unsafe { record.Anonymous.CpuSet };
        // SAFETY: both views of this union represent the same flag byte.
        let flags = unsafe { set.Anonymous1.AllFlags } as u32;
        if set.Group != 0 {
            return None;
        }
        lowest = lowest.min(set.EfficiencyClass);
        if set.EfficiencyClass > highest {
            highest = set.EfficiencyClass;
            logical = 0;
            physical = 0;
        }
        if set.EfficiencyClass != highest
            || flags
                & (SYSTEM_CPU_SET_INFORMATION_PARKED
                    | SYSTEM_CPU_SET_INFORMATION_ALLOCATED
                    | SYSTEM_CPU_SET_INFORMATION_REALTIME)
                != 0
        {
            continue;
        }
        let bit = 1u64.checked_shl(set.LogicalProcessorIndex.into())?;
        if allowed & bit == 0 || logical & bit != 0 {
            return None;
        }
        ids[logical.count_ones() as usize] = set.Id;
        logical |= bit;
        physical |= 1u64.checked_shl(set.CoreIndex.into())?;
    }
    // Keep at least three distinct physical cores for the OS to choose
    // between. SMT siblings do not turn a two-core group into four cores.
    if lowest == highest || physical.count_ones() < 3 {
        return None;
    }
    ids[..logical.count_ones() as usize].sort_unstable();
    Some(Selection {
        cores: PerformanceCores {
            efficiency_class: highest,
            physical_cores: physical.count_ones(),
            logical_mask: logical,
        },
        ids,
    })
}

#[cfg(test)]
mod tests;
