use super::geometry::*;
use crate::weather::CLEAR_SUN_LUX;
use crate::{Game, valley::*};
use sashiko::asset::{
    Digest,
    vt::{PageKey, PageProducer, PinnedPages},
};
use sashiko::math::Vec3;
use sashiko::vegetation::cooked::{TreeMap, herb as herb_catalog};
use sashiko_renderer_pbr::{
    Frame, PipelineResult as Result, WindowRenderer, WindowRendererConfig,
    canvas::{CanvasFragment, FrameCanvas},
    core::{
        graph::ImageDesc,
        runtime::{ManagedImage, Runtime, RuntimeConfig},
    },
    material::{AlphaMode, MaterialHandle, Materials, graph as ir},
    mesh::{MeshCapacity, MeshData, MeshHandle, Meshes, SkinPoseId},
    model::MaterialLod,
    passes::{
        output::{
            CameraDisplay, DisplayPrograms, ExposureMode, OutputFragment, OutputPrograms,
            SdrOutput, ToneCurve,
        },
        pbr::PbrShaderAssets,
        temporal,
    },
    pbr::{Bounds, ShadowSettings, Sun, Transform},
    pipeline::{AssetPreparation, EnvironmentMaps, SceneAssets, SceneInput, StandardConfig},
    scene::RenderObject,
    view::CameraView,
};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

// Clear daylight. Sun is illuminance normal to the beam. The first row
// of the shipped sky-light.hdr16 stores upward diffuse irradiance.
const SKY_LUX: f32 = 13_326.;
const SKY_UP: [f32; 3] = [0.178_064_35, 0.310_916_9, 0.751_068_1];
const SKY_SCALE: f32 = SKY_LUX / (0.2126 * SKY_UP[0] + 0.7152 * SKY_UP[1] + 0.0722 * SKY_UP[2]);
pub(super) const FIXED_EV: f32 = -14.25;
// Lift deep shade above 8-bit quantization without adapting independently
// to the isolated direct, indirect and composite captures.
const FOREST_EV: f32 = -10.5;

mod forest;
mod herbs;
mod lod;
use lod::{LodView, fade};
mod actors;
mod indirect;
pub(super) use indirect::Lighting;
mod effects;
mod grove;
mod landscape;
mod post;
#[cfg(feature = "visual-qa")]
mod quality;
mod stream;
pub use post::Post;
#[cfg(feature = "capture")]
pub(super) use stream::TIGHT_GPU;

#[derive(Clone, Copy)]
struct Piece {
    mesh: MeshHandle,
    mat: MaterialHandle,
}
impl Piece {
    fn object(self, t: Transform) -> RenderObject {
        RenderObject::new(self.mesh, self.mat).with_transform(t)
    }
}

#[derive(Clone, Copy)]
struct Placement {
    material: MaterialLod,
    o: RenderObject,
    pos: Vec3,
    far: f32,
}
fn shadows() -> ShadowSettings {
    ShadowSettings {
        resolution: 1536,
        distance: 92.,
        ..Default::default()
    }
}

struct WorldAssets<'a> {
    worlds: [Option<&'a world::Landscape>; 2],
    peak: world::Population,
    trees: landscape::TreeSet,
    herbs: herb_catalog::Catalog,
    terrain_meshlets: bool,
}

impl<'a> WorldAssets<'a> {
    fn new(
        worlds: [Option<&'a world::Landscape>; 2],
        terrain_meshlets: bool,
        herbs: herb_catalog::Catalog,
    ) -> Self {
        let peak = worlds
            .into_iter()
            .flatten()
            .map(|s| s.peak())
            .fold(world::Population::default(), world::Population::union);
        let trees = landscape::TreeSet::new(
            worlds
                .into_iter()
                .flatten()
                .flat_map(|s| s.trees.required()),
        );
        Self {
            worlds,
            peak,
            herbs,
            trees,
            terrain_meshlets: terrain_meshlets && worlds[0].is_some(),
        }
    }
}

struct Maps {
    canopies: forest::layer::Canopies,
    images: BTreeMap<String, ManagedImage>,
    environment: EnvironmentMaps,
    terrain: Vec<(Digest, PinnedPages<ManagedImage>)>,
}

impl Maps {
    fn load(
        folder: &Path,
        renderer: &mut WindowRenderer,
        plan: &WorldAssets<'_>,
        fx: Option<&effects::Effects>,
        playable: bool,
        #[cfg(feature = "review")] studio: Option<[u32; 2]>,
    ) -> Result<Self> {
        let worlds = plan.worlds;
        let mut raw = vec![];
        let names = ["base-surface", "proposed-surface"];
        for (scene, name) in worlds.into_iter().zip(names) {
            if let Some(scene) = scene {
                let pages = scene.pages.layout();
                let [w, h] = pages.extent();
                raw.push((
                    name.to_owned(),
                    ImageDesc::rgba8(w, h),
                    scene.surface_page(pages.root())?,
                    0,
                ));
            }
        }
        let virtual_terrain = worlds.iter().any(Option::is_some);
        for (name, map) in herb_catalog::UNDERSTORY.into_iter().zip(TreeMap::FOLIAGE) {
            raw.push((
                name.to_owned(),
                map.description(),
                herbs::pixels(folder, name, map)?,
                0,
            ));
        }
        let common = [
            "ground",
            "ground-normal",
            "gravelly_sand",
            "gravelly_sand-normal",
            "cliff_side",
            "cliff_side-normal",
            "glyphs",
            "valley-fx",
            "bush",
            "trunk",
            "crown",
            "boulder",
            "traveller",
            "traveller-normal",
        ]
        .into_iter()
        .map(|name| {
            let srgb = !name.ends_with("-normal") && !matches!(name, "glyphs" | "valley-fx");
            (name.to_owned(), srgb)
        });
        for (name, srgb) in common.chain(plan.trees.textures()) {
            let path = if name.starts_with("traveller") {
                if !playable {
                    continue;
                }
                match crate::Traveller::local_folder() {
                    Some(local) => local.join(format!("{name}.rgba")),
                    None if name == "traveller" => folder.join("mannequin.rgba"),
                    None => continue,
                }
            } else {
                folder.join(format!("{name}.rgba"))
            };
            if name == "valley-fx" && fx.is_none() {
                continue;
            }
            if name.starts_with("ground") && !virtual_terrain
                || name.starts_with("gravelly_sand") && virtual_terrain
            {
                continue;
            }
            let data = std::fs::read(path)?;
            let get = |at| -> Result<u32> {
                Ok(u32::from_le_bytes(
                    data.get(at..at + 4).ok_or("texture header")?.try_into()?,
                ))
            };
            let (w, h, levels) = (get(0)?, get(4)?, get(8)?);
            if !(1..=4096).contains(&w)
                || !(1..=4096).contains(&h)
                || levels == 0
                || levels > 32 - w.max(h).leading_zeros()
            {
                return Err("texture extent".into());
            }
            if name == "valley-fx"
                && let Some(fx) = fx
            {
                fx.layer.world.library().validate_atlas(&name, [w, h])?;
            }
            let mut desc = if srgb {
                ImageDesc::rgba8_srgb(w, h)
            } else {
                ImageDesc::rgba8(w, h)
            };
            desc.mip_levels = levels;
            raw.push((name, desc, data, 12));
        }
        for (name, w, h, levels) in [
            ("sky-light", 64, 32, 1),
            ("reflection", 256, 128, 5),
            ("brdf", 128, 128, 1),
        ] {
            let mut desc = ImageDesc::rgba16_float(w, h);
            desc.mip_levels = levels;
            raw.push((
                name.to_owned(),
                desc,
                std::fs::read(folder.join(format!("{name}.hdr16")))?,
                0,
            ));
        }
        let [w, h] = sashiko::environment::sky::Atlas::EXTENT;
        raw.push((
            "celestial".into(),
            ImageDesc::rgba8(w, h),
            crate::weather::sky().atlas().0,
            0,
        ));
        let canopies = forest::layer::images(folder, &plan.trees, &mut raw)?;
        let mut descs = raw.iter().map(|(_, d, _, _)| *d).collect::<Vec<_>>();
        stream::reserve_images(&mut descs, virtual_terrain);
        #[cfg(feature = "review")]
        if let Some(extent) = studio {
            sashiko_world_review_tools::desktop::Textures::reserve(&mut descs, extent);
        }
        if renderer
            .replace_asset_reservations(
                "valley maps",
                &stream::buffers(plan, virtual_terrain),
                &descs,
                &[Default::default()],
            )?
            .is_pending()
        {
            return Err("texture setup requires idle window".into());
        }
        let mut images = BTreeMap::new();
        for (name, desc, bytes, start) in raw {
            renderer.check_texture_support(desc, true)?;
            let (ticket, owner) = renderer.upload_texture_mips(
                "valley maps",
                desc,
                0..desc.mip_levels,
                &bytes[start..],
            )?;
            let begin = Instant::now();
            while !renderer.poll_texture_upload(ticket)? {
                if begin.elapsed() > Duration::from_secs(60) {
                    return Err("texture upload timed out".into());
                }
                std::thread::yield_now();
            }
            images.insert(name, owner);
        }
        let environment = EnvironmentMaps {
            irradiance: images["sky-light"].snapshot().clone(),
            reflection: images["reflection"].snapshot().clone(),
            brdf_lut: images["brdf"].snapshot().clone(),
            nits_per_unit: SKY_SCALE,
            yaw_radians: 0.,
            max_prefilter_lod: 4,
        };
        // The regional queue owns submission and retirement. Each review
        // revision has a separate lookup and a permanent fallback.
        let mut terrain = Vec::with_capacity(2);
        for (scene, name) in worlds.into_iter().zip(names) {
            if let Some(scene) = scene {
                let root = images.remove(name).ok_or("missing terrain root")?;
                let pages = PinnedPages::new(
                    scene.pages.layout(),
                    (crate::streaming::CELLS + 2) as u16,
                    root,
                )?;
                terrain.push((scene.revision, pages));
            }
        }
        Ok(Self {
            images,
            canopies,
            environment,
            terrain,
        })
    }

    fn pages(&mut self, revision: Digest) -> Result<&mut PinnedPages<ManagedImage>> {
        self.terrain
            .iter_mut()
            .find(|(id, _)| *id == revision)
            .map(|(_, pages)| pages)
            .ok_or_else(|| "VT generation not prepared".into())
    }
}

struct Library {
    meshes: Meshes,
    materials: Materials,
    maps: Maps,
}
impl Library {
    fn terrain(
        &mut self,
        scene: &world::Landscape,
        detail: Option<PageKey>,
    ) -> Result<MaterialHandle> {
        use sashiko_renderer_pbr::material::TerrainParams;
        let pages = self.maps.pages(scene.revision)?;
        let layout = pages.layout();
        let (page, image) = pages
            .resolve(detail.unwrap_or(layout.root()))
            .ok_or("invalid terrain page")?;
        let image = image.snapshot().clone();
        let root = pages.root().snapshot().clone();
        let transform = |page| -> Result<[f32; 4]> {
            let [sx, sz, ox, oz] = layout.transform(page)?;
            // Terrain UV repeats every 5 m and starts at world zero.
            Ok([sx * 0.05, sz * 0.05, ox + 2.5 * sx, oz + 2.5 * sz])
        };
        Ok(self.materials.create_terrain(TerrainParams {
            albedo: self.maps.images["ground"].snapshot().clone(),
            normal_roughness: self.maps.images["ground-normal"].snapshot().clone(),
            page: image,
            root,
            page_uv: transform(page)?,
            root_uv: transform(layout.root())?,
            gutter: layout.gutter(),
            normal_strength: 0.7,
            visualize: scene.is_diagnostic(),
        })?)
    }
    fn paint(&mut self, name: &str, color: [f32; 3], glow: f32) -> Result<MaterialHandle> {
        let mut surface = ir::Material::dielectric()
            .base_color(color)
            .roughness(0.84)
            .emission_nits(color.map(|v| v * glow));
        let mut coverage = ir::Coverage {
            double_sided: true,
            ..Default::default()
        };
        let mut images = Vec::new();
        if !name.is_empty() {
            let base = ir::texture("base");
            images.push(("base", self.maps.images[name].snapshot().clone().into()));
            surface = surface.base_color(base.clone().color(color));
            if let Some(n) = self.maps.images.get(format!("{name}-normal").as_str()) {
                surface = surface.normal(ir::NormalMap {
                    scale: ir::Factor::Value(0.65),
                    ..ir::texture("normal").into()
                });
                images.push(("normal", n.snapshot().clone().into()));
            }
            if name == "bush" || (name == "traveller" && crate::Traveller::local_folder().is_some())
            {
                coverage.mode = AlphaMode::Mask;
                coverage.cutoff = 0.33;
                coverage.opacity = base.channel(ir::Channel::A);
            }
        }
        Ok(self
            .materials
            .create_pbr(surface.with_coverage(coverage), &images)?)
    }
    fn river(&mut self, layout: &Layout) -> Result<Option<RenderObject>> {
        let Some(routes) = layout.landscape.as_ref().and_then(|s| s.routes.as_deref()) else {
            return Ok(None);
        };
        let Some(mesh) = water(routes)? else {
            return Ok(None);
        };
        let water = ir::Material::dielectric()
            .base_color([0.035, 0.31, 0.39])
            .roughness(0.32)
            .with_coverage(ir::Coverage {
                mode: AlphaMode::Blend,
                opacity: 0.62.into(),
                double_sided: true,
                ..Default::default()
            });
        let mat = self.materials.create_pbr(water, &[])?;
        let mut object = self.shape(mesh, mat)?.object(Transform::IDENTITY);
        object.casts_shadow = false;
        Ok(Some(object))
    }
    fn shape(&mut self, data: MeshData, material: MaterialHandle) -> Result<Piece> {
        Ok(Piece {
            mesh: self.meshes.create(data)?,
            mat: material,
        })
    }
    fn solid(&mut self, mesh: MeshHandle, rgb: [f32; 3], emission: f32) -> Result<Piece> {
        Ok(Piece {
            mesh,
            mat: self.paint("", rgb, emission)?,
        })
    }
}

pub struct View {
    #[cfg(feature = "visual-qa")]
    parts: Option<quality::Parts>,
    #[cfg(feature = "review")]
    pub review: Option<Review>,
    grove: Option<grove::Grove>,
    trees: forest::layer::Layer,
    #[cfg(feature = "capture")]
    trial: Option<RenderObject>,
    post: Post,
    fx: Option<effects::Effects>,
    lib: Library,
    landscape: Vec<Placement>,
    authored_lods: [Option<(Placed, MaterialLod)>; MAX_PLACEMENTS],
    water: Option<RenderObject>,
    instances: usize,
    cover: stream::Cover,
    placement_jobs: Option<stream::PlacementJobs>,
    palette: landscape::Palette,
    pub(super) environment: sashiko::environment::Snapshot,
    clouds: bool,
    title_tick: u64,
    actors: Option<actors::Cast>,
    prepared: Vec<RenderObject>,
    visible: Vec<RenderObject>,
    sun: Sun,
    indirect: Option<sashiko_renderer_pbr::ddgi::WindowProbes>,
    lighting: Option<sashiko::environment::sky::SkyFrame>,
    ddgi_view: Option<sashiko_renderer_pbr::pbr::DdgiView>,
    bounds: Bounds,
}
#[cfg(feature = "review")]
pub struct Review {
    picks: Vec<((bool, u64), usize)>,
    pub terrain_only: bool,
    pub after: bool,
    alternate: [Option<RenderObject>; 25],
    water: Option<RenderObject>,
}
impl View {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        folder: &Path,
        game: &Game,
        jobs: Option<super::render_jobs::RenderJobs>,
        #[cfg(feature = "review")] comparison: Option<&Layout>,
        #[cfg(feature = "review")] studio: Option<[u32; 2]>,
        window: Arc<sashiko::window::NativeWindow>,
        backend: RuntimeConfig,
        window_config: WindowRendererConfig,
        camera: CameraView,
        mut config: StandardConfig,
        reconstruction: &super::resolution::Settings,
        mut post: Post,
        clear_sky: bool,
        vfx: bool,
        world: Option<&str>,
    ) -> Result<(Self, WindowRenderer)> {
        let layout = game.world.layout();
        let format = backend.shader_format();
        // A view prepares one set of image and ground mesh classes. A mixed
        // pair would need both the procedural and virtual terrain resources.
        #[cfg(feature = "review")]
        if comparison.is_some_and(|other| other.landscape.is_some() != layout.landscape.is_some()) {
            return Err("cannot compare worlds with different terrain formats".into());
        }
        #[cfg(feature = "review")]
        let second = comparison
            .and_then(|other| other.landscape.as_deref())
            .filter(|v| Some(*v) != layout.landscape.as_deref());
        #[cfg(not(feature = "review"))]
        let second = None;
        let plan = WorldAssets::new(
            [layout.landscape.as_deref(), second],
            reconstruction.shadows.terrain_meshlets(),
            herbs::catalog(folder)?,
        );
        #[cfg(feature = "capture")]
        let trial = super::is_forest_trial(world);
        #[cfg(feature = "capture")]
        let trial_config = trial.then(|| forest_trial::Trial {
            height: camera.extent[1],
            faults: world == Some("forest-faults"),
        });
        #[cfg(feature = "capture")]
        let (plan, world) = if trial {
            let trees = landscape::TreeSet::new(forest_trial::TREES.into_iter());
            (WorldAssets { trees, ..plan }, Some("off"))
        } else {
            (plan, world)
        };
        let layouts = std::iter::once(layout);
        #[cfg(feature = "review")]
        let layouts = layouts.chain(comparison.filter(|l| l.landscape != layout.landscape));
        let mut trees = forest::layer::Layer::open(
            folder,
            layouts,
            #[cfg(feature = "capture")]
            trial_config,
        )?;
        let instances = landscape::instances(plan.peak)?;
        #[cfg(feature = "capture")]
        let instances = if trial { 1 } else { instances };
        let instances = instances + trees.capacity();
        let shaders = folder.join("shaders");
        let read = |n: &str| {
            std::fs::read(
                shaders
                    .join(format.asset_directory())
                    .join(format!("{n}.{}", format.extension())),
            )
        };
        let mut meshes = Meshes::new(MeshCapacity {
            // One water mesh per version. Tree meshes (3 LODs, trunk and
            // foliage) are shared, terrain tiles belong to each version.
            meshes: 130
                + usize::from(cfg!(feature = "capture"))
                + herbs::MESHES
                + 1
                + plan.trees.mesh_count()
                + if cfg!(feature = "review") { 25 + 1 } else { 0 },
            retired_mesh_versions: stream::SLOTS,
        })?;
        let mut materials = Materials::default();
        let fxaa = reconstruction.uses_fxaa(
            post.active && post.quality == sashiko::post_process::PostProcessQuality::Low,
        );
        #[cfg(feature = "review")]
        let output_fxaa = fxaa && studio.is_none();
        #[cfg(not(feature = "review"))]
        let output_fxaa = fxaa;
        let output = SdrOutput::display(output_fxaa);
        config.fxaa = output_fxaa;
        config.display = Some(CameraDisplay {
            curve: ToneCurve::AgX,
            mode: ExposureMode::Fixed(if reconstruction.ddgi_view.is_some() {
                FOREST_EV
            } else {
                FIXED_EV
            }),
            compensation_ev: 0.,
        });
        let mut shadow_settings = shadows();
        if let Some(bias) = reconstruction.virtual_lod_bias {
            shadow_settings.virtual_lod_bias = bias;
            config.virtual_shadows = Some(
                sashiko_renderer_pbr::passes::virtual_shadow::VirtualShadowPrograms::import(
                    format,
                    false,
                    reconstruction.shadows.meshlet_options(),
                    |name| -> Result<_> { Ok(read(name)?) },
                )?,
            );
        }
        config.shadows = Some(shadow_settings);
        config.shadow_front_to_back = reconstruction.shadows.sort;
        // SAFETY: This application pins the reviewed compiler output independently of the runtime files.
        config.shader_assets = unsafe {
            PbrShaderAssets::from_reviewed_directory(
                format,
                &shaders,
                include_str!("../../pipeline/materials.sha256"),
            )
        }?;
        config.shader_assets.register_graphs(
            ir::MaterialGraph::named_from_json(include_bytes!("../../pipeline/materials.json"))?
                .into_values(),
        )?;
        let lut = std::fs::read(folder.join("agx-base.rgba16f"))?;
        let canvas = FrameCanvas::import(
            format,
            Some(&read(CanvasFragment::Image.module())?),
            Some(&read(CanvasFragment::Fill.module())?),
        )?;
        #[cfg(feature = "review")]
        let canvas = if studio.is_some() {
            let shader = read(OutputFragment::Sdr(SdrOutput::display(fxaa)).module())?;
            canvas.with_surface(sashiko_world_review_tools::desktop::native_program(
                format,
                fxaa,
                &shader,
                sashiko_world_review_tools::studio::UI_DRAWS,
            )?)
        } else {
            canvas
        };
        let mut assets = SceneAssets::new(&mut meshes, &mut materials, &[])
            .with_render_scale(reconstruction.scale)
            .with_render_scale_options(reconstruction.alternatives())
            .with_output_programs(OutputPrograms::import(
                format,
                output,
                &read(OutputFragment::ToneNeutral.module())?,
                &read(OutputFragment::Sdr(output).module())?,
            )?)
            .with_display_programs(DisplayPrograms::import(
                ToneCurve::AgX,
                format,
                |n| -> Result<_> { Ok(read(n)?) },
            )?)
            .with_frame_canvas(canvas);
        if post.active {
            let p = sashiko::post_process::PostProcessPrograms::import(
                &post.profile,
                format,
                |n| -> Result<_> { Ok(read(n)?) },
            )?;
            post.programs = Some(p.clone());
            assets = assets.with_post_programs(p);
        }
        #[cfg(feature = "review")]
        let playable = comparison.is_none();
        #[cfg(not(feature = "review"))]
        let playable = true;
        let playable = playable && !reconstruction.forest_tour;
        let traveller = playable.then(crate::Traveller::mesh).transpose()?;
        let needs_motion = !fxaa || post.programs.as_ref().is_some_and(|p| p.motion_required());
        if needs_motion || reconstruction.froxel.is_none() {
            let motion = read(temporal::MOTION_MODULE)?;
            let cloud = read(temporal::CLOUD_MODULE)?;
            let temporal = if fxaa {
                temporal::TemporalPrograms::atmosphere_only(format, &motion, &cloud)?
            } else {
                temporal::TemporalPrograms::import(
                    format,
                    &motion,
                    &cloud,
                    &read(temporal::MODULE)?,
                )?
            };
            let temporal = if needs_motion {
                temporal.with_object_motion(
                    format,
                    &read("object_motion.vert")?,
                    &read("object_motion.frag")?,
                    instances + 256,
                    traveller
                        .as_ref()
                        .map(|skin| u32::try_from(skin.skin().vertices.len()))
                        .transpose()?
                        .as_slice(),
                )?
            } else {
                temporal
            };
            let temporal = if !fxaa && reconstruction.supersampled {
                temporal.with_supersampled_history(format, &read(temporal::DOWNSAMPLE_MODULE)?)?
            } else {
                temporal
            };
            assets = assets.with_temporal_programs(
                temporal.with_quality(reconstruction.quality.unwrap_or_default()),
            );
        }
        if let Some(fog) = reconstruction.froxel {
            let programs = sashiko_renderer_pbr::passes::froxel::FroxelPrograms::import(
                fog,
                format,
                |n| -> Result<_> { Ok(read(n)?) },
            )?;
            assets = assets.with_froxel_programs(programs);
        }
        #[cfg(feature = "capture")]
        let vfx = vfx && !trial;
        let fx = if vfx {
            let fx = effects::Effects::new(folder, game)?;
            let mut programs = sashiko_renderer_pbr::vfx::VfxPrograms::import(
                format,
                |n| -> Result<_> { Ok(read(n)?) },
                Some(fx.layer.world.capacity()),
                &[fx.hud.world.capacity()],
            )?;
            if reconstruction.froxel.is_some() {
                programs = programs.with_froxel(format, |n| -> Result<_> { Ok(read(n)?) })?;
            }
            assets = assets.with_vfx_programs(programs);
            Some(fx)
        } else {
            None
        };
        let grove = grove::Grove::open(world)?;
        if grove.is_some() {
            let mut cover =
                sashiko::world::WorldPrograms::import(format, |n| -> Result<_> { Ok(read(n)?) })?;
            if needs_motion {
                cover = cover.with_motion(
                    format,
                    &read("world_motion.vert")?,
                    &read("world_motion.frag")?,
                )?;
            }
            assets = assets.with_world_programs(cover);
        }
        assets.agx_lut = Some(&lut);
        let mut renderer = WindowRenderer::new_configured(
            window,
            backend,
            camera,
            config,
            assets,
            window_config,
            |_| Ok(()),
        )?;
        let maps = Maps::load(
            folder,
            &mut renderer,
            &plan,
            fx.as_ref(),
            playable,
            #[cfg(feature = "review")]
            studio,
        )?;
        let mut lib = Library {
            meshes,
            materials,
            maps,
        };
        let mut prepared = Vec::new();
        let (landscape, palette) =
            landscape::generate(&mut lib, folder, layout, &plan, reconstruction)?;
        #[cfg(feature = "capture")]
        let trial = if trial {
            let mat = lib.paint("", [0.085, 0.11, 0.045], 0.)?;
            let ground = lib.shape(trial_floor()?, mat)?.object(Transform::IDENTITY);
            prepared.push(ground);
            Some(ground)
        } else {
            None
        };
        let water = lib.river(layout)?;
        prepared.extend(water);
        #[cfg(feature = "review")]
        let review = if let Some(other) = comparison {
            let mut alternate = [None; 25];
            let ground = if let Some(scene) = second {
                lib.terrain(scene, None)?
            } else {
                palette.soil
            };
            for (i, slot) in alternate.iter_mut().enumerate() {
                if layout.changed(other, cell(i)) {
                    let proxy = lib
                        .shape(proxy(i, other)?, ground)?
                        .object(Transform::IDENTITY);
                    prepared.push(proxy);
                    *slot = Some(proxy);
                }
            }
            let water = lib.river(other)?;
            prepared.extend(water);
            Some(Review {
                water,
                picks: Vec::with_capacity(instances),
                terrain_only: false,
                after: false,
                alternate,
            })
        } else {
            None
        };
        let cover = stream::Cover::open(folder, &palette, &plan, grove.is_some())?;
        palette.prepare(&mut prepared);
        trees.register(&mut lib, &palette, &mut prepared)?;
        let actors = traveller
            .map(|mesh| actors::Cast::new(&mut lib, &mut prepared, mesh))
            .transpose()?;
        prepared.extend(landscape.iter().map(|v| v.o));
        let visible = Vec::with_capacity(
            prepared.len() + instances + stream::SLOTS + (MAX_PLACEMENTS + 1) * 3,
        );
        let placement_jobs = if let Some(jobs) = jobs {
            renderer.prepare_scene_jobs(jobs.team.clone(), jobs.min_objects)?;
            #[cfg(feature = "capture")]
            let placements = trial.is_none();
            #[cfg(not(feature = "capture"))]
            let placements = true;
            placements.then(|| stream::PlacementJobs::new(jobs.team, plan.peak, trees.capacity()))
        } else {
            None
        };
        let mut world = Self {
            placement_jobs,
            #[cfg(feature = "visual-qa")]
            parts: None,
            instances,
            #[cfg(feature = "review")]
            review,
            grove,
            trees,
            #[cfg(feature = "capture")]
            trial,
            post,
            fx,
            lib,
            landscape,
            authored_lods: [None; MAX_PLACEMENTS],
            water,
            cover,
            palette,
            environment: game.environment(),
            clouds: !clear_sky,
            title_tick: 0,
            actors,
            prepared,
            visible,
            sun: Sun::from_lux([-0.28, 0.62, 0.73], [1., 0.84, 0.71], CLEAR_SUN_LUX)?,
            indirect: None,
            lighting: None,
            ddgi_view: reconstruction.ddgi_view,
            bounds: Bounds::new([-600., -105., -600.], [600., 200., 600.])?,
        };
        #[cfg(feature = "capture")]
        if world.trial.is_some() {
            world.bounds = Bounds::new([-1000., -70., -1000.], [1000., 200., 1000.])?;
        }
        if let Some(probes) =
            indirect::prepare(reconstruction.ddgi, &mut renderer, &mut world, layout)?
        {
            world.indirect = Some(probes);
        } else {
            renderer.prepare_scene(world.assets())?;
        }
        Ok((world, renderer))
    }
    #[cfg(feature = "capture")]
    pub fn forest_trial(&self) -> bool {
        self.trial.is_some()
    }
    #[cfg(feature = "capture")]
    pub fn complete(&self, game: &Game, menu: &super::Menu) -> bool {
        self.cover.complete(game, menu.focus(game), |_| true)
    }
    /// A paused inspector may wait for transfers, never for future simulation
    /// ticks. Valley::update publishes at most one new terrain tile per tick.
    #[cfg(all(feature = "qa", feature = "capture"))]
    pub fn published_ready(&self, game: &Game, menu: &super::Menu) -> bool {
        self.cover
            .complete(game, menu.focus(game), |r| game.world.active(r))
    }
    pub fn drain(&mut self, renderer: &mut WindowRenderer) -> Result<()> {
        self.cover.drain(renderer)
    }
    pub fn assets(&mut self) -> SceneAssets<'_> {
        let mut assets = SceneAssets::new(
            &mut self.lib.meshes,
            &mut self.lib.materials,
            &self.prepared,
        );
        assets.reserve_repeated_pbr_instances(self.instances);
        self.cover.prepare(&mut assets);
        assets
    }
    pub fn pace(&mut self, interval: Duration) {
        self.cover.pace(interval);
    }

    pub fn retry_transfer(&mut self, g: &Game, renderer: &mut WindowRenderer) -> Result<()> {
        self.cover.retry_transfer(g, &mut self.lib, renderer)
    }

    pub fn sync(
        &mut self,
        g: &Game,
        menu: &mut super::Menu,
        renderer: &mut WindowRenderer,
        camera: CameraView,
    ) -> Result<()> {
        let focus = menu.focus(g);
        let high = menu.settings.high;
        // Prepare once for visibility, geometry, lighting and all draw retries.
        // The title is a separately lit portrait with its own preview clock.
        if menu.page == super::Page::Title {
            self.lighting = None;
            self.environment = g.weather.at(self.title_tick);
            self.sun = Sun::from_lux([-0.28, 0.62, 0.73], [1., 0.84, 0.71], CLEAR_SUN_LUX)?;
        } else {
            self.environment = g.environment();
            let lighting = crate::weather::sky().at(&self.environment);
            self.sun = Sun::from_lux(
                lighting.light_direction.to_array(),
                lighting.light_color,
                lighting.direct_lux,
            )?;
            self.lighting = Some(lighting);
        }
        #[cfg(feature = "capture")]
        if let Some(ground) = self.trial {
            let snapshot = lod::LodSnapshot::new(
                g,
                focus,
                camera,
                high,
                self.sun,
                self.environment.wind,
                #[cfg(feature = "review")]
                false,
            );
            self.visible.clear();
            self.visible.push(ground);
            return self.trees.draw(
                g.world.layout_owner(),
                &snapshot.view(),
                camera,
                &mut self.visible,
                #[cfg(feature = "review")]
                None,
            );
        }
        #[cfg(feature = "frame-profiling")]
        let stream = sashiko::profiling::zone("stream");
        self.cover.update(g, focus, &mut self.lib, renderer)?;
        #[cfg(feature = "frame-profiling")]
        drop(stream);
        if let Some(grove) = &mut self.grove {
            grove.sync(g, focus)?;
        }
        #[cfg(feature = "editor")]
        if let Some(e) = &mut menu.editor {
            self.cover.inspect(g, e);
            e.labels(g.world.layout());
        }
        let snapshot = lod::LodSnapshot::new(
            g,
            focus,
            camera,
            high,
            self.sun,
            self.environment.wind,
            #[cfg(feature = "review")]
            self.review.is_some(),
        );
        let view = snapshot.view();
        #[cfg(feature = "visual-qa")]
        let view = {
            let mut v = view;
            v.parts = self.parts.as_ref();
            if let Some(p) = v.parts {
                p.borrow_mut().clear();
            }
            v
        };
        let v = &mut self.visible;
        v.clear();
        #[cfg(feature = "review")]
        let terrain_only = self.review.as_ref().is_some_and(|s| s.terrain_only);
        #[cfg(not(feature = "review"))]
        let terrain_only = false;
        self.cover.draw_terrain(g, &view, v);
        // The first 25 objects are the distant terrain cells. During review
        // each version has immutable proxies for its changed cells.
        for i in 0..25 {
            if !self.cover.ready(g, cell(i)) {
                let object = self.landscape[i].o;
                #[cfg(feature = "review")]
                let object = self
                    .review
                    .as_ref()
                    .filter(|s| s.after)
                    .and_then(|s| s.alternate[i])
                    .unwrap_or(object);
                v.push(object);
                #[cfg(feature = "visual-qa")]
                view.terrain(v, v.len() - 1, cell(i), None);
            }
        }
        if terrain_only {
            return Ok(());
        }
        let water = self.water;
        #[cfg(feature = "review")]
        let water = if let Some(state) = self.review.as_ref().filter(|r| r.after) {
            state.water
        } else {
            water
        };
        if !g
            .world
            .layout()
            .landscape
            .as_ref()
            .is_some_and(|land| land.is_diagnostic())
        {
            #[cfg(feature = "visual-qa")]
            let start = v.len();
            v.extend(water);
            #[cfg(feature = "visual-qa")]
            view.tag(
                v,
                start,
                || ("water".into(), "river surface".into()),
                |_| None,
                None,
            );
        }
        for (index, &item) in g.world.layout().items().iter().enumerate() {
            if !matches!(item.prop, Prop::Tree | Prop::Fir) && g.world.active(id(item.position())) {
                #[cfg(feature = "visual-qa")]
                let start = v.len();
                view.authored(
                    g.world.layout(),
                    item,
                    &self.palette,
                    &mut self.authored_lods[index],
                    v,
                );
                #[cfg(feature = "visual-qa")]
                view.tag(
                    v,
                    start,
                    || {
                        (
                            format!("layout/{}/{}", item.x, item.z),
                            format!("layout {:?} at {},{}", item.prop, item.x, item.z),
                        )
                    },
                    |_| Some(0),
                    None,
                );
            }
        }
        #[cfg(feature = "editor")]
        if let Some(e) = &menu.editor
            && e.active
            && let Some(actors) = &self.actors
        {
            if e.sculpting {
                actors.brush(focus, e.radius.into(), g.world.layout(), v);
            } else if !g
                .world
                .layout()
                .items()
                .iter()
                .any(|p| p.x == e.cursor.x && p.z == e.cursor.z)
            {
                self.palette.draw(g.world.layout(), e.cursor, v);
            }
            let mut marker = actors.ring.object(pose(
                focus + Vec3::Y * 0.35,
                Vec3::ONE * if e.sculpting { 0.6 } else { 2.4 },
                0.,
            ));
            marker.casts_shadow = false;
            v.push(marker);
        }
        for item in &mut self.landscape[25..] {
            #[cfg(feature = "visual-qa")]
            let start = v.len();
            view.append(item, &self.palette, v);
            #[cfg(feature = "visual-qa")]
            view.tag(
                v,
                start,
                || {
                    (
                        format!(
                            "landmark/{:08x}/{:08x}",
                            item.pos.x().to_bits(),
                            item.pos.z().to_bits()
                        ),
                        format!("landscape landmark {:?}", item.pos),
                    )
                },
                |_| Some(0),
                None,
            );
        }
        self.cover.draw_placements(
            g,
            &view,
            &self.palette,
            v,
            self.placement_jobs.as_mut(),
            #[cfg(feature = "review")]
            self.review.as_mut(),
            &mut self.trees,
            camera,
        )?;
        if let Some(actors) = &mut self.actors {
            #[cfg(feature = "visual-qa")]
            let start = v.len();
            actors.animate(g, &mut self.lib.meshes, v)?;
            #[cfg(feature = "visual-qa")]
            for i in start..v.len() {
                view.tag(
                    &v[..=i],
                    i,
                    || (format!("cast/{}", i - start), "animated cast slot".into()),
                    |_| None,
                    None,
                );
            }
        }
        #[cfg(feature = "visual-qa")]
        view.finish_tags(v)?;
        Ok(())
    }
    pub fn draw(
        &mut self,
        frame: &mut Frame<'_>,
        ui: Option<&mut super::hud::Hud>,
        game: &Game,
        menu: &super::Menu,
    ) -> Result<()> {
        let sun = self.sun;
        #[cfg(feature = "frame-profiling")]
        if sashiko_renderer_pbr::core::profiling::trace::is_recording() {
            use sashiko::profiling::count;
            count("scene_objects", self.visible.len() as u64);
            let mut full = 0;
            let mut distant = 0;
            for o in &self.visible {
                full += u64::from(o.material == self.palette.rock.mat);
                distant += u64::from(Some(o.material) == self.palette.boulder.distant);
            }
            count("boulder_full_draws", full);
            count("boulder_distant_draws", distant);
        }
        let mut scene = SceneInput::new(&self.lib.meshes, &self.lib.materials, &self.visible)
            .with_sun(sun)
            .with_bounds(self.bounds);
        let source = self
            .cover
            .lighting(game, id(menu.focus(game)))
            .unwrap_or(&self.lib.maps.environment);
        let scale = self
            .lighting
            .map_or(SKY_SCALE, |l| SKY_SCALE * l.sky_lux / SKY_LUX);
        let maps = EnvironmentMaps {
            nits_per_unit: scale,
            irradiance: source.irradiance.clone(),
            reflection: source.reflection.clone(),
            brdf_lut: source.brdf_lut.clone(),
            yaw_radians: source.yaw_radians,
            max_prefilter_lod: source.max_prefilter_lod,
        };
        scene.environment = Some(&maps);
        if let Some(lighting) = self.lighting
            && self.ddgi_view.is_none()
        {
            frame.set_sky(lighting, self.lib.maps.images["celestial"].snapshot())?;
        }
        if let Some(probes) = &mut self.indirect {
            scene = scene.with_ddgi(
                probes.update(frame, sun, indirect::sky(scale), game.clock)?,
                self.ddgi_view.unwrap_or_default(),
            );
        }
        // Use the same world-space mixture as the surface under the camera.
        let eye = game.view.eye;
        if self.post.active {
            let eye = frame.scene_view().camera.eye();
            let camera = self.post.profile.camera(eye);
            // Reserve focus pulls for the title and the relic discovery.
            let lens = if menu.page == super::Page::Title {
                camera.focus(
                    (game.player + Vec3::Y * 1.58 - Vec3::from_array(eye))
                        .dot(game.view.forward)
                        .max(0.6),
                    0.6,
                )?
            } else {
                let relic = at(RELIC) + Vec3::Y * 1.3;
                let weight = if game.progress.relic || game.progress.seals != 3 {
                    0.
                } else {
                    ((8. - (game.player - relic).length()) / 4.).clamp(0., 1.)
                };
                camera.focus((Vec3::from_array(eye) - relic).length().max(0.6), weight)?
            };
            frame.set_post_process(lens)?;
        }
        // Isolate the surface light transport in diagnostic captures.
        if self.ddgi_view.is_none() {
            let (dust, mist) = game
                .world
                .layout()
                .landscape
                .as_ref()
                .and_then(|scene| scene.map.sample([eye.x(), eye.z()]))
                .map(|sample| {
                    (
                        sample.property("dust").clamp(0., 1.),
                        sample.property("mist").clamp(0., 1.),
                    )
                })
                .unwrap_or((0., 0.));
            let air = self.environment.sample(eye).weather;
            let extinction = air.extinction_per_m;
            let aerosol = temporal::Atmosphere::new(extinction, 23., [0.92, 0.97, 1.])?
                .blend(
                    temporal::Atmosphere::new(extinction + 0.0038, 29., [1., 0.79, 0.48])?,
                    dust,
                )
                .blend(
                    temporal::Atmosphere::new(extinction + 0.005, 22., [0.9, 0.97, 1.])?,
                    mist,
                );
            frame.set_atmosphere(aerosol);
            if self.clouds {
                let w = self.environment.background;
                let layer = temporal::CloudLayer::new(
                    [w.cloud_base_m, w.cloud_base_m + w.cloud_depth_m],
                    w.cloud_cover,
                    0.059,
                )?
                .with_front(self.environment.front);
                frame.set_clouds(layer, self.environment.cloud_offset_m.to_array())?;
            }
        }
        #[cfg(feature = "review")]
        let show_grove = !self.review.as_ref().is_some_and(|s| s.terrain_only);
        #[cfg(not(feature = "review"))]
        let show_grove = true;
        if show_grove && let Some(grove) = &mut self.grove {
            grove.draw(frame, self.environment.wind, menu.settings.high)?;
        }
        let effects = if let Some(fx) = &mut self.fx {
            let g = frame.graph();
            let handle = g.import_image(
                "VFX atlas",
                self.lib.maps.images[fx.layer.world.atlas()].snapshot(),
            )?;
            let atlas = g.image_view(handle, 0, 0)?;
            frame.draw_scene_vfx(scene, 1., &mut fx.layer, atlas)?;
            Some((fx, atlas))
        } else {
            frame.draw_scene(scene, 1.)?;
            None
        };
        #[cfg(feature = "capture")]
        let ui = ui.filter(|_| self.trial.is_none());
        if let Some(ui) = ui {
            ui.draw(frame, self.lib.maps.images["glyphs"].snapshot(), game, menu)?;
        }
        if let Some((fx, atlas)) = effects
            && menu.page == super::Page::Play
        {
            frame.draw_vfx_overlay(&mut fx.hud, atlas, [1280, 720], None)?;
        }
        Ok(())
    }
    #[cfg(feature = "capture")]
    pub fn report(&self) {
        self.cover.report();
        self.trees.report();
    }
    #[cfg(feature = "review")]
    pub fn settled(&self, game: &Game, menu: &super::Menu) -> bool {
        self.complete(game, menu) && self.cover.settled()
    }

    #[cfg(feature = "review")]
    pub fn selection(
        &self,
        game: &Game,
        camera: CameraView,
        depth: &[u8],
    ) -> Result<(
        sashiko_world_review_core::view::Selection,
        Vec<sashiko_world_review_core::landscape::Instance>,
    )> {
        let mut map = sashiko_world_review_core::view::Selection::new(camera, depth)?;
        let mut instances = vec![];
        for i in 0..25 {
            if let Some(s) = game.world.surface(cell(i))
                && self.cover.ready(game, cell(i))
            {
                map.terrain(
                    s.grid.vertices().iter().map(|v| v.to_array()),
                    s.grid.triangles(),
                )?;
            }
        }
        if let Some(state) = self.review.as_ref().filter(|s| !s.terrain_only) {
            let mut parts = Vec::with_capacity(3);
            let layout = game.world.layout();
            let mut ordinals = BTreeMap::new();
            for (i, &item) in layout.items().iter().enumerate() {
                if matches!(item.prop, Prop::Tree | Prop::Fir) {
                    ordinals.insert((true, world::forest::authored_id(layout, i)), i.try_into()?);
                } else if game.world.active(id(item.position())) {
                    parts.clear();
                    self.palette.draw(layout, item, &mut parts);
                    parts.retain(|p| p.camera_visible);
                    map.placement(i.try_into()?, &self.lib.meshes, &parts)?;
                }
            }
            for i in 0..25 {
                let active = game.world.active(cell(i));
                for (item, rule) in layout.generated(cell(i)).filter(|(_, r)| !r.ground_cover) {
                    if !active
                        && !matches!(Prop::from_asset(&rule.asset), Some(Prop::Tree | Prop::Fir))
                    {
                        continue;
                    }
                    ordinals.insert(
                        (false, item.id),
                        u16::try_from(layout.items().len() + instances.len())?,
                    );
                    instances.push(sashiko_world_review_core::landscape::Instance::new(
                        item, rule,
                    ));
                }
            }
            // Project exactly the drawn instances, including sway and both
            // adjacent LODs during a transition. The captured D32 resolves occlusion.
            for (id, index) in &state.picks {
                if let Some(&ordinal) = ordinals.get(id) {
                    map.placement(
                        ordinal,
                        &self.lib.meshes,
                        std::slice::from_ref(&self.visible[*index]),
                    )?;
                }
            }
        }
        Ok((map, instances))
    }
    pub fn close(mut self, rt: &mut Runtime) -> Result<()> {
        if let Some(probes) = self.indirect.take() {
            probes.release(rt)?;
        }
        self.lib.meshes.release_gpu(rt)?;
        self.lib.materials.clear(rt)?;
        drop(self);
        rt.collect_released_images()?;
        Ok(())
    }
}
