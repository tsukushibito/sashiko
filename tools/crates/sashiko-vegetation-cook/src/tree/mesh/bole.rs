//! Features on the exposed portion of a mature cedar. Use only retained
//! rings, so a branch remnant always meets the trunk even on a coarse LOD.
use super::Sweep;
use crate::{
    Error, Mesh, Vec3,
    tree::{Segment, StemForm, TreeSkeleton},
    unit,
};
use std::f32::consts::TAU;

pub(super) fn flare(form: StemForm, height: f32, angle: f32) -> f32 {
    if form != StemForm::Sugi || !(0.0..1.2).contains(&height) {
        return 0.;
    }
    let t = 1. - height / 1.2;
    t * t * (0.32 + 0.11 * (5. * angle).sin())
}

pub(super) fn stubs(tree: &TreeSkeleton, s: &Segment, lod: usize) -> usize {
    if lod == 2
        || tree.species.stem_form != StemForm::Sugi
        || s.order > 0
        || s.year >= tree.species.first_branch
        || s.tip.y() < 1.55
    {
        return 0;
    }
    // Sparse broken whorls below the green crown, not living shoots.
    (unit(s.id, 800) * 3.5) as usize
}

impl Sweep<'_> {
    pub(super) fn remnants(&self, wood: &mut Mesh, parent: usize) -> Result<(), Error> {
        let s = &self.tree.segments[parent];
        for i in 0..stubs(self.tree, s, self.lod) {
            let noise = |channel| unit(s.id, 810 + 4 * i as u64 + channel);
            let angle = TAU * unit(s.id, 801) + i as f32 * 2.4 + noise(0) * 0.7;
            let axis = Vec3::new(angle.cos(), 0.85 * noise(1) - 0.38, angle.sin());
            // Reuse the capped branch sweep for a blunt break. Most
            // remnants are short knots, a few reach past the bark.
            let stub = Segment {
                parent: Some(parent),
                tip: s.tip + axis * (s.radius + 0.04 + 0.19 * noise(3).powi(2)),
                radius: (s.radius * 0.26).min(0.018 + 0.019 * noise(2)),
                order: 1,
                ..*s
            };
            self.append(wood, &stub, None, None)?;
        }
        Ok(())
    }
}
