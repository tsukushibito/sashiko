use super::{Target, program::*};
use crate::backend::{
    Bodies, BodyKey, Hit, IndependentBox, Limit, PhysicsError, PhysicsWorld, RayQuery, Shape, Vec3,
    geometry::{Frame, finite},
    reserved,
};

pub(super) struct Transfer {
    pub input: Vec<u8>,
    pub output: Vec<u8>,
    pub scene: Vec<u8>,
    order: Vec<(BodyKey, usize)>,
    hits: Vec<Option<Hit>>,
}

fn bytes(n: usize) -> Result<Vec<u8>, PhysicsError> {
    let mut v = reserved(n)?;
    v.resize(n, 0);
    Ok(v)
}

fn write3(dest: &mut [u8], v: Vec3, w: u32) {
    let [x, y, z] = v.to_array().map(f32::to_bits);
    for (word, component) in dest.as_chunks_mut::<4>().0.iter_mut().zip([x, y, z, w]) {
        word.copy_from_slice(&component.to_le_bytes());
    }
}

fn unpack(row: &[u8; OUTPUT_BYTES]) -> [u32; 8] {
    std::array::from_fn(|i| u32::from_le_bytes(row[i * 4..i * 4 + 4].try_into().unwrap()))
}

impl Transfer {
    pub fn new(padded: usize, rays: bool) -> Result<Self, PhysicsError> {
        Ok(Self {
            input: bytes(padded * BOX_BYTES)?,
            output: bytes(padded * OUTPUT_BYTES)?,
            scene: bytes(if rays { SCENE_BYTES } else { 0 })?,
            order: reserved(if rays { SCENE_MAX } else { 0 })?,
            hits: reserved(if rays { padded } else { 0 })?,
        })
    }

    pub fn boxes(&mut self, boxes: &[IndependentBox]) {
        for (row, b) in self
            .input
            .as_chunks_mut::<BOX_BYTES>()
            .0
            .iter_mut()
            .zip(boxes)
        {
            for (part, (v, w)) in row.as_chunks_mut::<16>().0.iter_mut().zip([
                (b.position, b.gravity),
                (b.velocity, b.bounce),
                (b.lower, b.drag),
                (b.upper, 0),
            ]) {
                for (word, x) in part
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip([v[0], v[1], v[2], w])
                {
                    word.copy_from_slice(&x.to_le_bytes());
                }
            }
        }
    }

    pub fn rays(&mut self, world: &PhysicsWorld, queries: &[RayQuery]) -> Result<(), PhysicsError> {
        self.order.clear();
        for b in world.state.slots.iter().flatten() {
            let count = world.meshes[b.key.slot]
                .as_ref()
                .map_or(1, |m| m.triangles.len());
            if count > SCENE_MAX - self.order.len() {
                return Err(PhysicsError::Capacity(Limit::Primitives));
            }
            self.order.extend((0..count).map(|index| (b.key, index)));
        }
        // Keep the earliest (serial, triangle) on equal distances, regardless
        // of slot reuse. The GPU never dereferences a CPU handle or pointer.
        self.order.sort_unstable();
        self.scene[..4].copy_from_slice(&(self.order.len() as u32).to_le_bytes());
        for (row, &(key, index)) in self.scene[16..]
            .as_chunks_mut::<80>()
            .0
            .iter_mut()
            .zip(&self.order)
        {
            let b = world.state.slots[key.slot].as_ref().unwrap();
            let f = Frame::new(b.pose);
            match b.shape {
                Shape::Box(half) => {
                    write3(row, f.center, if b.dynamic() { 2 } else { 1 });
                    write3(&mut row[16..], half, 0);
                    for (axis, dir) in row[32..].as_chunks_mut::<16>().0.iter_mut().zip(f.axes) {
                        write3(axis, dir, 0);
                    }
                }
                Shape::Mesh(_) => {
                    let tri =
                        world.meshes[key.slot].as_ref().unwrap().triangles[index].transformed(f);
                    for (dest, p) in row.as_chunks_mut::<16>().0.iter_mut().zip(tri.0) {
                        write3(dest, p, 5);
                    }
                }
            }
        }
        for (row, q) in self
            .input
            .as_chunks_mut::<RAY_BYTES>()
            .0
            .iter_mut()
            .zip(queries)
        {
            let filter = if !finite(q.origin) || !finite(q.delta) || !finite(q.origin + q.delta) {
                0
            } else {
                match q.bodies {
                    Bodies::All => 3,
                    Bodies::Fixed => 1,
                    Bodies::Dynamic => 2,
                }
            };
            write3(row, q.origin, filter);
            write3(&mut row[16..], q.delta, 0);
        }
        Ok(())
    }

    pub fn publish(&mut self, target: &mut Target<'_>) -> Result<(), PhysicsError> {
        let rows = self.output.as_chunks::<OUTPUT_BYTES>().0.iter().map(unpack);
        match target {
            Target::Boxes(boxes) => {
                for (b, row) in boxes.iter_mut().zip(rows) {
                    b.position = [0, 1, 2].map(|i| row[i] as i32);
                    b.velocity = [4, 5, 6].map(|i| row[i] as i32);
                    b.faces = row[3];
                }
            }
            Target::Rays {
                world,
                queries,
                out,
            } => {
                self.hits.clear();
                for (q, row) in queries.iter().zip(rows) {
                    let hit = if row[4] == u32::MAX {
                        None
                    } else {
                        let &(key, _) = self
                            .order
                            .get(row[4] as usize)
                            .ok_or(PhysicsError::NumericalFailure)?;
                        let normal = Vec3::from([0, 1, 2].map(|i| f32::from_bits(row[i])));
                        let fraction = f32::from_bits(row[3]);
                        if !finite(normal) || !(0. ..=1.).contains(&fraction) {
                            return Err(PhysicsError::NumericalFailure);
                        }
                        let collider = world
                            .body_id(key)
                            .ok_or(PhysicsError::WrongWorld)?
                            .collider();
                        Some(Hit {
                            collider,
                            fraction,
                            normal,
                            point: q.origin + q.delta * fraction,
                        })
                    };
                    self.hits.push(hit);
                }
                out[..self.hits.len()].copy_from_slice(&self.hits);
            }
        }
        Ok(())
    }
}
