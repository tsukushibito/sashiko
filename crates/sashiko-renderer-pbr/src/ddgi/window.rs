//! Scrolling DDGI over static or streamed opaque geometry in a native window.
use crate::{
    Frame, PipelineResult as Result, WindowRenderer,
    core::{
        capacity::{GraphRequirements, ResourceClass, WorkingSet},
        d3d12::D3D12RayQueryInstance,
        graph::{BufferDesc, ImageView, ResourceKey},
    },
    core::{graph::ImageDesc, runtime::Runtime},
    ddgi::{
        DdgiBuffers, DdgiCamera, DdgiLighting, DdgiObservation, DdgiPlacement, DdgiSky,
        DdgiTracking, PreparedDdgi,
    },
    pbr::Sun,
    pipeline::SceneAssets,
};

mod streaming;
#[cfg(test)]
mod tests;
mod wet;
use wet::SurfaceMap;
pub use wet::WetLayout;

const NAMES: [&str; 4] = [
    "static surfaces",
    "static placement",
    "static irradiance",
    "static convergence",
];
const IMAGE: &str = "static DDGI";

/// Work to record before publishing the first camera image, including after a cut.
/// Every later submission records exactly one update.
#[derive(Clone, Copy, Debug)]
pub struct WindowProbeSchedule {
    tracking: DdgiTracking,
    initial_batches: u8,
}

impl WindowProbeSchedule {
    pub fn progressive(tracking: DdgiTracking) -> Self {
        Self {
            tracking,
            initial_batches: 1,
        }
    }

    /// Visit every physical slot at a fixed camera position before first publication.
    /// The shader still classifies probes and can reject unsuitable placements.
    pub fn sweep(tracking: DdgiTracking) -> Result<Self> {
        let slots = tracking.near.probe_count();
        let batches = tracking
            .budgets
            .into_iter()
            .filter(|&budget| budget != 0)
            // At rest the first run spans the budget. Each next run overlaps
            // the previous one because the scheduling cursor advances by half.
            .map(|budget| 1 + (slots - budget).div_ceil(budget.div_ceil(2)))
            .max()
            .unwrap_or(1);
        Ok(Self {
            tracking,
            initial_batches: batches
                .try_into()
                .map_err(|_| "DDGI initial sweep exceeds 255 batches")?,
        })
    }
}

pub struct WindowProbes {
    plan: PreparedDdgi,
    schedule: WindowProbeSchedule,
    persistent: [ResourceKey; 4],
    // One prior surface buffer at most. Reclaim it before staging the next
    // paint, so no fallible renderer work follows a durable document commit.
    retired_surface: Option<ResourceKey>,
    sizes: [u64; 4],
    previous: Option<([f32; 3], u64)>,
    frame: u32,
    wet: Option<SurfaceMap>,
}

impl WindowProbes {
    pub fn supported(renderer: &mut WindowRenderer) -> Result<bool> {
        let rt = renderer.runtime_info();
        let supported = if let Some(vk) = rt.as_vulkan() {
            vk.ray_query_enabled()
        } else {
            rt.as_d3d12()
                .ok_or("expected D3D12")?
                .supports_ray_query()?
        };
        Ok(supported)
    }
    /// The prefix of receiving triangles guides probe placement. All triangles
    /// occlude rays. Supply one normal/padding/albedo/padding float8 per face.
    pub fn prepare(
        renderer: &mut WindowRenderer,
        assets: SceneAssets<'_>,
        tracking: DdgiTracking,
        triangles: &[[[f32; 3]; 3]],
        receivers: usize,
        materials: &[u8],
    ) -> Result<Self> {
        Self::prepare_surfaces(
            renderer,
            assets,
            WindowProbeSchedule::progressive(tracking),
            triangles,
            receivers,
            materials,
            None,
        )
    }

    /// Optionally project a dynamic reflectance mask onto a regional hardware
    /// volume. Geometry, base colors and the triangle order stay immutable.
    pub fn prepare_surfaces(
        renderer: &mut WindowRenderer,
        assets: SceneAssets<'_>,
        schedule: WindowProbeSchedule,
        triangles: &[[[f32; 3]; 3]],
        receivers: usize,
        materials: &[u8],
        layout: Option<WetLayout<'_>>,
    ) -> Result<Self> {
        let tracking = schedule.tracking;
        if layout.is_some() && !tracking.regional() {
            return Err("wet surfaces require regional DDGI".into());
        }
        let wet = layout
            .map(|l| SurfaceMap::new(l, triangles.len()))
            .transpose()?;
        if receivers > triangles.len() || triangles.len().checked_mul(32) != Some(materials.len()) {
            return Err("DDGI triangle record mismatch".into());
        }
        let (surfaces, occluders) = triangles.split_at(receivers);
        let placement = DdgiPlacement::tracked_with_occluders(tracking, surfaces, occluders)?;
        let rt = renderer.runtime_info();
        let scene = if let Some(vk) = rt.as_vulkan() {
            vk.build_opaque_ray_query_scene(triangles)?.0
        } else {
            let dx = rt.as_d3d12().ok_or("expected D3D12")?;
            let mesh = dx.build_ray_query_mesh(triangles)?;
            dx.build_ray_query_scene(&[D3D12RayQueryInstance {
                mesh: &mesh,
                material_offset: 0,
                transform: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
            }])?
        };
        let plan = if let Some(mask) = &wet {
            if scene.primitive_count().get() as usize != triangles.len() {
                return Err("DDGI surface geometry count".into());
            }
            let mut profile = super::Profile::new(super::Backend::Hardware(&scene), &placement, 1)?;
            profile.wet_bytes = mask.size();
            PreparedDdgi::from_profile(profile, &placement)?
        } else {
            PreparedDdgi::new(scene, &placement, 1)?
        };
        Self::install(renderer, assets, schedule, placement, materials, wet, plan)
    }

    fn install(
        renderer: &mut WindowRenderer,
        assets: SceneAssets<'_>,
        schedule: WindowProbeSchedule,
        placement: DdgiPlacement,
        materials: &[u8],
        wet: Option<SurfaceMap>,
        plan: PreparedDdgi,
    ) -> Result<Self> {
        let tracking = schedule.tracking;
        let sizes = [
            materials.len() as u64,
            placement.initial_data().len() as u64,
            tracking.atlas_bytes(),
            tracking.convergence_bytes(),
        ];
        Self::prepare_view(renderer, assets, schedule, &plan, wet.as_ref(), sizes)?;
        let zero = vec![0; sizes[2].max(sizes[3]) as usize];
        let inputs = [
            materials,
            placement.initial_data(),
            &zero[..sizes[2] as usize],
            &zero[..sizes[3] as usize],
        ];
        let mut registered = [None; 4];
        for (i, bytes) in inputs.into_iter().enumerate() {
            match renderer.upload_buffer(NAMES[i], bytes) {
                Ok(key) => registered[i] = Some(key),
                Err(error) => {
                    // A failed later upload must not leave permanent registrations
                    // behind every time the editor retries the same change.
                    renderer.discard_uploads(registered.into_iter().flatten())?;
                    return Err(error);
                }
            }
        }
        Ok(Self {
            plan,
            wet,
            schedule,
            persistent: registered.map(Option::unwrap),
            retired_surface: None,
            sizes,
            previous: None,
            frame: 0,
        })
    }

    /// Reclaim the previous material version before staging another buffer
    /// or a complete replacement volume. Release also handles an unused tail.
    pub fn collect_repaint(&mut self, renderer: &mut WindowRenderer) -> Result<()> {
        if let Some(key) = self.retired_surface {
            renderer.discard_uploads([key])?;
            self.retired_surface = None;
        }
        Ok(())
    }

    /// Change normal/albedo records in the original triangle order at an idle
    /// scene boundary. The caller must keep positions, mask groups and probe
    /// layout fixed. Failed publication leaves the current lighting intact.
    pub fn repaint(
        &mut self,
        renderer: &mut WindowRenderer,
        materials: &[u8],
        publish: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        if materials.len() as u64 != self.sizes[0] {
            return Err("DDGI surface record count changed".into());
        }
        self.collect_repaint(renderer)?;
        let next = renderer.upload_buffer(NAMES[0], materials)?;
        if let Err(error) = publish() {
            self.retired_surface = Some(next);
            return Err(error);
        }
        self.retired_surface = Some(std::mem::replace(&mut self.persistent[0], next));
        self.cut();
        Ok(())
    }

    /// Rebind a retained volume when publication of a replacement failed.
    /// Its existing acceleration structure and buffer contents remain valid.
    pub fn restore_scene(
        &self,
        renderer: &mut WindowRenderer,
        assets: SceneAssets<'_>,
    ) -> Result<()> {
        Self::prepare_view(
            renderer,
            assets,
            self.schedule,
            &self.plan,
            self.wet.as_ref(),
            self.sizes,
        )
    }

    fn prepare_view(
        renderer: &mut WindowRenderer,
        assets: SceneAssets<'_>,
        schedule: WindowProbeSchedule,
        plan: &PreparedDdgi,
        wet: Option<&SurfaceMap>,
        sizes: [u64; 4],
    ) -> Result<()> {
        let tracking = schedule.tracking;
        let batches = usize::from(schedule.initial_batches);
        let [w, h] = tracking.image_extent();
        let uploads = usize::try_from(
            sizes
                .into_iter()
                .max()
                .unwrap()
                .max(tracking.frame_bytes() * batches as u64),
        )?;
        renderer.prepare_scene_with_passes(assets, |p| {
            if let Some(mask) = wet {
                mask.reserve(p)?;
            }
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
                passes: batches,
                accesses: batches,
                name_bytes: 256 + (batches - 1) * "DDGI lighting snapshot".len(),
                upload_bytes: uploads,
                ..Default::default()
            })?;
            for _ in 0..batches {
                for (name, program) in plan.update_programs() {
                    p.reserve_dispatch(name, program)?;
                }
            }
            let (name, program) = plan.publication_program();
            p.reserve_dispatch(name, program)
        })
    }

    /// Stage one CPU snapshot before the next submission. Disabled inputs
    /// keep the same resource layout, and use the dry Lambert coefficients.
    pub fn set_wetness(&mut self, enabled: bool, mask: &[[u8; 4]], factors: &[f32]) -> Result<()> {
        self.wet
            .as_mut()
            .ok_or("wet surfaces were not prepared")?
            .set(enabled, mask, factors)
    }

    pub fn cut(&mut self) {
        self.frame = 0;
        self.previous = None;
    }
    /// Record once per new submission. Presentation retries skip recording.
    pub fn update(
        &mut self,
        frame: &mut Frame<'_>,
        sun: Sun,
        sky: DdgiSky,
        tick: u64,
    ) -> Result<ImageView> {
        let camera = frame.scene_view().camera;
        let current = camera.eye();
        let (previous, last) = self.previous.unwrap_or((current, tick));
        let mut import = |i: usize| frame.import_buffer(NAMES[i], self.persistent[i]);
        let [world, placement, atlas, convergence] =
            [import(0)?, import(1)?, import(2)?, import(3)?];
        let g = frame.graph();
        let config = self.schedule.tracking;
        let b = DdgiBuffers {
            world,
            placement,
            atlas,
            frame: g.buffer(
                "static schedule",
                BufferDesc {
                    size: config.frame_bytes(),
                },
            )?,
            rays: g.buffer(
                "static rays",
                BufferDesc {
                    size: self.plan.ray_bytes(),
                },
            )?,
        };
        let wet = self.wet.as_ref().map(|m| m.upload(g)).transpose()?;
        let batches = if self.previous.is_none() {
            self.schedule.initial_batches
        } else {
            1
        };
        let observation = DdgiObservation {
            view_projection: camera.clip_from_world(),
            scene_revision: self.wet.as_ref().map_or(0, |m| m.revision),
            delta_seconds: tick.saturating_sub(last).max(1) as f32 / (60. * f32::from(batches)),
            convergence,
        };
        // Reuse the ray and schedule buffers in graph order. Only the final
        // atlas is published. Extra observations never advance game time.
        let mut next = self.frame;
        for _ in 0..batches {
            self.plan.update_tracked(
                g,
                b,
                DdgiCamera { previous, current },
                DdgiLighting::from_lights(next, 6318, sky, sun, &[]),
                super::Update {
                    wet,
                    reset_history: false,
                    observation: Some(observation),
                },
            )?;
            next = next.wrapping_add(1);
        }
        g.export_buffer(atlas)?;
        g.export_buffer(convergence)?;
        let [w, h] = config.image_extent();
        let image = g.image(IMAGE, ImageDesc::rgba16_float(w, h))?;
        let published = self.plan.publish(g, b, image)?;
        // WindowRenderer only calls the draw closure for a new submission.
        // Submission errors end the session, presentation retries skip recording.
        self.previous = Some((current, tick));
        self.frame = next;
        Ok(published)
    }
    pub fn release(self, rt: &mut Runtime) -> Result<()> {
        WindowRenderer::release_buffers(rt, self.persistent.into_iter().chain(self.retired_surface))
    }
}
