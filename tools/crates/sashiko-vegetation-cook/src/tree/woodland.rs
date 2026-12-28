//! Metric crown designs. A single growth pass owns every fork and terminal
//! spray. Reduction changes the representation of those sprays, never the
//! random sequence describing the tree. Y is up and the collar is at zero.
mod branches;
mod flush;
mod mesh;
mod specimen;
use sashiko_vegetation::cooked::woodland::branch::{Branch, Library, Placement};
pub use specimen::Specimen;
pub mod surface;

use super::{Bud, Level, Segment, TreeAsset, TrunkCollider};
use crate::{Error, Mesh, Vec3, Vertex, mix, unit};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Species {
    Konara,
    Arakashi,
    Sugi,
    Yamatsutsuji,
}

impl Species {
    pub const ALL: [Self; 4] = [Self::Konara, Self::Arakashi, Self::Sugi, Self::Yamatsutsuji];
    fn oak(self) -> bool {
        matches!(self, Self::Konara | Self::Arakashi)
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Konara => "konara",
            Self::Arakashi => "arakashi",
            Self::Sugi => "sugi-ravine",
            Self::Yamatsutsuji => "yamatsutsuji",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Konara => "コナラ",
            Self::Arakashi => "アラカシ",
            Self::Sugi => "スギ（谷筋）",
            Self::Yamatsutsuji => "ヤマツツジ",
        }
    }
    pub fn design(self) -> Design {
        let [height_m, diameter_cm, crown_m, clear, density, lean] = match self {
            Self::Konara => [12.4, 47., 12.85, 0.235, 1., 0.073],
            Self::Arakashi => [9.6, 38., 9.7, 0.15, 1.12, 0.052],
            Self::Sugi => [18.5, 43., 7.7, 0.157, 1., 0.015],
            Self::Yamatsutsuji => [1.75, 3.2, 2.55, 0.08, 1., 0.12],
        };
        Design {
            species: self,
            seed: 42,
            height_m,
            diameter_cm,
            crown_m,
            clear,
            density,
            lean,
            gap_bias: 0.,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Design {
    pub species: Species,
    pub seed: u64,
    pub height_m: f32,
    pub diameter_cm: f32,
    pub crown_m: f32,
    /// Attachment height of the first live bough, relative to the height.
    pub clear: f32,
    /// Retains the crown architecture while changing shoot density.
    pub density: f32,
    /// Fractional horizontal displacement at the top of the leader.
    pub lean: f32,
    /// Growth towards the unshaded half of a crown. Local +X is the
    /// opening. The planting pass rotates that axis to face the gap.
    pub gap_bias: f32,
}

/// Editor controls and cooker validation use the same bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Height,
    Diameter,
    Spread,
    Clear,
    Density,
    Lean,
    Gap,
}
impl Control {
    pub const ALL: [Self; 7] = [
        Self::Height,
        Self::Diameter,
        Self::Spread,
        Self::Clear,
        Self::Density,
        Self::Lean,
        Self::Gap,
    ];
    pub fn range(self, species: Species) -> (&'static str, [f32; 2], usize) {
        let small = species == Species::Yamatsutsuji;
        match self {
            Self::Height => ("樹高  m", if small { [0.6, 3.2] } else { [4., 28.] }, 2),
            Self::Diameter => ("幹径  cm", if small { [1., 8.] } else { [12., 95.] }, 1),
            Self::Spread => ("樹冠の幅  m", if small { [0.8, 4.] } else { [2.4, 17.] }, 2),
            Self::Clear => ("枝下高の割合", [0.04, 0.65], 2),
            Self::Density => ("葉の密度", [0.4, 1.55], 2),
            Self::Lean => ("傾き", [0., 0.22], 3),
            Self::Gap => ("開けた側への張り出し", [0., 1.], 2),
        }
    }
    pub fn slot(self, d: &mut Design) -> &mut f32 {
        match self {
            Self::Height => &mut d.height_m,
            Self::Diameter => &mut d.diameter_cm,
            Self::Spread => &mut d.crown_m,
            Self::Clear => &mut d.clear,
            Self::Density => &mut d.density,
            Self::Lean => &mut d.lean,
            Self::Gap => &mut d.gap_bias,
        }
    }
}

impl Design {
    pub fn preset(name: &str) -> Option<Self> {
        Species::ALL
            .into_iter()
            .find(|s| s.key() == name)
            .map(Species::design)
    }
    pub fn validate(&self) -> Result<(), Error> {
        let mut d = self.clone();
        for k in Control::ALL {
            let (_, [lo, hi], _) = k.range(self.species);
            if !(lo..=hi).contains(k.slot(&mut d)) {
                return Err(Error::Invalid("woodland dimensions"));
            }
        }
        Ok(())
    }
    /// In planting order: open-grown, leaning towards a gap, then
    /// over-topped or self-pruned. All three use the same bark, leaves
    /// and collision radius. Accept edited designs as well as presets.
    pub fn habitats(&self) -> [Self; 3] {
        let mut edge = self.clone();
        edge.gap_bias = if self.species == Species::Sugi {
            0.69
        } else {
            0.90
        };
        edge.clear += 0.04;
        let mut interior = self.clone();
        interior.gap_bias = 0.;
        interior.lean *= 0.5;
        interior.crown_m *= match self.species {
            Species::Yamatsutsuji => 0.87,
            Species::Sugi => 0.81,
            _ => 0.825,
        };
        interior.clear += match self.species {
            Species::Yamatsutsuji => 0.04,
            Species::Sugi => 0.12,
            _ => 0.135,
        };
        interior.height_m *= if self.species == Species::Yamatsutsuji {
            0.85
        } else {
            1.06
        };
        for d in [&mut edge, &mut interior] {
            for k in Control::ALL {
                let (_, [lo, hi], _) = k.range(self.species);
                let v = k.slot(d);
                *v = v.clamp(lo, hi);
            }
        }
        [self.clone(), edge, interior]
    }
    pub fn shoot_span(&self) -> f32 {
        match self.species {
            Species::Konara => 0.61,
            Species::Arakashi => 0.57,
            Species::Sugi => 0.66,
            Species::Yamatsutsuji => 0.28,
        }
    }
}

/// The first two atlas rows show individual sun and shade leaves, the next
/// two show compounds. All share an attachment point on the lower edge.
pub const CELLS: usize = 4;
pub const ATTACH: f32 = 0.966;

#[derive(Clone, Copy)]
struct Limb {
    start: usize,
    count: usize,
    base: Vec3,
    radius: f32,
    order: u8,
    root: bool,
}

#[derive(Clone, Copy)]
struct Fan {
    /// Index of the last real branch segment supporting the twigs.
    anchor: usize,
    base: Vec3,
    tip: Vec3,
    span: f32,
    outward: Vec3,
    seed: u64,
}

#[derive(Default)]
struct Scaffold {
    bones: Vec<Segment>,
    limbs: Vec<Limb>,
    fans: Vec<Fan>,
}

pub struct Model {
    pub skeleton: Vec<Segment>,
    pub specimen: Specimen,
    pub asset: TreeAsset,
}

/// Immutable source of a single specimen. Construction is independent of
/// camera, target LOD and the order in which levels are exported.
pub struct Original {
    design: Design,
    tree: Scaffold,
    clusters: Vec<flush::Flush>,
    forms: Vec<flush::Form>,
}
impl Original {
    pub fn generate(design: &Design, cancelled: impl Fn() -> bool) -> Result<Self, Error> {
        design.validate()?;
        let tree = branches::grow(design);
        let mut clusters = Vec::with_capacity(tree.fans.len());
        for &fan in &tree.fans {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            clusters.push(flush::grow(design, fan, &tree.fans));
        }
        let forms = (0..flush::FORMS)
            .map(|id| flush::form(design, id))
            .collect();
        Ok(Self {
            design: design.clone(),
            tree,
            clusters,
            forms,
        })
    }
    pub fn leaves(&self) -> usize {
        self.clusters
            .iter()
            .flat_map(|f| &f.shoots)
            .flat_map(|s| &self.forms[s.form].twigs)
            .map(|b| b.leaves.len())
            .sum()
    }
    pub fn model(self, cancelled: impl Fn() -> bool) -> Result<Model, Error> {
        let mut specimen = Specimen::new(&self.design, &self.forms, &self.clusters, &cancelled)?;
        let level = |i| {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            mesh::build(&self, i)
        };
        let mut lods = [level(0)?, level(1)?, level(2)?];
        let Self {
            design, mut tree, ..
        } = self;
        let height = lods[0]
            .wood
            .vertices
            .iter()
            .map(|v| v.position.y())
            .fold(specimen.top(), f32::max);
        // A broad spray may overshoot its supporting stem. Fit all levels and
        // the authored skeleton to the height of the full crown exactly once.
        let scale = design.height_m / height;
        let fit = |v: Vec3| Vec3::new(v.x(), v.y() * scale, v.z());
        for l in &mut lods {
            for m in [&mut l.wood, &mut l.foliage] {
                for v in &mut std::sync::Arc::make_mut(m).vertices {
                    v.position = fit(v.position);
                    v.normal = Vec3::new(v.normal.x(), v.normal.y() / scale, v.normal.z())
                        .normalize_or_zero();
                    let [x, y, z, s] = v.tangent;
                    v.tangent =
                        crate::geometry::tangent_frame(v.normal, Vec3::new(x, y * scale, z), s);
                    let y = (v.position.y() / design.height_m).clamp(0., 1.);
                    v.wind[0] = y * y;
                }
            }
        }
        specimen.library.scale_y = scale;
        for (i, l) in lods[..2].iter_mut().enumerate() {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            l.foliage = specimen.library.expand(i)?.into();
        }
        for bone in &mut tree.bones {
            bone.tip = fit(bone.tip);
        }
        let collider = TrunkCollider {
            base: Vec3::ZERO,
            top: tree.bones[tree.limbs[0].count / 4].tip,
            radius: design.diameter_cm * 0.005,
        };
        Ok(Model {
            skeleton: tree.bones,
            specimen,
            asset: TreeAsset {
                material: design.species.key().to_owned(),
                lods,
                collider,
                height: design.height_m,
            },
        })
    }
}

pub fn grow(design: &Design, cancelled: impl Fn() -> bool) -> Result<Model, Error> {
    Original::generate(design, &cancelled)?.model(cancelled)
}

#[cfg(test)]
mod tests;
