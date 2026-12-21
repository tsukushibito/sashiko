//! Compact drop receivers, built at load from the same control curves as LOD 0.
use super::*;
use crate::vegetation::grass::{
    blade::Part as Organ,
    interaction::{GrassInteractionField, GrassInteractor, GrassResponse},
};

const RATE: usize = 32;
#[derive(Clone, Copy, Default)]
struct Catch {
    y: f32,
    tip: [f32; 3],
    species: usize,
}
pub(super) struct Leaves {
    side: usize,
    samples: Vec<Catch>,
}
impl Leaves {
    pub fn new(p: &Prototype<'_>) -> Self {
        let side = p.profile.side * RATE;
        let mut samples = vec![Catch::default(); side * side];
        for leaf in p.axes.iter().filter(|a| matches!(a.part, Organ::Leaf)) {
            let [a, b, c] = leaf.curve;
            for i in 0..=12 {
                let t = i as f32 / 12.;
                let q = a * ((1. - t) * (1. - t)) + b * (2. * t * (1. - t)) + c * (t * t);
                let ix = |x: f32| ((x * RATE as f32 + side as f32 * 0.5) as usize).min(side - 1);
                let entry = &mut samples[ix(q.z()) * side + ix(q.x())];
                if q.y() > entry.y {
                    *entry = Catch {
                        y: q.y(),
                        tip: (c - q).to_array(),
                        species: usize::from(leaf.tile >= 8),
                    };
                }
            }
        }
        Self { side, samples }
    }
}

#[derive(Clone, Copy)]
pub(in crate::landscape::render) struct Canopy<'a> {
    field: &'a Field,
    stands: &'a [Stand],
}
impl Grass {
    pub(in crate::landscape::render) fn split<'a>(
        &'a mut self,
        field: &'a Field,
    ) -> (Canopy<'a>, &'a mut GrassInteractionField) {
        (
            Canopy {
                field,
                stands: &self.stands,
            },
            &mut self.motion,
        )
    }
}
pub(in crate::landscape::render) struct Receiver {
    pub y: f32,
    pub tip: Vec3,
    pub species: usize,
    pub kind: usize,
    pub response: [GrassResponse; 2],
}
impl<'a> Canopy<'a> {
    pub fn active(self) -> bool {
        !self.stands.is_empty() && !self.field.is_empty()
    }
    pub fn profiles(self) -> [[GrassResponse; 2]; 3] {
        std::array::from_fn(|i| {
            self.stands
                .get(i)
                .map_or_else(GrassResponse::presets, |s| s.profile.response)
        })
    }
    fn site(self, p: [f32; 2]) -> Option<(&'a field::Cell, field::Site, [usize; 2])> {
        let [x, z] = self.field.index(p);
        let [w, h] = self.field.dim;
        if x < 0 || z < 0 || x as usize >= w || z as usize >= h {
            return None;
        }
        let c = &self.field.cells[z as usize * w + x as usize];
        let pix = std::array::from_fn(|i| ((p[i] - self.field.origin[i]) * RATE as f32) as usize);
        let site = c.sites[(pix[1] % RATE / 8) * 4 + pix[0] % RATE / 8];
        (site.fill > 0).then_some((c, site, pix))
    }
    pub fn trace(self, p: [f32; 2], ground: &Ground) -> Option<Receiver> {
        let (c, s, [u, v]) = self.site(p)?;
        let stand = self.stands.get(s.kind as usize)?;
        let side = stand.leaves.side;
        let [i, j] = field::rotate(u, v, side, c.turn);
        let a = stand.leaves.samples[j * side + i];
        if a.y <= 0. {
            return None;
        }
        let h = s.height as f32 / 150.;
        let y = ground.detail.height(p)? + h * a.y;
        let [x, dy, z] = a.tip;
        let [dx, dz] = [[x, z], [z, -x], [-x, -z], [-z, x]][c.turn];
        Some(Receiver {
            y,
            tip: Vec3::new(p[0] + dx, y + dy * h, p[1] + dz),
            species: a.species,
            kind: s.kind as usize,
            response: stand.profile.response,
        })
    }
    pub fn touch(self, motion: &mut GrassInteractionField, move_: GrassInteractor) -> [f32; 4] {
        let p = move_.foot.unwrap_or(move_.to);
        let Some((c, s, [x, z])) = self.site(p).or_else(|| self.site(move_.to)) else {
            return [0.; 4];
        };
        let stand = &self.stands[s.kind as usize];
        let l = &stand.leaves;
        let [i, j] = field::rotate(x, z, l.side, c.turn);
        let species = l.samples[j * l.side + i].species;
        let r = stand.profile.response;
        motion.touch(move_, r);
        let wet = motion.water[s.kind as usize][species];
        let gain = (move_.speed * 0.26).min(1.)
            * (s.fill as f32 / 255.)
            * r[species].0[7]
            * if move_.foot.is_some() { 1. } else { 0.4 };
        let mut gains = [0.; 4];
        gains[species * 2] = gain * (1. - wet);
        gains[species * 2 + 1] = gain * wet;
        gains
    }
}
