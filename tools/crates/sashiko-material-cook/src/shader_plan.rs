//! Offline resolution of application-selected standard shader variants.
use sashiko_renderer_pbr::core::program::BindingLayout;
use sashiko_renderer_pbr::{
    canvas::CanvasFragment,
    core::graph::{GraphError, SampleCount},
    mesh::ComputeSkinProgram,
    passes::{
        bloom::Bloom,
        froxel::{FroxelPrograms, FroxelSettings, MAX_FOG_VOLUMES},
        output::{DisplayPrograms, FilmProgram, OutputFragment, SdrOutput, ToneCurve},
        pbr::{RasterInventory, forward_plus::TileCulling},
        picking::PickPrograms,
        post::{PostProcessProfile, PostProcessSettings, PostProcessVolume},
        temporal::{self, TemporalPrograms},
        virtual_shadow::VirtualShadowPrograms,
        visibility::VisibilityProgram,
        vt::FeedbackProgram,
    },
    pbr::{DirectionalShadows, SceneLimits, ShadowSettings},
    shader_assets::{FROXEL_VFX_MODULES, ShaderFormat, VFX_MODULES, reviewed_digest},
    techniques::{CameraStorage, GeometryPipeline, GeometryPrograms, PbrConfig, Technique},
    world::WorldPrograms,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Geometry configurations with the same shader-relevant scene limits.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeometrySettings {
    pub techniques: Vec<Technique>,
    #[serde(default)]
    pub max_transforms: u32,
    #[serde(default)]
    pub local_lights: bool,
    #[serde(default)]
    pub indirect_shadows: bool,
    #[serde(default)]
    pub shadows: bool,
    /// Match Forward+ preparation unless the application explicitly opts out.
    #[serde(default = "default_depth_prepass")]
    pub depth_prepass: bool,
    /// Native Forward+ camera Hi-Z, independent of the optional world layer.
    #[serde(default)]
    pub two_pass_occlusion: bool,
    #[serde(default)]
    pub lightmaps: bool,
    /// Prepare native skin and eye surfaces for this transform tier.
    #[serde(default)]
    pub characters: bool,
}

fn default_depth_prepass() -> bool {
    true
}

impl GeometrySettings {
    fn collect(&self, modules: &mut Modules, variants: &RasterInventory) -> Result<(), GraphError> {
        if self.techniques.is_empty() {
            return Err(GraphError::invalid_input(
                "geometry requires at least one technique",
            ));
        }
        if self.characters {
            variants.check_character_support()?;
        }
        let limits = SceneLimits {
            frames_in_flight: std::num::NonZeroUsize::MIN,
            max_draws: 1,
            max_visibility_groups: None,
            max_materials: 1,
            max_shadow_casters: 1,
            max_shadowed_rect_lights: 0,
            max_transforms: RasterInventory::transform_records(self.max_transforms as usize)?,
            max_local_lights: usize::from(self.local_lights),
            max_indirect_shadow_capsules: usize::from(self.indirect_shadows),
            max_lightmapped_draws: usize::from(self.lightmaps),
            max_character_draws: usize::from(self.characters),
        };
        for &technique in &self.techniques {
            let programs = GeometryPrograms::metadata(technique, self.local_lights);
            if technique == Technique::VisibilityBuffer {
                modules.add(variants.visibility(limits));
            }
            match &programs {
                GeometryPrograms::ForwardPlus(Some(_))
                | GeometryPrograms::VisibilityBuffer(Some(_)) => modules.add([TileCulling::MODULE]),
                _ => {}
            }
            let pipeline = GeometryPipeline::new(
                programs,
                PbrConfig {
                    shader_assets: Default::default(),
                    extent: [16, 16],
                    clear_color: [0.; 4],
                    output: None,
                    // This profile flag requests the four-map raster programs.
                    // Virtual page programs are enumerated separately below.
                    shadows: if self.shadows {
                        DirectionalShadows::Cascades(ShadowSettings::default())
                    } else {
                        DirectionalShadows::Disabled
                    },
                    samples: SampleCount::X1,
                    depth_prepass: self.depth_prepass,
                    camera_storage: CameraStorage::Transient,
                },
                limits,
            )?;
            variants.visit_raster_modules(
                pipeline.preparation(),
                |vertex, fragment, bindings, fog| {
                    modules.add([vertex]);
                    modules.fragment(fragment, bindings, fog);
                },
            );
        }
        Ok(())
    }
}

/// Only capacity changes that affect kernel selection belong in an offline profile.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FroxelProfile {
    pub page_budget: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VfxProfile {
    /// World effects need both fog blend modes when the view uses Froxel.
    pub world: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorldProfile {
    pub motion: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemporalMode {
    #[default]
    AtmosphereOnly,
    Resolve,
    Supersampled,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TemporalProfile {
    pub mode: TemporalMode,
    pub object_motion: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PostProfile {
    pub base: PostProcessSettings,
    pub volumes: Vec<PostProcessVolume>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CanvasProfile {
    pub image: bool,
    pub fill: bool,
    /// Scene transfers before UI composition, independent of the final SDR output.
    pub surface_fxaa: Vec<bool>,
}

/// A target describes one combination of frame effects. Use multiple targets for
/// different combinations, e.g. the same geometry with and without fog.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShaderSettings {
    pub geometry: Vec<GeometrySettings>,
    pub neutral_tone_map: bool,
    pub display_fxaa: Vec<bool>,
    pub capture_fxaa: Vec<bool>,
    pub film: bool,
    pub display_curves: Vec<ToneCurve>,
    pub virtual_shadows: bool,
    pub virtual_shadow_meshlets: bool,
    pub virtual_shadow_inspect: bool,
    pub virtual_textures: bool,
    pub froxel: Option<FroxelProfile>,
    pub vfx: Option<VfxProfile>,
    pub temporal: Option<TemporalProfile>,
    pub post: Option<PostProfile>,
    /// Native verification views with the object-ID and sun diagnostics.
    pub quality_capture: bool,
    pub world: Option<WorldProfile>,
    pub canvas: CanvasProfile,
    pub bloom: Bloom,
    pub picking: bool,
    pub compute_skin: bool,
    pub frustum_visibility: bool,
}

#[derive(Default)]
struct Modules {
    names: BTreeSet<String>,
    fragments: BTreeMap<String, (Vec<BindingLayout>, bool)>,
}

impl Modules {
    fn add(&mut self, names: impl IntoIterator<Item = impl Into<String>>) {
        self.names.extend(names.into_iter().map(Into::into));
    }
    fn fragment(&mut self, name: String, bindings: &[BindingLayout], fog: bool) {
        self.fragments
            .entry(name.clone())
            .or_insert_with(|| (bindings.to_vec(), fog));
        self.names.insert(name);
    }
}

impl ShaderSettings {
    fn collect(&self, format: ShaderFormat, modules: &mut Modules) -> Result<(), GraphError> {
        let mut variants = RasterInventory::new(self.froxel.is_some());
        if let Some(profile) = &self.froxel {
            let mut settings = FroxelSettings::default();
            if let Some(budget) = profile.page_budget {
                settings = settings.with_capacity(MAX_FOG_VOLUMES, budget)?;
            }
            modules.add(FroxelPrograms::modules(settings));
        }
        if let Some(post) = &self.post {
            let profile = PostProcessProfile::new(post.base, post.volumes.clone())?;
            modules.add(variants.post(&profile));
        }
        if self.quality_capture {
            if format == ShaderFormat::Wgsl || self.geometry.iter().any(|g| g.lightmaps) {
                return Err(GraphError::invalid_input(
                    "quality capture requires native AO surfaces without lightmaps",
                ));
            }
            variants.enable_quality_capture()?;
        }
        for geometry in &self.geometry {
            if format == ShaderFormat::Wgsl
                && geometry.techniques.contains(&Technique::VisibilityBuffer)
            {
                return Err(GraphError::invalid_input(
                    "Visibility Buffer requires native Vulkan or D3D12",
                ));
            }
            if geometry.two_pass_occlusion {
                if format == ShaderFormat::Wgsl
                    || !geometry.depth_prepass
                    || !geometry.techniques.contains(&Technique::ForwardPlus)
                {
                    return Err(GraphError::invalid_input(
                        "two-pass occlusion requires a native Forward+ depth prepass",
                    ));
                }
                modules.add(RasterInventory::OCCLUSION);
            }
            geometry.collect(modules, &variants)?;
        }
        if self.virtual_shadows {
            modules.add(VirtualShadowPrograms::modules(
                format,
                self.virtual_shadow_inspect,
                self.virtual_shadow_meshlets,
            ));
        } else if self.virtual_shadow_meshlets || self.virtual_shadow_inspect {
            return Err(GraphError::invalid_input(
                "shadow meshlets and visibility inspection require virtual_shadows",
            ));
        }
        if self.virtual_textures {
            modules.add(FeedbackProgram::MODULES);
        }
        if let Some(vfx) = &self.vfx {
            modules.add(VFX_MODULES);
            if vfx.world && self.froxel.is_some() {
                modules.add(FROXEL_VFX_MODULES);
            }
        }
        if let Some(world) = &self.world {
            modules.add(WorldPrograms::MODULES);
            if self
                .geometry
                .iter()
                .any(|g| g.techniques.contains(&Technique::VisibilityBuffer))
            {
                modules.add(variants.world_visibility());
            }
            if world.motion {
                let (vertex, fragment) = WorldPrograms::MOTION_MODULES;
                modules.add([vertex, fragment]);
            }
        }
        if let Some(temporal) = &self.temporal {
            modules.add([temporal::MOTION_MODULE, temporal::CLOUD_MODULE]);
            match temporal.mode {
                TemporalMode::AtmosphereOnly => {}
                TemporalMode::Resolve => modules.add([temporal::MODULE]),
                TemporalMode::Supersampled => {
                    modules.add([temporal::MODULE, temporal::DOWNSAMPLE_MODULE])
                }
            }
            if temporal.object_motion {
                let (vertex, fragment) = TemporalPrograms::OBJECT_MOTION_MODULES;
                modules.add([vertex, fragment]);
            }
        }
        if self.picking {
            modules.add([PickPrograms::VERTEX, PickPrograms::FRAGMENT]);
        }
        if self.compute_skin {
            modules.add([ComputeSkinProgram::MODULE]);
        }
        if self.frustum_visibility {
            modules.add([VisibilityProgram::MODULE]);
        }
        self.collect_output(modules);
        Ok(())
    }

    fn collect_output(&self, modules: &mut Modules) {
        modules.add(self.bloom.modules());
        if self.canvas.image {
            modules.add([CanvasFragment::Image.module()]);
        }
        if self.canvas.fill {
            modules.add([CanvasFragment::Fill.module()]);
        }
        if !self.canvas.surface_fxaa.is_empty() {
            modules.add([CanvasFragment::Surface.module()]);
        }
        if self.neutral_tone_map {
            modules.add([OutputFragment::ToneNeutral.module()]);
        }
        let outputs = self
            .display_fxaa
            .iter()
            .chain(&self.canvas.surface_fxaa)
            .copied()
            .map(SdrOutput::display)
            .chain(self.capture_fxaa.iter().copied().map(SdrOutput::capture));
        modules.add(outputs.map(|output| OutputFragment::Sdr(output).module()));
        if self.film {
            modules.add([FilmProgram::MODULE]);
        }
        for &curve in &self.display_curves {
            modules.add(DisplayPrograms::modules(curve));
        }
    }
}

/// Resolve the union of the supplied configurations into a deterministic backend manifest.
pub fn resolve<'a>(
    format: ShaderFormat,
    settings: impl IntoIterator<Item = &'a ShaderSettings>,
) -> Result<BTreeMap<String, String>, GraphError> {
    Ok(plan(format, settings)?.modules)
}

/// Reachable modules and the actual raster layouts used by this profile.
pub struct ShaderPlan {
    pub modules: BTreeMap<String, String>,
    format: ShaderFormat,
    fragments: BTreeMap<String, (Vec<BindingLayout>, bool)>,
}

impl ShaderPlan {
    pub fn check_material(
        &self,
        name: &str,
        variant: sashiko_renderer_pbr::material::MaterialVariant,
    ) -> Result<(), GraphError> {
        if self.format == ShaderFormat::Wgsl {
            // Coverage-only motion and shadow stages have no scene textures.
            let (bindings, fog) = self
                .fragments
                .get(name)
                .map(|(b, f)| (b.as_slice(), *f))
                .unwrap_or_default();
            variant.layout.check_webgpu(name, bindings, fog)?;
        }
        Ok(())
    }
}

pub fn plan<'a>(
    format: ShaderFormat,
    settings: impl IntoIterator<Item = &'a ShaderSettings>,
) -> Result<ShaderPlan, GraphError> {
    let mut modules = Modules::default();
    for settings in settings {
        settings.collect(format, &mut modules)?;
    }
    let Modules {
        names: modules,
        fragments,
    } = modules;
    if modules.is_empty() {
        return Err(GraphError::invalid_input(
            "shader profile selected no modules",
        ));
    }
    let modules = modules
        .into_iter()
        .map(|name| {
            if reviewed_digest(format, &name).is_none() {
                return Err(GraphError::invalid_input(format!(
                    "no reviewed {} shader for {name}",
                    format.asset_directory()
                )));
            }
            let path = format!("{name}.{}", format.extension());
            Ok((name, path))
        })
        .collect::<Result<_, GraphError>>()?;
    Ok(ShaderPlan {
        modules,
        fragments,
        format,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removed_techniques_are_rejected_at_input() {
        for name in ["forward", "deferred"] {
            assert!(name.parse::<Technique>().is_err());
            assert!(serde_json::from_value::<Technique>(serde_json::Value::from(name)).is_err());
        }
    }

    #[test]
    fn techniques_only_pull_their_own_lighting_and_transform_variants() {
        let geometry = |technique, local_lights, max_transforms| GeometrySettings {
            techniques: vec![technique],
            local_lights,
            max_transforms,
            shadows: true,
            depth_prepass: false,
            two_pass_occlusion: false,
            indirect_shadows: false,
            lightmaps: false,
            characters: false,
        };
        let mut settings = ShaderSettings {
            geometry: vec![geometry(Technique::ForwardPlus, false, 16)],
            ..Default::default()
        };
        let forward = resolve(ShaderFormat::Wgsl, [&settings]).unwrap();
        assert!(forward.contains_key("pbr_transformed_small.vert"));
        assert!(!forward.contains_key(TileCulling::MODULE));
        assert!(!forward.contains_key("pbr_forward_plus.frag"));
        settings
            .geometry
            .extend([geometry(Technique::ForwardPlus, true, 256)]);
        let combined = resolve(ShaderFormat::Wgsl, [&settings]).unwrap();
        assert!(forward.keys().all(|name| combined.contains_key(name)));
        assert!(combined.contains_key(TileCulling::MODULE));
    }

    #[test]
    fn native_inventory_can_resolve_quality_variants_without_a_capture_build() {
        let settings: ShaderSettings = serde_json::from_str(
            r#"{"geometry":[{"techniques":["forward_plus"]}],
               "post":{"base":{"gtao":0.5}},"quality_capture":true}"#,
        )
        .unwrap();
        for format in [ShaderFormat::SpirV, ShaderFormat::Dxil] {
            let inventory = resolve(format, [&settings]).unwrap();
            assert!(inventory.contains_key("qa_ao_pbr.frag"));
        }
        assert!(resolve(ShaderFormat::Wgsl, [&settings]).is_err());
    }

    #[test]
    fn visibility_selects_only_reachable_native_stages() {
        let mut settings: ShaderSettings = serde_json::from_str(
            r#"{"geometry":[{"techniques":["visibility_buffer"],"max_transforms":16}]}"#,
        )
        .unwrap();
        assert!(resolve(ShaderFormat::Wgsl, [&settings]).is_err());
        for format in [ShaderFormat::SpirV, ShaderFormat::Dxil] {
            let plan = resolve(format, [&settings]).unwrap();
            for module in [
                "visibility.vert",
                "visibility_depth_transformed_small.vert",
                "visibility_transformed.frag",
                "visibility.frag",
                "visibility_count.comp",
                "visibility_prefix.comp",
                "visibility_scatter.comp",
                "visibility_shade.comp",
                "visibility_resolve.comp",
            ] {
                assert!(plan.contains_key(module), "{module}");
            }
            for module in [
                "visibility_shade_tiled.comp",
                "visibility_depth_transformed.vert",
                "visibility_shade_compact.comp",
                "depth.vert",
                "gbuffer.frag",
            ] {
                assert!(!plan.contains_key(module), "{module}");
            }
        }
        settings.geometry[0].local_lights = true;
        settings.geometry[0].lightmaps = true;
        settings.geometry[0].indirect_shadows = true;
        let plan = resolve(ShaderFormat::SpirV, [&settings]).unwrap();
        for name in [
            "visibility_shade_tiled_compact_half.comp",
            "visibility_shade_shadow.comp",
            TileCulling::MODULE,
        ] {
            assert!(plan.contains_key(name), "{name}");
        }
    }

    #[test]
    fn atmosphere_includes_both_kernels_even_without_temporal_resolve() {
        for format in [ShaderFormat::SpirV, ShaderFormat::Dxil, ShaderFormat::Wgsl] {
            let mut settings = ShaderSettings {
                neutral_tone_map: true,
                ..Default::default()
            };
            let off = resolve(format, [&settings]).unwrap();
            assert!(!off.contains_key(temporal::CLOUD_MODULE));
            settings.temporal = Some(TemporalProfile::default());
            let atmosphere = resolve(format, [&settings]).unwrap();
            assert!(atmosphere.contains_key(temporal::MOTION_MODULE));
            assert!(atmosphere.contains_key(temporal::CLOUD_MODULE));
            assert!(!atmosphere.contains_key(temporal::MODULE));
        }
    }

    #[test]
    fn profiles_include_camera_depth_only_when_the_recipe_uses_it() {
        let mut settings: ShaderSettings = serde_json::from_str(
            r#"{"geometry":[{"techniques":["forward_plus"],"max_transforms":32}]}"#,
        )
        .unwrap();
        for format in [ShaderFormat::SpirV, ShaderFormat::Dxil, ShaderFormat::Wgsl] {
            let plan = resolve(format, [&settings]).unwrap();
            for module in [
                "depth.vert",
                "shadow.frag",
                "depth_transformed_small.vert",
                "depth_transformed.frag",
            ] {
                assert!(plan.contains_key(module), "{module}");
            }
            assert!(!plan.contains_key("shadow.vert"));
            assert!(!plan.contains_key("depth_transformed.vert"));
        }
        settings.geometry[0].depth_prepass = false;
        let direct = resolve(ShaderFormat::SpirV, [&settings]).unwrap();
        assert!(!direct.contains_key("depth.vert"));
        assert!(!direct.contains_key("shadow.frag"));
    }

    #[test]
    fn camera_hi_z_requires_native_forward_plus_and_only_includes_its_kernels() {
        let mut settings: ShaderSettings = serde_json::from_str(
            r#"{"geometry":[{"techniques":["forward_plus"],"two_pass_occlusion":true}]}"#,
        )
        .unwrap();
        for format in [ShaderFormat::SpirV, ShaderFormat::Dxil] {
            let plan = resolve(format, [&settings]).unwrap();
            for module in RasterInventory::OCCLUSION {
                assert!(plan.contains_key(module), "{module}");
            }
            assert!(!plan.contains_key("world_occlusion.comp"));
        }
        assert!(resolve(ShaderFormat::Wgsl, [&settings]).is_err());
        settings.geometry[0].depth_prepass = false;
        assert!(resolve(ShaderFormat::SpirV, [&settings]).is_err());
        settings.geometry[0].depth_prepass = true;
        settings.geometry[0].techniques = vec![Technique::VisibilityBuffer];
        assert!(resolve(ShaderFormat::Dxil, [&settings]).is_err());
    }

    #[test]
    fn character_profiles_select_native_modules_for_the_requested_tier() {
        let mut settings: ShaderSettings = serde_json::from_str(
            r#"{"geometry":[{"techniques":["forward_plus"],"characters":true,
                "local_lights":true,"max_transforms":32}]}"#,
        )
        .unwrap();
        for format in [ShaderFormat::SpirV, ShaderFormat::Dxil] {
            let plan = resolve(format, [&settings]).unwrap();
            for module in [
                "character_small.vert",
                "character.frag",
                "character_forward_plus.frag",
            ] {
                assert!(plan.contains_key(module), "{module}");
            }
            assert!(!plan.contains_key("character.vert"));
        }
        assert!(resolve(ShaderFormat::Wgsl, [&settings]).is_err());
        settings.geometry[0].max_transforms = 1024;
        let full = resolve(ShaderFormat::SpirV, [&settings]).unwrap();
        assert!(full.contains_key("character.vert"));
        assert!(!full.contains_key("character_small.vert"));
        settings.geometry[0].max_transforms = 0;
        assert!(resolve(ShaderFormat::SpirV, [&settings]).is_err());
    }

    #[test]
    fn shadow_caster_selection_depends_on_backend() {
        let settings = ShaderSettings {
            virtual_shadows: true,
            ..Default::default()
        };
        assert!(resolve(ShaderFormat::Wgsl, [&settings]).is_err());
        for format in [ShaderFormat::SpirV, ShaderFormat::Dxil] {
            let modules = resolve(format, [&settings]).unwrap();
            // A virtual-only profile may have no scene depth prepass.
            // It still needs the camera LOD mask in both placement paths.
            assert!(modules.contains_key("virtual_shadow/camera_depth.vert"));
            assert!(modules.contains_key("virtual_shadow/camera_instances.vert"));
            assert!(modules.contains_key("depth_transformed.frag"));
            assert!(!modules.contains_key("shadow_transformed.frag"));
            assert!(modules.contains_key("virtual_shadow/caster.vert"));
            assert_eq!(
                modules.contains_key("virtual_shadow/caster_clipped.vert"),
                format == ShaderFormat::SpirV
            );
        }
    }
}
