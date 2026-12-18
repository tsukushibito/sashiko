//! One opaque, two-sided caster per tree, independent of camera LOD.
use super::{Geometry, TreeAsset, reduction, sides, sweep_level};
use crate::{Error, Mesh, tree::TreeSkeleton};

pub use sashiko_vegetation::tree::SHADOW_TRIANGLES;
const FAR: usize = 2;

/// Cook the visible tree and a sun caster from the same shoot clusters.
/// Coverage is the fraction of texels passing the alpha test in each of
/// the 2x2 foliage atlas cells, in row-major order.
pub fn build_asset_with_shadow(
    tree: &TreeSkeleton,
    coverage: [f32; 4],
) -> Result<(TreeAsset, Mesh), Error> {
    if !coverage.iter().all(|c| (0.0..=1.).contains(c)) {
        return Err(Error::Invalid("shadow coverage"));
    }
    let geometry = Geometry::prepare(tree)?;
    let sprays = &geometry.lods[FAR].sprays;
    let mut shadow = wood(tree, geometry.height, sprays.len())?;
    let count = sprays
        .len()
        .min(SHADOW_TRIANGLES - shadow.indices.len() / 3);
    // Thin evenly in the spatial order of the far clusters. Keep the
    // projected area of the surviving sprays close to the original total.
    for i in 0..count {
        let index = (2 * i + 1) * sprays.len() / (2 * count);
        sprays[index].shadow(&mut shadow, coverage, sprays.len() as f32 / count as f32)?;
    }
    Ok((geometry.asset(&tree.species)?, shadow))
}

fn wood(tree: &TreeSkeleton, height: f32, sprays: usize) -> Result<Mesh, Error> {
    let mut keep = vec![false; tree.segments.len()];
    let mut trunk = Vec::new();
    let mut branches = Vec::new();
    let mut tips: Vec<_> = (0..tree.segments.len()).collect();
    for (i, s) in tree.segments.iter().enumerate().rev() {
        if s.order == 0 {
            trunk.push(i);
        } else if s.order == 1
            && let Some(p) = s.parent
        {
            if tree.segments[p].order == 0 {
                branches.push(i);
            } else {
                tips[p] = tips[i];
            }
        }
    }
    // Retain both ends, the root flare and a small number of taper rings.
    let rings = trunk.len().min(9);
    for i in 0..rings {
        keep[trunk[i * (trunk.len() - 1) / (rings - 1).max(1)]] = true;
    }
    let trunk_cost = reduction::branch_cost(FAR, 0) + 2 * sides(FAR, 0) as usize * (rings - 1);
    let branch_cost = reduction::branch_cost(FAR, 1) + 2 * sides(FAR, 1) as usize;
    let budget = (SHADOW_TRIANGLES - trunk_cost)
        .saturating_sub(sprays)
        .max(4 * branch_cost);
    // Collapse primary branches to their first section and their end.
    // Reserve the most silhouette area first, independent of growth order.
    let weight = |i: usize| {
        let s = &tree.segments[i];
        s.radius * (tree.segments[tips[i]].tip - tree.start(s)).length()
    };
    branches.sort_unstable_by(|&a, &b| weight(b).total_cmp(&weight(a)).then(a.cmp(&b)));
    for i in branches.into_iter().take(budget / branch_cost) {
        keep[i] = true;
        keep[tips[i]] = true;
    }
    let plan = reduction::simplify(tree, &keep, Vec::new());
    let (wood, _) = sweep_level(tree, plan, FAR, height)?;
    Ok(wood)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::{Design, build_asset, grow};

    #[test]
    fn alpha_coverage_controls_only_the_shadow_sprays() {
        let tree = grow(&Design::preset("sugi").unwrap()).unwrap();
        let (asset, caster) = build_asset_with_shadow(&tree, [0.33; 4]).unwrap();
        let (_, wood) = build_asset_with_shadow(&tree, [0.; 4]).unwrap();
        assert_eq!(asset, build_asset(&tree).unwrap());
        assert!(caster.indices.starts_with(&wood.indices));
        assert!(wood.indices.len() < caster.indices.len());
        assert!(caster.indices.len() <= 3 * SHADOW_TRIANGLES);
        assert!(caster.vertices.iter().any(|v| v.position.y() <= 0.));
        assert!(
            caster
                .vertices
                .iter()
                .any(|v| v.position.y() > asset.height * 0.9)
        );
        assert!(build_asset_with_shadow(&tree, [f32::NAN; 4]).is_err());
    }
}
