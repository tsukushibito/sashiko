//! Persistent CPU data only. No graph handles or references cross a frame.
use crate::{
    WatercolorMaterials,
    frame::{self, ViewData},
};
use sashiko_renderer::{
    core::graph::{GraphError, RasterConstants},
    instance::{Geometry, MaterialSlot},
    mesh::MeshHandle,
    pipeline::MaterialBindings,
    view::Matrix4,
};

type Key = (MeshHandle, MaterialSlot, bool, bool);
#[derive(Clone)]
struct Record {
    revision: u64,
    tint: [u32; 4],
    words: [u32; 48],
    destination: usize,
}

pub(crate) struct Cache {
    keys: Vec<Key>,
    pub order: Vec<usize>,
    fresh: Vec<usize>,
    merged: Vec<usize>,
    records: Vec<Record>,
    shadow: Option<Matrix4>,
}
fn slots<T>(n: usize) -> sashiko_renderer::PipelineResult<Vec<T>> {
    let mut v = Vec::new();
    v.try_reserve_exact(n)?;
    Ok(v)
}
impl Cache {
    pub fn new(n: usize) -> sashiko_renderer::PipelineResult<Self> {
        Ok(Self {
            keys: slots(n)?,
            order: slots(n)?,
            fresh: slots(n)?,
            merged: slots(n)?,
            records: slots(n)?,
            shadow: None,
        })
    }
    fn arrange(&mut self, n: usize, group: bool, key: impl Fn(usize) -> Key) {
        if !group {
            self.order.truncate(n);
            self.order.extend(self.order.len()..n);
            return;
        }
        self.fresh.clear();
        self.order.retain(|&i| {
            if i >= n {
                return false;
            }
            let k = key(i);
            if self.keys[i] == k {
                return true;
            }
            self.keys[i] = k;
            self.fresh.push(i);
            false
        });
        self.keys.truncate(n);
        for i in self.keys.len()..n {
            self.keys.push(key(i));
            self.fresh.push(i);
        }
        if self.fresh.is_empty() {
            return;
        }
        // Stable ties are source indices. Merge only the entries whose
        // batch key changed into the already sorted survivors.
        let by = |i: usize| (self.keys[i], i);
        self.fresh.sort_unstable_by_key(|&i| by(i));
        self.merged.clear();
        let mut old = self.order.iter().copied().peekable();
        for &i in &self.fresh {
            while old.peek().is_some_and(|&j| by(j) < by(i)) {
                self.merged.push(old.next().unwrap());
            }
            self.merged.push(i);
        }
        self.merged.extend(old);
        std::mem::swap(&mut self.order, &mut self.merged);
    }
    pub fn paint(&self, at: usize) -> Result<RasterConstants, GraphError> {
        RasterConstants::new(&self.records[self.order[at]].words[..32])
    }
    // Overlay controls.x in page order, including cache hits. Dilution
    // still comes from the original draw constants returned by paint().
    pub fn dither<E>(
        &self,
        objects: &[sashiko_renderer::instance::Instance<E>],
        select: fn(&sashiko_renderer::instance::Instance<E>) -> f32,
        bytes: &mut [u8],
    ) -> bool {
        let mut active = false;
        for (&index, record) in self.order.iter().zip(bytes.as_chunks_mut::<192>().0) {
            let obj = &objects[index];
            let keep = select(obj);
            let keep = if keep.is_nan() {
                1.
            } else {
                keep.clamp(0., 1.)
            };
            active |= obj.camera_visible && keep < 1.;
            record[112..116].copy_from_slice(&keep.to_le_bytes());
        }
        active
    }

    pub fn refresh<E>(
        &mut self,
        scene: &Geometry<'_, E, WatercolorMaterials>,
        data: &ViewData,
        group: bool,
        tag: bool,
        bytes: &mut [u8],
    ) -> Result<(), GraphError> {
        let objects = scene.objects;
        self.arrange(objects.len(), group, |i| {
            let obj = &objects[i];
            (obj.mesh, obj.material, obj.camera_visible, obj.casts_shadow)
        });
        self.records.truncate(objects.len());
        self.records.resize(
            objects.len(),
            Record {
                revision: 0,
                tint: [0; 4],
                words: [0; 48],
                destination: usize::MAX,
            },
        );
        // A rejected view must not leave an old shadow matrix associated
        // with partly updated constants.
        let relight = self.shadow.take() != Some(data.shadow);
        let mut material = None;
        for (pos, &index) in self.order.iter().enumerate() {
            let obj = &objects[index];
            let r = &mut self.records[index];
            let revision = match material {
                Some((slot, rev)) if slot == obj.material => rev,
                _ => {
                    let rev = scene.materials.revision(obj.material)?;
                    material = Some((obj.material, rev));
                    rev
                }
            };
            let moved = r.destination == usize::MAX
                || r.words[..12] != *obj.transform.model_key().as_flattened();
            let tint = obj.tint.map(f32::to_bits);
            let paint = moved || revision != r.revision || tint != r.tint;
            if !paint && !relight && pos == r.destination {
                continue;
            }
            if paint {
                let value = frame::paint(obj, scene.materials.get(obj.material)?)?;
                r.words[..32].copy_from_slice(value.words());
                r.tint = tint;
                r.revision = revision;
            }
            if moved || relight {
                r.words[32..].copy_from_slice(data.shadow(obj)?.words());
            }
            let dst = &mut bytes[pos * 192..][..192];
            for (out, v) in dst.as_chunks_mut::<4>().0.iter_mut().zip(r.words) {
                *out = v.to_le_bytes();
            }
            if tag && matches!(obj.tint[3], -3. | -4. | -5. | -6. | -7. | -8.) {
                dst[108..112].copy_from_slice(&(obj.tint[3] - 1.).to_le_bytes());
            } else if obj.tint[3] == -2. {
                dst[108..112].copy_from_slice(&(-3_f32).to_le_bytes());
            } else if obj.tint[3] < 0. {
                // A background or luminous stroke uses the authored wash.
                dst[108..112].copy_from_slice(&(-2_f32).to_le_bytes());
            } else if tag && obj.tint[3] > 0. {
                dst[108..112].copy_from_slice(&(-1_f32).to_le_bytes());
            }
            r.destination = pos;
        }
        self.shadow = Some(data.shadow);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_renderer::{
        geometry::SurfaceVertex,
        instance::Instance,
        mesh::MeshData,
        mesh::{MeshCapacity, Meshes},
        view::IDENTITY,
    };
    #[test]
    fn reuse_tracks_moves_visibility_removals_and_rebinding() -> sashiko_renderer::PipelineResult<()>
    {
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 1,
            retired_mesh_versions: 0,
        })?;
        let vertices = [[0., 0., 0.], [1., 0., 0.], [0., 0., 1.]]
            .map(|p| SurfaceVertex::new(p, [0., 1., 0.], [1., 0., 0., 1.], [0.; 2]).unwrap());
        let mesh = meshes.create(MeshData::surface(&vertices, &[0, 2, 1])?)?;
        let mut materials = WatercolorMaterials::default();
        let slot = materials.insert(crate::WatercolorMaterial::new([1.; 3]));
        let mut objs = [Instance::<f32>::new(mesh, slot); 4];
        let mut view = ViewData {
            bytes: [0; frame::VIEW_BYTES],
            shadow: IDENTITY,
        };
        let mut cache = Cache::new(4)?;
        let mut bytes = [0; 4 * 192];
        for (obj, keep) in objs.iter_mut().zip([1., 0.25, -1., f32::NAN]) {
            obj.surface = keep;
        }
        for i in 0..7 {
            if i == 2 {
                objs[2].camera_visible = false;
            }
            if i == 3 {
                objs[0].tint[0] = 0.4;
                objs[1].transform = objs[1].transform.with_translation([1., 0., 0.])?;
            }
            if i == 4 {
                materials.bind(slot, crate::WatercolorMaterial::new([0.25; 3]));
            }
            if i == 5 {
                view.shadow[3][1] = 2.;
            }
            let n = if i == 5 { 2 } else { 4 };
            let scene = Geometry::new(&meshes, &materials, &objs[..n]);
            cache.refresh(&scene, &view, true, false, &mut bytes)?;
            if i >= 2 && n == 4 {
                assert_eq!(cache.order, [2, 0, 1, 3]);
            }
            // Original pages are untouched unless the pipeline opts in.
            let mut upload = bytes;
            assert!(cache.dither(scene.objects, |obj| obj.surface, &mut upload));
            for (at, &id) in cache.order.iter().enumerate() {
                let keep: f32 = [1., 0.25, 0., 1.][id];
                assert_eq!(upload[192 * at + 112..192 * at + 116], keep.to_le_bytes());
                let obj = &objs[id];
                let expected = frame::paint(obj, materials.get(slot)?)?;
                assert_eq!(cache.paint(at)?.words(), expected.words());
                let cast = view.shadow(obj)?;
                for (j, w) in expected.words().iter().chain(cast.words()).enumerate() {
                    let from = 192 * at + j * 4;
                    assert_eq!(bytes[from..from + 4], w.to_le_bytes());
                }
            }
            assert!(!cache.dither(scene.objects, |_| 2., &mut upload));
            assert!(
                upload
                    .as_chunks::<192>()
                    .0
                    .iter()
                    .take(n)
                    .all(|r| r[112..116] == 1_f32.to_le_bytes())
            );
        }
        Ok(())
    }
}
