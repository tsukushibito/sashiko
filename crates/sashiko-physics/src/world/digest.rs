//! A canonical, allocation-free replay fingerprint. Never hash object bytes:
//! world identities, pointers, padding and target-dependent usize widths vary.
use super::{BodyKey, ContactChange, PhysicsWorld, Shape};
use crate::collision::Triangle;
use sashiko_math::Vec3;

pub(super) const RULES: &[u8] = b"sashiko-physics/2";

pub(super) struct Digest(pub u64);

impl Digest {
    pub fn new() -> Self {
        Self(0xcbf29ce484222325)
    }
    pub fn bytes(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
    }
}
struct Encoder<F>(F);
impl<F: FnMut(&[u8])> Encoder<F> {
    fn bytes(&mut self, bytes: &[u8]) {
        self.0(bytes);
    }
    fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }
    fn size(&mut self, v: usize) {
        self.u64(v as u64);
    }
    fn scalar(&mut self, x: f32) {
        self.bytes(&x.to_bits().to_le_bytes());
    }
    fn vec(&mut self, v: Vec3) {
        for x in v.to_array() {
            self.scalar(x);
        }
    }
    fn key(&mut self, k: BodyKey) {
        self.u64(k.serial);
        self.size(k.slot);
    }
}

pub(super) fn mesh(triangles: &[Triangle]) -> u64 {
    let mut digest = Digest::new();
    let mut h = Encoder(|b: &[u8]| digest.bytes(b));
    h.size(triangles.len());
    for t in triangles {
        for p in t.0 {
            h.vec(p);
        }
    }
    digest.0
}

impl PhysicsWorld {
    /// Hash the physics state at a tick boundary, including all solver history
    /// that can influence the next tick. Compare on identical simulation rules.
    /// Excludes workers, provisioned capacity and the handle epoch.
    pub fn state_hash(&self) -> u64 {
        let mut digest = Digest::new();
        self.encode(|b| digest.bytes(b));
        digest.0
    }

    pub(super) fn encode(&self, emit: impl FnMut(&[u8])) {
        let mut h = Encoder(emit);
        h.bytes(RULES);
        h.vec(self.config.gravity);
        h.scalar(self.config.timestep);
        let s = &self.state;
        h.u64(s.tick);
        h.u64(s.serial);
        for x in s.origin {
            h.u64(x.to_bits());
        }
        h.size(s.slots.len());
        for slot in &s.slots {
            let Some(b) = slot else {
                h.bytes(&[0]);
                continue;
            };
            match b.shape {
                Shape::Box(v) => {
                    h.bytes(&[1]);
                    h.vec(v);
                }
                Shape::Mesh(_) => {
                    h.bytes(&[2]);
                    h.u64(self.meshes[b.key.slot].as_ref().unwrap().digest);
                }
            }
            h.key(b.key);
            h.vec(b.pose.translation);
            h.bytes(&[u8::from(b.target.is_some())]);
            if let Some(target) = b.target {
                h.vec(target);
            }
            for x in <[f32; 4]>::from(b.pose.rotation) {
                h.scalar(x);
            }
            h.vec(b.velocity);
            h.vec(b.spin);
            h.scalar(b.inv_mass);
            h.vec(b.inv_inertia);
            h.scalar(b.material.friction);
            h.scalar(b.material.restitution);
            h.u64(b.quiet.into());
        }
        h.size(s.free.len());
        for &i in &s.free {
            h.size(i);
        }
        h.size(s.manifolds.len());
        for m in &s.manifolds {
            for key in m.pair {
                h.key(key);
            }
            h.size(m.index);
            h.vec(m.normal);
            h.size(m.len);
            for p in &m.points[..m.len] {
                for arm in p.arms {
                    h.vec(arm);
                }
                h.scalar(p.normal_impulse);
                h.scalar(p.rebound);
                h.vec(p.friction_impulse);
            }
        }
        h.size(s.joints.len());
        for j in &s.joints {
            h.u64(j.serial);
            for key in j.pair {
                h.key(key);
            }
            h.scalar(j.distance);
            h.scalar(j.impulse);
        }
        h.size(s.touching.len());
        for &pair in &s.touching {
            for key in pair {
                h.key(key);
            }
        }
        h.size(s.events.len());
        for event in &s.events {
            for key in event.pair {
                h.key(key);
            }
            h.bytes(&[match event.change {
                ContactChange::Began => 1,
                ContactChange::Ended => 0,
            }]);
        }
    }
}
