//! One opaque scene for the whole playable valley. Tile residency and raster
//! LOD changes therefore don't invalidate a moving probe's lighting history.
use super::*;
use sashiko_renderer::{
    core::{
        capacity::{GraphRequirements, ResourceClass, WorkingSet},
        d3d12::D3D12RayQueryInstance,
        graph::{BufferDesc, ImageView, ResourceKey},
    },
    ddgi::{
        DdgiBuffers, DdgiCamera, DdgiLighting, DdgiObservation, DdgiPlacement, DdgiTracking,
        DdgiVolume, PreparedDdgi,
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::desktop) enum Lighting {
    #[default]
    Off,
    Auto,
    Directional,
    Approximate,
}

impl Lighting {
    pub(in crate::desktop) fn parse(force: bool, approx: bool, off: bool) -> Result<Self> {
        match (force, approx, off) {
            (false, false, false) => Ok(Self::Auto),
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

    fn build(world: &View, layout: &Layout) -> Result<Self> {
        let mut geo = Self::default();
        for i in 0..25 {
            let region = cell(i);
            let terrain = grid(region, layout);
            for face in terrain.triangles() {
                geo.add(
                    face.map(|j| terrain.vertices()[j as usize]),
                    [0.32, 0.22, 0.13],
                );
            }
            for (item, rule) in layout.generated(region) {
                if Prop::from_asset(&rule.asset) == Some(Prop::Boulder) {
                    let [x, z] = item.xz;
                    geo.rock(pose(
                        Vec3::new(x, layout.height(x, z), z),
                        Vec3::ONE * item.scale,
                        item.yaw,
                    ));
                }
            }
        }
        for &item in layout.items() {
            if item.prop == Prop::Boulder {
                geo.rock(pose(layout.position(item), item.size(), item.yaw()));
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
        Ok(geo)
    }
}

// Upward-facing sky-light.hdr16 texel in the shipped environment, scaled
// by 5800 nits per unit and divided by pi. The DDGI tracer applies this
// ambient term at opaque hits, not as an additional direct light.
const SKY: [f32; 3] = [310., 540., 1330.];
const STONE: [f32; 3] = [0.23, 0.16, 0.11];
const NAMES: [&str; 4] = [
    "valley surfaces",
    "valley placement",
    "valley irradiance",
    "valley convergence",
];
const IMAGE: &str = "valley DDGI";

pub(super) struct Probes {
    plan: PreparedDdgi,
    tracking: DdgiTracking,
    persistent: [ResourceKey; 4],
    previous: Option<([f32; 3], u64)>,
    frame: u32,
}

impl Probes {
    pub(super) fn prepare(
        mode: Lighting,
        renderer: &mut WindowRenderer,
        world: &mut View,
        layout: &Layout,
    ) -> Result<Option<Self>> {
        if mode == Lighting::Off {
            return Ok(None);
        }
        let rt = renderer.runtime_info();
        let supported = if let Some(vk) = rt.as_vulkan() {
            vk.ray_query_enabled()
        } else {
            rt.as_d3d12()
                .ok_or("expected D3D12")?
                .supports_ray_query()?
        };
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
        let Geometry {
            triangles,
            materials,
        } = Geometry::build(world, layout)?;
        let placement = DdgiPlacement::tracked(tracking, &triangles)?;
        let scene = if let Some(vk) = rt.as_vulkan() {
            sashiko_lighting::build_opaque_ray_query_scene(vk, &triangles)?.0
        } else {
            let dx = rt.as_d3d12().ok_or("expected D3D12")?;
            let mesh = dx.build_ray_query_mesh(&triangles)?;
            dx.build_ray_query_scene(&[D3D12RayQueryInstance {
                mesh: &mesh,
                material_offset: 0,
                transform: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
            }])?
        };
        let plan = PreparedDdgi::new(scene, &placement, 1)?;
        let sizes = [
            materials.len() as u64,
            placement.initial_data().len() as u64,
            tracking.atlas_bytes(),
            tracking.convergence_bytes(),
        ];
        let [w, h] = tracking.image_extent();
        #[cfg(feature = "capture")]
        eprintln!(
            "DDGI {mode:?} triangles {} probes {} updates {} bytes {sizes:?} publication {w}x{h}",
            triangles.len(),
            tracking.probes(),
            tracking.updates()
        );
        let uploads =
            usize::try_from(sizes.into_iter().max().unwrap().max(tracking.frame_bytes()))?;
        renderer.prepare_scene_with_passes(world.assets(), |p| {
            for size in sizes {
                p.add_working_set(WorkingSet {
                    resources: &[ResourceClass::Buffer {
                        desc: BufferDesc { size },
                        count: 1,
                    }],
                    ..Default::default()
                })?;
            }
            for size in [tracking.frame_bytes(), plan.ray_bytes()] {
                p.reserve_buffer(BufferDesc { size }, 1)?;
            }
            p.reserve_transient_image(IMAGE, ImageDesc::rgba16_float(w, h))?;
            p.add_graph_requirements(GraphRequirements {
                resources: 6,
                initial_ranges: 4,
                passes: 1,
                accesses: 1,
                name_bytes: 256,
                upload_bytes: uploads,
                ..Default::default()
            })?;
            for (name, program) in plan.update_programs().chain([plan.publication_program()]) {
                p.reserve_dispatch(name, program)?;
            }
            Ok(())
        })?;
        let zero = vec![0; sizes[2].max(sizes[3]) as usize];
        let persistent = [
            renderer.upload_buffer(NAMES[0], &materials)?,
            renderer.upload_buffer(NAMES[1], placement.initial_data())?,
            renderer.upload_buffer(NAMES[2], &zero[..sizes[2] as usize])?,
            renderer.upload_buffer(NAMES[3], &zero[..sizes[3] as usize])?,
        ];
        Ok(Some(Self {
            plan,
            tracking,
            persistent,
            previous: None,
            frame: 0,
        }))
    }

    pub(super) fn update(
        &mut self,
        frame: &mut Frame<'_>,
        sun: Sun,
        tick: u64,
    ) -> Result<ImageView> {
        let camera = frame.scene_view().camera;
        let current = camera.eye();
        let (previous, last) = self.previous.unwrap_or((current, tick));
        let mut import = |i: usize| frame.import_buffer(NAMES[i], self.persistent[i]);
        let [world, placement, atlas, convergence] =
            [import(0)?, import(1)?, import(2)?, import(3)?];
        let g = frame.graph();
        let config = self.tracking;
        let b = DdgiBuffers {
            world,
            placement,
            atlas,
            frame: g.buffer(
                "valley schedule",
                BufferDesc {
                    size: config.frame_bytes(),
                },
            )?,
            rays: g.buffer(
                "valley rays",
                BufferDesc {
                    size: self.plan.ray_bytes(),
                },
            )?,
        };
        self.plan.update_observed_camera(
            g,
            b,
            DdgiCamera { previous, current },
            DdgiLighting::from_lights(self.frame, 6318, SKY, sun, &[]),
            DdgiObservation {
                view_projection: camera.clip_from_world(),
                scene_revision: 0,
                delta_seconds: tick.saturating_sub(last).max(1) as f32 / 60.,
                convergence,
            },
        )?;
        g.export_buffer(atlas)?;
        g.export_buffer(convergence)?;
        let [w, h] = config.image_extent();
        let image = g.image(IMAGE, ImageDesc::rgba16_float(w, h))?;
        let published = self.plan.publish(g, b, image)?;
        // WindowRenderer only calls the draw closure for a new submission.
        // Submission errors end the session, presentation retries skip recording.
        self.previous = Some((current, tick));
        self.frame = self.frame.wrapping_add(1);
        Ok(published)
    }
    pub(super) fn release(self, rt: &mut Runtime) -> Result<()> {
        for key in self.persistent {
            rt.delete(key)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_selection_is_unambiguous() {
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
