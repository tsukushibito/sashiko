//! Local joint tracks stored separately from geometry and skinning palettes.
//! Each channel is either rest, constant, dense, or a sequence of exact runs.
use crate::{Digest, invalid};
use serde::Deserialize;
use std::io;

#[derive(Clone, Copy, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Trs {
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestJoint {
    pub name: String,
    pub parent: Option<usize>,
    pub local: Trs,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestSkeleton {
    pub joints: Vec<RestJoint>,
}

impl RestSkeleton {
    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        let bytes = bytes
            .strip_prefix(b"SKRIG001")
            .ok_or_else(|| invalid("unsupported rest skeleton"))?;
        let rig: Self = serde_json::from_slice(bytes).map_err(invalid)?;
        let mut names = std::collections::HashSet::new();
        if rig.joints.is_empty()
            || rig.joints.iter().enumerate().any(|(i, j)| {
                j.name.is_empty() || !names.insert(&j.name) || j.parent.is_some_and(|p| p >= i)
            })
        {
            return Err(invalid("expected unique joints ordered parent first"));
        }
        Ok(rig)
    }
}

fn take<'a, const N: usize>(input: &mut &'a [u8]) -> io::Result<&'a [u8; N]> {
    input
        .split_off(..N)
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| invalid("truncated motion clip"))
}

fn count(input: &mut &[u8]) -> io::Result<usize> {
    Ok(u32::from_le_bytes(*take(input)?) as usize)
}

pub struct LocalTracks<'a> {
    pub skeleton: Digest,
    pub timeline: &'a [u8],
    joints: usize,
    data: &'a [u8],
}

impl<'a> LocalTracks<'a> {
    pub fn decode(mut input: &'a [u8]) -> io::Result<Self> {
        if take(&mut input)? != b"SKCLIP01" {
            return Err(invalid("unsupported motion clip"));
        }
        let skeleton = Digest::from_sha256(*take(&mut input)?);
        let joints = count(&mut input)?;
        let len = count(&mut input)?;
        let timeline = input
            .split_off(..len)
            .ok_or_else(|| invalid("truncated clip timeline"))?;
        Ok(Self {
            skeleton,
            timeline,
            joints,
            data: input,
        })
    }

    /// Expand directly into frame-major runtime storage. Scratch is bounded
    /// by one joint's frame count, independent of the number of joints.
    /// Discard the output on error.
    pub fn expand<T>(
        &self,
        rest: &[RestJoint],
        out: &mut [T],
        pack: impl Fn(Trs) -> T,
    ) -> io::Result<()> {
        if self.joints == 0
            || rest.len() != self.joints
            || out.is_empty()
            || !out.len().is_multiple_of(self.joints)
        {
            return Err(invalid("motion and skeleton dimensions disagree"));
        }
        let mut data = self.data;
        let frames = out.len() / self.joints;
        let mut samples = vec![rest[0].local; frames];
        for (joint, bind) in rest.iter().enumerate() {
            read_channel(&mut data, frames, bind.local.translation, |i, v| {
                samples[i].translation = v
            })?;
            read_channel(&mut data, frames, bind.local.rotation, |i, v| {
                samples[i].rotation = v
            })?;
            read_channel(&mut data, frames, bind.local.scale, |i, v| {
                samples[i].scale = v
            })?;
            for (dest, &value) in out[joint..].iter_mut().step_by(self.joints).zip(&samples) {
                *dest = pack(value);
            }
        }
        if !data.is_empty() {
            return Err(invalid("trailing motion data"));
        }
        Ok(())
    }
}

fn read_channel<const N: usize>(
    input: &mut &[u8],
    frames: usize,
    rest: [f32; N],
    mut write: impl FnMut(usize, [f32; N]),
) -> io::Result<()> {
    let [codec] = *take(input)?;
    let mut start = 0;
    while start < frames {
        let length = match codec {
            0 | 1 => frames,
            2 => 1,
            3 => count(input)?,
            _ => return Err(invalid("unknown motion channel encoding")),
        };
        if length == 0 || length > frames - start {
            return Err(invalid("invalid motion run"));
        }
        let mut value = rest;
        if codec != 0 {
            for v in &mut value {
                *v = f32::from_le_bytes(*take(input)?);
            }
        }
        for i in start..start + length {
            write(i, value);
        }
        start += length;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_runs_cover_all_samples_and_malformed_runs_fail() {
        let mut track = vec![3];
        for (n, value) in [(2u32, 1.5f32), (3, -0.2)] {
            track.extend(n.to_le_bytes());
            track.extend(value.to_le_bytes());
        }
        let mut out = [0.; 5];
        read_channel(&mut track.as_slice(), 5, [0.], |i, [v]| out[i] = v).unwrap();
        assert_eq!(out, [1.5, 1.5, -0.2, -0.2, -0.2]);
        for n in [0u32, 6, u32::MAX] {
            track[1..5].copy_from_slice(&n.to_le_bytes());
            assert!(read_channel(&mut track.as_slice(), 5, [0.], |_, _| {}).is_err());
        }
    }
}
