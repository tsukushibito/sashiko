//! Authoring master for a single open-grown Pinus densiflora. Geometry is
//! built directly in metres. No billboard, canopy bake or runtime LOD budget
//! participates in the construction of the master.
pub mod bark;
mod crown;
mod fracture;
pub mod game;
mod ground;
mod junction;
mod periderm;
mod scales;
mod shoot;
mod wood;

use crate::{
    Error, Mesh, Vec3, Vertex,
    geometry::{radial, tangent_frame},
    mix, unit,
};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

pub const PRESET: &str = "akamatsu-master";
pub const MEADOW: &str = "akamatsu-meadow";

/// One source of truth for design validation, the inspector and CLI presets.
macro_rules! parameters {
    ($($(#[$attr:meta])* $id:ident $field:ident $value:literal [$min:expr, $max:expr]),+ $(,)?) => {
        #[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
        #[serde(deny_unknown_fields)]
        pub struct Design {
            pub akamatsu_version: u32,
            pub seed: u64,
            $($(#[$attr])* pub $field: f32,)+
        }
        impl Default for Design {
            fn default() -> Self {
                Self { akamatsu_version: 1, seed: 42, $($field: $value,)+ }
            }
        }

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Parameter { $($id,)+ }
        impl Parameter {
            pub const ALL: &'static [Self] = &[$(Self::$id,)+];
            pub fn range(self) -> [f32; 2] {
                match self { $(Self::$id => [$min, $max],)+ }
            }
            pub fn value(self, design: &Design) -> f32 {
                match self { $(Self::$id => design.$field,)+ }
            }
            pub fn set(self, design: &mut Design, value: f32) -> Result<(), Error> {
                let [min, max] = self.range();
                if !(min..=max).contains(&value) {
                    return Err(Error::Invalid(self.key()));
                }
                match self { $(Self::$id => design.$field = value,)+ }
                Ok(())
            }
            pub fn key(self) -> &'static str {
                match self { $(Self::$id => stringify!($field),)+ }
            }
        }
    };
}

fn vertical(value: &f32) -> bool {
    *value == 0.
}
parameters! {
    Height height_m 10.4 [6., 17.],
    Diameter diameter_cm 58. [26., 95.],
    Lean lean_m 2.18 [-3., 3.],
    Bend bend 0.85 [0., 1.5],
    Spread spread_m 12.3 [5., 16.],
    Base crown_base 0.405 [0.24, 0.61],
    Ramification ramification 1. [0.5, 1.35],
    Density density 1. [0.4, 1.6],
    Length needle_cm 9.6 [6., 13.],
    Old old_fraction 0.055 [0., 0.36],
    Cones cones 1. [0., 2.],
    Flare root_spread 1. [0.55, 1.5],
    #[serde(default,skip_serializing_if="vertical")]
    Layering layering 0. [0.,1.],
    #[serde(default,skip_serializing_if="vertical")]
    Scaffold scaffold 0. [0.,1.],
}

impl Design {
    /// A shorter, broad open crown and a leaning bole for the sunlit
    /// meadow. The original studio master keeps its own proportions.
    pub fn meadow() -> Self {
        Self {
            height_m: 9.1,
            diameter_cm: 83.,
            lean_m: 2.44,
            bend: 0.76,
            spread_m: 13.55,
            crown_base: 0.31,
            ramification: 1.08,
            density: 1.13,
            needle_cm: 9.3,
            layering: 1.,
            scaffold: 1.,
            ..Self::default()
        }
    }

    pub fn validate(&self) -> Result<(), Error> {
        if self.akamatsu_version != 1 {
            return Err(Error::Invalid("akamatsu_version"));
        }
        for &p in Parameter::ALL {
            let [min, max] = p.range();
            if !(min..=max).contains(&p.value(self)) {
                return Err(Error::Invalid(p.key()));
            }
        }
        Ok(())
    }
}

/// Separate surfaces allow the same geometry and texel coordinates to be
/// inspected in the studio and exported as ordinary opaque glTF primitives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Root,
    Bole,
    Limb,
    Scale,
    Needle,
    OuterBark,
    Soil,
    Granite,
}

impl Surface {
    pub const ALL: [Self; 8] = [
        Self::Root,
        Self::Bole,
        Self::Limb,
        Self::Scale,
        Self::Needle,
        Self::OuterBark,
        Self::Soil,
        Self::Granite,
    ];

    pub fn is_site(self) -> bool {
        matches!(self, Self::Soil | Self::Granite)
    }
}

pub struct Part {
    pub surface: Surface,
    pub mesh: Mesh,
}

/// The world-space basis and base of a short shoot. Each basis vector
/// includes its scale. glTF and the editor use the same column vectors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub axes: [Vec3; 3],
    pub base: Vec3,
}
impl Placement {
    pub fn point(self, p: Vec3) -> Vec3 {
        self.base + self.axes[0] * p.x() + self.axes[1] * p.y() + self.axes[2] * p.z()
    }
    pub fn columns(self) -> [[f32; 4]; 4] {
        let [x, y, z] = self.axes.map(|a| [a.x(), a.y(), a.z(), 0.]);
        [x, y, z, [self.base.x(), self.base.y(), self.base.z(), 1.]]
    }
}

/// A distinct spray, including the two-needle fascicles and their sheaths.
/// All instances share these meshes, from camera passes to shadow passes.
pub struct Shoot {
    pub parts: Vec<Part>,
    pub placements: Vec<Placement>,
    pub pairs: usize,
    pub bud: Vec3,
}

pub const VARIANTS: usize = 64;
const CONE_VARIANTS: usize = 5;
// Leave room for another complete root or branch. Longer trunk sweeps
// split on a ring. glTF can then address vertices with 16-bit indices.
const PART_LIMIT: usize = 55_000;

#[derive(Default, Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Counts {
    pub shoots: usize,
    pub pairs: usize,
    pub cones: usize,
    pub dead_limbs: usize,
    pub bark_plates: usize,
}

#[derive(Default)]
pub struct Model {
    pub parts: Vec<Part>,
    pub shoots: Vec<Shoot>,
    /// Authoring topology only. The game cooker samples the final, fitted
    /// surfaces through these spans without inferring branches from triangles.
    pub topology: game::Topology,
    pub counts: Counts,
    /// Branch, bud and cone inspection points selected on actual geometry.
    pub branch: Vec3,
    pub bud: Vec3,
    pub cone: Option<Vec3>,
    pub bark: Vec3,
    /// Fixed patch on the nominal bole, before relief or peeling. Changing
    /// the skin must not change the cameras used for comparisons.
    pub bark_patch: Vec3,
    pub bark_axis: Vec3,
    pub roots: Vec3,
    pub min: Vec3,
    pub max: Vec3,
}

impl Model {
    pub fn triangles(&self) -> usize {
        self.surfaces()
            .map(|(part, copies)| copies * part.mesh.indices.len() / 3)
            .sum()
    }
    /// Unique mesh storage for the tree (the study ground is not exported).
    pub fn surfaces(&self) -> impl Iterator<Item = (&Part, usize)> {
        self.parts
            .iter()
            .filter(|p| !p.surface.is_site())
            .map(|p| (p, 1))
            .chain(
                self.shoots
                    .iter()
                    .flat_map(|s| s.parts.iter().map(|p| (p, s.placements.len()))),
            )
    }
    pub fn height(&self) -> f32 {
        self.max.y()
    }
    fn mesh_index(&mut self, surface: Surface) -> usize {
        // Start a new primitive *between* organs. This bounds upload sizes
        // and skin dispatches without dropping a single branch or needle.
        self.parts
            .iter()
            .rposition(|p| p.surface == surface && p.mesh.vertices.len() < PART_LIMIT)
            .unwrap_or_else(|| {
                self.parts.push(Part {
                    surface,
                    mesh: Mesh::default(),
                });
                self.parts.len() - 1
            })
    }

    fn mesh(&mut self, surface: Surface) -> &mut Mesh {
        let i = self.mesh_index(surface);
        &mut self.parts[i].mesh
    }
}

/// Close-up anchor, stem axis and outward normal on the nominal bole.
/// Reproduce the authoring view without building the tree or sampling relief.
pub fn bark_view(d: &Design) -> (Vec3, Vec3, Vec3) {
    let section = wood::stem(d, 1.55 / d.height_m);
    let axis = (wood::stem(d, 1.57 / d.height_m).p - wood::stem(d, 1.53 / d.height_m).p)
        .normalize_or_zero();
    let toward_sun = Vec3::new(-0.45, 0., 1.);
    let outward = (toward_sun - axis * axis.dot(toward_sun)).normalize_or_zero();
    (section.p + outward * section.r, axis, outward)
}

pub fn generate(d: &Design, cancelled: impl Fn() -> bool) -> Result<Model, Error> {
    grow(d, cancelled, ground::build)
}

fn grow(
    d: &Design,
    cancelled: impl Fn() -> bool,
    roots: fn(&mut Model, &Design, &mut junction::Collars),
) -> Result<Model, Error> {
    d.validate()?;
    let check = || {
        if cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    };
    check()?;
    let mut model = Model {
        shoots: (0..VARIANTS)
            .map(|i| shoot::variant(d, i))
            .chain((0..CONE_VARIANTS).map(|i| scales::cone(seed(d.seed, 9000 + i))))
            .collect(),
        ..Model::default()
    };
    let mut collars = wood::bole(&mut model, d);
    check()?;
    roots(&mut model, d, &mut collars);
    check()?;
    crown::build(&mut model, d, &mut collars, &check)?;
    check()?;
    collars.finish(&mut model, d.seed, &check)?;
    model.topology.compact(&mut model.shoots);
    for part in model.parts.iter().filter(|p| !p.surface.is_site()) {
        check()?;
        for v in &part.mesh.vertices {
            for i in 0..3 {
                model.min[i] = model.min[i].min(v.position[i]);
                model.max[i] = model.max[i].max(v.position[i]);
            }
        }
    }
    for shoot in &model.shoots {
        check()?;
        for placement in &shoot.placements {
            for v in shoot.parts.iter().flat_map(|p| &p.mesh.vertices) {
                let p = placement.point(v.position);
                for i in 0..3 {
                    model.min[i] = model.min[i].min(p[i]);
                    model.max[i] = model.max[i].max(p[i]);
                }
            }
        }
    }
    Ok(model)
}

fn seed(parent: u64, slot: usize) -> u64 {
    mix(parent ^ (slot as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15))
}
fn signed(id: u64, stream: u64) -> f32 {
    unit(id, stream) * 2. - 1.
}
fn flat(angle: f32) -> Vec3 {
    Vec3::new(angle.cos(), 0., angle.sin())
}
fn blend(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    a + (b - a) * t
}
fn vertex(p: Vec3, n: Vec3, du: Vec3, uv: [f32; 2], sign: f32) -> Vertex {
    Vertex {
        position: p,
        normal: n,
        uv,
        tangent: tangent_frame(n, du, sign),
        wind: [
            (p.y() / 10.).clamp(0., 1.),
            (p.x().hypot(p.z()) / 5.).min(1.),
        ],
    }
}
fn join(mesh: &mut Mesh, a: u32, b: u32) {
    mesh.indices.extend([a, a + 1, b, b, a + 1, b + 1]);
}

#[cfg(test)]
mod tests;
