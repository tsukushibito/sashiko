//! Build a playable tree from the fitted master. Each reduction operates on
//! complete organs, before any mesh is split into renderer-sized chunks.
use super::*;
use std::ops::Range;
mod chart;
pub mod contact;
mod crown;
pub use chart::{Chart, RootChart, RootSample};
mod relief;
mod shadow;
mod shafts;
pub use crown::Atlas;
pub use sashiko_vegetation::model::relief::{Bark, Shadow, Skin, TreeDetail};

struct Shaft {
    parent: Option<usize>,
    part: usize,
    first: usize,
    sides: usize,
    rings: usize,
    cap: bool,
}

struct Group {
    parent: Option<usize>,
    origin: Vec3,
    start: usize,
}

#[derive(Default)]
pub struct Topology {
    pub(super) chart: Option<Chart>,
    pub(super) parent: Option<usize>,
    shafts: Vec<Shaft>,
    plates: Vec<(usize, Range<usize>)>,
    boughs: Vec<Group>,
    fans: Vec<Group>,
    sprays: Vec<Group>,
    tips: Vec<(usize, Placement)>,
    tip_stems: Vec<usize>,
}

impl Topology {
    pub(super) fn shaft(&mut self, part: usize, first: u32, sides: usize, rings: usize, cap: bool) {
        self.shafts.push(Shaft {
            parent: self.parent,
            part,
            first: first as usize,
            sides,
            rings,
            cap,
        });
    }
    /// The growth recursion visits the supporting shaft before its children.
    /// Remember that exact parent even when two boughs touch in space.
    pub(super) fn descend(&mut self) -> Option<usize> {
        self.parent.replace(self.shafts.len() - 1)
    }
    pub(super) fn plate(&mut self, part: usize, indices: Range<usize>) {
        self.plates.push((part, indices));
    }
    pub(super) fn branch(&mut self, origin: Vec3, order: usize) {
        let g = Group {
            parent: self.parent,
            origin,
            start: self.tips.len(),
        };
        match order {
            1 => self.boughs.push(g),
            2 => self.fans.push(g),
            _ => (),
        }
    }
    pub(super) fn spray(&mut self, origin: Vec3) {
        self.sprays.push(Group {
            parent: self.parent,
            origin,
            start: self.tips.len(),
        });
    }
    pub(super) fn tip(&mut self, variant: usize, placement: Placement) {
        self.tip_stems.push(self.shafts.len() - 1);
        self.tips.push((variant, placement));
    }
    pub(super) fn compact(&mut self, shoots: &mut Vec<Shoot>) {
        let mut ids = [0; VARIANTS + CONE_VARIANTS];
        let mut count = 0;
        for (id, s) in shoots.iter().enumerate() {
            ids[id] = count;
            count += usize::from(!s.placements.is_empty());
        }
        shoots.retain(|s| !s.placements.is_empty());
        for (id, _) in &mut self.tips {
            *id = ids[*id];
        }
    }
}

/// Each level is in the same root-relative coordinates as the glTF master.
/// The four primitives are roots, bole, branches and masked foliage.
pub struct Game {
    pub shoots: Vec<sashiko_vegetation::model::relief::Shoot>,
    pub trunk: Chart,
    pub levels: [[Mesh; 3]; 4],
    pub atlas: Atlas,
    pub bark: Bark,
    pub shadow: Shadow,
    pub height: f32,
    pub patch: Vec3,
    pub axis: Vec3,
    pub original_triangles: usize,
}

/// Sample the same growth curve as the render mesh. A horizontal slice
/// through a leaning cylinder is wider than its normal cross section.
/// Keep a conservative radius and let the game instance the profile.
pub fn stem_profile(design: &Design) -> Result<Vec<[f32; 4]>, Error> {
    design.validate()?;
    let steps = (design.height_m / 0.32).ceil() as usize;
    Ok((0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let ring = wood::stem(design, t);
            let a = wood::stem(design, (t - 0.005).max(0.));
            let b = wood::stem(design, (t + 0.005).min(1.));
            let tangent = (b.p - a.p).normalize_or_zero();
            let [x, y, z] = ring.p.to_array();
            [x, y, z, ring.r / tangent.y().max(0.5)]
        })
        .collect())
}

pub fn build(design: &Design) -> Result<Game, Error> {
    let model = grow(
        design,
        || false,
        |model, design, collars| {
            model.topology.chart = Some(Chart::default());
            ground::field(model, design, collars);
        },
    )?;
    let ([roots, bole, limbs], axes) = shafts::build(&model);
    let (leaves, atlas, shoots) = crown::build(&model, &axes);
    let bark = relief::build(&model)?;
    let shadow = shadow::build(&model);
    Ok(Game {
        shoots,
        height: model.height(),
        original_triangles: model.triangles(),
        trunk: model.topology.chart.unwrap(),
        levels: [roots, bole, limbs, leaves],
        atlas,
        bark,
        shadow,
        patch: model.bark_patch,
        axis: model.bark_axis,
    })
}
