//! Prepared rendering, virtual shadows, water and wet ray-query lighting.
use super::{TerrainRuntime as Ground, TerrainSurface};
use crate::environment::water::TerrainWater;
use sashiko_renderer_pbr::pbr::{Projection, ViewInput};
use std::{path::Path, time::Duration};
pub mod geometry;
pub use geometry::AtlasStats;
pub mod decals;
mod distant;
mod ground_pages;
pub use ground_pages::{GroundPageStats, GroundSourceStats};
pub mod meadow;
#[cfg(test)]
mod shadow_tests;
pub mod textures;
mod verge;
pub mod weather;
use crate::{
    environment::{Snapshot, sky::SkyFrame},
    math::{Vec2, Vec3},
    terrain::{TerrainChangeSet, TerrainDetail},
};
use geometry::{Geometry, Models};
use sashiko_renderer_pbr::{
    CapturePlane, Frame, PipelineResult as Result, WindowRenderer, WindowRendererConfig,
    core::runtime::RuntimeConfig,
    material::{Materials, graph as ir},
    mesh::{MeshCapacity, MeshData, MeshHandle, Meshes},
    passes::{
        froxel::{FroxelPrograms, FroxelSettings},
        output::{
            CameraDisplay, DisplayPrograms, OutputFragment, OutputPrograms, SdrOutput, ToneCurve,
        },
        post::{ColorGrade, PostProcessProfile, PostProcessPrograms, PostProcessSettings},
        temporal,
        virtual_shadow::{MeshletOptions, VirtualShadowPrograms},
        water::{WaterOptics, WaterPrograms, WaterSurface, WaterView},
    },
    pbr::{
        Bounds, DdgiView, DirectionalShadows, LocalLight, ShadowSettings, Sun, Transform,
        VirtualFallback,
    },
    pipeline::{SceneAssets, SceneInput, StandardConfig},
    scene::{MotionId, RenderObject},
    view::{CameraView, ViewId},
};
use sashiko_renderer_pbr::{
    ddgi::{DdgiSky, DdgiTracking, DdgiVolume, WetLayout, WindowProbeSchedule, WindowProbes},
    material::MaterialHandle,
};
use textures::Maps;
const WAIT: Duration = Duration::from_secs(if cfg!(feature = "development-validation") {
    300
} else {
    60
});

#[derive(Clone, Copy)]
pub struct Lens {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    /// The ground and all of its instances share the same far plane.
    pub far_m: f32,
}
pub const FOCAL: f32 = 1.84;
const SHADOW_DISTANCE: f32 = 70.;

impl Lens {
    pub fn new(eye: Vec3, yaw: f32, pitch: f32) -> Self {
        Self {
            eye,
            yaw,
            pitch,
            far_m: 550.,
        }
    }
    pub fn with_surround(mut self, ground: &Ground) -> Self {
        if let Some(hills) = &ground.scene.surround {
            self.far_m = self
                .far_m
                .max(hills.view_distance(ground.detail.base().grid()));
        }
        self
    }
    pub fn look(at: [f32; 3], target: [f32; 3]) -> Self {
        let eye = Vec3::from(at);
        let d = (Vec3::from(target) - eye).normalize_or_zero();
        Self::new(eye, d.x().atan2(-d.z()), d.y().asin())
    }
    pub fn axes(self) -> [Vec3; 3] {
        let (s, c) = self.yaw.sin_cos();
        let (v, h) = self.pitch.sin_cos();
        let forward = Vec3::new(h * s, v, -h * c);
        let right = Vec3::new(c, 0., s);
        [right, right.cross(forward), forward]
    }
    pub fn view(self, [w, h]: [u32; 2]) -> Result<ViewInput> {
        let [r, u, f] = self.axes();
        let near = 0.075;
        let far = self.far_m;
        let a = far / (far - near);
        let b = -near * a;
        let x = r * (FOCAL * h as f32 / w as f32);
        let y = -u * FOCAL;
        let col = |axis: Vec3| [x.dot(axis), y.dot(axis), a * f.dot(axis), f.dot(axis)];
        let mut t = col(-self.eye);
        t[2] += b;
        Ok(ViewInput::new(
            [col(Vec3::X), col(Vec3::Y), col(Vec3::Z), t],
            self.eye.to_array(),
            f.to_array().map(f64::from),
            [near, far],
            Projection::Perspective,
        )?)
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Light {
    Ibl,
    Dynamic,
    Fixed,
}

/// Ray-scene coverage and tracking policy for landscape DDGI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProbeCoverage {
    /// Single inspection volume around a site, or placement data for streamed sectors.
    #[default]
    Site,
    /// Near and far lattices moving across an immutable, fully resident heightfield.
    /// The authored site sets the center and scale. Focus the near lattice
    /// on the forest floor while the far lattice covers four site widths.
    Landscape,
}

impl ProbeCoverage {
    fn sky(self, lux: f32, color: [f32; 3]) -> DdgiSky {
        let radiance = lux / std::f32::consts::PI;
        DdgiSky::UpperHemisphere(match self {
            Self::Site => [radiance; 3],
            Self::Landscape => {
                // Use the atmosphere's diffuse chromaticity at constant illuminance.
                let [r, g, b] = color;
                let y = (0.2126 * r + 0.7152 * g + 0.0722 * b).max(1e-6);
                color.map(|c| c * (radiance / y))
            }
        })
    }
}
const MAX_EXPOSURE_EV: f32 = 4.;
const NIGHT_GRAIN: f32 = 0.025;
// A uniform half-code offset on each side of the sRGB rounding boundary
// near 1% display-linear gray, before compositing the HUD.
const SDR_DITHER: f32 = 0.006;

/// Explicit shadow budget chosen by the application. The renderer never
/// changes page selection when grass or tree assets enter or leave the scene.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShadowQuality {
    /// Request the full parent chain at the native virtual level.
    #[default]
    Standard,
    /// Target roughly one shadow texel per display pixel, with a coarse fallback.
    Lightweight,
}

impl ShadowQuality {
    fn settings(self, height: u32, bias: Option<i8>) -> ShadowSettings {
        let (default_bias, virtual_fallback) = match self {
            Self::Standard => (0, VirtualFallback::Full),
            Self::Lightweight => (
                match height {
                    ..=1200 => 2,
                    1201..=2400 => 1,
                    _ => 0,
                },
                VirtualFallback::Compact,
            ),
        };
        ShadowSettings {
            distance: SHADOW_DISTANCE,
            virtual_fallback,
            virtual_lod_bias: bias.unwrap_or(default_bias),
            ..Default::default()
        }
    }
}

pub struct TerrainSettings {
    /// Opt into GPU-composed ground pages on a static terrain window.
    /// Requested texels per metre, rounded up to whole pages on each axis.
    pub ground_texels_per_metre: Option<u32>,
    /// Retain direct sampling for sub-millimetre footprints on a paged terrain.
    pub ground_hybrid: bool,
    /// Cook and stream static ground masks and UV1 from this cache directory.
    /// Requires full VT at 960 texels/m and no dynamic meadow.
    pub ground_source_cache: Option<std::path::PathBuf>,
    pub extent: [u32; 2],
    pub light: Light,
    /// None disables directional shadows. Terrain uses virtual pages.
    pub shadow_quality: Option<ShadowQuality>,
    /// Initial emitters and their preparation budget. Positions, radiance
    /// and active count may change within this capacity after startup.
    pub local_lights: Vec<LocalLight>,
    /// Override only the level offset, retaining the selected fallback policy.
    pub virtual_lod_bias: Option<i8>,
    pub screen_reflections: bool,
    pub moonlit: bool,
    pub automatic_exposure: bool,
    pub audio: bool,
    pub indirect: bool,
    pub terrain_only: bool,
    pub capture: Option<CapturePlane>,
    pub overlay: Option<sashiko_renderer_pbr::canvas::FrameCanvas>,
}
impl Default for TerrainSettings {
    fn default() -> Self {
        Self {
            ground_texels_per_metre: None,
            ground_hybrid: false,
            ground_source_cache: None,
            extent: [1280, 720],
            light: Light::Ibl,
            shadow_quality: Some(ShadowQuality::Standard),
            local_lights: Vec::new(),
            virtual_lod_bias: None,
            screen_reflections: true,
            moonlit: true,
            automatic_exposure: true,
            audio: false,
            indirect: false,
            terrain_only: false,
            capture: None,
            overlay: None,
        }
    }
}
pub struct TerrainRenderer {
    region: Option<geometry::Region>,
    collision: Option<super::CollisionStream>,
    pub grass: meadow::Grass,
    pub grove: geometry::Grove,
    pub woodland: geometry::Woodland,
    pub rocks: geometry::Outcrops,
    rock_shadows: bool,
    pub models: Option<Models>,
    pub indices: [usize; geometry::OBJECTS + 1],
    terrain_draws: usize,
    pub cover: geometry::Cover,
    pub lens: Lens,
    pub extent: [u32; 2],
    pub display_hz: u32,
    pub ground: Ground,
    pub meshes: Meshes,
    pub materials: Materials,
    pub handles: [MaterialHandle; 5],
    pub outcrop: Option<MaterialHandle>,
    trail_debris: Option<MaterialHandle>,
    structures: Option<MaterialHandle>,
    trail_pages: Vec<geometry::TrailPage>,
    decal_receivers: [Option<MaterialHandle>; 3],
    pub objects: Vec<RenderObject>,
    pub maps: Maps,
    distant_sun: Option<distant::Shadow>,
    pub stone_normals: textures::Texture,
    pub bounds: Bounds,
    pub sun: Sun,
    /// Active lights, bounded by the initial light and shadowed-rectangle counts.
    pub local_lights: Vec<LocalLight>,
    pub light: Light,
    pub probes: Option<WindowProbes>,
    probe_coverage: ProbeCoverage,
    pub gi_groups: Vec<usize>,
    pub indirect: bool,
    pub terrain_only: bool,
    pub weather: weather::Storm,
    pub snapshot: Snapshot,
    pub sky: SkyFrame,
    pub post: PostProcessProfile,
    curve: ToneCurve,
    pub tick: u64,
    pub water_mesh: Option<MeshHandle>,
    pub water_view: WaterView,
    pub screen_reflections: bool,
}
pub struct TerrainScene<'a> {
    pub package: Option<(&'a crate::asset::ObjectStore, &'a super::TerrainAsset)>,
    pub ground: Ground,
    pub water: TerrainWater,
    pub lens: Lens,
    pub snapshot: Snapshot,
    pub models: Option<Models>,
}

/// Extra assets prepared with an immutable landscape. A game HUD does not
/// require the editor's live material replacements or disable ground paging.
#[derive(Default)]
pub struct TerrainContent {
    /// Optional replacement for the default fixed-track projections. A game
    /// can append its own marks to [`decals::Set::landscape`] before packing.
    pub decals: Option<ir::decal::Atlas>,
    pub mesh_capacity: usize,
    pub hud: Option<sashiko_renderer_pbr::canvas::FrameCanvas>,
    pub probe_coverage: ProbeCoverage,
    /// Extend the near virtual shadow with static casters for a fixed sun.
    pub distant_sun: bool,
    /// Select AgX Base sRGB by supplying the packed Blender 4.5 LUT.
    pub agx_lut: Option<Vec<u8>>,
    /// Prepare the game's color grade before choosing post-processing passes.
    pub grade: ColorGrade,
}

impl TerrainRenderer {
    /// Reveal an inclusive interval on the selected decal receivers. Selection
    /// uses the same mask as a projector. Each material retains its interval.
    pub fn decal_sequence(&mut self, receivers: u8, range: [f32; 2], opacity: f32) -> Result<()> {
        let masks = [decals::SOIL, decals::ROCK, decals::STRUCTURES];
        for (mask, handle) in masks.into_iter().zip(self.decal_receivers) {
            let Some(handle) = handle.filter(|_| mask & receivers != 0) else {
                continue;
            };
            self.materials.set_parameter(
                handle,
                ir::Scope::Instance,
                ir::decal::SEQUENCE,
                &[range[0], range[1], opacity],
            )?;
        }
        Ok(())
    }

    /// A discontinuous inspection jump has no outgoing foliage or
    /// lighting history. Keep the resident terrain and water state.
    pub fn cut_camera(&mut self, renderer: &mut WindowRenderer, lens: Lens) -> Result<()> {
        self.grove.cut();
        self.woodland.cut();
        if let Some(p) = &mut self.probes {
            p.cut();
        }
        renderer.cut_camera(lens.view(self.extent)?)?;
        Ok(())
    }
    pub fn open(
        host: &crate::window::WindowHost<impl crate::window::WindowControls>,
        assets: &Path,
        backend: RuntimeConfig,
        settings: TerrainSettings,
        scene: TerrainScene<'_>,
    ) -> Result<(WindowRenderer, Self)> {
        let (renderer, world, ()) = Self::open_with_content(
            host,
            assets,
            backend,
            settings,
            scene,
            TerrainContent::default(),
            |_, _| Ok((Vec::new(), ())),
        )?;
        Ok((renderer, world))
    }

    /// Build game meshes and materials before sizing the renderer. Return a
    /// maximum draw list covering all mesh/material pairs, and the game's
    /// handles. Each frame append up to that many objects after the original
    /// landscape prefix in `objects`. Keep motion IDs unique across both lists.
    pub fn open_with_content<T>(
        host: &crate::window::WindowHost<impl crate::window::WindowControls>,
        assets: &Path,
        backend: RuntimeConfig,
        settings: TerrainSettings,
        scene: TerrainScene<'_>,
        content: TerrainContent,
        build: impl FnOnce(&mut Meshes, &mut Materials) -> Result<(Vec<RenderObject>, T)>,
    ) -> Result<(WindowRenderer, Self, T)> {
        let window = host.window();
        host.loading_stage("地形とマテリアルを準備しています")?;
        let TerrainScene {
            package,
            mut ground,
            water,
            lens,
            snapshot,
            mut models,
        } = scene;
        let lens = lens.with_surround(&ground);
        let TerrainSettings {
            ground_texels_per_metre,
            ground_hybrid,
            ground_source_cache,
            extent,
            light,
            shadow_quality,
            local_lights,
            virtual_lod_bias,
            screen_reflections,
            moonlit,
            automatic_exposure,
            audio,
            indirect,
            terrain_only,
            capture,
            overlay,
        } = settings;
        let interactive = overlay.is_some();
        if interactive && (content.hud.is_some() || content.mesh_capacity != 0) {
            return Err("game content requires an immutable landscape".into());
        }
        if interactive
            && (content.probe_coverage == ProbeCoverage::Landscape || content.distant_sun)
        {
            return Err("landscape lighting requires an immutable heightfield".into());
        }
        let streamed_fields = ground.atlas.as_ref().is_some_and(|a| !a.resident_fields());
        if streamed_fields && ground_source_cache.is_none() {
            return Err("terrain atlas requires streamed ground sources".into());
        }
        if ground.atlas.as_ref().is_some_and(|a| a.resident_fields())
            && (ground_source_cache.is_some()
                || ground_texels_per_metre != Some(960)
                || ground_hybrid
                || interactive)
        {
            return Err("resident landscape sectors require fixed VT 960".into());
        }
        if ground_source_cache.is_some()
            && (ground_texels_per_metre != Some(960)
                || ground_hybrid
                || ground.scene.meadow.is_some())
        {
            return Err("ground source streaming requires full VT 960 without meadow".into());
        }
        if ground_hybrid && ground_texels_per_metre.is_none() {
            return Err("hybrid cover requires ground VT".into());
        }
        if interactive && ground_texels_per_metre.is_some() {
            return Err("ground VT requires an immutable terrain window".into());
        }
        let quality = matches!(capture, Some(CapturePlane::Quality));
        let [origin, end] = ground.detail.base().grid().bounds();
        let source = textures::MaterialSource {
            root: assets,
            maps: package,
        };
        let stone_normals = source.stone_normals()?;
        let uptake = source.uptake()?;
        let grove_source = models.as_mut().and_then(|m| m.grove.take());
        let woodland_source = models.as_mut().and_then(|m| m.woodland.take());
        if (grove_source.is_some() || woodland_source.is_some()) && (interactive || streamed_fields)
        {
            return Err("an instanced grove requires resident terrain fields".into());
        }
        if let Some(woodland) = &woodland_source {
            woodland.forest_floor(&mut ground);
        }
        let distant = content.distant_sun && shadow_quality.is_some();
        let coverage = if distant {
            Some(ProbeCoverage::Landscape)
        } else {
            (light != Light::Ibl).then_some(content.probe_coverage)
        };
        let mut geo = Geometry::build(&ground, models.as_ref(), None, coverage, &stone_normals)?;
        if let (Some(src), Some(rays)) = (&grove_source, &mut geo.rays) {
            src.rays(rays);
        }
        let tree_slots = usize::from(grove_source.is_some()) * geometry::Grove::MESHES
            + woodland_source.as_ref().map_or(0, |s| s.meshes());
        let grass_slots = if interactive || ground.scene.meadow.is_some() {
            meadow::MESHES
        } else {
            0
        };
        let rock_slots = if interactive {
            geo.ensure_edit_slot()?;
            geometry::Outcrops::EDIT_SLOTS
        } else {
            geometry::Outcrops::mesh_count(ground.rocks.as_deref())
        };
        let sectors = ground
            .atlas
            .as_ref()
            .map_or(0, |a| geometry::Region::capacity(a.source()));
        let fixed_tracks = !interactive && !streamed_fields && !ground.scene.tracks.is_empty();
        let trail = if fixed_tracks && !terrain_only {
            geometry::trail_debris(&ground)?
        } else {
            Default::default()
        };
        // STATIC_DRAWS already allows for one ground-detail mesh.
        let extra_pages = trail.len().saturating_sub(1);
        let capacity = (geometry::STATIC_DRAWS + 1 + grass_slots + rock_slots) * 2
            + sectors
            + tree_slots
            + extra_pages;
        let capacity = capacity
            .checked_add(content.mesh_capacity)
            .ok_or("terrain mesh capacity")?;
        let mut meshes = Meshes::new(MeshCapacity {
            // One live generation and one incoming change at an idle boundary.
            meshes: capacity,
            retired_mesh_versions: capacity,
        })?;
        let bounds = Bounds::new(
            [origin[0] - 1., -32., origin[1] - 1.],
            [end[0] + 1., 112., end[1] + 1.],
        )?;
        let water_mesh = geometry::water(&ground, bounds)?
            .map(|data| meshes.create(data))
            .transpose()?;
        let full_pages =
            ground_texels_per_metre.is_some() && !ground_hybrid && ground_source_cache.is_none();
        let atlas = match content.decals {
            Some(_) if !full_pages => return Err("terrain decals require full ground pages".into()),
            Some(atlas) => Some(atlas),
            None if full_pages && fixed_tracks => decals::Set::landscape(&ground)?.pack()?,
            None => None,
        };
        let receiver = |graph: ir::MaterialGraph| {
            if atlas.is_some() {
                graph.layer(ir::Layer::decals())
            } else {
                graph
            }
        };
        let mut materials = Materials::default();
        let graphs = ir::MaterialGraph::named_from_json(include_bytes!("render/materials.json"))?;
        let mut handles = Vec::new();
        for name in geometry::NAMES {
            let graph = graphs.get(name).ok_or("missing terrain material")?;
            let graph = if name == "ground" && ground_texels_per_metre.is_some() {
                if ground_hybrid {
                    graph.hybrid_ground()
                } else if ground_source_cache.is_some() {
                    graph.compact_ground()
                } else {
                    graph.paged_ground()
                }
                .ok_or("missing terrain cover layer or grid")?
            } else {
                graph.clone()
            };
            let graph = if name == "ground" {
                receiver(graph)
            } else {
                graph
            };
            handles.push(materials.reserve_pbr(graph)?);
        }
        let handles: [MaterialHandle; 5] =
            handles.try_into().map_err(|_| "wrong material count")?;
        let mut objects = Vec::new();
        // Stable motion and QA IDs, even when prop pages are absent.
        let mut indices = [usize::MAX; geometry::OBJECTS + 1];
        let mineral = ground.rocks.as_ref().filter(|r| r.mineral_surface);
        let outcrop = if interactive || mineral.is_some() {
            let graph = graphs.get("outcrop").ok_or("missing mineral material")?;
            if !matches!(&graph.nodes[graph.output.0], ir::Node::Layer {
                layer: ir::Layer::Mineral { period_m, .. }, ..
            } if mineral.is_none_or(|field| *period_m == field.library.material.period_m))
            {
                return Err("mineral atlas period differs from the reviewed projection".into());
            }
            Some(materials.reserve_pbr(receiver(graph.clone()))?)
        } else {
            None
        };
        let active_outcrop = outcrop.filter(|_| mineral.is_some());
        let mut rocks = geometry::Outcrops::registered(
            &mut meshes,
            ground.rocks.as_deref(),
            active_outcrop.unwrap_or(handles[geometry::ROCK]),
            quality,
            ground.atlas.is_some(),
        )?;
        let region = ground
            .atlas
            .as_ref()
            .map(|a| {
                geometry::Region::new(
                    &ground,
                    a.source(),
                    lens,
                    &mut meshes,
                    [
                        handles[geometry::SOIL],
                        outcrop.unwrap_or(handles[geometry::ROCK]),
                    ],
                    geometry::RegionOptions {
                        quality,
                        gi: light != Light::Ibl,
                        forest: woodland_source
                            .as_ref()
                            .map(|s| s.districts(a.source().index().layout()))
                            .transpose()?
                            .unwrap_or_default(),
                    },
                )
            })
            .transpose()?;
        let collision = if ground.atlas.is_some() {
            let point = [
                lens.eye.x().clamp(origin[0], end[0]),
                lens.eye.z().clamp(origin[1], end[1]),
            ];
            Some(ground.open_collision(point)?)
        } else {
            None
        };
        let mut prep =
            sashiko_renderer_pbr::core::capacity::Preparation::new(std::num::NonZeroUsize::MIN);
        if let Some(r) = &region {
            r.reserve(&meshes, &mut prep)?;
        }
        let terrain_draws = geo
            .pages
            .iter()
            .take_while(|p| p.kind == geometry::SOIL || p.slot == geometry::OUTCROP)
            .count();
        for p in geo.pages {
            indices[p.slot] = objects.len();
            let material = if p.slot == geometry::OUTCROP {
                active_outcrop.unwrap_or(handles[p.kind])
            } else {
                handles[p.kind]
            };
            let mut object =
                RenderObject::new(meshes.create(p.mesh)?, material).with_motion(MotionId {
                    instance: p.slot as u64,
                    generation: 0,
                });
            object.casts_shadow = true;
            if quality {
                object.transform = Transform::IDENTITY.with_capture_token(p.slot as u32 + 1)?;
            }
            objects.push(object);
        }
        // Landscape sectors can stream the mesh while retaining the
        // complete height and habitat fields. Both wear and debris need
        // these immutable fields, independent of mesh residency.
        let mut trail_pages = Vec::with_capacity(trail.pages.len());
        let mut scenery = textures::Scenery {
            fixed_tracks,
            ..Default::default()
        };
        if !terrain_only {
            let mut add = |slot: usize, mesh, casts_shadow| -> Result<_> {
                let graph = if slot == geometry::STRUCTURES {
                    receiver(
                        graphs
                            .get("joinery")
                            .ok_or("missing joinery material")?
                            .clone(),
                    )
                } else {
                    graphs
                        .get("boulder")
                        .ok_or("missing scenery material")?
                        .clone()
                };
                let handle = materials.reserve_pbr(graph)?;
                let mut object =
                    RenderObject::new(meshes.create(mesh)?, handle).with_motion(MotionId {
                        instance: slot as u64,
                        generation: 0,
                    });
                object.casts_shadow = casts_shadow;
                if quality {
                    object.transform = Transform::IDENTITY.with_capture_token(slot as u32 + 1)?;
                }
                objects.push(object);
                Ok(Some(handle))
            };
            if !ground.scene.blocks.is_empty() {
                scenery.structures = add(
                    geometry::STRUCTURES,
                    geometry::structures(&ground.scene.blocks, &source)?,
                    true,
                )?;
            }
            if let Some(hills) = &ground.scene.surround {
                scenery.surround = add(
                    geometry::SURROUND,
                    geometry::surround(&ground, hills)?,
                    false,
                )?;
            }
            // The gravel is a fixed render mesh. A brush session can
            // move the bed below it, so it only belongs to fixed views.
            if !interactive
                && let Some(area) = ground.scene.stream
                && let Some(bed) = geometry::bed(&ground, area)?
            {
                scenery.bed = add(geometry::STREAM_BED, bed, false)?;
            }
            if trail.len() > 0 {
                let graph = graphs.get("trail_debris").ok_or("missing trail material")?;
                let handle = materials.reserve_pbr(graph.clone())?;
                scenery.litter = Some(handle);
                let pages = trail.pages.len();
                for (i, mesh) in trail.pages.into_iter().chain(trail.wood).enumerate() {
                    let mut draw =
                        RenderObject::new(meshes.create(mesh)?, handle).with_motion(MotionId {
                            instance: (geometry::TRAIL_DEBRIS + i) as u64,
                            generation: 0,
                        });
                    if i < pages {
                        trail_pages.push(geometry::TrailPage::new(
                            objects.len(),
                            meshes.source_bounds(draw.mesh)?,
                        ));
                    }
                    if quality {
                        draw.transform = Transform::IDENTITY
                            .with_capture_token(geometry::TRAIL_DEBRIS as u32 + 1)?;
                    }
                    objects.push(draw);
                }
            }
        }
        let prefix = objects.len();
        let (draws, game) = build(&mut meshes, &mut materials)?;
        let extra_draws = draws.len() + extra_pages;
        objects.extend(draws);
        rocks.reserve_game_draws(extra_draws)?;
        host.wait_for_surface()?;
        if <[u32; 2]>::from(window.inner_size()) != extent {
            return Err("terrain window extent changed".into());
        }
        window.set_resizable(false);
        let settings = PostProcessSettings {
            quality: sashiko_renderer_pbr::passes::post::PostProcessQuality::High,
            grade: content.grade,
            auto_exposure: automatic_exposure,
            compensation_ev: ground.scene.daylight.map_or(-0.33, |d| d.compensation_ev),
            sharpen: 0.12,
            adaptation: [-15.75, MAX_EXPOSURE_EV, 3., 1.5],
            gtao: 0.5,
            ssr: if quality || !screen_reflections || indirect {
                0.
            } else {
                1.
            },
            ..Default::default()
        };
        let post = PostProcessProfile::new(settings, vec![])?;
        let effects = PostProcessProfile::new(
            PostProcessSettings {
                grain: NIGHT_GRAIN,
                ..settings
            },
            vec![],
        )?;
        let fmt = backend.shader_format();
        let shaders = assets.join("shaders");
        let root = shaders.join(fmt.asset_directory());
        let read = |name: &str| -> Result<Vec<u8>> {
            let path = root.join(format!("{name}.{}", fmt.extension()));
            std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()).into())
        };
        let temporal = {
            temporal::TemporalPrograms::import(
                fmt,
                &read(temporal::MOTION_MODULE)?,
                &read(temporal::CLOUD_MODULE)?,
                &read(temporal::MODULE)?,
            )?
            .with_object_motion(
                fmt,
                &read("object_motion.vert")?,
                &read("object_motion.frag")?,
                objects.len().max(1)
                    + grove_source.as_ref().map_or(0, |s| s.motion_slots())
                    + woodland_source.as_ref().map_or(0, |s| s.motion_slots()),
                &[],
            )?
        };
        let output = if content.agx_lut.is_some() {
            SdrOutput::display_f16(false)
        } else {
            SdrOutput::display(false)
        };
        let programs = OutputPrograms::import(
            fmt,
            output,
            &read(OutputFragment::ToneNeutral.module())?,
            &read(OutputFragment::Sdr(output).module())?,
        )?;
        // SAFETY: The reviewed inventory pins the ground and prop material graphs
        // and the exact AO, quality and reflection stage binaries for both APIs.
        let standard = || unsafe {
            sashiko_renderer_pbr::passes::pbr::PbrShaderAssets::from_reviewed_directory(
                fmt,
                &shaders,
                include_str!("render/materials.sha256"),
            )
        };
        #[cfg(not(feature = "material-diagnostics"))]
        let pbr = standard()?;
        #[cfg(feature = "material-diagnostics")]
        let pbr = match std::env::var("SASHIKO_MATERIAL_DIAGNOSTIC") {
            Err(std::env::VarError::NotPresent) => standard()?,
            Err(e) => return Err(e.into()),
            Ok(mode) => {
                eprintln!("material diagnostic: {mode}");
                // SAFETY: Only reviewed native variants of this material profile
                // are listed. No pin is read from the scene or the environment.
                unsafe {
                    sashiko_renderer_pbr::passes::pbr::PbrShaderAssets::from_reviewed_diagnostic(
                        fmt,
                        &shaders,
                        &mode,
                        include_str!("render/diagnostics.sha256"),
                    )?
                }
            }
        };
        let mut config = StandardConfig::new(extent);
        config.fxaa = false;
        let curve = if content.agx_lut.is_some() {
            ToneCurve::AgX
        } else {
            ToneCurve::Neutral
        };
        config.display = Some(CameraDisplay {
            curve,
            ..Default::default()
        });
        if let Some(quality) = shadow_quality {
            let groups = MeshletOptions {
                // Cover is merged by material. Keep trees and rocks partitioned
                // when the camera reveals a new set of shadow pages.
                max_groups: if models.is_some() || rock_slots > 0 {
                    2048
                } else {
                    1024
                },
                cull: true,
                sort: false,
            };
            config.shadows = DirectionalShadows::virtual_map(
                quality.settings(extent[1], virtual_lod_bias),
                VirtualShadowPrograms::import(fmt, false, Some(groups), read)?,
            );
        }
        let mut wc = WindowRendererConfig::new(2usize.try_into()?);
        wc.capture = capture;
        wc.transfer_slot = ground_texels_per_metre.is_some() || distant;
        if matches!(backend, RuntimeConfig::Vulkan(_)) {
            wc.presentation.max_frames = 1;
        }
        let grove_source = if let Some(source) = grove_source {
            let contact = geometry::Grove::reserve_contact(
                &mut materials,
                graphs
                    .get("bark_contact")
                    .ok_or("missing bark contact material")?,
            )?;
            Some((source, contact))
        } else {
            None
        };
        let woodland_source = if let Some(source) = woodland_source {
            let handles = source.reserve(
                &mut materials,
                graphs
                    .get("bark_contact")
                    .ok_or("missing forest bark material")?,
            )?;
            Some((source, handles))
        } else {
            None
        };
        let mut scene_assets = SceneAssets::new(&mut meshes, &mut materials, &objects)
            .with_lights(&local_lights)
            .with_pbr_shaders(pbr)
            .with_output_programs(programs)
            .with_display_programs(DisplayPrograms::import(curve, fmt, read)?)
            .with_water_programs(WaterPrograms::import(
                fmt,
                read,
                quality,
                ground.pools.map().dimensions().map(|n| n as u32),
            )?)
            .with_temporal_programs(temporal)
            .with_froxel_programs(FroxelPrograms::import(
                FroxelSettings::default().with_capacity(1, 0)?,
                fmt,
                read,
            )?)
            .with_post_programs(PostProcessPrograms::import(&effects, fmt, read)?);
        scene_assets.agx_lut = content.agx_lut.as_deref();
        rocks.register(&mut scene_assets, &meadow::Grass::default());
        if let Some((_, handles)) = &woodland_source {
            handles.preload(&mut scene_assets);
        }
        if let Some((_, contact)) = &grove_source {
            for &h in contact.iter().flatten() {
                scene_assets.preload_material(h);
            }
        }
        if let Some(r) = &region {
            r.register(&mut scene_assets);
        }
        if let Some(mesh) = water_mesh {
            scene_assets.preload_mesh(mesh);
        }
        {
            let fx =
                crate::vfx::VfxPrograms::import(fmt, read, Some(crate::rain::Rain::CAPACITY), &[])?
                    .with_froxel(fmt, read)?;
            scene_assets = scene_assets.with_vfx_programs(fx);
        }
        if let Some(canvas) = overlay.or(content.hud) {
            scene_assets = scene_assets.with_frame_canvas(canvas);
        }
        if interactive || (models.is_some() && ground.scene.meadow.is_some() && !terrain_only) {
            let p = sashiko_renderer_pbr::meadow::Programs::import(fmt, read)?;
            scene_assets = scene_assets.with_meadow_programs(p);
        }
        let pages = ground_texels_per_metre
            .map(|rate| {
                use sashiko_renderer_pbr::passes::ground::{CoverProgram, MODULE};
                let program = CoverProgram::import(fmt, &read(MODULE)?)?;
                ground_pages::Plan::new(
                    &ground.detail,
                    rate,
                    program,
                    lens,
                    extent,
                    ground_hybrid,
                    ground_source_cache,
                )
            })
            .transpose()?;
        if let Some(plan) = &pages {
            plan.prepare(&mut prep)?;
        }
        if distant {
            distant::Shadow::reserve(&mut prep)?;
        }
        let extra = (pages.is_some() || distant).then_some(prep);
        host.loading_stage("GPU とシェーダーを準備しています")?;
        host.wait_for_surface()?;
        let mut renderer = WindowRenderer::new_configured(
            host.presentation_target(),
            backend,
            CameraView {
                id: ViewId(0),
                extent,
                camera: lens.view(extent)?,
            },
            config,
            scene_assets,
            wc,
            |p| {
                if let Some(extra) = extra {
                    p.add_requirements(extra.graph_requirements(), extra.working_set())?;
                }
                Ok(())
            },
        )?;

        host.loading_stage("草地と地表を読み込んでいます")?;
        let mut grass = if models.is_some() && !terrain_only {
            meadow::Grass::load(
                &mut renderer,
                assets,
                &ground,
                grove_source
                    .as_ref()
                    .map_or(&[], |(src, _)| src.detail.shoots.as_slice()),
                package,
                &mut meshes,
                &mut materials,
            )?
        } else {
            Default::default()
        };
        grass.reserve_game_draws(extra_draws)?;
        let decal_receivers = if atlas.is_some() {
            [Some(handles[geometry::SOIL]), outcrop, scenery.structures]
        } else {
            [None; 3]
        };
        let trail_debris = scenery.litter;
        let structures = scenery.structures;
        scenery.decals = atlas;
        let maps = Maps::load(
            &mut renderer,
            source,
            &ground,
            &mut materials,
            (&handles, outcrop, scenery),
            (interactive, moonlit, pages),
            (&grass, woodland_source.as_ref().map(|(source, _)| source)),
        )?;
        let sky = maps.sky.at(&snapshot);
        let trees = woodland_source.as_ref().map(|(s, _)| s);
        // Use the actual light-facing foliage for direct light. Append the
        // coarse, opaque DDGI proxies only after the static map is complete.
        let distant_sun = if distant && let Some(rays) = &geo.rays {
            host.loading_stage("谷と樹木の影を準備しています")?;
            distant::Shadow::prepare(&mut renderer, rays, trees, sky.light_direction)?
        } else {
            None
        };
        if light == Light::Ibl {
            geo.rays = None;
        } else if let (Some(src), Some(rays)) = (trees, &mut geo.rays) {
            src.rays(rays);
        }
        host.loading_stage("樹木を準備しています")?;
        let grove = if let Some((source, contact)) = grove_source {
            geometry::Grove::prepare(
                &mut renderer,
                source,
                &mut meshes,
                &mut materials,
                &rocks,
                handles[geometry::BARK],
                contact,
            )?
        } else {
            geometry::Grove::default()
        };
        let woodland = geometry::Woodland::prepare(
            woodland_source,
            &mut renderer,
            &mut meshes,
            &mut materials,
            grove.draw_capacity(&rocks),
        )?;
        let mut ready =
            SceneAssets::new(&mut meshes, &mut materials, &objects).with_lights(&local_lights);
        let trees = grove.register(&mut ready);
        let crowns = woodland.register(&mut ready);
        rocks.register_with(&mut ready, &grass, trees, crowns);
        if let Some(r) = &region {
            r.register(&mut ready);
        }
        if let Some(mesh) = water_mesh {
            ready.preload_mesh(mesh);
        }
        if geo.rays.is_none() {
            renderer.prepare_scene(ready)?;
        }
        host.loading_stage("環境音と天候を準備しています")?;
        let mut weather = weather::Storm::new(water, audio)?;
        if ground.scene.stream.is_some() {
            weather.sound.prepare_stream()?;
        }
        weather.uptake = uptake;
        host.wait_for_surface()?;
        host.loading_stage("最初の画面を描いています")?;
        let mut stage = Self {
            region,
            collision,
            grass,
            grove,
            woodland,
            rocks,
            rock_shadows: shadow_quality.is_some(),
            models,
            indices,
            terrain_draws,
            outcrop,
            trail_debris,
            structures,
            trail_pages,
            decal_receivers,
            cover: geo.cover,
            lens,
            extent,
            display_hz: 60,
            ground,
            meshes,
            materials,
            handles,
            objects,
            maps,
            distant_sun,
            stone_normals,
            bounds,
            sun: Sun::from_lux(
                sky.light_direction.to_array(),
                sky.light_color,
                sky.direct_lux,
            )?,
            light,
            local_lights,
            probes: None,
            probe_coverage: content.probe_coverage,
            gi_groups: Vec::new(),
            indirect,
            terrain_only,
            weather,
            snapshot,
            sky,
            post,
            curve,
            tick: 0,
            water_view: WaterView::default(),
            screen_reflections,
            water_mesh,
        };
        if let Some(rays) = geo.rays {
            stage.trace(&mut renderer, rays)?;
        }
        stage.objects.truncate(prefix);
        Ok((renderer, stage, game))
    }
    pub fn trace(&mut self, renderer: &mut WindowRenderer, geo: geometry::Rays) -> Result<()> {
        if let Some(r) = &mut self.region {
            r.build_scene(renderer, &self.meshes, self.lens.eye)?;
        }
        let mut assets = SceneAssets::new(&mut self.meshes, &mut self.materials, &self.objects)
            .with_lights(&self.local_lights);
        let trees = self.grove.register(&mut assets);
        let crowns = self.woodland.register(&mut assets);
        self.rocks
            .register_with(&mut assets, &self.grass, trees, crowns);
        if let Some(r) = &self.region {
            r.register(&mut assets);
        }
        if let Some(mesh) = self.water_mesh {
            assets.preload_mesh(mesh);
        }
        let (probes, groups) = if let Some(r) = &self.region {
            let [x, y, z] = self.lens.eye.to_array();
            let volume = DdgiVolume::new(
                [x - 15., y - 6., z - 15.],
                [x + 15., y + 6., z + 15.],
                [10, 4, 10],
            )?;
            let tracking = DdgiTracking::new(volume, 80, None, true)?.with_rough_reflections();
            r.probes(renderer, assets, tracking, &geo)?
        } else {
            Self::prepare_probes(renderer, assets, geo)?
        };
        self.probes = Some(probes);
        self.gi_groups = groups;
        Ok(())
    }
    pub fn prepare_probes(
        renderer: &mut WindowRenderer,
        assets: SceneAssets<'_>,
        geo: geometry::Rays,
    ) -> Result<(WindowProbes, Vec<usize>)> {
        if !WindowProbes::supported(renderer)? {
            return Err("DDGI requires hardware ray queries".into());
        }
        let [a, b] = geo.bounds;
        let tracking = geo.tracking()?;
        let wet = WetLayout {
            extent: geo.water,
            center_xz: geo.center(),
            size_xz: [b[0] - a[0], b[1] - a[1]],
            ground: geo.soil,
            saturated_to_dry: 0.48,
            water_to_saturated: crate::rain::WATER_REFLECTANCE,
            groups: &geo.groups,
        };
        let probes = WindowProbes::prepare_surfaces(
            renderer,
            assets,
            match geo.coverage {
                ProbeCoverage::Site => WindowProbeSchedule::progressive(tracking),
                ProbeCoverage::Landscape => WindowProbeSchedule::sweep(tracking)?,
            },
            &geo.triangles,
            geo.receivers,
            &geo.materials,
            Some(wet),
        )?;
        Ok((probes, geo.types))
    }
    pub fn atlas_stats(&self) -> Option<AtlasStats> {
        self.region.as_ref().map(geometry::Region::stats)
    }
    pub fn collision_stats(&self) -> Option<super::CollisionStats> {
        self.collision.as_ref().map(super::CollisionStream::stats)
    }
    pub fn retry_sector(&mut self, id: crate::terrain::TileId) -> bool {
        let retry = self.region.as_mut().is_some_and(|r| r.retry(id));
        self.collision.as_mut().is_some_and(|c| c.retry(id)) || retry
    }
    pub fn ground_page_stats(&self) -> Option<GroundPageStats> {
        self.maps.pages.as_ref().map(ground_pages::Pages::stats)
    }
    /// Retire outstanding page work before ending profiling or releasing
    /// the terrain's resources. No new demand is issued here.
    pub fn drain_ground_pages(&mut self, renderer: &mut WindowRenderer) -> Result<()> {
        if let Some(region) = &mut self.region {
            region.drain(renderer, &mut self.meshes)?;
        }
        if let Some(pages) = &mut self.maps.pages {
            pages.drain(renderer)?;
        }
        Ok(())
    }
    /// Continue page requests for a frozen view without advancing simulation time.
    pub fn update_ground_pages(&mut self, renderer: &mut WindowRenderer) -> Result<()> {
        if let Some(reader) = &mut self.collision {
            let [origin, end] = self.ground.detail.base().grid().bounds();
            let eye = self.lens.eye;
            reader.advance(
                &mut self.ground,
                [
                    eye.x().clamp(origin[0], end[0]),
                    eye.z().clamp(origin[1], end[1]),
                ],
            )?;
        }
        if let Some(pages) = &mut self.maps.pages {
            if let Some(region) = &mut self.region
                && region.advance(
                    renderer,
                    &mut self.meshes,
                    &self.materials,
                    pages,
                    self.lens,
                    self.probes.as_mut(),
                )?
            {
                return Ok(());
            }
            pages.advance(
                renderer,
                &self.ground.detail,
                self.lens,
                self.extent,
                &mut self.maps.surface,
            )?;
        }
        Ok(())
    }

    pub fn simulate(&mut self, renderer: &mut WindowRenderer, moving: bool) -> Result<()> {
        self.tick += 1;
        renderer.set_camera(self.lens.view(self.extent)?);
        self.update_ground_pages(renderer)?;
        self.sky = self.maps.sky.at(&self.snapshot);
        self.sun = Sun::from_lux(
            self.sky.light_direction.to_array(),
            self.sky.light_color,
            self.sky.direct_lux,
        )?;
        self.maps.ibl.nits_per_unit = self.sky.sky_lux;
        self.weather.tick(
            self.grass.split(&self.maps.surface.field),
            &self.ground,
            &self.snapshot,
            &self.sky,
            (self.lens, moving),
            (
                &mut self.materials,
                self.handles,
                [self.outcrop, self.trail_debris, self.structures],
            ),
        )?;
        // Regional draws carry their own vegetation transforms. No legacy
        // combined cover meshes are allocated for this path.
        if self.region.is_none() && self.models.as_ref().is_some_and(Models::is_project) {
            let pivots = self.cover.pivots();
            let phase = (self.snapshot.time.wind as f64 / crate::environment::SECOND as f64) as f32;
            let w = self.snapshot.background.wind;
            for (slot, group) in [
                (geometry::TILES.len() + 1, 0),
                (geometry::OBJECTS - 3, 1),
                (geometry::OBJECTS - 2, 2),
                (geometry::OBJECTS - 1, 2),
            ] {
                let t = phase * (if group == 2 { 1.7 } else { 3.1 }) + group as f32;
                let scale = (0.52 + 0.29 * t.sin() + 0.19 * (t * 2.17).sin())
                    * if group == 2 { 0.009 } else { 0.015 };
                let slope = (w * (scale / w.dot(w).max(36.).sqrt())).to_array();
                self.objects[self.indices[slot]].transform =
                    Transform::IDENTITY.shear_xz(pivots[group], slope)?;
            }
        }
        if let Some(p) = &mut self.probes {
            self.weather
                .reflectance(p, &self.gi_groups, self.light == Light::Dynamic)?;
        }
        Ok(())
    }
    pub fn draw(&mut self, frame: &mut Frame<'_>) -> Result<()> {
        frame.set_display_delta(Duration::from_secs_f64(1. / f64::from(self.display_hz)));
        let eye = frame.scene_view().camera.eye();
        let mut post = self.post.camera(eye);
        let night = ((-self.sky.sun.direction.y() - 0.105) / 0.204).clamp(0., 1.);
        if !post.settings().auto_exposure || night > 0. || self.ground.scene.daylight.is_some() {
            let mut settings = post.settings();
            let mut estimate = None;
            if !settings.auto_exposure {
                settings.exposure_ev = survey_ev(&self.sky);
            } else if self.ground.scene.daylight.is_some() {
                let beam = self.sky.direct_lux * self.sky.light_direction.y().max(0.);
                estimate = daylight_meter(
                    &mut settings,
                    self.curve,
                    survey_ev(&self.sky),
                    self.sky.sky_lux,
                    beam,
                );
            }
            settings.grain = if self.curve == ToneCurve::AgX {
                SDR_DITHER
            } else {
                NIGHT_GRAIN * night
            };
            post = PostProcessProfile::new(settings, vec![])?.camera(eye);
            if let Some(ev) = estimate {
                post = post.with_exposure_estimate(ev)?;
            }
        }
        frame.set_post_process(post)?;
        frame.set_sky(self.sky, self.maps.atlas.snapshot())?;
        let w = self.snapshot.background;
        // In the clear-night preset the local haze has settled. Keep the
        // weather front and the daytime aerosol profile at full density.
        let clear = ((0.9 - w.cloud_cover) / 0.45).clamp(0., 1.);
        // The old weather curve already includes a rainfall allowance.
        // Replace it, retaining the dry background and the clear-night profile.
        let rain = crate::rain::RainModel::new(w.rain_mm_h).extinction_per_m();
        let extinction = if w.rain_mm_h > 0. {
            0.00185 + rain
        } else {
            w.extinction_per_m * (1. - 0.92 * clear * night)
        };
        frame.set_atmosphere(temporal::Atmosphere::new(
            extinction,
            self.ground.scene.daylight.map_or(28., |d| d.haze_height_m),
            [0.91, 0.955, 1.],
        )?);
        frame.set_clouds(
            temporal::CloudLayer::new(
                [w.cloud_base_m, w.cloud_base_m + w.cloud_depth_m],
                w.cloud_cover,
                super::Climate(self.ground.scene.daylight).cloud_extinction(w.rain_mm_h),
            )?
            .with_front(self.snapshot.front),
            self.snapshot.cloud_offset_m.to_array(),
        )?;
        let [origin, end] = self.ground.detail.base().grid().bounds();
        let sun = self
            .rock_shadows
            .then(|| Vec3::from(self.sun.direction()).normalize_or_zero());
        if !self.trail_pages.is_empty() {
            let camera = geometry::Camera::new(self.lens, self.extent, sun);
            for page in &self.trail_pages {
                page.select(&camera, !self.local_lights.is_empty(), &mut self.objects);
            }
        }
        let mut crowns = Default::default();
        if !self.terrain_only {
            #[cfg(all(
                feature = "frame-profiling",
                any(feature = "vulkan", feature = "d3d12")
            ))]
            let trees = crate::profiling::zone("terrain_woodland");
            // Use the last submitted view as the origin for both fades.
            // A dropped recording may be rebuilt for the same simulation tick.
            let previous = frame.previous_scene_graph();
            let current = frame.graph().graph_id();
            self.woodland.begin_plan(previous, current);
            self.woodland.plan(
                self.lens,
                self.extent,
                sun,
                &self.snapshot,
                self.weather.foliage_wetness(),
                self.region.as_ref(),
            )?;
            #[cfg(all(
                feature = "frame-profiling",
                any(feature = "vulkan", feature = "d3d12")
            ))]
            let _pine = {
                drop(trees);
                crate::profiling::zone("terrain_pine")
            };
            self.grove.begin_plan(previous, current);
            self.grove.plan(
                self.lens,
                self.extent,
                sun,
                &self.snapshot,
                self.weather.foliage_wetness(),
                self.grass.has_shoots.then_some(&mut crowns),
            )?;
        }
        let mut meadow = None;
        let objects = if self.terrain_only {
            &self.objects[..self.terrain_draws]
        } else if self.grass.active() {
            #[cfg(all(
                feature = "frame-profiling",
                any(feature = "d3d12", feature = "vulkan")
            ))]
            let _zone = crate::profiling::zone("terrain_grass");
            let (objects, draw) = self.grass.draw(
                (&self.maps.surface.field, &self.ground),
                (self.lens, sun),
                &self.snapshot,
                &self.objects,
                crowns,
                frame,
            )?;
            meadow = Some(draw);
            objects
        } else {
            &self.objects[..]
        };

        #[cfg(all(
            feature = "frame-profiling",
            any(feature = "vulkan", feature = "d3d12")
        ))]
        let assemble = crate::profiling::zone("terrain_assemble");
        let objects = if let Some(region) = &mut self.region {
            self.rocks
                .draw_region(self.lens, self.extent, sun, objects, region)?
        } else {
            self.rocks.draw(self.lens, self.extent, sun, objects)
        };
        let objects = if self.terrain_only {
            objects
        } else {
            self.woodland.draw(self.grove.draw(objects))
        };
        #[cfg(all(
            feature = "frame-profiling",
            any(feature = "vulkan", feature = "d3d12")
        ))]
        drop(assemble);
        let mut scene = SceneInput::new(&self.meshes, &self.materials, objects)
            .with_lights(&self.local_lights)
            .with_sun(self.sun)
            .with_bounds(self.bounds);
        if let Some(draw) = meadow {
            scene = scene.with_meadow(draw);
        }
        scene.environment = Some(&self.maps.ibl);
        if let Some(map) = &self.distant_sun
            && let Some((image, projection)) = map.view(frame.graph(), self.sky.light_direction)?
        {
            scene = scene.with_distant_sun(image, projection);
        }
        if !self.terrain_only
            && !self.indirect
            && let Some(mesh) = self.water_mesh
        {
            let seconds =
                (self.snapshot.time.wind as f64 / crate::environment::SECOND as f64) as f32;
            scene = scene.with_water(WaterSurface {
                mesh,
                levels: &self.weather.levels,
                terrain: self.maps.surface.horizon.snapshot(),
                reflection_window: self.maps.reflection_window(),
                bank: Some(self.maps.bank()),
                origin,
                size: [end[0] - origin[0], end[1] - origin[1]],
                soil: &self.weather.soil,
                ripples: &self.weather.waves,
                ripple_center: self.weather.rings.center().to_array(),
                seconds,
                phase: super::StreamSurface::phase(seconds),
                wind: w.wind.to_array(),
                rain_mm_h: w.rain_mm_h,
                turbidity: self.weather.water.turbidity(),
                reflect_sky: true,
                screen_reflections: self.screen_reflections,
                optics: WaterOptics::default(),
                tokens: geometry::WATER_TOKENS,
                view: self.water_view,
            });
        }
        if self.light != Light::Ibl
            && let Some(p) = &mut self.probes
        {
            let sky = self
                .probe_coverage
                .sky(self.sky.sky_lux, self.sky.sky_color);
            scene = scene.with_ddgi(
                p.update(frame, self.sun, sky, self.tick)?,
                if self.indirect {
                    DdgiView::Indirect
                } else {
                    DdgiView::Shaded
                },
            );
        }
        let graph = frame.graph();
        let tex = graph.import_image("rain atlas", self.maps.drops.snapshot())?;
        let view = graph.image_view(tex, 0, 0)?;
        frame.draw_scene_vfx(scene, 1., self.weather.drops.layer(), view)?;
        Ok(())
    }
}
// Match the normal ceiling to the contrast between daylight and open
// shade. A dark view can use the same number of stops again under canopy.
fn daylight_meter(
    settings: &mut PostProcessSettings,
    curve: ToneCurve,
    survey: f32,
    sky_lux: f32,
    beam_lux: f32,
) -> Option<f32> {
    const OPEN_SHADE: f32 = 1.02;
    let floor = settings.adaptation[0] + 0.1;
    let range = match curve {
        ToneCurve::Neutral => OPEN_SHADE,
        ToneCurve::AgX => (1. + beam_lux / sky_lux.max(1.))
            .log2()
            .clamp(OPEN_SHADE, 2.),
    };
    let baseline = (survey + range).clamp(floor, MAX_EXPOSURE_EV);
    settings.adaptation[1] = baseline;
    if curve == ToneCurve::Neutral {
        return None;
    }
    let reserve = range.min(MAX_EXPOSURE_EV - baseline);
    settings.adaptation[1] += reserve;
    settings.highlight_protection_ev = reserve;
    settings.adaptation[2] = 5.;
    settings.adaptation[3] = 2.;
    Some((survey + OPEN_SHADE).clamp(floor, MAX_EXPOSURE_EV))
}

pub fn survey_ev(sky: &SkyFrame) -> f32 {
    let lux = sky.sky_lux + sky.direct_lux * sky.light_direction.y().abs();
    // Never brighten a night survey beyond the studio's adaptation limit.
    // Moonless and moonlit views must expose the difference in actual light.
    (std::f32::consts::PI * 1.65 / lux.max(0.0001))
        .log2()
        .min(MAX_EXPOSURE_EV)
}
