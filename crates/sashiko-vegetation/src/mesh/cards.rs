//! A shoot is a spray of leaves and its stem, not an individual blade.
//! Keep the masked footprint in UV space when trimming transparent corners.
use super::{Canopy, Sweep, tangent_frame, wind};
use crate::{
    Bud, Error, LeafNormals, Mesh, Segment, SpeciesPreset, TreeSkeleton, Vec3, Vertex,
    growth::radial, unit,
};
use std::f32::consts::TAU;

fn span(p: &SpeciesPreset, id: u64) -> f32 {
    p.leaf_span_m * (0.76 + 0.44 * unit(id, 201))
}

fn card_count(p: &SpeciesPreset, shoot: &Segment, tips: usize) -> usize {
    if shoot.bud == Bud::Dead {
        return 1;
    }
    ((p.leaf_density * (1. + 0.18 * tips.min(8) as f32) + unit(shoot.id, 203)) as usize).clamp(1, 5)
}

fn shoot_area(p: &SpeciesPreset, shoot: &Segment) -> f32 {
    let cards = card_count(p, shoot, 1) as f32;
    // The sparse third cell covers about two thirds of a full spray.
    let coverage = cards.min(2.) + 0.66 * (cards - 2.).max(0.);
    span(p, shoot.id).powi(2) * coverage
}

pub(super) struct Cluster {
    pub source: usize,
    pub(super) cards: usize,
    length: f32,
    center: Vec3,
    branch: Vec3,
    stem_length: f32,
    pub single: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Spray {
    source: usize,
    order: u8,
    anchor: Vec3,
    axis: Vec3,
    right: Vec3,
    length: f32,
    cell: usize,
    curve: f32,
    twist: f32,
}

impl Cluster {
    /// Each card is a quad, with at most one extra section on the first.
    /// Allow four wood triangles for the support to the selected branch.
    pub fn budget(&self, lod: usize) -> usize {
        self.cards * 2 + usize::from(lod == 0) * 2 + Self::SUPPORT
    }
    pub const SUPPORT: usize = 4;

    pub fn from_tips(tree: &TreeSkeleton, tips: &[usize]) -> Self {
        let point = |i: usize| tree.segments[i].tip;
        let axis = |i: usize| point(i) - tree.start(&tree.segments[i]);
        let p = &tree.species;
        let count = tips.len();
        let single = count == 1;
        let mean = tips.iter().fold(Vec3::ZERO, |v, &i| v + point(i)) / count as f32;
        let dist = |i: usize| point(i).distance_squared(mean);
        // Transfer normals and stable spray variation from a real shoot.
        // Prefer a living tip closest to the mean of this group.
        let source = *tips
            .iter()
            .min_by(|&&a, &&b| {
                let dead = |i: usize| tree.segments[i].bud == Bud::Dead;
                dead(a)
                    .cmp(&dead(b))
                    .then_with(|| dist(a).total_cmp(&dist(b)))
                    .then(a.cmp(&b))
            })
            .unwrap();
        let shoot = &tree.segments[source];
        let cards = card_count(p, shoot, count);
        let length = if single {
            span(p, shoot.id)
        } else {
            // Conserve projected area. Spread out sparse clusters a little
            // but limit a dense whorl to its actual extent plus one spray.
            let area = tips
                .iter()
                .map(|&i| shoot_area(p, &tree.segments[i]))
                .sum::<f32>();
            let spread = (tips.iter().map(|&i| dist(i)).sum::<f32>() / count as f32).sqrt();
            let width = (area / cards as f32).sqrt();
            let extension = (spread - 0.32 * width).max(0.);
            let overlap = (count - 1).min(8) as f32 / 8.;
            (width * 0.96 + extension * (0.50 * overlap)).min(1.45 * p.leaf_span_m + spread)
        };
        let direction = tips
            .iter()
            .fold(Vec3::ZERO, |dir, &i| dir + axis(i).normalize_or_zero());
        Self {
            source,
            cards,
            length,
            single,
            center: if single {
                shoot.tip
            } else {
                mean * 0.7 + shoot.tip * 0.3
            },
            branch: if direction.length() < 0.05 {
                axis(source).normalize_or_zero()
            } else {
                direction.normalize_or_zero()
            },
            stem_length: if single {
                axis(source).length()
            } else {
                length * 0.64
            },
        }
    }
}

impl Sweep<'_> {
    pub(super) fn leaves(
        &self,
        wood: &mut Mesh,
        sprays: &mut Vec<Spray>,
        s: &Segment,
        group: Cluster,
    ) -> Result<(), Error> {
        let Cluster {
            source,
            cards: count,
            length,
            center,
            branch,
            stem_length,
            single,
        } = group;
        let p = &self.tree.species;
        let shoot = &self.source.segments[source];
        let id = shoot.id;
        let reach = (center - s.tip).length();
        // Keep every stem on real wood. A collapsed cluster can instead
        // attach along the short bridge to its surviving ancestor.
        let (base, tip) = if reach > length * 0.12 {
            self.twig(wood, s, center)?;
            (s.tip, center)
        } else {
            (self.tree.start(s), s.tip)
        };
        let stem = base - tip;
        let stem = if stem.length() > stem_length {
            stem.normalize_or_zero() * stem_length
        } else {
            stem
        };
        for k in 0..count {
            let random = |channel| unit(id, 400 + 8 * k as u64 + channel);
            let turn = unit(id, 202) * TAU
                + k as f32 * p.divergence_deg.to_radians()
                + (random(0) - 0.5) * 0.46;
            let lateral = radial(branch, turn);
            let along = if k == 0 {
                0.
            } else {
                (k as f32 - 0.16 + 0.32 * random(1)) / count as f32
            };
            let spread = if k == 0 { 0.23 } else { 0.64 } + 0.26 * random(2);
            let direction = branch * 0.77
                + lateral * spread
                + (center - tip) / length
                + Vec3::Y * (0.04 + 0.26 * random(3));
            let axis = if direction.dot(direction) < 1e-6 {
                branch
            } else {
                direction.normalize_or_zero()
            };
            let right = radial(axis, turn + random(4) * 2.1);
            let cell = if shoot.bud == Bud::Dead {
                3
            } else if k > 1 && single {
                2
            } else if single {
                usize::from(unit(id, 300 + k as u64) > 0.48)
            } else {
                // Alternate broad cells within an aggregate instead of
                // accidentally assigning a whole branch the lighter spray.
                (k + usize::from(unit(id, 300) > 0.48)) % 2
            };
            // Spend just one extra cross-section on the leading spray.
            let curved = k == 0 && self.lod == 0 && cell != 3;
            sprays.push(Spray {
                source,
                order: s.order,
                anchor: tip + stem * along,
                axis,
                right,
                length: length * (0.9 + 0.2 * random(5)),
                cell,
                curve: if curved { 0.05 + 0.07 * random(6) } else { 0. },
                twist: (random(7) - 0.5)
                    * if curved {
                        0.48
                    } else if self.lod == 0 {
                        0.32
                    } else {
                        0.
                    },
            });
        }
        Ok(())
    }
}

impl Spray {
    // The projected area of a planar triangle and of the original planar
    // masked card both scale by |dot(normal, light)| for any light direction.
    pub(super) fn shadow(
        self,
        mesh: &mut Mesh,
        coverage: [f32; 4],
        scale: f32,
    ) -> Result<(), Error> {
        let area = coverage[self.cell] * scale;
        if area <= 0. {
            return Ok(());
        }
        let normal = self.right.cross(self.axis).normalize_or_zero();
        let axis = self.axis * (self.length * crate::cooked::STEM_V);
        let side = self.right * (self.length * (1.04 * area / 0.8).min(0.53));
        let base = self.anchor + axis * 0.18;
        let i = mesh.vertices.len() as u32;
        for position in [base - side, base + side, self.anchor + axis * 0.98] {
            mesh.vertices.push(Vertex {
                position,
                normal,
                uv: [0.; 2],
                tangent: tangent_frame(normal, self.right, -1.),
                wind: [0.; 2],
            });
        }
        mesh.triangle(i, i + 1, i + 2)
    }

    pub(super) fn sections(&self) -> usize {
        1 + usize::from(self.curve > 0.)
    }

    pub(super) fn emit(
        self,
        mesh: &mut Mesh,
        canopy: &Canopy,
        radius: f32,
        tree_height: f32,
        mode: LeafNormals,
    ) -> Result<(), Error> {
        let Spray {
            source,
            order,
            anchor,
            axis,
            right,
            length,
            cell,
            curve,
            twist,
        } = self;
        let face = right.cross(axis).normalize_or_zero();
        // Transfer over a shoot-sized footprint, even when the distant
        // sheet is enlarged to cover a number of collapsed tips.
        let probe_scale = (radius * 1.2 / length).min(1.);
        let probe = |p: Vec3| anchor + (p - anchor) * probe_scale;
        let card = canopy.card(mode, source, probe(anchor + axis * (0.46 * length)), face);
        // Start the surface itself on the wood, at the opaque part of the
        // stem. Backing up a curved card by its gutter leaves a visible gap.
        let height = length * crate::cooked::STEM_V;
        let u = (cell % 2) as f32 * 0.5;
        let v = (cell / 2) as f32 * 0.5;
        let narrow = if cell >= 2 { 0.41 } else { 0.5 };
        let curved = [(0., 0.34), (0.46, 0.5), (1., 0.32)];
        let flat = [(0., narrow), (1., narrow)];
        let rows: &[(f32, f32)] = if self.sections() == 2 { &curved } else { &flat };
        mesh.check_space(rows.len() * 2)?;
        for (row, &(h, half)) in rows.iter().enumerate() {
            let t = (right + face * (twist * (h - 0.5))).normalize_or_zero();
            let arc = face * (4. * curve * h * (1. - h));
            let center = anchor + (axis * h + arc) * height;
            let index = mesh.vertices.len() as u32;
            for x in [-half, half] {
                let position = center + t * (x * length * 1.04);
                let mut wind = wind(position, tree_height, order);
                wind[1] += (1. - wind[1]) * h;
                let stem = axis
                    + face
                        * (4. * curve * (1. - 2. * h) + twist * x * 1.04 / crate::cooked::STEM_V);
                let normal = card.normal(probe(position), t.cross(stem).normalize_or_zero());
                mesh.vertices.push(Vertex {
                    position,
                    normal,
                    uv: [
                        u + (0.5 + x) * 0.5,
                        v + (1. - h) * crate::cooked::STEM_V * 0.5,
                    ],
                    tangent: tangent_frame(normal, t, if card.reversed { 1. } else { -1. }),
                    wind,
                });
            }
            if row != 0 {
                let (a, b) = if card.reversed {
                    (index, index - 1)
                } else {
                    (index - 1, index)
                };
                mesh.triangle(index - 2, a, index + 1)?;
                mesh.triangle(index - 2, index + 1, b)?;
            }
        }
        Ok(())
    }
}
