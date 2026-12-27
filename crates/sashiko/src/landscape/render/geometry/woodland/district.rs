//! The horizon keeps a cheap, correctly seated crown for every tree.
//! Only the workers reading the corresponding terrain build its detailed
//! placement. A resident trunk follows the same quantised morph as the
//! ground. Neither a failed read nor an upload in progress can expose a
//! floating or duplicated forest.
use super::*;
use crate::terrain::{
    TerrainSnapshot, TileId,
    atlas::{AtlasLayout, SECTOR_METRES},
};

struct Seed {
    site: usize,
    xz: [f32; 2],
    ground: f32,
    radius: f32,
}

#[derive(Default)]
pub(in crate::landscape::render) struct Index(BTreeMap<TileId, Vec<Seed>>);

impl Source {
    pub(in crate::landscape::render) fn districts(&self, layout: AtlasLayout) -> Result<Index> {
        let mut index = Index::default();
        for (i, s) in self.sites.iter().enumerate() {
            let xz = [s.root.x(), s.root.z()];
            let id = layout.sector(xz).ok_or("missing forest district")?;
            index.0.entry(id).or_default().push(Seed {
                site: i,
                xz,
                ground: s.bed,
                radius: s.trunk,
            });
        }
        Ok(index)
    }
}

struct Tree {
    site: usize,
    local: [f32; 2],
    lift: f32,
}

pub(in crate::landscape::render::geometry) struct Page(Box<[Tree]>);

impl Index {
    pub(in crate::landscape::render::geometry) fn prepare(
        &self,
        id: TileId,
        bed: &TerrainSnapshot,
    ) -> Result<Page> {
        let rows = self.0.get(&id).map_or(&[][..], Vec::as_slice);
        let mut trees = Vec::with_capacity(rows.len());
        let [lo, _] = bed.grid().bounds();
        for s in rows {
            let q = bed.query(s.xz).ok_or("partial forest district")?;
            let local = [0, 1].map(|k| ((s.xz[k] - lo[k]) / SECTOR_METRES as f32).clamp(0., 1.));
            // A flared bole on a steep bank needs its downhill half
            // buried as well. Cap the descent at one trunk radius.
            let lift = collar(q.elevation, q.slope_rad, s.radius) - s.ground;
            trees.push(Tree {
                site: s.site,
                local,
                lift,
            });
        }
        Ok(Page(trees.into_boxed_slice()))
    }
}

pub(super) fn collar(y: f32, slope: f32, radius: f32) -> f32 {
    y - radius * slope.sin().clamp(0., 1.)
}

impl Page {
    pub(super) fn seat(&self, weights: [u8; 4], sites: &mut [Site]) -> usize {
        for t in &self.0 {
            let s = &mut sites[t.site];
            (s.lift, s.detail) = t.support(s.parent, weights);
        }
        self.0.len()
    }
}
impl Tree {
    fn support(&self, parent: f32, weights: [u8; 4]) -> (f32, f32) {
        let w = super::super::region::blend(weights, self.local);
        let lift = if w == 1. {
            self.lift
        } else {
            parent + (self.lift - parent) * w
        };
        (lift, w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::TerrainSample;

    #[test]
    fn a_shared_edge_keeps_one_height_on_both_sides_of_a_turn() {
        // Compare adjacent sectors at the same point, with unrelated
        // heights on the two edges that do not meet.
        let tree = |local| Tree {
            site: 1,
            local,
            lift: 2.3,
        };
        for i in 0..=128 {
            let t = i as f32 / 128.;
            let west = tree([1., t]).support(-0.7, [17, 0, 5, 31]);
            let east = tree([0., t]).support(-0.7, [0, 31, 31, 7]);
            let south = tree([t, 0.]).support(-0.7, [0, 31, 0, 11]);
            assert_eq!(west, east);
            assert_eq!(east, south);
            assert!((west.0 - (-0.7 + 3. * t)).abs() < 1e-6);
            assert_eq!(west.1, t);
        }
    }

    #[test]
    fn a_reloaded_district_uses_the_current_tile_and_has_no_drift() {
        let layout = AtlasLayout::new([-2, -2], 4).unwrap();
        let id = [1, 2];
        let grid = layout.window(id, [1; 2]).unwrap();
        let xz = [-48., 56.];
        let index = Index(BTreeMap::from([(
            id,
            vec![Seed {
                site: 12,
                xz,
                ground: 3.,
                radius: 0.21,
            }],
        )]));
        for (generation, y) in [(1, 4.5), (2, -2.), (3, 4.5)] {
            let bed =
                TerrainSnapshot::from_fn(grid, generation, |_| TerrainSample::soil(y)).unwrap();
            assert!(index.prepare([0, 2], &bed).unwrap().0.is_empty());
            let page = index.prepare(id, &bed).unwrap();
            let [t] = page.0.as_ref() else {
                panic!("expected one trunk")
            };
            assert_eq!(t.site, 12);
            assert_eq!(t.local, [0.25, 0.875]);
            assert_eq!(t.support(2., [0; 4]), (2., 0.));
            assert_eq!(t.support(2., [31; 4]), (y - 3., 1.));
            assert_eq!(t.support(2., [0; 4]), (2., 0.));
        }
    }
    #[test]
    fn even_on_steep_banks_the_collar_stays_within_the_trunk() {
        assert_eq!(collar(4., 0., 0.5), 4.);
        assert!(collar(4., 0.5, 0.5) < 3.8);
        assert_eq!(collar(4., 1.56, 0.), 4.);
        assert!(collar(4., 1.56, 0.5) >= 3.5);
    }
}
