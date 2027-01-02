mod garments;
#[path = "../../../../../crates/sashiko-renderer-pbr/examples/support/procedural.rs"]
mod procedural;
use super::{FOV, Lab, Player, Result, hud::Hud};
use crate::lab::{FLOOR, MAX_BOXES};
use sashiko::{
    math::{Pose3, Vec3},
    window::NativeWindow,
};
use sashiko_renderer_pbr::pipeline::AssetPreparation;
use sashiko_renderer_pbr::{
    Frame, WindowRenderer, WindowRendererConfig,
    canvas::{CanvasFragment, FrameCanvas},
    core::runtime::{ManagedImage, Runtime, RuntimeConfig},
    material::{Materials, graph as ir},
    mesh::{MeshCapacity, MeshData, Meshes},
    passes::output::{
        CameraDisplay, DisplayPrograms, ExposureMode, OutputFragment, OutputPrograms, SdrOutput,
        ToneCurve,
    },
    pbr::{Bounds, PbrVertex, ShadowSettings, Sun, Transform},
    pipeline::{SceneAssets, SceneInput, StandardConfig},
    scene::RenderObject,
    view::CameraView,
};
use std::{
    fs,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) fn camera(player: &Player, extent: [u32; 2]) -> Result<CameraView> {
    player.camera(extent).view(
        sashiko_renderer_pbr::view::ViewId(0),
        extent,
        FOV,
        [0.1, 100.],
    )
}
fn basis(p: Vec3, x: Vec3, y: Vec3, z: Vec3) -> Transform {
    let cols = [x, y, z, p].map(Vec3::to_array);
    Transform::new(std::array::from_fn(|i| cols.map(|v| v[i]))).unwrap()
}

fn model(pose: Pose3, scale: Vec3) -> Transform {
    let r = pose.rotation;
    basis(
        pose.translation,
        r.rotate_vector(Vec3::X) * scale.x(),
        r.rotate_vector(Vec3::Y) * scale.y(),
        r.rotate_vector(Vec3::Z) * scale.z(),
    )
}

// A unit box with narrow chamfers. Only the mesh is bevelled. Every
// collision shape uses the full half extents of the corresponding box.
fn cube(inset: f32) -> Result<MeshData> {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut face = |points: &[Vec3]| -> Result<()> {
        let base = vertices.len() as u32;
        let u = (points[1] - points[0]).normalize_or_zero();
        let n = u.cross(points[2] - points[0]).normalize_or_zero();
        let [x, y, z] = u.to_array();
        for p in points {
            vertices.push(PbrVertex::new(
                (*p).into(),
                n.into(),
                [x, y, z, 1.],
                [0.; 2],
            )?);
        }
        for i in 2..points.len() as u32 {
            indices.extend([base, base + i - 1, base + i]);
        }
        Ok(())
    };
    let k = 1. - inset;
    for (axis, u) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::Z, Vec3::X)] {
        for n in [axis, -axis] {
            let v = n.cross(u);
            face(&[
                n - (u + v) * k,
                n + (u - v) * k,
                n + (u + v) * k,
                n + (v - u) * k,
            ])?;
            if inset > 0. {
                for side in [u, -u] {
                    let e = n.cross(side) * k;
                    let a = n + side * k;
                    let b = n * k + side;
                    face(&[a - e, b - e, b + e, a + e])?;
                    if axis == Vec3::X {
                        let c = n * k + side * k + e * (1. / k);
                        face(&[a + e, b + e, c])?;
                        face(&[b - e, a - e, c - e * (2. / k)])?;
                    }
                }
            }
        }
    }
    Ok(MeshData::surface(&vertices, &indices)?)
}

pub(super) struct Stage {
    garments: garments::Garments,
    meshes: Meshes,
    materials: Materials,
    atlas: ManagedImage,
    prepared: Vec<RenderObject>,
    visible: Vec<RenderObject>,
    hud: Hud,
    sun: Sun,
    bounds: Bounds,
}

impl Stage {
    pub fn new(
        window: Arc<NativeWindow>,
        backend: RuntimeConfig,
        camera: CameraView,
        lab: &Lab,
    ) -> Result<(Self, WindowRenderer)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let dir = root.join("crates/sashiko-renderer-pbr/standard-shaders");
        let canvas = root.join("crates/sashiko-renderer-pbr/canvas-shaders");
        let format = backend.shader_format();
        let read = |name: &str| {
            let folder = if name.starts_with("canvas") {
                &canvas
            } else {
                &dir
            };
            fs::read(
                folder
                    .join(format.asset_directory())
                    .join(format!("{name}.{}", format.extension())),
            )
        };
        let mut config = StandardConfig::new(camera.extent);
        config.shader_assets = procedural::load(format, dir.clone())?;
        config.clear_color = [0.025, 0.036, 0.057, 1.];
        config.fxaa = true;
        config.display = Some(CameraDisplay {
            mode: ExposureMode::Fixed(0.),
            ..Default::default()
        });
        config.shadows = sashiko_renderer_pbr::pbr::DirectionalShadows::Cascades(ShadowSettings {
            resolution: 1536,
            distance: 45.,
            ..Default::default()
        });
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 10,
            retired_mesh_versions: 0,
        })?;
        let mut materials = Materials::default();
        let beveled = meshes.create(cube(0.065)?)?;
        let square = meshes.create(cube(0.)?)?;
        let mut prepared = Vec::new();
        // Four body colours, then the floor, metre grid and reference marks.
        for (i, [r, g, b]) in [
            [0.025, 0.30, 0.48],
            [0.025, 0.68, 0.64],
            [0.88, 0.78, 0.55],
            [1., 0.235, 0.052],
            [0.042, 0.065, 0.102],
            [0.078, 0.12, 0.17],
            [0.12, 0.44, 0.46],
        ]
        .into_iter()
        .enumerate()
        {
            let glow = if i < 4 { 0.23 } else { 0.45 };
            let params = ir::Material::dielectric()
                .base_color([r, g, b])
                .roughness(0.72)
                .emission_nits([r * glow, g * glow, b * glow]);
            let mut object = RenderObject::new(
                if i < 4 { beveled } else { square },
                materials.create_pbr(params, &[])?,
            );
            object.casts_shadow = i < 4;
            prepared.push(object);
        }
        let garments =
            garments::Garments::new(&lab.cloth, &mut meshes, &mut materials, &mut prepared)?;
        let visible = Vec::with_capacity(MAX_BOXES + 59);
        let output = SdrOutput::display(true);
        let mut setup = SceneAssets::new(&mut meshes, &mut materials, &prepared)
            .with_output_programs(OutputPrograms::import(
                format,
                output,
                &read(OutputFragment::ToneNeutral.module())?,
                &read(OutputFragment::Sdr(output).module())?,
            )?)
            .with_display_programs(DisplayPrograms::import(
                ToneCurve::Neutral,
                format,
                |n| -> Result<_> { Ok(read(n)?) },
            )?)
            .with_frame_canvas(FrameCanvas::import(
                format,
                Some(&read(CanvasFragment::Image.module())?),
                Some(&read(CanvasFragment::Fill.module())?),
            )?);
        setup.reserve_pbr_instances(visible.capacity());
        let mut window_config = WindowRendererConfig::new(2_usize.try_into()?);
        window_config.presentation.max_frames = 1;
        let mut renderer = WindowRenderer::new_configured(
            window,
            backend,
            camera,
            config,
            setup,
            window_config,
            |_| Ok(()),
        )?;

        let (hud, (desc, pixels)) =
            Hud::load(&root.join("crates/sashiko-ui/fonts/NotoSansJP-Regular.otf"))?;
        renderer.check_texture_support(desc, true)?;
        if renderer
            .replace_asset_reservations("physics lab", &[], &[desc], &[Default::default()])?
            .is_pending()
        {
            return Err("unexpected pending asset reservation".into());
        }
        let (ticket, atlas) = renderer.upload_texture_mips("physics lab", desc, 0..1, &pixels)?;
        let start = Instant::now();
        while !renderer.poll_texture_upload(ticket)? {
            if start.elapsed() > Duration::from_secs(30) {
                return Err("font upload timeout".into());
            }
            std::thread::yield_now();
        }

        let stage = Self {
            garments,
            meshes,
            materials,
            atlas,
            hud,
            prepared,
            visible,
            sun: Sun::from_lux([-0.54, 0.85, 0.38], [1., 0.96, 0.9], 4.5)?,
            bounds: Bounds::new([-FLOOR, -2., -FLOOR], [FLOOR, 25., FLOOR])?,
        };
        Ok((stage, renderer))
    }

    pub fn assets(&mut self) -> SceneAssets<'_> {
        let mut assets = SceneAssets::new(&mut self.meshes, &mut self.materials, &self.prepared);
        assets.reserve_pbr_instances(self.visible.capacity());
        assets
    }

    pub fn update(&mut self, lab: &Lab) -> Result<()> {
        self.visible.clear();
        if lab.scene == crate::Scene::Cloth {
            return self
                .garments
                .update(&lab.cloth, &mut self.meshes, &mut self.visible);
        }
        let mut place = |index: usize, pose, half| {
            self.visible
                .push(self.prepared[index].with_transform(model(pose, half)));
        };
        place(
            4,
            Pose3::from_translation(-Vec3::Y),
            Vec3::new(FLOOR, 1., FLOOR),
        );
        for i in -12..=12 {
            let d = i as f32;
            place(
                5,
                Pose3::from_translation(Vec3::new(d, 0., 0.)),
                Vec3::new(0.007, 0.002, 12.),
            );
            place(
                5,
                Pose3::from_translation(Vec3::new(0., 0., d)),
                Vec3::new(12., 0.002, 0.007),
            );
        }
        for x in [-1., 1.] {
            for z in [-1., 1.] {
                place(
                    6,
                    Pose3::from_translation(Vec3::new(5.6 * x, 0., 4. * z)),
                    Vec3::new(0.4, 0.006, 0.024),
                );
                place(
                    6,
                    Pose3::from_translation(Vec3::new(6. * x, 0., 3.6 * z)),
                    Vec3::new(0.024, 0.006, 0.4),
                );
            }
        }
        for (piece, id) in lab.pieces() {
            place(piece.color, lab.world.pose(id)?, piece.half);
        }
        Ok(())
    }

    pub fn draw(&mut self, frame: &mut Frame<'_>, player: &Player) -> Result<()> {
        let input = SceneInput::new(&self.meshes, &self.materials, &self.visible)
            .with_sun(self.sun)
            .with_bounds(self.bounds);
        frame.draw_scene(input, 1.)?;
        self.hud.draw(frame, self.atlas.snapshot(), player)
    }
    pub fn close(mut self, runtime: &mut Runtime) -> Result<()> {
        self.meshes.release_gpu(runtime)?;
        self.materials.clear(runtime)?;
        drop(self);
        runtime.collect_released_images()?;
        Ok(())
    }
}
