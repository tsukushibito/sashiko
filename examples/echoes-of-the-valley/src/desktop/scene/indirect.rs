//! One opaque scene for the whole playable valley. Tile residency and raster
//! LOD changes therefore don't invalidate a moving probe's lighting history.
use super::*;
use sashiko_renderer_pbr::ddgi::{DdgiSky, DdgiTracking, DdgiVolume, WindowProbes};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::desktop) enum Lighting {
    Off,
    #[default]
    Auto,
    Directional,
    Approximate,
}

impl Lighting {
    pub(in crate::desktop) fn parse(force: bool, approx: bool, off: bool) -> Result<Self> {
        match (force, approx, off) {
            (false, false, false) => Ok(Self::default()),
            (true, false, false) => Ok(Self::Directional),
            (false, true, false) => Ok(Self::Approximate),
            (false, false, true) => Ok(Self::Off),
            _ => Err("choose one of --ddgi, --ddgi-approx or --no-ddgi".into()),
        }
    }
}

#[derive(Default)]
struct Geometry {
    triangles: Vec<[[f32; 3]; 3]>,
    materials: Vec<u8>,
}

impl Geometry {
    fn add(&mut self, points: [Vec3; 3], rgb: [f32; 3]) {
        let [a, b, c] = points;
        let n = (b - a).cross(c - a).normalize_or_zero();
        if n == Vec3::ZERO {
            return;
        }
        self.triangles.push(points.map(Vec3::to_array));
        let [x, y, z] = n.to_array();
        let [r, g, b] = rgb;
        self.materials.extend(
            [x, y, z, 0., r, g, b, 0.]
                .into_iter()
                .flat_map(f32::to_le_bytes),
        );
    }

    // Low-poly hull matching the radii and center of the collision ellipsoid.
    fn rock(&mut self, t: Transform) {
        let ring = [
            [0.71, 0.27, 0.],
            [0., 0.27, 0.4],
            [-0.71, 0.27, 0.],
            [0., 0.27, -0.4],
        ];
        for i in 0..4 {
            let (a, b) = (ring[i], ring[(i + 1) % 4]);
            for face in [[b, a, [0., 0.59, 0.]], [a, b, [0., -0.05, 0.]]] {
                self.add(face.map(|p| Vec3::from_array(t.transform_point(p))), STONE);
            }
        }
    }

    // Fit a closed hull to the coarsest leaf cards. Their off-centre
    // spread and the planted yaw matter along the edge of a stand. Leave
    // gaps at the tips and corners instead of sealing a solid canopy box.
    fn tree(&mut self, t: Transform, leaves: Bounds, radius: f32) {
        // Radius relative to the full card span. A solid hull at 0.5
        // seals the holes between needles. At 0.34 the projected area
        // averages about 70% of the opaque sugi shadow mesh.
        const CROWN_RADIUS: f32 = 0.34;
        const BARK: [f32; 3] = [0.16, 0.085, 0.045];
        const NEEDLES: [f32; 3] = [0.065, 0.15, 0.045];
        let point = |p| Vec3::from_array(t.transform_point(p));
        let [x, _, z] = leaves.center();
        let [lo_x, bottom, lo_z] = leaves.min();
        let [hi_x, top, hi_z] = leaves.max();
        let waist = bottom + (top - bottom) * 0.36;
        let tip = point([x, top, z]);
        let base = point([x, bottom, z]);
        let ring = [
            [1., 0.],
            [0.5, 0.866],
            [-0.5, 0.866],
            [-1., 0.],
            [-0.5, -0.866],
            [0.5, -0.866],
        ]
        .map(|[a, b]| {
            point([
                x + a * (hi_x - lo_x) * CROWN_RADIUS,
                waist,
                z + b * (hi_z - lo_z) * CROWN_RADIUS,
            ])
        });
        for i in 0..6 {
            let (a, b) = (ring[i], ring[(i + 1) % 6]);
            self.add([b, a, tip], NEEDLES);
            self.add([a, b, base], NEEDLES);
        }
        // A tapered trunk reaches inside the crown. Close both ends so
        // back-face classification works even on a sloped forest floor.
        let stem = |y, r: f32| [[-r, -r], [r, -r], [r, r], [-r, r]].map(|[a, b]| point([a, y, b]));
        let low = stem(-radius, radius * 0.88);
        let high = stem(waist, radius * 0.50);
        for i in 0..4 {
            let j = (i + 1) % 4;
            self.add([low[j], low[i], high[i]], BARK);
            self.add([low[j], high[i], high[j]], BARK);
        }
        for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
            self.add([low[a], low[b], low[c]], BARK);
            self.add([high[c], high[b], high[a]], BARK);
        }
    }

    fn build(world: &View, layout: &Layout) -> Result<(Self, usize)> {
        let mut geo = Self::default();
        let mut trees = Vec::new();
        let leaves = |id| {
            world
                .lib
                .meshes
                .source_bounds(world.palette.canopy_mesh(id))
        };
        for i in 0..25 {
            let region = cell(i);
            let terrain = grid(region, layout);
            for face in terrain.triangles() {
                geo.add(
                    face.map(|j| terrain.vertices()[j as usize]),
                    [0.32, 0.22, 0.13],
                );
            }
            for prop in layout.scenery(region) {
                let t = pose(prop.position, prop.size, prop.yaw);
                match prop.kind {
                    Prop::Boulder => geo.rock(t),
                    Prop::Tree | Prop::Fir => trees.push((
                        t,
                        leaves(prop.tree.map(|tree| tree.prototype))?,
                        prop.tree.map_or(DEFAULT_TRUNK_RADIUS, |tree| tree.radius),
                    )),
                    Prop::Bush | Prop::Fern => {}
                }
            }
        }
        for &item in layout.items() {
            let t = pose(layout.position(item), item.size(), item.yaw());
            match item.prop {
                Prop::Boulder => geo.rock(t),
                Prop::Tree | Prop::Fir => {
                    let tree = (item.prop == Prop::Fir).then_some(trees::AUTHORED_FIR);
                    trees.push((
                        t,
                        leaves(tree)?,
                        layout
                            .trunk_radius(item.prop)
                            .unwrap_or(DEFAULT_TRUNK_RADIUS),
                    ));
                }
                Prop::Bush | Prop::Fern => {}
            }
        }
        // Skip the terrain skirts and the distant perimeter. The remaining
        // static landmarks use the same indexed PBR positions as the camera.
        for obj in world.landscape[25..].iter().map(|v| v.o) {
            if obj.mesh == world.palette.ridge.mesh {
                continue;
            }
            let data = world.lib.meshes.geometry(obj.mesh)?;
            for face in data.index_bytes().as_chunks::<12>().0 {
                let vertices = std::array::from_fn(|i| {
                    let index = u32::from_le_bytes(face.as_chunks::<4>().0[i]) as usize;
                    let start = index * data.vertex_stride() as usize;
                    let bytes = &data.vertex_bytes()[start..start + 12];
                    let p =
                        std::array::from_fn(|j| f32::from_le_bytes(bytes.as_chunks::<4>().0[j]));
                    Vec3::from_array(obj.transform.transform_point(p))
                });
                geo.add(vertices, STONE);
            }
        }
        // Give placement priority to real receivers, especially the ground.
        // The approximate tree hulls should block rays, not attract probes to
        // invented surfaces. Clearance and visibility still trace the full TLAS.
        let receivers = geo.triangles.len();
        geo.triangles.reserve(24 * trees.len());
        geo.materials.reserve(24 * 32 * trees.len());
        for (t, leaves, radius) in trees {
            geo.tree(t, leaves, radius);
        }
        Ok((geo, receivers))
    }
}

// A constant unobstructed hemisphere integrates to pi times its radiance.
pub(super) fn sky(scale: f32) -> DdgiSky {
    DdgiSky::UpperHemisphere(SKY_UP.map(|v| v * scale / std::f32::consts::PI))
}
const STONE: [f32; 3] = [0.23, 0.16, 0.11];
pub(super) fn prepare(
    mode: Lighting,
    renderer: &mut WindowRenderer,
    world: &mut View,
    layout: &Layout,
) -> Result<Option<WindowProbes>> {
    if mode == Lighting::Off {
        return Ok(None);
    }
    let supported = WindowProbes::supported(renderer)?;
    if !supported {
        if mode == Lighting::Auto {
            return Ok(None);
        }
        return Err("DDGI requires hardware ray queries".into());
    }
    let near = DdgiVolume::new([-22., -8., -22.], [22., 8., 22.], [12, 5, 12])?;
    let tracking = DdgiTracking::new(near, 96, Some((6, 48)), true)?;
    let tracking = if mode == Lighting::Approximate {
        tracking.with_regional_history()
    } else {
        tracking.with_rough_reflections()
    };
    let (geometry, receivers) = Geometry::build(world, layout)?;
    Ok(Some(WindowProbes::prepare(
        renderer,
        world.assets(),
        tracking,
        &geometry.triangles,
        receivers,
        &geometry.materials,
    )?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diffuse_sky_matches_the_open_ground_reference() {
        let DdgiSky::UpperHemisphere([r, g, b]) = sky(SKY_SCALE) else {
            panic!()
        };
        let lux = std::f32::consts::PI * (r * 0.2126 + g * 0.7152 + b * 0.0722);
        assert!((lux - 13_326.).abs() < 0.01);
    }

    #[test]
    fn mode_selection_is_unambiguous() {
        assert_eq!(Lighting::default(), Lighting::Auto);
        let parse = Lighting::parse;
        assert_eq!(parse(false, false, false).unwrap(), Lighting::Auto);
        assert_eq!(parse(true, false, false).unwrap(), Lighting::Directional);
        assert_eq!(parse(false, true, false).unwrap(), Lighting::Approximate);
        assert_eq!(parse(false, false, true).unwrap(), Lighting::Off);
        assert!(parse(true, true, false).is_err());
        assert!(parse(false, true, true).is_err());
        assert!(parse(true, false, true).is_err());
    }

    #[test]
    fn tree_occluders_are_closed_with_outward_normals() {
        let mut geo = Geometry::default();
        let leaves = Bounds::new([-1., 4., -0.8], [1.4, 8., 0.8]).unwrap();
        let t = pose(Vec3::new(1., 2., 3.), Vec3::new(1.4, 1.6, 0.8), 1.15);
        geo.tree(t, leaves, 0.11);
        assert_eq!(geo.triangles.len(), 24);
        for (part, center) in [[0.2, 5.5, 0.], [0., 1., 0.]].into_iter().enumerate() {
            let center = Vec3::from_array(t.transform_point(center));
            let faces = &geo.triangles[12 * part..12 * (part + 1)];
            for &face in faces {
                let [a, b, c] = face.map(Vec3::from_array);
                assert!((b - a).cross(c - a).dot(a - center) > 0.);
                for i in 0..3 {
                    let reversed = |f: &&[[f32; 3]; 3]| {
                        (0..3).any(|j| f[j] == face[(i + 1) % 3] && f[(j + 1) % 3] == face[i])
                    };
                    assert_eq!(faces.iter().filter(reversed).count(), 1);
                }
            }
        }
    }

    #[test]
    fn opaque_hits_use_upward_terrain_and_outward_rock_normals() {
        let mut scene = Geometry::default();
        let terrain = grid(cell(0), &Layout::default());
        let face = terrain.triangles()[0];
        scene.add(face.map(|i| terrain.vertices()[i as usize]), STONE);
        scene.add([Vec3::ZERO; 3], STONE);
        scene.rock(Transform::IDENTITY);
        assert_eq!(scene.triangles.len(), 9);
        assert_eq!(scene.materials.len(), 9 * 32);
        for (i, record) in scene.materials.as_chunks::<32>().0.iter().enumerate() {
            let normal = Vec3::from_array(std::array::from_fn(|j| {
                f32::from_le_bytes(record.as_chunks::<4>().0[j])
            }));
            assert!((normal.length() - 1.).abs() < 1e-5);
            if i == 0 {
                assert!(normal.y() > 0.);
            } else {
                let p = Vec3::from_array(scene.triangles[i][0]);
                assert!(normal.dot(p - Vec3::Y * 0.27) > 0.);
            }
        }
    }
}
