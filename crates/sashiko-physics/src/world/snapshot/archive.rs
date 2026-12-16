//! A portable checkpoint uses exactly the same field order as state_hash.
//! Decode only at an explicit load boundary, into an unpublished candidate.
//! The checksum detects corruption, it does not authenticate the source.
use super::WorldSnapshot;
use crate::{
    Determinism, Limit, PhysicsConfig, PhysicsError,
    collision::finite,
    config::reserved,
    world::{
        Body, BodyKey, BodyKind, ContactChange, ContactEvent, Joint, Material, PhysicsWorld,
        PreparedStaticMesh, Shape, State,
        body::box_properties,
        digest::{Digest, RULES},
        solver::{EVENTS_PER_CONTACT, Manifold, Point, SLEEP},
    },
};
use PhysicsError::IncompatibleSnapshot as Invalid;
use sashiko_math::{Pose3, Rotation3, Vec3};

const FORMAT: &[u8] = b"SKPH\x01";
const OVERHEAD: usize = FORMAT.len() + 1 + 8;

fn mode(d: Determinism) -> u8 {
    match d {
        Determinism::None => 0,
        Determinism::Local => 1,
        Determinism::CrossPlatform => 2,
        Determinism::CrossBackend => 3,
    }
}

impl PhysicsWorld {
    /// Required bytes at the current boundary. Mesh vertices and indices are
    /// referenced by content and supplied separately to restore_bytes.
    pub fn snapshot_size(&self) -> usize {
        let mut n = OVERHEAD;
        self.encode(|data| n += data.len());
        n
    }

    /// Write to preallocated space. On capacity failure not a single byte is
    /// overwritten. Returns the length of the initialized prefix.
    pub fn write_snapshot(&self, output: &mut [u8]) -> Result<usize, PhysicsError> {
        let size = self.snapshot_size();
        let out = output
            .get_mut(..size)
            .ok_or(PhysicsError::Capacity(Limit::Results))?;
        let mut cursor = 0;
        let mut digest = Digest::new();
        let mut emit = |data: &[u8]| {
            digest.bytes(data);
            out[cursor..cursor + data.len()].copy_from_slice(data);
            cursor += data.len();
        };
        emit(FORMAT);
        emit(&[mode(self.config.determinism)]);
        self.encode(emit);
        out[cursor..].copy_from_slice(&digest.0.to_le_bytes());
        Ok(size)
    }

    /// Loads into a new handle epoch. Supply a prepared asset for each distinct
    /// mesh. The registered pose, including origin shifts, comes from the file.
    /// Budget and validate the entire candidate before touching the live world.
    pub fn restore_bytes(
        &mut self,
        input: &[u8],
        assets: &[PreparedStaticMesh],
    ) -> Result<(), PhysicsError> {
        let (bytes, trailer) = input.split_last_chunk::<8>().ok_or(Invalid)?;
        let mut digest = Digest::new();
        digest.bytes(bytes);
        if digest.0 != u64::from_le_bytes(*trailer) {
            return Err(Invalid);
        }
        let save = Reader(bytes).decode(self.config, assets)?;
        self.restore(&save)
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], PhysicsError> {
        let (head, rest) = self.0.split_first_chunk().ok_or(Invalid)?;
        self.0 = rest;
        Ok(*head)
    }
    fn expect(&mut self, prefix: &[u8]) -> Result<(), PhysicsError> {
        self.0 = self.0.strip_prefix(prefix).ok_or(Invalid)?;
        Ok(())
    }
    fn tag(&mut self) -> Result<u8, PhysicsError> {
        Ok(self.take::<1>()?[0])
    }
    fn u64(&mut self) -> Result<u64, PhysicsError> {
        Ok(u64::from_le_bytes(self.take()?))
    }
    fn size(&mut self) -> Result<usize, PhysicsError> {
        self.u64()?.try_into().map_err(|_| Invalid)
    }
    fn count(&mut self, max: usize, limit: Limit) -> Result<usize, PhysicsError> {
        let n = self.size()?;
        if n > max {
            return Err(PhysicsError::Capacity(limit));
        }
        Ok(n)
    }
    fn scalar(&mut self) -> Result<f32, PhysicsError> {
        let x = f32::from_le_bytes(self.take()?);
        if x.is_finite() { Ok(x) } else { Err(Invalid) }
    }
    fn vector(&mut self) -> Result<Vec3, PhysicsError> {
        Ok(Vec3::new(self.scalar()?, self.scalar()?, self.scalar()?))
    }
    fn key(&mut self, last: u64, slots: usize) -> Result<BodyKey, PhysicsError> {
        let k = BodyKey {
            serial: self.u64()?,
            slot: self.size()?,
        };
        if k.serial == 0 || k.serial > last || k.slot >= slots {
            return Err(Invalid);
        }
        Ok(k)
    }
    fn pair(&mut self, s: &State) -> Result<[BodyKey; 2], PhysicsError> {
        let [a, b] = [
            self.key(s.serial, s.slots.len())?,
            self.key(s.serial, s.slots.len())?,
        ];
        if a.slot == b.slot || a.serial == b.serial {
            return Err(Invalid);
        }
        Ok([a, b])
    }

    fn body(&mut self, key: BodyKey, shape: Shape, dt: f32) -> Result<Body, PhysicsError> {
        let translation = self.vector()?;
        let target = match self.tag()? {
            0 => None,
            1 => Some(self.vector()?),
            _ => return Err(Invalid),
        };
        let rotation = Rotation3::from_unit_components([
            self.scalar()?,
            self.scalar()?,
            self.scalar()?,
            self.scalar()?,
        ])
        .map_err(|_| Invalid)?;
        let velocity = self.vector()?;
        let spin = self.vector()?;
        let inv_mass = self.scalar()?;
        let inv_inertia = self.vector()?;
        let material = Material {
            friction: self.scalar()?,
            restitution: self.scalar()?,
        };
        let quiet = u16::try_from(self.u64()?).map_err(|_| Invalid)?;
        if !material.valid()
            || quiet > SLEEP
            || (spin != Vec3::ZERO && inv_inertia == Vec3::ZERO)
            || (quiet == SLEEP && (velocity != Vec3::ZERO || spin != Vec3::ZERO))
        {
            return Err(Invalid);
        }
        let kind = if inv_mass > 0. {
            if target.is_some() {
                return Err(Invalid);
            }
            BodyKind::Dynamic {
                lock_rotation: inv_inertia == Vec3::ZERO,
            }
        } else {
            if velocity != Vec3::ZERO || target.is_some_and(|p| !finite((p - translation) / dt)) {
                return Err(Invalid);
            }
            BodyKind::Fixed
        };
        let expected = match shape {
            Shape::Box(half) => box_properties(half, kind).map_err(|_| Invalid)?,
            Shape::Mesh(_) => (0., Vec3::ZERO),
        };
        if expected != (inv_mass, inv_inertia) {
            return Err(Invalid);
        }
        Ok(Body {
            key,
            shape,
            pose: Pose3::new(translation, rotation),
            target,
            velocity,
            spin,
            inv_mass,
            inv_inertia,
            material,
            quiet,
        })
    }

    fn manifold(&mut self, save: &WorldSnapshot) -> Result<Manifold, PhysicsError> {
        let s = &save.state;
        let pair = self.pair(s)?;
        let a = s.find(pair[0]).ok_or(Invalid)?;
        let b = s.find(pair[1]).ok_or(Invalid)?;
        let index = self.size()?;
        let primitives = b.primitive_count(&save.meshes);
        if !a.dynamic() || (b.dynamic() && a.key >= b.key) || index >= primitives {
            return Err(Invalid);
        }
        let normal = self.vector()?;
        let len = self.size()?;
        if (normal.dot(normal) - 1.).abs() > 0.001 || !(1..=4).contains(&len) {
            return Err(Invalid);
        }
        let mut points = [Point::default(); 4];
        for p in &mut points[..len] {
            p.arms = [self.vector()?, self.vector()?];
            p.normal_impulse = self.scalar()?;
            p.rebound = self.scalar()?;
            p.friction_impulse = self.vector()?;
            if p.normal_impulse < 0. || p.rebound < 0. {
                return Err(Invalid);
            }
        }
        Ok(Manifold {
            reusable: false,
            pair,
            index,
            normal,
            friction: (a.material.friction * b.material.friction).sqrt(),
            points,
            len,
        })
    }

    fn decode(
        mut self,
        config: PhysicsConfig,
        assets: &[PreparedStaticMesh],
    ) -> Result<WorldSnapshot, PhysicsError> {
        self.expect(FORMAT)?;
        self.expect(&[mode(config.determinism)])?;
        self.expect(RULES)?;
        for x in config
            .gravity
            .to_array()
            .into_iter()
            .chain([config.timestep])
        {
            self.expect(&x.to_le_bytes())?;
        }
        let cap = config.capacity;
        let mut s = State::prepare(cap)?;
        let mut meshes = reserved(cap.bodies)?;
        s.tick = self.u64()?;
        s.serial = self.u64()?;
        for value in &mut s.origin {
            *value = f64::from_bits(self.u64()?);
            if !value.is_finite() {
                return Err(Invalid);
            }
        }
        let n = self.count(cap.bodies, Limit::Bodies)?;
        let mut serials = reserved(n.checked_add(cap.joints).ok_or(Invalid)?)?;
        let mut vacant = reserved(n)?;
        for i in 0..n {
            let (shape, mesh) = match self.tag()? {
                0 => {
                    s.slots.push(None);
                    meshes.push(None);
                    vacant.push(true);
                    continue;
                }
                1 => (Shape::Box(self.vector()?), None),
                2 => {
                    let hash = self.u64()?;
                    let asset = assets
                        .iter()
                        .find(|a| a.mesh.digest == hash)
                        .ok_or(Invalid)?;
                    (Shape::Mesh(asset.mesh.bounds), Some(asset.mesh.clone()))
                }
                _ => return Err(Invalid),
            };
            let key = self.key(s.serial, n)?;
            if key.slot != i {
                return Err(Invalid);
            }
            s.slots.push(Some(self.body(key, shape, config.timestep)?));
            serials.push(key.serial);
            vacant.push(false);
            meshes.push(mesh);
        }
        let free = self.size()?;
        if free != n - serials.len() {
            return Err(Invalid);
        }
        for _ in 0..free {
            let i = self.size()?;
            if !std::mem::take(vacant.get_mut(i).ok_or(Invalid)?) {
                return Err(Invalid);
            }
            s.free.push(i);
        }
        let mut save = WorldSnapshot {
            config,
            state: s,
            meshes,
        };
        for _ in 0..self.count(cap.contacts, Limit::Contacts)? {
            let m = self.manifold(&save)?;
            if save
                .state
                .manifolds
                .last()
                .is_some_and(|x| (x.pair, x.index) >= (m.pair, m.index))
            {
                return Err(Invalid);
            }
            save.state.manifolds.push(m);
        }
        let s = &mut save.state;
        for _ in 0..self.count(cap.joints, Limit::Joints)? {
            let serial = self.u64()?;
            let pair = self.pair(s)?;
            let a = s.find(pair[0]).ok_or(Invalid)?;
            let b = s.find(pair[1]).ok_or(Invalid)?;
            let distance = self.scalar()?;
            let impulse = self.scalar()?;
            if serial <= a.key.serial.max(b.key.serial)
                || serial > s.serial
                || distance <= 0.
                || !(a.dynamic() || b.dynamic())
            {
                return Err(Invalid);
            }
            serials.push(serial);
            s.joints.push(Joint {
                serial,
                pair,
                distance,
                impulse,
            });
        }
        serials.sort_unstable();
        if serials.windows(2).any(|p| p[0] == p[1]) {
            return Err(Invalid);
        }
        // End events and touching pairs may refer to just-retired bodies.
        for _ in 0..self.count(cap.contacts, Limit::Contacts)? {
            let pair = self.pair(s)?;
            if s.touching.last().is_some_and(|last| *last >= pair) {
                return Err(Invalid);
            }
            s.touching.push(pair);
        }
        for _ in 0..self.count(cap.contacts * EVENTS_PER_CONTACT, Limit::Contacts)? {
            let pair = self.pair(s)?;
            let change = match self.tag()? {
                0 => ContactChange::Ended,
                1 => ContactChange::Began,
                _ => return Err(Invalid),
            };
            s.events.push(ContactEvent { pair, change });
        }
        if !self.0.is_empty() {
            return Err(Invalid);
        }
        Ok(save)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PhysicsCapacity;

    #[test]
    fn incompatible_solver_history_is_not_loaded_with_a_valid_checksum() {
        let mut world = PhysicsWorld::prepare(PhysicsConfig::default()).unwrap();
        let mut buf = vec![0; world.snapshot_size()];
        world.write_snapshot(&mut buf).unwrap();
        let (bytes, trailer) = buf.split_last_chunk_mut::<8>().unwrap();
        let start = FORMAT.len() + 1;
        bytes[start..start + RULES.len()].copy_from_slice(b"sashiko-physics/1");
        let mut digest = Digest::new();
        digest.bytes(bytes);
        *trailer = digest.0.to_le_bytes();
        let prior = world.state_hash();
        assert_eq!(world.restore_bytes(&buf, &[]), Err(Invalid));
        assert_eq!(world.state_hash(), prior);
    }

    #[test]
    fn verify_the_payload_even_with_a_valid_checksum() {
        let config = PhysicsConfig {
            capacity: PhysicsCapacity {
                bodies: 3,
                contacts: 1,
                joints: 1,
                pairs: 1,
            },
            ..Default::default()
        };
        let mut source = PhysicsWorld::prepare(config).unwrap();
        let mut dst = PhysicsWorld::prepare(config).unwrap();
        let create = |w: &mut PhysicsWorld| {
            w.add_box(Pose3::IDENTITY, Vec3::ONE, BodyKind::Fixed)
                .unwrap()
                .0
        };
        let handle = create(&mut dst);
        let prior = dst.state_hash();
        let a = create(&mut source);
        let b = create(&mut source);
        create(&mut source);
        source.remove_body(a).unwrap();
        source.remove_body(b).unwrap();
        let check = |world: &PhysicsWorld, target: &mut PhysicsWorld| {
            let mut buf = vec![0; world.snapshot_size()];
            world.write_snapshot(&mut buf).unwrap();
            assert_eq!(target.restore_bytes(&buf, &[]), Err(Invalid));
            assert_eq!(target.state_hash(), prior);
            assert!(target.pose(handle).is_ok());
        };
        // Simulate a broken producer. The payload has the right length and
        // checksum but recycling this slot twice would overwrite a live body.
        source.state.free[1] = a.key().slot;
        check(&source, &mut dst);
        source.state.free[1] = b.key().slot;
        source.state.slots[2].as_mut().unwrap().velocity = Vec3::Y;
        check(&source, &mut dst);
        source.state.slots[2].as_mut().unwrap().velocity = Vec3::ZERO;
        source.state.origin[0] = f64::NAN;
        check(&source, &mut dst);
    }
}
