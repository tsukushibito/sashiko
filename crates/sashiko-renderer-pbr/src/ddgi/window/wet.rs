//! Linear reflectance data for regional-trace. One bounded upload per Graph,
//! independent of the mask's visibility in the main view.
use super::*;
use crate::core::{
    capacity::Preparation,
    graph::{BufferHandle, Graph, GraphError},
};
use std::ops::Range;

const NAME: &str = "DDGI wet surfaces";
const HEADER: usize = 12;
const GROUP: usize = 3;

/// Triangle ranges address the same static array passed to WindowProbes.
/// Ground uses R = soil film and G = water coverage. Other ranges receive
/// one linear multiplier each, in order. All ranges must be disjoint.
pub struct WetLayout<'a> {
    pub extent: [u32; 2],
    pub center_xz: [f32; 2],
    pub size_xz: [f32; 2],
    pub ground: Range<u32>,
    pub saturated_to_dry: f32,
    pub water_to_saturated: f32,
    pub groups: &'a [Range<u32>],
}

pub(super) struct SurfaceMap {
    data: Box<[[u8; 4]]>,
    start: usize,
    pub revision: u32,
}

impl SurfaceMap {
    pub fn new(layout: WetLayout<'_>, triangles: usize) -> Result<Self> {
        let [w, h] = layout.extent;
        let [x, z] = layout.center_xz;
        let [sx, sz] = layout.size_xz;
        let ground = layout.ground;
        let valid = |r: &Range<u32>| !r.is_empty() && r.end as usize <= triangles;
        if ![w, h].into_iter().all(|v| (1..=4096).contains(&v))
            || ![x, z].into_iter().all(f32::is_finite)
            || ![sx, sz].into_iter().all(|v| (0.01..=4096.).contains(&v))
            || ![layout.saturated_to_dry, layout.water_to_saturated]
                .into_iter()
                .all(|v| (0.0..=1.).contains(&v))
            || !valid(&ground)
            || layout.groups.len() > 64
            || layout.groups.iter().enumerate().any(|(i, r)| {
                !valid(r)
                    || layout.groups[..i]
                        .iter()
                        .chain([&ground])
                        .any(|p| p.start < r.end && r.start < p.end)
            })
        {
            return Err("invalid DDGI wet surface layout".into());
        }
        let start = HEADER + GROUP * layout.groups.len();
        let mut data = vec![[0; 4]; start + (w * h) as usize].into_boxed_slice();
        // std430 header, followed by tightly packed triplets, then RGBA8.
        data[..4].copy_from_slice(&[w, h, ground.start, ground.end].map(u32::to_le_bytes));
        data[4..10].copy_from_slice(
            &[
                x,
                z,
                1. / sx,
                -1. / sz,
                layout.saturated_to_dry,
                layout.water_to_saturated,
            ]
            .map(f32::to_le_bytes),
        );
        data[10] = (layout.groups.len() as u32).to_le_bytes();
        for (dst, span) in data[HEADER..start]
            .as_chunks_mut::<GROUP>()
            .0
            .iter_mut()
            .zip(layout.groups)
        {
            dst[0] = span.start.to_le_bytes();
            dst[1] = span.end.to_le_bytes();
            dst[2] = 1f32.to_le_bytes();
        }
        Ok(Self {
            data,
            start,
            revision: 0,
        })
    }

    pub fn set(&mut self, enabled: bool, mask: &[[u8; 4]], factors: &[f32]) -> Result<()> {
        let (header, pixels) = self.data.split_at_mut(self.start);
        if pixels.len() != mask.len()
            || factors.len() != (self.start - HEADER) / GROUP
            || !factors.iter().all(|v| (0.0..=1.).contains(v))
        {
            return Err("invalid DDGI wet surface update".into());
        }
        let flag = u32::from(enabled).to_le_bytes();
        let mut changed = header[11] != flag;
        header[11] = flag;
        if enabled {
            for (r, scale) in header[HEADER..]
                .as_chunks_mut::<GROUP>()
                .0
                .iter_mut()
                .zip(factors)
            {
                changed |= r[2] != scale.to_le_bytes();
                r[2] = scale.to_le_bytes();
            }
            if pixels != mask {
                pixels.copy_from_slice(mask);
                changed = true;
            }
        }
        if changed {
            self.revision = self.revision.wrapping_add(1);
        }
        Ok(())
    }

    pub fn size(&self) -> u64 {
        self.data.as_flattened().len() as u64
    }
    pub fn reserve(&self, p: &mut Preparation) -> std::result::Result<(), GraphError> {
        p.reserve_buffer(BufferDesc { size: self.size() }, 1)?;
        p.add_graph_requirements(GraphRequirements {
            resources: 1,
            passes: 1,
            accesses: 1,
            name_bytes: 2 * NAME.len(),
            upload_bytes: self.size() as usize,
            ..Default::default()
        })
    }
    pub fn upload(&self, g: &mut Graph) -> std::result::Result<BufferHandle, GraphError> {
        let b = g.buffer(NAME, BufferDesc { size: self.size() })?;
        g.upload_buffer(NAME, b, 0, self.data.as_flattened())?;
        Ok(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(groups: &[Range<u32>]) -> WetLayout<'_> {
        WetLayout {
            extent: [2, 1],
            center_xz: [-1., 3.],
            size_xz: [2., 4.],
            ground: 2..4,
            saturated_to_dry: 0.5,
            water_to_saturated: 0.25,
            groups,
        }
    }

    #[test]
    fn rejects_invalid_layouts_before_allocating() {
        let invalid = [
            WetLayout {
                extent: [0, 1],
                ..sample(&[])
            },
            WetLayout {
                extent: [2, 4097],
                ..sample(&[])
            },
            WetLayout {
                size_xz: [1., f32::NAN],
                ..sample(&[])
            },
            WetLayout {
                center_xz: [1., f32::INFINITY],
                ..sample(&[])
            },
            WetLayout {
                water_to_saturated: 1.01,
                ..sample(&[])
            },
            WetLayout {
                saturated_to_dry: -0.5,
                ..sample(&[])
            },
            WetLayout {
                ground: 3..3,
                ..sample(&[])
            },
            sample(&[0..2, 3..5]),
            sample(&[0..2, 1..2]),
            sample(&[1..1, 4..5]),
            sample(&[0..1, 4..6]),
        ];
        for layout in invalid {
            assert!(SurfaceMap::new(layout, 5).is_err());
        }
    }

    #[test]
    fn shader_words_and_revision_follow_valid_changes_only() -> Result<()> {
        let mut map = SurfaceMap::new(sample(&[4..5, 0..2]), 5)?;
        let mask = [[41, 12, 0, 0], [255, 238, 1, 1]];
        let scales = [1., 0.625];
        assert_eq!(map.size(), 80);
        assert_eq!(map.revision, 0);
        map.set(true, &mask, &scales)?;
        let u = |i| u32::from_le_bytes(map.data[i]);
        let f = |i| f32::from_bits(u(i));
        assert_eq!([0, 1, 2, 3].map(u), [2, 1, 2, 4]);
        assert_eq!([4, 5, 6, 7, 8, 9].map(f), [-1., 3., 0.5, -0.25, 0.5, 0.25]);
        assert_eq!([10, 11, 12, 13, 15, 16].map(u), [2, 1, 4, 5, 0, 2]);
        assert_eq!([14, 17].map(f), scales);
        assert_eq!(&map.data[18..], &mask);
        let snapshot = map.data.clone();
        assert!(map.set(false, &mask[..1], &scales).is_err());
        assert!(map.set(false, &mask, &scales[..1]).is_err());
        assert!(map.set(true, &mask, &[0., f32::NAN]).is_err());
        assert_eq!(snapshot, map.data);
        map.set(true, &mask, &scales)?;
        assert_eq!(map.revision, 1);
        map.set(true, &mask, &[1.; 2])?;
        assert_eq!(map.revision, 2);
        map.set(true, &[[0; 4]; 2], &[1.; 2])?;
        assert_eq!(map.revision, 3);
        map.set(false, &mask, &scales)?;
        map.set(false, &mask, &scales)?;
        assert_eq!(map.revision, 4);
        assert_eq!(map.data[11], [0; 4]);
        map.set(true, &mask, &scales)?;
        assert_eq!(map.revision, 5);
        assert_eq!(map.data, snapshot);
        Ok(())
    }
}
