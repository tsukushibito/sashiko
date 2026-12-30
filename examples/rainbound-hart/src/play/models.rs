//! Faceted, articulated stand-ins. Meshes and material instances are made once.
//! The simulation supplies contact positions, timing and the actual arrow targets.
use super::*;
use crate::{
    combat::{Enemy, Kind, Motion},
    game::{EVADE, EYE_HEIGHT, Hunter, SWING},
    trail::forward,
};
use sashiko_renderer_pbr::{
    material::{Materials, graph as ir},
    mesh::{MeshData, Meshes},
    pbr::{PbrVertex, Transform},
    scene::{MotionId, RenderObject},
};
use std::f32::consts::{PI, TAU};

mod beings;
mod hunter;
mod signs;

pub const MESHES: usize = 3;
const LIMIT: usize = 384;
const SIDES: usize = 10;
const UP: Vec3 = Vec3::Y;

#[derive(Clone, Copy)]
enum Shape {
    Round,
    Limb,
    Panel,
}
use Shape::*;

macro_rules! palette {
    ($($name:ident: $color:expr),+ $(,)?) => {
        #[derive(Clone, Copy)]
        enum Dye { $($name),+ }
        const COLORS: &[[f32; 3]] = &[$($color),+];
    };
}
palette! {
    Ink: [0.014,0.010,0.017],
    Hair: [0.027,0.019,0.024],
    Indigo: [0.028,0.102,0.192],
    Navy: [0.019,0.041,0.079],
    Cloth: [0.096,0.245,0.325],
    Cream: [0.81,0.692,0.51],
    Ochre: [0.53,0.298,0.079],
    Leather: [0.146,0.051,0.018],
    Skin: [0.58,0.295,0.147],
    Red: [0.63,0.049,0.019],
    Steel: [0.43,0.53,0.57],
    Clay: [0.182,0.083,0.045],
    Loam: [0.084,0.045,0.023],
    Moss: [0.21,0.346,0.03],
    Ivory: [0.89,0.88,0.81],
    Pearl: [0.69,0.72,0.69],
    Horn: [0.54,0.415,0.265],
    Knot: [1.,0.065,0.004],
    Water: [0.027,0.31,0.47],
    Foam: [0.33,0.91,1.],
}
use Dye::*;

/// Revolve a short profile with separate face normals to keep the silhouettes crisp.
fn mesh(shape: Shape) -> Result<MeshData> {
    let (n, profile): (usize, &[(f32, f32)]) = match shape {
        Round => (
            SIDES,
            &[
                (-1., 0.22),
                (-0.78, 0.64),
                (-0.32, 0.96),
                (0.27, 0.97),
                (0.78, 0.66),
                (1., 0.22),
            ],
        ),
        Limb => (8, &[(-1., 0.91), (-0.81, 1.), (0.9, 0.66), (1., 0.56)]),
        Panel => (4, &[(-1., 1.32), (-0.88, 1.414), (0.88, 1.414), (1., 1.32)]),
    };
    let point = |(y, r): (f32, f32), i: usize| {
        let (s, c) = ((i as f32 + 0.5) * TAU / n as f32).sin_cos();
        Vec3::new(c * r, y, s * r)
    };
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut face = |points: &[Vec3]| -> Result<()> {
        let offset = vertices.len() as u32;
        let t = (points[1] - points[0]).normalize_or_zero();
        let normal = t.cross(points[2] - points[0]).normalize_or_zero();
        for &p in points {
            vertices.push(PbrVertex::new(
                p.into(),
                normal.into(),
                [t.x(), t.y(), t.z(), 1.],
                [0.; 2],
            )?);
        }
        for i in 2..points.len() as u32 {
            indices.extend([offset, offset + i - 1, offset + i]);
        }
        Ok(())
    };
    for i in 0..n {
        for pair in profile.windows(2) {
            face(&[
                point(pair[0], i),
                point(pair[1], i),
                point(pair[1], i + 1),
                point(pair[0], i + 1),
            ])?;
        }
    }
    let mut end: Vec<_> = (0..n).map(|i| point(profile[0], i)).collect();
    face(&end)?;
    end.clear();
    end.extend((0..n).rev().map(|i| point(*profile.last().unwrap(), i)));
    face(&end)?;
    Ok(MeshData::surface(&vertices, &indices)?)
}

pub struct Models {
    palette: Vec<RenderObject>,
    draws: Vec<(usize, RenderObject)>,
}

impl Models {
    pub fn prepare(
        meshes: &mut Meshes,
        materials: &mut Materials,
    ) -> Result<(Vec<RenderObject>, Self)> {
        let shapes = [
            meshes.create(mesh(Round)?)?,
            meshes.create(mesh(Limb)?)?,
            meshes.create(mesh(Panel)?)?,
        ];
        let mut palette = Vec::new();
        for (index, &base) in COLORS.iter().enumerate() {
            let shine = [Dye::Water, Dye::Steel, Dye::Foam]
                .iter()
                .any(|&d| d as usize == index);
            let surface = ir::Material::dielectric()
                .base_color(base)
                .roughness(if shine { 0.22 } else { 0.78 })
                .with_coverage(ir::Coverage {
                    double_sided: true,
                    ..Default::default()
                });
            let handle = materials.create_pbr(surface, &[])?;
            for &shape in &shapes {
                let mut object = RenderObject::new(shape, handle);
                object.casts_shadow = true;
                palette.push(object);
            }
        }
        let prepared = palette
            .iter()
            .copied()
            .cycle()
            .take(LIMIT)
            .enumerate()
            .map(|(i, o)| o.with_motion(motion(i as u64)))
            .collect();
        Ok((
            prepared,
            Self {
                palette,
                draws: Vec::with_capacity(LIMIT),
            },
        ))
    }

    pub fn pose(&mut self, world: &mut TerrainRenderer, prefix: usize, game: &Game) -> Result<()> {
        self.draws.clear();
        let mut art = Art {
            models: self,
            id: 0,
            right: Vec3::X,
            front: -Vec3::Z,
            shadow: true,
        };
        let h = &game.hunter;
        let coverage = hunter_coverage((game.view.eye - h.feet - UP * EYE_HEIGHT).length());
        if coverage != 0 {
            art.actor(0, h.facing);
            art.hunter(h, game.view.pitch, &world.ground)?;
            if coverage != u8::MAX {
                // The hair, bow, arrows and coat must use the same screen
                // samples. Keep the rest of the cast and the HUD opaque.
                for (_, part) in &mut art.models.draws {
                    part.transform = part.transform.with_lod_coverage(coverage, false);
                }
            }
        }
        for (i, foe) in game.foes.iter().enumerate() {
            if (foe.hp == 0 && foe.motion != Motion::Peace)
                || foe.feet.distance_squared(h.feet) > 85. * 85.
            {
                continue;
            }
            art.actor(128 + i as u64 * 128, foe.yaw);
            match foe.kind {
                Kind::Straw => art.straw(foe)?,
                Kind::Hound | Kind::Hart => art.beast(foe, game.ticks)?,
                Kind::Mud | Kind::Warrior => art.spirit(foe, game.ticks)?,
            }
        }
        art.signs(game)?;
        // Sorting by the immutable mesh/material pair lets the renderer batch
        // adjacent parts. Motion IDs remain attached to the original joints.
        self.draws.sort_unstable_by_key(|(key, _)| *key);
        world.objects.truncate(prefix);
        world.objects.extend(self.draws.iter().map(|&(_, o)| o));
        Ok(())
    }
}

fn hunter_coverage(distance: f32) -> u8 {
    let t = ((distance - 0.4) / 0.84).clamp(0., 1.);
    (255. * t * t * (3. - 2. * t)).round() as u8
}

fn motion(id: u64) -> MotionId {
    MotionId {
        instance: (1 << 52) + id,
        generation: 0,
    }
}

struct Art<'a> {
    models: &'a mut Models,
    id: u64,
    right: Vec3,
    front: Vec3,
    shadow: bool,
}

impl Art<'_> {
    fn actor(&mut self, id: u64, yaw: f32) {
        self.id = id;
        self.front = forward(yaw);
        self.right = self.front.cross(UP);
        self.shadow = true;
    }

    fn piece(&mut self, shape: Shape, dye: Dye, center: Vec3, xyz: [Vec3; 3]) -> Result<()> {
        if self.models.draws.len() == LIMIT {
            return Err("actor draw budget exceeded".into());
        }
        let key = (dye as usize) * MESHES + shape as usize;
        let mut part = self.models.palette[key];
        let [x, y, z] = xyz;
        part.transform = Transform::new(std::array::from_fn(|i| [x[i], y[i], z[i], center[i]]))?;
        part.casts_shadow = self.shadow;
        self.models
            .draws
            .push((key, part.with_motion(motion(self.id))));
        self.id += 1;
        Ok(())
    }

    fn ball(&mut self, c: Dye, p: Vec3, [x, y, z]: [f32; 3]) -> Result<()> {
        self.piece(Round, c, p, [self.right * x, UP * y, -self.front * z])
    }

    fn panel(&mut self, c: Dye, p: Vec3, [x, y, z]: [f32; 3]) -> Result<()> {
        self.piece(Panel, c, p, [self.right * x, UP * y, -self.front * z])
    }

    fn rod(&mut self, c: Dye, a: Vec3, b: Vec3, radius: f32) -> Result<()> {
        self.taper(c, a, b, radius, radius)
    }

    fn taper(&mut self, c: Dye, a: Vec3, b: Vec3, width: f32, depth: f32) -> Result<()> {
        let axis = (b - a).normalize_or_zero();
        if axis == Vec3::ZERO {
            self.id += 1;
            return Ok(());
        }
        let side = if axis.dot(self.right).abs() > 0.95 {
            self.front
        } else {
            self.right
        };
        let back = side.cross(axis).normalize_or_zero();
        let right = axis.cross(back);
        self.piece(
            Limb,
            c,
            (a + b) * 0.5,
            [right * width, (b - a) * 0.5, back * depth],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::hunter_coverage;

    #[test]
    fn the_whole_hunter_fades_smoothly_as_the_eye_approaches_his_head() {
        assert_eq!(hunter_coverage(0.2), 0);
        let mut previous = 0u8;
        for cm in 40..=125 {
            let next = hunter_coverage(cm as f32 * 0.01);
            assert!((previous..=previous.saturating_add(5)).contains(&next));
            previous = next;
        }
        assert_eq!(previous, 255);
        assert_eq!(hunter_coverage(2.65), 255);
    }
}
