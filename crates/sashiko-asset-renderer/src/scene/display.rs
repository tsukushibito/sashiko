use super::{FilmProjection, InfiniteSky, PerspectiveView};
use crate::{BlobRef, ObjectStore};
use glam::{Mat4, Vec3};
use sashiko_renderer_pbr::{
    PipelineResult,
    core::{
        graph::ImageDesc,
        runtime::{ManagedImage, Runtime},
    },
    material::{MaterialHandle, Materials},
    mesh::Meshes,
    model::{MaterialLod, MaterialLodMode, projected_size},
    passes::output::FilmOutput,
    pbr::{Bounds, Projection, Sun, ViewInput},
    pipeline::{AssetPreparation, EnvironmentMaps, SceneAssets, SceneInput},
    scene::RenderObject,
    view::{CameraView, ViewId},
};
use std::{collections::HashMap, path::Path};

mod load;
mod reflections;
mod streaming;

pub use load::SceneLoad;

/// External standard stages published for one backend of a cooked scene.
pub struct SceneShaders {
    directory: std::path::PathBuf,
    format: sashiko_renderer_pbr::shader_assets::ShaderFormat,
    manifest: std::collections::BTreeMap<String, String>,
}

impl SceneShaders {
    pub fn open(
        root: &Path,
        format: sashiko_renderer_pbr::shader_assets::ShaderFormat,
    ) -> PipelineResult<Self> {
        let directory = root.join(format.asset_directory());
        let file = directory.join("manifest.json");
        let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let manifest =
            serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", file.display()))?;
        Ok(Self {
            directory,
            format,
            manifest,
        })
    }

    /// Untrusted package contents. The host verifies the inventory against
    /// its compiled-in review before it can authorize any generated module.
    pub fn material_inventory(&self) -> PipelineResult<String> {
        let path = self
            .directory
            .parent()
            .ok_or("missing shader root")?
            .join(format!(
                "materials-{}.review",
                self.format.asset_directory()
            ));
        Ok(std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?)
    }

    pub fn read(&self, module: &str) -> PipelineResult<Vec<u8>> {
        if module.starts_with("materials/") {
            let file = sashiko_renderer_pbr::shader_assets::module_path(self.format, module)?;
            let path = self.directory.join(file);
            return Ok(std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?);
        }
        let relative =
            sashiko_renderer_pbr::shader_assets::asset_path(&self.manifest, self.format, module)
                .map_err(|e| format!("{}: {e}", self.directory.display()))?;
        let path = self.directory.join(relative);
        Ok(std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?)
    }
}

pub trait RenderCamera {
    fn camera(&self, extent: [u32; 2], clip: [f32; 2]) -> PipelineResult<CameraView>;
}
impl RenderCamera for PerspectiveView {
    fn camera(&self, extent: [u32; 2], clip: [f32; 2]) -> PipelineResult<CameraView> {
        let eye = Vec3::from(self.position);
        let direction = Vec3::from(self.forward)
            .try_normalize()
            .ok_or("zero camera direction")?;
        let up = Vec3::from(self.up)
            .try_normalize()
            .ok_or("zero camera up")?;
        if direction.cross(up).length_squared() < f32::EPSILON
            || extent.contains(&0)
            || !(0. < self.vertical_fov_degrees && self.vertical_fov_degrees < 180.)
            || !(0. < clip[0] && clip[0] < clip[1])
        {
            return Err("invalid scene camera".into());
        }
        let aspect = extent[0] as f32 / extent[1] as f32;
        let mut projection = Mat4::perspective_rh(
            self.vertical_fov_degrees.to_radians(),
            aspect,
            clip[0],
            clip[1],
        );
        projection.y_axis.y *= -1.;
        if self.mirror_x {
            projection.x_axis.x *= -1.;
        }
        let matrix = projection * Mat4::look_to_rh(eye, direction, up);
        Ok(CameraView {
            id: ViewId(0),
            extent,
            camera: ViewInput::new(
                matrix.to_cols_array_2d(),
                self.position,
                direction.as_dvec3().to_array(),
                clip,
                Projection::SymmetricPerspective {
                    vertical_fov_degrees: self.vertical_fov_degrees,
                    aspect,
                },
            )?,
        })
    }
}

/// CPU-side draw registrations and device image owners for a cooked scene.
pub struct DisplayScene {
    lighting: Option<sashiko_renderer_pbr::pipeline::ResidentBakedLighting>,
    store: ObjectStore,
    stream: Option<streaming::Stream>,
    reflection_stream: Option<reflections::ReflectionStream>,
    meshes: Meshes,
    materials: Materials,
    objects: Vec<RenderObject>,
    lods: Vec<PlacementLod>,
    surfaces: Vec<SurfaceLod>,
    selected: Vec<RenderObject>,
    material_mode: MaterialLodMode,
    material_stats: MaterialLodStats,
    lod_pairs: Vec<(sashiko_renderer_pbr::mesh::MeshHandle, MaterialHandle)>,
    images: HashMap<BlobRef, ManagedImage>,
    environment_maps: Option<EnvironmentMaps>,
    environment_images: Vec<ManagedImage>,
    filter_backdrop: bool,
    film: Option<(FilmProjection, InfiniteSky, glam::Mat3, ManagedImage)>,
    named_view: PerspectiveView,
    sun: Sun,
    bounds: Bounds,
}

/// Counts of eligible placements, before frustum/occlusion culling.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct MaterialLodStats {
    pub full: usize,
    pub transitioning: usize,
    pub distant: usize,
    /// A streamed revision has different texture content and is not assessed.
    pub streamed: usize,
}

struct SurfaceLod {
    object: usize,
    full: MaterialHandle,
    distant: MaterialHandle,
    bounds: Bounds,
    state: MaterialLod,
}

struct PlacementLod {
    object: usize,
    full: sashiko_renderer_pbr::mesh::MeshHandle,
    coarse: sashiko_renderer_pbr::mesh::MeshHandle,
    center: Vec3,
    diameter: f32,
    min_pixels: f32,
}

impl DisplayScene {
    /// The authored pose selected at load time, before any film or camera offsets.
    pub fn named_view(&self) -> PerspectiveView {
        self.named_view
    }

    /// Actual surface-lighting images selected for the current rendering device.
    pub fn surface_lightmap_images(&self) -> impl Iterator<Item = ImageDesc> + '_ {
        self.lighting
            .iter()
            .flat_map(|light| light.surface_images())
    }

    /// Override only material selection on subsequent calls to `select_lods`.
    pub fn set_material_lod(&mut self, mode: MaterialLodMode) {
        self.material_mode = mode;
    }

    pub fn material_lod_stats(&self) -> MaterialLodStats {
        self.material_stats
    }

    /// Select the original meshes and materials for a full-detail comparison.
    pub fn select_full_detail(&mut self) {
        self.selected.clear();
        self.material_stats = MaterialLodStats {
            full: self.surfaces.len(),
            ..Default::default()
        };
        for lod in &self.lods {
            self.objects[lod.object].mesh = lod.full;
        }
    }

    /// Select prepared meshes and materials for the actual rendering extent.
    /// Call after advancing streaming. Each placement has a single shadow owner.
    pub fn select_lods(&mut self, view: &PerspectiveView, camera: &CameraView) {
        let height = camera.extent[1];
        let eye = Vec3::from(view.position);
        let focal = 0.5 * height as f32 / (0.5 * view.vertical_fov_degrees.to_radians()).tan();
        for lod in &self.lods {
            // Keep the current level inside a 10% distance band to prevent
            // subpixel camera jitter repeatedly changing silhouettes.
            let mesh = &mut self.objects[lod.object].mesh;
            let margin = if *mesh == lod.full { 1.05 } else { 0.95 };
            let cutoff = focal * lod.diameter / lod.min_pixels * margin;
            *mesh = if lod.center.distance_squared(eye) <= cutoff * cutoff {
                lod.full
            } else {
                lod.coarse
            };
        }
        if self.surfaces.is_empty() {
            return;
        }
        // Keep stream ownership and chart identities in the original array.
        // The view can add at most one complementary draw per eligible placement.
        self.selected.clear();
        self.selected.extend_from_slice(&self.objects);
        let mut stats = MaterialLodStats::default();
        for lod in &mut self.surfaces {
            let base = self.objects[lod.object];
            if base.material != lod.full {
                stats.streamed += 1;
                lod.state = MaterialLod::default();
                continue;
            }
            let size = projected_size(
                lod.bounds,
                sashiko_renderer_pbr::pbr::Transform::IDENTITY,
                camera,
            );
            let (draw, other) = lod
                .state
                .draws(base, lod.distant, size as f32, self.material_mode);
            self.selected[lod.object] = draw;
            if let Some(extra) = other {
                self.selected.push(extra);
                stats.transitioning += 1;
            } else if draw.material == lod.distant {
                stats.distant += 1;
            } else {
                stats.full += 1;
            }
        }
        self.material_stats = stats;
    }

    /// Poll one bounded streaming change before recording the next frame.
    /// The fallback stays visible during reads, transfer backpressure and retries.
    pub fn advance_streaming(
        &mut self,
        renderer: &mut impl AssetPreparation,
        view: &PerspectiveView,
        extent: [u32; 2],
        full_detail: bool,
    ) -> PipelineResult<()> {
        if let Some(stream) = &mut self.reflection_stream {
            stream.advance(renderer, view, extent, &self.store)?;
        }
        if let Some(mut stream) = self.stream.take() {
            // No selected draw may keep a retired streaming handle.
            self.selected.clear();
            let result = stream.tick(self, renderer, view, extent[1], full_detail);
            self.stream = Some(stream);
            result?;
        }
        Ok(())
    }

    /// Whether the previous view selection has finished loading or reached its fallback.
    pub fn streaming_settled(&self) -> bool {
        self.stream.as_ref().is_none_or(streaming::Stream::settled)
            && self
                .reflection_stream
                .as_ref()
                .is_none_or(reflections::ReflectionStream::settled)
    }

    #[cfg(feature = "metrics")]
    pub fn streaming_metrics(&self) -> Option<crate::scene::StreamingMetrics> {
        self.stream.as_ref().map(streaming::Stream::metrics)
    }

    /// Registrations to prepare after upload or when reconfiguring the renderer.
    pub fn assets(&mut self) -> SceneAssets<'_> {
        let mut assets = SceneAssets::new(&mut self.meshes, &mut self.materials, &self.objects);
        if let Some(stream) = &self.stream {
            assets.reserve_streaming_slots(stream.slots());
            stream.preload_live(&mut assets);
        }
        for lod in &self.surfaces {
            let mut extra = self.objects[lod.object];
            extra.material = lod.distant;
            extra.surface.indirect_shadow_source =
                sashiko_renderer_pbr::scene::IndirectShadowSource::Disabled;
            assets.add_object(extra);
        }
        for &(mesh, material) in &self.lod_pairs {
            assets.preload_pair(mesh, material);
        }
        assets
    }

    pub fn input(&self) -> SceneInput<'_> {
        let objects = if self.selected.is_empty() {
            &self.objects
        } else {
            &self.selected
        };
        let mut input = SceneInput::new(&self.meshes, &self.materials, objects)
            .with_sun(self.sun)
            .with_bounds(self.bounds);
        input.environment = self.environment_maps.as_ref();
        if let Some(lighting) = &self.lighting {
            input = input.with_baked_lighting(lighting, 0.);
        }
        if let Some(stream) = &self.reflection_stream {
            input.reflection_probes = stream.input();
        }
        input
    }

    /// The optional film and sky sampled at the actual camera and scene extent.
    pub fn film_output(&self, view: &CameraView) -> Option<FilmOutput<'_>> {
        let (projection, sky, matrix, image) = self.film.as_ref()?;
        Some(projection.output(
            image.snapshot(),
            *matrix,
            sky.scale,
            self.filter_backdrop,
            view,
        ))
    }

    /// Release registrations on the original device after all draws have finished.
    pub fn release(mut self, runtime: &mut Runtime) -> PipelineResult<()> {
        if let Some(stream) = &mut self.reflection_stream {
            stream.finish(runtime)?;
        }
        if let Some(stream) = &mut self.stream {
            stream.finish(runtime)?;
        }
        self.meshes.release_gpu(runtime)?;
        self.materials.clear(runtime)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perspective_projects_to_pixel_centres_with_optional_horizontal_mirror() -> PipelineResult<()>
    {
        for (mirror_x, expected_x) in [(false, 4.5), (true, 3.5)] {
            let view = PerspectiveView {
                position: [1., 2., 3.],
                forward: [0., 0., -1.],
                up: [0., 1., 0.],
                vertical_fov_degrees: 90.,
                mirror_x,
            };
            let camera = view.camera([8, 4], [0.1, 100.])?;
            let matrix = Mat4::from_cols_array_2d(&camera.camera.clip_from_world());
            // Half a unit right and up, two units in front of the eye.
            let ndc = matrix.project_point3(Vec3::new(1.5, 2.5, 1.));
            assert!((4. * (1. + ndc.x) - expected_x).abs() < 0.001);
            assert!((2. * (1. + ndc.y) - 1.5).abs() < 0.001);
        }
        Ok(())
    }
}
