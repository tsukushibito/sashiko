//! Grass representations baked from one population. An override only affects
//! its own representation. Selection settings are independent of mesh data.
use super::{
    Axis, GrassDesign, GrassSkeleton, Part, Section,
    growth::susuki::{CENTRAL_WIDTH, RACEME_TILE},
    mesh,
};
use crate::{Error, Mesh, Vec3, Vertex, geometry::tangent_frame, unit};
pub use sashiko_vegetation::grass::{Level, Patch, package};
use serde::{Deserialize, Serialize};
pub mod projection;

#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Settings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retention: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plumes: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fade: Option<f32>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knob {
    Detail,
    Retention,
    Plumes,
    End,
    Fade,
}
use Knob::*;
impl Knob {
    pub fn list(level: usize) -> &'static [Self] {
        match level {
            0 => &[Detail, Plumes, End, Fade],
            5 => &[Retention, Detail],
            _ => &[Detail, Retention, Plumes, End, Fade],
        }
    }
    pub fn range(self, l: usize) -> (&'static str, f32, f32, usize) {
        match self {
            Detail if l == 5 => ("地表へのなじみ", 0., 1., 2),
            Detail if l >= 3 => ("葉の密度", 0.15, 1., 2),
            Detail => ("葉の分割倍率", 0.55, 1.5, 2),
            Retention if l == 5 => ("被覆率補正", 0.5, 1.5, 2),
            Retention if l >= 3 => ("葉幅の補正", 0.5, 1.5, 2),
            Retention if l == 1 => ("葉の残存率", 0.15, 1., 2),
            Retention => ("株の残存率", 0.08, 1., 2),
            Plumes if l == 0 => ("穂の繊維密度", 0.3, 1., 2),
            Plumes => ("穂の残存率", 0., 1., 2),
            End => (
                "切替の目安  m",
                [0.65, 2.6, 8., 23., 61.][l],
                [2., 6., 19., 52., 112.][l],
                2,
            ),
            Fade => ("移行幅の割合", 0.03, 0.45, 2),
        }
    }
    fn base(self, l: usize) -> f32 {
        match self {
            Detail => [1., 1., 1., 1., 1., 0.74][l],
            Retention => [1., 0.78, 0.54, 1., 1., 1.][l],
            Plumes => [1., 1., 1., 1., 0.85, 0.][l],
            End => [1., 3.2, 9.5, 25., 64.][l],
            Fade if l >= 3 => 0.32,
            Fade => 0.28,
        }
    }
    pub fn slot(self, s: &mut Settings) -> &mut Option<f32> {
        match self {
            Detail => &mut s.detail,
            Retention => &mut s.retention,
            Plumes => &mut s.plumes,
            End => &mut s.end,
            Fade => &mut s.fade,
        }
    }
    /// Keep the editor readout, reference meshes and runtime pack on
    /// the same automatic profile. Short turf within a mixed stand is
    /// additionally thinned per blade in the camera kernel.
    pub fn for_design(self, d: &GrassDesign, l: usize) -> f32 {
        let mut settings = d.lod[l];
        if let Some(value) = *self.slot(&mut settings) {
            return value;
        }
        // Use the leafy silhouette, not bloom count: the same crown must
        // not switch at a different distance when seasons change.
        let tall = &d.plants[1];
        let height = if d.stand.ratio == 0. {
            d.plants[0].length
        } else if tall.susuki.is_some() {
            tall.internode * 11. + tall.length * 0.8
        } else {
            tall.length
        };
        let rise = ((height - 0.455) / 0.55).clamp(0., 1.);
        let extension = match self {
            End => [0., 0., 1., 4., 20.][l],
            Fade if l >= 3 => 0.06,
            _ => 0.,
        };
        self.base(l) + extension * rise
    }

    fn value(self, mut s: Settings, l: usize) -> f32 {
        self.slot(&mut s).unwrap_or_else(|| self.base(l))
    }
}
impl Settings {
    pub(super) fn validate(mut self, l: usize) -> Result<(), Error> {
        for k in [Detail, Retention, Plumes, End, Fade] {
            if let Some(x) = *k.slot(&mut self) {
                if !Knob::list(l).contains(&k) {
                    return Err(Error::Invalid("unused LOD override"));
                }
                let (_, lo, hi, _) = k.range(l);
                if !(lo..=hi).contains(&x) {
                    return Err(Error::Invalid("grass LOD parameter"));
                }
            }
        }
        Ok(())
    }
    pub fn geometry(self) -> Self {
        Self {
            end: None,
            fade: None,
            ..self
        }
    }
}
pub fn automatic(settings: &[Settings; 6]) -> bool {
    *settings == [Settings::default(); 6]
}

pub(super) fn fine(a: &Axis, stand: bool, s: Settings) -> Option<(usize, usize)> {
    if a.part == Part::Silk && a.width < 0.0029 && unit(a.seed, 93) >= Plumes.value(s, 0) {
        return None;
    }
    let (mut n, w) = mesh::divisions(a, stand);
    if a.part == Part::Leaf {
        n = ((n as f32 * Detail.value(s, 0)).round() as usize).max(3)
    }
    Some((n, w))
}
fn spine(a: &Axis) -> bool {
    a.part == Part::Silk
        && a.width
            >= if a.tile == RACEME_TILE {
                CENTRAL_WIDTH
            } else {
                0.0029
            }
}
fn reduced(
    a: &Axis,
    l: usize,
    s: Settings,
    susuki: bool,
    loft: f32,
) -> Option<(Axis, (usize, usize))> {
    let mut b = *a;
    let keep = Retention.value(s, l);
    let plume = Plumes.value(s, l);
    let segments = Detail.value(s, l);
    let divisions = match a.part {
        // The high nodes on a silvergrass tiller still need a supporting
        // stalk after the detailed collar rings have been removed.
        Part::Stem if susuki && a.tile >= 8 && (l == 1 || unit(a.plant, 79) < keep) => {
            b.width *= if l == 1 { 1. } else { 1.5 };
            (1, 2)
        }
        Part::Stem => return None,
        Part::Culm | Part::Silk => {
            if unit(a.plant, 181) >= plume {
                return None;
            }
            if a.part == Part::Culm {
                b.width *= if susuki && l == 2 { 2.25 } else { 1.35 };
                (1, 2)
            } else if susuki {
                // Retain whole rays, never detached tufts of hair.
                if a.tile != RACEME_TILE || (l == 2 && !spine(a) && unit(a.seed, 91) >= 0.30) {
                    return None;
                }
                b.width *= if l == 1 { 1. } else { 1.65 };
                (if l == 1 { 5 } else { 3 }, 1)
            } else if spine(a) {
                b.width = if l == 1 { 0.0065 } else { 0.012 };
                (2, 1)
            } else if unit(a.seed, 91) < if l == 1 { 0.14 + 0.166 * loft } else { 0.048 } {
                // An open head retains more distinct, thinner hairs. L2
                // always keeps a subset of the same L1 fibres.
                b.width *= if l == 1 { 2.4 - 0.79 * loft } else { 4. };
                (1, 1)
            } else {
                return None;
            }
        }
        Part::Leaf => {
            let tall = a.tile >= 8;
            if l == 1 {
                if unit(a.seed, 80) >= keep {
                    return None;
                }
                b.width *= keep.sqrt().recip().min(2.);
            } else {
                if unit(a.plant, 79) >= keep || unit(a.seed, 80) > if tall { 0.64 } else { 0.34 } {
                    return None;
                }
                b.width *= ((if tall { 1.95 } else { 3.1 }) / keep.sqrt()).min(6.);
            }
            let n = match (l, tall) {
                (1, true) if susuki => 8.,
                (_, true) if susuki => 4.,
                (1, true) => 6.,
                (1, false) => 3.,
                (_, true) => 3.,
                _ => 1.,
            };
            (
                (n * segments)
                    .round()
                    .clamp(1., if l == 1 { 9. } else { 5. }) as usize,
                1,
            )
        }
    };
    Some((b, divisions))
}

// Keep a nested, stable subset of the default LOD 2 population. Selecting
// individual leaves by seed preserves the track and the original clumps.
// A culm and its plume spine share a plant key. Omit individual silk fibres.
fn distant(a: &Axis, l: usize, s: Settings, susuki: bool) -> Option<(Axis, (usize, usize))> {
    let mut b = *a;
    let density = Detail.value(s, l);
    let far = l == 4;
    let width = match a.part {
        Part::Leaf => {
            let tall = a.tile >= 8;
            // Keep more of the L2 population. Width is independent of both
            // the thinning threshold and the artist's density control.
            let fraction = match (tall, far) {
                (true, false) => 0.88,
                (true, true) => 0.62,
                // A short L2 leaf uses only one segment, L3 uses three.
                (false, false) => 0.30,
                (false, true) => 0.18,
            };
            if unit(a.plant, 79) >= 0.54
                || unit(a.seed, 80) > if tall { 0.64 } else { 0.34 }
                || unit(a.seed, 81) >= fraction * density
            {
                return None;
            }
            a.width * if tall { 2.15 } else { 3.2 }
        }
        Part::Culm | Part::Silk => {
            if a.part == Part::Silk && !spine(a) {
                return None;
            }
            let keep = Plumes.value(s, l) * if far { 0.22 } else { 0.65 };
            if unit(a.plant, 181) >= keep {
                return None;
            }
            if a.part == Part::Culm {
                a.width
                    * if susuki {
                        if far { 5. } else { 3.25 }
                    } else {
                        2.
                    }
            } else if a.tile == RACEME_TILE {
                if far { 0.038 } else { 0.029 }
            } else if far {
                0.034
            } else {
                0.021
            }
        }
        _ => return None,
    };
    b.width = (width * Retention.value(s, l)).clamp(0.002, 0.254);
    Some((b, (6 - l, 1)))
}

/// The exact subset and topology for both reference meshes and runtime skeletons.
pub fn strip(d: &GrassDesign, a: &Axis, l: usize) -> Option<(Axis, (usize, usize))> {
    let settings = *d.lod.get(l)?;
    let loft = d.plants[1].loft;
    let (mut axis, mut grid) = match l {
        0 => fine(a, true, settings).map(|v| (*a, v)),
        1 | 2 => reduced(a, l, settings, d.season().is_some(), loft),
        3 | 4 => distant(a, l, settings, d.season().is_some()),
        _ => None,
    }?;
    if l > 0 && spine(a) && d.season().is_none() {
        // Integrate the lost fibres into their own parent. Keep an open
        // head below the full diameter of the silk envelope for the
        // nearest reductions, and taper off compensation in the distance.
        let openness = loft * (0.76 + 0.24 * unit(a.plant, 34));
        axis.width += openness * [0., 0.00155, 0.016, 0.012, 0.004][l];
        if l <= 2 && loft > 0. {
            grid.0 = 3;
        }
    }
    Some((axis, grid))
}
/// Rigid metre patches for the moving view. The reference view keeps its
/// original per-organ skinning. All shoots of one runner stay in the same cell.
pub fn blades(
    d: &GrassDesign,
    g: &GrassSkeleton,
    l: usize,
    cancel: impl Fn() -> bool,
) -> Result<Level, Error> {
    subdivide(d, g, l, 1, cancel)
}

pub fn subdivide(
    d: &GrassDesign,
    g: &GrassSkeleton,
    l: usize,
    div: usize,
    cancel: impl Fn() -> bool,
) -> Result<Level, Error> {
    d.validate()?;
    if l > 4 || !(1..=4).contains(&div) {
        return Err(Error::Invalid("invalid blade level"));
    }
    // Distant studio layers repeat the entire stand as a single mesh.
    // Packaged axes are independently binned into metre cells by the writer.
    let whole = l >= 3 && div == 1;
    let side = if whole {
        1
    } else {
        d.stand.side as usize * div
    };
    let mut parts: Vec<_> = (0..side * side).map(|_| Section::default()).collect();
    let cell = |x: f32| ((x * div as f32 + side as f32 * 0.5).floor() as usize).min(side - 1);
    let mut count = 0;
    for a in &g.axes {
        if cancel() {
            return Err(Error::Cancelled);
        }
        let part = &mut parts[cell(a.origin.x()) + side * cell(a.origin.z())];
        let Some((b, (n, w))) = strip(d, a, l) else {
            continue;
        };
        count += (n + 1) * (w + 1);
        if count > 3_500_000 {
            return Err(Error::Capacity("grass LOD vertex budget"));
        }
        mesh::emit(part, &b, (n, w));
    }
    let cells = parts
        .into_iter()
        .enumerate()
        .filter(|(_, p)| !p.mesh.indices.is_empty())
        .map(|(i, p)| Patch {
            center: [
                (i % side) as f32 + 0.5 - side as f32 * 0.5,
                (i / side) as f32 + 0.5 - side as f32 * 0.5,
            ]
            .map(|v| v / div as f32),
            mesh: p.mesh,
        })
        .collect();
    Ok(Level { cells })
}

fn quad(mesh: &mut Mesh, points: [Vec3; 4], lo: [f32; 2], hi: [f32; 2], normal: Vec3) {
    let base = mesh.vertices.len() as u32;
    let tangent = tangent_frame(normal, (points[2] - points[0]).normalize_or_zero(), -1.);
    for (i, position) in points.into_iter().enumerate() {
        mesh.vertices.push(Vertex {
            position,
            normal,
            tangent,
            uv: [
                if i < 2 { lo[0] } else { hi[0] },
                if i % 2 == 0 { lo[1] } else { hi[1] },
            ],
            wind: [0.; 2],
        });
    }
    mesh.indices.extend([0, 1, 2, 2, 1, 3].map(|i| base + i));
}
