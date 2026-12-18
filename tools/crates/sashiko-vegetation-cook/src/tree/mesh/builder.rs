//! Incremental, single-document tree editing. Keep exactly one prepared tree.
use super::{Geometry, TreeAsset};
use crate::{
    Error,
    tree::{Design, GrowthEnvironment, TreeSkeleton, grow_with_cancel},
};

#[derive(Default)]
pub struct TreeBuilder {
    cached: Option<Prepared>,
}

struct Prepared {
    environment: GrowthEnvironment,
    tree: TreeSkeleton,
    geometry: Geometry,
    asset: TreeAsset,
}

enum Reuse {
    Axes,
    Geometry,
}

impl Prepared {
    /// Opt out only the fields known to be downstream. A new biological
    /// control therefore invalidates growth without a second list of fields.
    fn reuse(&self, design: &Design) -> Option<Reuse> {
        if self.environment != design.environment || self.tree.config != design.growth {
            return None;
        }
        let mut previous = self.tree.species.clone();
        let next = &design.species;
        previous.name.clone_from(&next.name);
        previous.material.clone_from(&next.material);
        previous.leaf_normals = next.leaf_normals;
        if &previous == next {
            return Some(Reuse::Geometry);
        }
        previous.leaf_density = next.leaf_density;
        previous.leaf_span_m = next.leaf_span_m;
        previous.bark_tile_m = next.bark_tile_m;
        (&previous == next).then_some(Reuse::Axes)
    }
}

impl TreeBuilder {
    /// The returned snapshot remains independent of later edits. Growth is
    /// reused for appearance edits, wood and spray placement for lighting edits.
    pub fn build(
        &mut self,
        design: &Design,
        cancelled: impl Fn() -> bool,
    ) -> Result<(TreeSkeleton, TreeAsset), Error> {
        if cancelled() {
            return Err(Error::Cancelled);
        }
        let tree = if let Some(cache) = &mut self.cached
            && let Some(reuse) = cache.reuse(design)
        {
            design.validate()?;
            let tree = TreeSkeleton {
                species: design.species.clone(),
                segments: cache.tree.segments.clone(),
                config: design.growth,
            };
            if matches!(reuse, Reuse::Geometry) {
                if cache.tree.species.leaf_normals == tree.species.leaf_normals {
                    cache.asset.material.clone_from(&tree.species.material);
                } else {
                    cache.asset = cache.geometry.asset(&tree.species)?;
                }
                cache.tree = tree.clone();
                return Ok((tree, cache.asset.clone()));
            }
            tree
        } else {
            grow_with_cancel(design, &cancelled)?
        };
        if cancelled() {
            return Err(Error::Cancelled);
        }
        let geometry = Geometry::prepare(&tree)?;
        if cancelled() {
            return Err(Error::Cancelled);
        }
        let asset = geometry.asset(&tree.species)?;
        self.cached = Some(Prepared {
            environment: design.environment.clone(),
            tree: tree.clone(),
            geometry,
            asset: asset.clone(),
        });
        Ok((tree, asset))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::{Habitat, LeafNormals, build_asset, grow};
    use std::sync::Arc;

    #[test]
    fn incremental_edits_match_a_clean_build_and_retain_old_snapshots() {
        let mut d = Design::preset("keyaki").unwrap();
        let mut builder = TreeBuilder::default();
        let mut previous = builder.build(&d, || false).unwrap();
        let mut edit = |d: &Design, same_growth, same_wood| {
            let next = builder.build(d, || false).unwrap();
            assert_eq!(
                Arc::ptr_eq(&previous.0.segments, &next.0.segments),
                same_growth
            );
            for (a, b) in previous.1.lods.iter().zip(&next.1.lods) {
                assert_eq!(Arc::ptr_eq(&a.wood, &b.wood), same_wood);
                assert_eq!(
                    Arc::ptr_eq(&a.foliage, &b.foliage),
                    same_wood && previous.0.species.leaf_normals == d.species.leaf_normals
                );
            }
            let fresh = grow(d).unwrap();
            assert_eq!(next.0, fresh);
            assert_eq!(next.1, build_asset(&fresh).unwrap());
            previous = next;
        };
        for mode in LeafNormals::ALL {
            d.species.leaf_normals = mode;
            edit(&d, true, true);
        }
        d.species.material = "other".into();
        edit(&d, true, true);
        d.species.leaf_density *= 0.75;
        edit(&d, true, false);
        d.species.bark_tile_m *= 1.1;
        edit(&d, true, false);
        d.species.leaf_span_m *= 0.8;
        edit(&d, true, false);
        d.environment.habitat = Habitat::Forest;
        edit(&d, false, false);
        d.species.angle_deg += 1.;
        edit(&d, false, false);
        d.growth.seed += 1;
        edit(&d, false, false);
        d.species.material = "../invalid".into();
        assert!(builder.build(&d, || false).is_err());
        assert_eq!(builder.build(&d, || true), Err(Error::Cancelled));
    }
}
