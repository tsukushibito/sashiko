//! Local joint tracks stored separately from geometry and skinning palettes.
//! Each channel is either rest, constant, dense, or a sequence of exact runs.
use crate::{Digest, invalid};
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Trs {
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RestJoint {
    pub name: String,
    pub parent: Option<usize>,
    pub local: Trs,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RestSkeleton {
    pub joints: Vec<RestJoint>,
}

const RIG: &[u8] = b"SKRIG001";
const CLIP: &[u8; 8] = b"SKCLIP01";

impl RestSkeleton {
    fn check(&self) -> io::Result<()> {
        let mut names = std::collections::HashSet::new();
        if self.joints.is_empty()
            || self.joints.iter().enumerate().any(|(i, j)| {
                j.name.is_empty() || !names.insert(&j.name) || j.parent.is_some_and(|p| p >= i)
            })
        {
            return Err(invalid("expected unique joints ordered parent first"));
        }
        Ok(())
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.check()?;
        let mut out = RIG.to_vec();
        serde_json::to_writer(&mut out, self).map_err(invalid)?;
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        let bytes = bytes
            .strip_prefix(RIG)
            .ok_or_else(|| invalid("unsupported rest skeleton"))?;
        let rig: Self = serde_json::from_slice(bytes).map_err(invalid)?;
        rig.check()?;
        Ok(rig)
    }
}

/// Store frame-major local transforms against a cooked rest skeleton.
/// `timeline` is the clip's JSON clock and gameplay tracks. Channels that stay
/// at rest take one byte, and repeated samples are stored as exact runs.
pub fn encode_clip(
    skeleton: Digest,
    rest: &RestSkeleton,
    timeline: &[u8],
    poses: &[Trs],
) -> io::Result<Vec<u8>> {
    let joints = rest.joints.len();
    if joints == 0 || poses.is_empty() || !poses.len().is_multiple_of(joints) {
        return Err(invalid("motion and skeleton dimensions disagree"));
    }
    let mut out = CLIP.to_vec();
    out.extend(skeleton.to_bytes());
    for n in [joints, timeline.len()] {
        out.extend(u32::try_from(n).map_err(invalid)?.to_le_bytes());
    }
    out.extend(timeline);
    for (j, bind) in rest.joints.iter().enumerate() {
        let track = || poses[j..].iter().step_by(joints);
        write_channel(
            &mut out,
            bind.local.translation,
            track().map(|p| p.translation),
        )?;
        write_channel(&mut out, bind.local.rotation, track().map(|p| p.rotation))?;
        write_channel(&mut out, bind.local.scale, track().map(|p| p.scale))?;
    }
    Ok(out)
}

fn write_channel<const N: usize>(
    out: &mut Vec<u8>,
    rest: [f32; N],
    samples: impl Iterator<Item = [f32; N]>,
) -> io::Result<()> {
    let mut runs: Vec<(u32, [f32; N])> = Vec::new();
    let mut frames = 0usize;
    for value in samples {
        if !value.iter().all(|v| v.is_finite()) {
            return Err(invalid("nonfinite motion sample"));
        }
        frames += 1;
        match runs.last_mut() {
            Some((count, last)) if *last == value => *count += 1,
            _ => runs.push((1, value)),
        }
    }
    let put = |out: &mut Vec<u8>, v: [f32; N]| out.extend(v.iter().flat_map(|v| v.to_le_bytes()));
    if let [(_, value)] = runs[..] {
        out.push(u8::from(value != rest));
        if value != rest {
            put(out, value);
        }
    } else if runs.len() * (4 + 4 * N) >= frames * 4 * N {
        out.push(2);
        for (count, value) in runs {
            (0..count).for_each(|_| put(out, value));
        }
    } else {
        out.push(3);
        for (count, value) in runs {
            out.extend(count.to_le_bytes());
            put(out, value);
        }
    }
    Ok(())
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
        if take(&mut input)? != CLIP {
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

    #[test]
    fn encoded_clips_expand_to_the_same_samples() -> io::Result<()> {
        let local = Trs {
            translation: [0., 1., 0.],
            rotation: [0., 0., 0., 1.],
            scale: [1.; 3],
        };
        let rig = RestSkeleton {
            joints: [("root", None), ("tip", Some(0))]
                .map(|(name, parent)| RestJoint {
                    name: name.into(),
                    parent,
                    local,
                })
                .into(),
        };
        let bytes = rig.encode()?;
        assert_eq!(RestSkeleton::decode(&bytes)?, rig);
        // The root moves every frame, the tip holds two scales and never turns.
        let poses: Vec<_> = (0..40)
            .flat_map(|i| {
                let root = Trs {
                    translation: [0.1 * i as f32, 1., 0.],
                    ..local
                };
                let tip = Trs {
                    scale: [if i < 25 { 1. } else { 0.5 }; 3],
                    ..local
                };
                [root, tip]
            })
            .collect();
        let clip = encode_clip(Digest::of(&bytes), &rig, b"{}", &poses)?;
        let tracks = LocalTracks::decode(&clip)?;
        assert_eq!(
            (tracks.skeleton, tracks.timeline),
            (Digest::of(&bytes), &b"{}"[..])
        );
        let mut out = vec![local; poses.len()];
        tracks.expand(&rig.joints, &mut out, |v| v)?;
        assert_eq!(out, poses);
        assert!(encode_clip(Digest::of(&bytes), &rig, b"{}", &poses[..3]).is_err());
        Ok(())
    }
}
