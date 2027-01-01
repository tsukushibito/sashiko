use super::{
    Result, accessor,
    rig::{self, Rig},
};
use glam::{DQuat, DVec4};
use gltf::{
    Animation,
    accessor::Dimensions,
    animation::{Interpolation, Property},
};
use sashiko_asset::{Digest, motion};
use std::collections::HashSet;

struct Track {
    joint: usize,
    property: Property,
    interpolation: Interpolation,
    times: Vec<f64>,
    values: Vec<DVec4>,
}
impl Track {
    fn sample(&self, time: f64) -> DVec4 {
        let end = self.times.partition_point(|&t| t <= time);
        let cubic = self.interpolation == Interpolation::CubicSpline;
        let key = |i: usize| self.values[if cubic { 3 * i + 1 } else { i }];
        if end == 0 {
            return key(0);
        }
        let a = key(end - 1);
        if end == self.times.len() || self.interpolation == Interpolation::Step {
            return a;
        }
        let b = key(end);
        let delta = self.times[end] - self.times[end - 1];
        let u = (time - self.times[end - 1]) / delta;
        if cubic {
            let v = 1. - u;
            return a * ((1. + 2. * u) * v * v)
                + b * ((1. + 2. * v) * u * u)
                + self.values[3 * end - 1] * (u * v * v * delta)
                - self.values[3 * end] * (u * u * v * delta);
        }
        if self.property == Property::Rotation {
            let q = |v: DVec4| DQuat::from_array(v.to_array()).normalize();
            return q(a).slerp(q(b), u).to_array().into();
        }
        a.lerp(b, u)
    }
}
pub(super) struct Clip {
    pub name: String,
    tracks: Vec<Track>,
    duration: f64,
    pub inputs: Vec<u8>,
}

impl Clip {
    pub fn read(
        animation: Animation<'_>,
        buffers: &[Vec<u8>],
        rig: &Rig,
        names: &mut HashSet<String>,
        notes: &mut Vec<String>,
    ) -> Result<Option<Self>> {
        let label = animation
            .name()
            .map_or_else(|| animation.index().to_string(), str::to_owned);
        use sha2::{Digest as _, Sha256};
        let mut hash = Sha256::new();
        let mut tracks = Vec::new();
        let mut duration = 0f64;
        let mut morph = false;
        for c in animation.channels() {
            let property = c.target().property();
            let sampler = c.sampler();
            let input = accessor::Reader::new(sampler.input(), buffers)?;
            let times: Vec<_> = input
                .read::<1>(Dimensions::Scalar)?
                .into_iter()
                .map(|[t]| t)
                .collect();
            if times[0] < 0. || times.windows(2).any(|w| w[1] < w[0]) {
                return Err(
                    format!("animation {label} needs nondecreasing non-negative times").into(),
                );
            }
            duration = duration.max(times[times.len() - 1]);
            if property == Property::MorphTargetWeights {
                morph = true;
                continue;
            }
            let node = c.target().node().index();
            let Some(joint) = rig.indices[node] else {
                notes.push(format!(
                    "Skipped animation {label} channel outside the scene on node {node}."
                ));
                continue;
            };
            let interpolation = sampler.interpolation();
            hash.update(joint.to_le_bytes());
            hash.update([property as u8, interpolation as u8]);
            let output = accessor::Reader::new(sampler.output(), buffers)?;
            input.hash(&mut hash);
            output.hash(&mut hash);
            let values: Vec<DVec4> = if property == Property::Rotation {
                output
                    .read::<4>(Dimensions::Vec4)?
                    .into_iter()
                    .map(Into::into)
                    .collect()
            } else {
                output
                    .read::<3>(Dimensions::Vec3)?
                    .into_iter()
                    .map(|[x, y, z]| DVec4::new(x, y, z, 0.))
                    .collect()
            };
            let multiple = if interpolation == Interpolation::CubicSpline {
                3
            } else {
                1
            };
            if times.len().checked_mul(multiple) != Some(values.len()) {
                return Err(format!("animation {label} has mismatched samples").into());
            }
            tracks.push(Track {
                joint,
                property,
                interpolation,
                times,
                values,
            });
        }
        if morph {
            notes.push(format!("Ignored morph weights in animation {label}."));
        }
        if tracks.is_empty() {
            notes.push(format!("Skipped animation {label} with no joint channels."));
            return Ok(None);
        }
        // A longer morph track still determines when the joint motion repeats.
        hash.update(duration.to_le_bytes());
        let name = rig::unique(names, animation.name(), "animation", animation.index());
        Ok(Some(Self {
            name,
            inputs: hash.finalize().to_vec(),
            tracks,
            duration,
        }))
    }

    pub fn encode(
        &self,
        rig: &Rig,
        digest: Digest,
        looping: bool,
        notes: &mut Vec<String>,
    ) -> Result<Vec<u8>> {
        let ticks = self.duration * 60.;
        if ticks >= u32::MAX as f64 {
            return Err("animation duration exceeds frame range".into());
        }
        let frames = if looping {
            (ticks.round() as usize).max(1)
        } else {
            ticks.ceil() as usize + 1
        };
        let timeline = serde_json::to_vec(
            &serde_json::json!({"frames":frames,"hz":60,"looping":looping,"tracks":{}}),
        )?;
        let mut poses = Vec::new();
        poses.try_reserve_exact(
            frames
                .checked_mul(rig.joints.len())
                .ok_or("clip size overflow")?,
        )?;
        let mut clamped = vec![false; rig.joints.len()];
        let mut locals: Vec<_> = rig.joints.iter().map(|j| j.local).collect();
        for frame in 0..frames {
            let time = if looping {
                frame as f64 * self.duration / frames as f64
            } else {
                frame as f64 / 60.
            };
            for track in &self.tracks {
                let value = track.sample(time);
                let p = &mut locals[track.joint];
                match track.property {
                    Property::Rotation => p.r = DQuat::from_array(value.to_array()).normalize(),
                    Property::Translation => p.t = value.truncate(),
                    Property::Scale => p.s = value.truncate(),
                    Property::MorphTargetWeights => unreachable!(),
                }
            }
            for (i, j) in rig.joints.iter().enumerate() {
                poses.push(j.sample(locals[i], &mut clamped[i])?);
            }
        }
        for (i, changed) in clamped.into_iter().enumerate() {
            if changed {
                notes.push(format!(
                    "Clamped animated scale on node {} in animation {}.",
                    rig.rest.joints[i].name, self.name
                ));
            }
        }
        Ok(motion::encode_clip(digest, &rig.rest, &timeline, &poses)?)
    }
}
