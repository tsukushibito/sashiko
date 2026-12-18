use super::{
    Error, HerbDesign, HerbKind, HerbSkeleton, Tile, Vec3,
    growth::{Organ, Shape},
};
use crate::{Mesh, Vertex, geometry::tangent_frame};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub struct HerbAsset {
    kind: HerbKind,
    seed: u64,
    /// Ray count for the middle-distance corolla in the shared atlas.
    pub petals: u8,
    pub lods: [Arc<Mesh>; 3],
    pub shadow: Option<Arc<Mesh>>,
    pub height: f32,
    /// Bounds about the planting point, including wind displacement.
    pub radius: f32,
    patch: Option<[Projection; 2]>,
}

/// Source mesh and framing used to bake a distant view into the atlas.
#[derive(Debug, Clone, PartialEq)]
pub struct Projection {
    pub mesh: Arc<Mesh>,
    pub half: f32,
    pub height: f32,
}

impl HerbAsset {
    pub fn kind(&self) -> HerbKind {
        self.kind
    }

    /// The seed used to grow the organs and place the clumps.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn is_patch(&self) -> bool {
        self.patch.is_some()
    }

    pub fn projection(&self, side: bool) -> Projection {
        if let Some(patch) = &self.patch {
            return patch[side as usize].clone();
        }
        Projection {
            mesh: self.lods[0].clone(),
            half: self.lods[2].vertices[0].position.length(),
            height: self.height,
        }
    }
}

pub fn build_asset(plant: &HerbSkeleton) -> Result<HerbAsset, Error> {
    if plant.design.patch {
        return super::patch::build(plant);
    }
    single(plant)
}
pub(super) fn single(plant: &HerbSkeleton) -> Result<HerbAsset, Error> {
    let kind = plant.design.herb;
    let mut near = Mesh::default();
    let mut middle = Mesh::default();
    let mut shadow = Mesh::default();
    let mut blades = 0;
    let mut leaves = 0;
    for organ in &plant.organs {
        use Shape::*;
        match organ.shape {
            Blade => {
                // Extra curvature for older, drooping leaves within the clump budget.
                let n = plant.design.shoots as usize;
                let extra = (kind.budgets()[0] - 12 - 3 * n) / 2;
                ribbon(
                    &mut near,
                    organ,
                    if blades + extra >= n { 3 } else { 2 },
                    true,
                );
                if blades < 20 {
                    ribbon(&mut middle, &organ.wider(1.5), 1, true);
                }
                blades += 1;
            }
            Frond => {
                ribbon(&mut near, organ, 10, false);
                ribbon(&mut middle, organ, 2, false);
                ribbon(&mut shadow, &organ.wider(0.69), 1, true);
            }
            Bamboo => {
                ribbon(&mut near, organ, 3, true);
                ribbon(&mut middle, &organ.wider(1.27), 1, true);
                if leaves % 5 == 1 || leaves % 5 == 2 {
                    ribbon(&mut shadow, organ, 1, true);
                }
                leaves += 1;
            }
            Stem => {
                let n = if kind == HerbKind::YellowFlower { 2 } else { 1 };
                ribbon(&mut near, organ, n, false);
                if kind == HerbKind::Sasa || kind.is_flower() {
                    let mut cross = *organ;
                    cross.across = (organ.curve[2] - organ.curve[0])
                        .normalize_or_zero()
                        .cross(organ.across)
                        .normalize_or_zero();
                    ribbon(&mut near, &cross, n, false);
                    ribbon(&mut middle, &organ.wider(1.42), 1, false);
                }
            }
            FlowerLeaf => {
                ribbon(
                    &mut near,
                    organ,
                    if kind == HerbKind::YellowFlower && plant.design.shoots < 4 {
                        3
                    } else {
                        2
                    },
                    true,
                );
                ribbon(&mut middle, &organ.wider(1.58), 1, true);
            }
            Petal => {
                let detailed = match kind {
                    HerbKind::BlueFlower => plant.design.petals <= 5 || plant.design.shoots < 6,
                    _ => plant.design.petals <= 12 || plant.design.shoots < 4,
                };
                ribbon(&mut near, organ, 2, !detailed);
            }
            Disc | Bud => {
                ribbon(&mut near, organ, 1, false);
                if organ.shape == Bud {
                    ribbon(&mut middle, organ, 1, false);
                }
            }
            Grain => ribbon(&mut near, organ, 1, true),
        }
    }
    let mut height = 0f32;
    let mut half = 0f32;
    for v in &near.vertices {
        height = height.max(v.position.y());
        half = half.max(v.position.x().abs().max(v.position.z().abs()));
    }
    let far = cross(kind, height, half, None);
    if kind.is_flower() {
        // Retain the corollas from above, where a vertical impostor disappears.
        for disc in plant.organs.iter().filter(|o| o.shape == Shape::Disc) {
            let mut head = disc.wider(if kind == HerbKind::BlueFlower {
                3.
            } else {
                2.7
            });
            head.tile = if kind == HerbKind::BlueFlower {
                Tile::BlueHead
            } else {
                Tile::YellowHead
            };
            let [a, b, c] = head.curve;
            let v = (c - a).normalize_or_zero() * (head.width * 0.5);
            head.curve = [b - v, b, b + v];
            ribbon(&mut middle, &head, 1, false);
        }
    }
    let shadow = (!shadow.indices.is_empty()).then_some(shadow);
    finish(&plant.design, [near, middle, far], shadow, None)
}

pub(super) fn top(m: &Mesh) -> f32 {
    m.vertices.iter().map(|v| v.position.y()).fold(0., f32::max)
}

/// Set motion weights in the final coordinate system. Include all display and
/// shadow levels in the same bounds, even if an impostor extends past the tips.
pub(super) fn finish(
    design: &HerbDesign,
    mut levels: [Mesh; 3],
    mut shadow: Option<Mesh>,
    patch: Option<[Projection; 2]>,
) -> Result<HerbAsset, Error> {
    let kind = design.herb;
    let height = top(&levels[0]);
    let budgets = if patch.is_some() {
        kind.patch_budgets()
    } else {
        kind.budgets()
    };
    let mut radius = 0f32;
    for (mesh, limit) in levels.iter_mut().chain(&mut shadow).zip(budgets) {
        if mesh.indices.len() > limit * 3 {
            return Err(Error::Capacity("herb triangle budget"));
        }
        for v in &mut mesh.vertices {
            radius = radius.max(v.position.length());
            let k = (v.position.y() / height).clamp(0., 1.);
            v.wind = [k * k, k];
        }
    }
    Ok(HerbAsset {
        kind,
        seed: design.seed,
        petals: design.petals,
        patch,
        lods: levels.map(Arc::new),
        height,
        radius: radius + 0.15 * height,
        shadow: shadow.map(Arc::new),
    })
}

impl Organ {
    fn wider(self, f: f32) -> Self {
        Self {
            width: self.width * f,
            ..self
        }
    }
}

fn ribbon(mesh: &mut Mesh, o: &Organ, steps: u32, pointed: bool) {
    let [a, b, c] = o.curve;
    let start = mesh.vertices.len() as u32;
    for j in 0..=steps {
        let t = j as f32 / steps as f32;
        let along = ((b - a) * (1. - t) + (c - b) * t).normalize_or_zero();
        let normal = o.across.cross(along).normalize_or_zero();
        let (s, co) = (t * o.twist).sin_cos();
        let right = along.cross(normal) * co + normal * s;
        let up = right.cross(along);
        let profile = match o.shape {
            Shape::Petal => 0.38 + 0.75 * (t * 2.8).sin(),
            Shape::Blade => 1. - t * 0.52,
            Shape::Bamboo | Shape::FlowerLeaf => 0.38 + 0.62 * (t * 2.86).sin(),
            _ => 1.,
        };
        // A crossed card represents many blades facing different directions.
        // Give both planes the same sky light. Keep the individual blade tips,
        // petals and broad leaves sensitive to their own orientation.
        let n = match o.tile {
            Tile::View(..) => (Vec3::Y + up * 0.16).normalize_or_zero(),
            Tile::Plume | Tile::Culm | Tile::Stem => (Vec3::Y + up * 0.46).normalize_or_zero(),
            _ if o.shape == Shape::Disc => up,
            _ => (up + Vec3::Y * if o.shape == Shape::Blade { 1.45 } else { 0.64 })
                .normalize_or_zero(),
        };
        let profile = if pointed && steps == 1 { 1. } else { profile };
        let tip = pointed && j == steps;
        for edge in 0..if tip { 1 } else { 2 } {
            let sign = if tip { 0. } else { edge as f32 * 2. - 1. };
            let normal = (n + right * (sign * 0.21)).normalize_or_zero();
            mesh.vertices.push(Vertex {
                position: o.point(t) + right * (sign * profile * o.width * 0.5),
                normal,
                tangent: tangent_frame(normal, right, -1.),
                uv: o.tile.uv(sign * 0.5 + 0.5, t),
                wind: [0.; 2],
            });
        }
        if j > 0 {
            let i = start + 2 * (j - 1);
            mesh.indices.extend([i, i + 1, i + 2]);
            if !tip {
                mesh.indices.extend([i + 2, i + 1, i + 3]);
            }
        }
    }
}

pub(super) fn cross(kind: HerbKind, height: f32, half: f32, view: Option<bool>) -> Mesh {
    let mut far = Mesh::default();
    // The projection baker uses the same extents. Keep the centre of
    // rotation at the roots so a gust never moves the planting point.
    for side in [false, true] {
        let view = Organ {
            curve: [Vec3::ZERO, Vec3::Y * (height * 0.5), Vec3::Y * height],
            across: if side { Vec3::Z } else { Vec3::X },
            width: 2. * half,
            twist: 0.,
            tile: Tile::View(kind, view.unwrap_or(side)),
            shape: Shape::Disc,
        };
        ribbon(&mut far, &view, 1, false);
    }
    far
}
