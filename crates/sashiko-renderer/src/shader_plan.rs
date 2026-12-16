//! Offline resolution of application-selected standard shader variants.
use crate::{
    core::graph::{GraphError, SampleCount},
    passes::{
        output::{DisplayPrograms, FilmProgram, OutputFragment, SdrOutput, ToneCurve},
        pbr::raster_modules,
        virtual_shadow::VirtualShadowPrograms,
    },
    pbr::{CameraStorage, Config, SceneLimits, ShadowSettings},
    pbr_deferred::passes::DeferredPrograms,
    pbr_forward_plus::TileCulling,
    pipeline::{GeometryPipeline, GeometryPrograms, Technique},
    shader_assets::{ShaderFormat, reviewed_digest},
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
    /// Match standard Forward preparation unless the application explicitly opts out.
    #[serde(default = "default_depth_prepass")]
    pub depth_prepass: bool,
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
    fn collect(&self, modules: &mut BTreeSet<&'static str>) -> Result<(), GraphError> {
        if self.techniques.is_empty() {
            return Err(GraphError::invalid_input(
                "geometry requires at least one technique",
            ));
        }
        for &technique in &self.techniques {
            let limits = SceneLimits {
                frames_in_flight: std::num::NonZeroUsize::MIN,
                max_draws: 1,
                max_materials: 1,
                max_shadow_casters: 1,
                max_shadowed_rect_lights: 0,
                // A representative page selects the same shader tier without reserving scene-sized storage.
                max_transforms: crate::pbr::instances::InstanceTier::for_limit(
                    self.max_transforms as usize,
                )?
                .map_or(0, |tier| tier.records()),
                max_local_lights: usize::from(self.local_lights),
                max_indirect_shadow_capsules: usize::from(self.indirect_shadows),
                max_lightmapped_draws: usize::from(self.lightmaps),
                max_character_draws: usize::from(self.characters),
            };
            let pipeline = GeometryPipeline::new(
                GeometryPrograms::metadata(technique, self.local_lights),
                Config {
                    shader_assets: Default::default(),
                    extent: [16, 16],
                    clear_color: [0.; 4],
                    output: None,
                    shadows: self.shadows.then(ShadowSettings::default),
                    samples: SampleCount::X1,
                    depth_prepass: self.depth_prepass && technique != Technique::Deferred,
                    camera_storage: CameraStorage::Transient,
                },
                limits,
            )?;
            modules.extend(raster_modules(pipeline.preparation()));
            match technique {
                Technique::Deferred => modules.extend(DeferredPrograms::modules(self.local_lights)),
                Technique::ForwardPlus if self.local_lights => {
                    modules.insert(TileCulling::MODULE);
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// All settings the application can select. Each FXAA list enumerates its allowed states.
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
    pub virtual_textures: bool,
}

/// Resolve the union of the supplied configurations into a deterministic backend manifest.
pub fn resolve<'a>(
    format: ShaderFormat,
    settings: impl IntoIterator<Item = &'a ShaderSettings>,
) -> Result<BTreeMap<&'static str, String>, GraphError> {
    let mut modules = BTreeSet::new();
    for settings in settings {
        for geometry in &settings.geometry {
            geometry.collect(&mut modules)?;
        }
        if settings.neutral_tone_map {
            modules.insert(OutputFragment::ToneNeutral.module());
        }
        let outputs = settings
            .display_fxaa
            .iter()
            .copied()
            .map(SdrOutput::display)
            .chain(
                settings
                    .capture_fxaa
                    .iter()
                    .copied()
                    .map(SdrOutput::capture),
            );
        modules.extend(outputs.map(|output| OutputFragment::Sdr(output).module()));
        if settings.film {
            modules.insert(FilmProgram::MODULE);
        }
        for &curve in &settings.display_curves {
            modules.extend(DisplayPrograms::modules(curve));
        }
        if settings.virtual_shadows {
            modules.extend(VirtualShadowPrograms::modules(format, false, false));
        }
        if settings.virtual_textures {
            modules.extend(crate::passes::vt::FeedbackProgram::MODULES);
        }
    }
    if modules.is_empty() {
        return Err(GraphError::invalid_input(
            "shader profile selected no modules",
        ));
    }
    modules
        .into_iter()
        .map(|name| {
            if reviewed_digest(format, name).is_none() {
                return Err(GraphError::invalid_input(format!(
                    "no reviewed {} shader for {name}",
                    format.asset_directory()
                )));
            }
            Ok((name, format!("{name}.{}", format.extension())))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn techniques_only_pull_their_own_lighting_and_transform_variants() {
        let geometry = |technique, local_lights, max_transforms| GeometrySettings {
            techniques: vec![technique],
            local_lights,
            max_transforms,
            shadows: true,
            depth_prepass: false,
            indirect_shadows: false,
            lightmaps: false,
            characters: false,
        };
        let mut settings = ShaderSettings {
            geometry: vec![geometry(Technique::Forward, false, 16)],
            ..Default::default()
        };
        let forward = resolve(ShaderFormat::Wgsl, [&settings]).unwrap();
        assert!(forward.contains_key("pbr_transformed_small.vert"));
        assert!(!forward.contains_key(TileCulling::MODULE));
        assert!(!forward.contains_key("deferred_local_lights.frag"));
        settings.geometry.extend([
            geometry(Technique::ForwardPlus, true, 256),
            geometry(Technique::Deferred, true, 0),
        ]);
        let combined = resolve(ShaderFormat::Wgsl, [&settings]).unwrap();
        assert!(forward.keys().all(|name| combined.contains_key(name)));
        assert!(combined.contains_key(TileCulling::MODULE));
        assert!(combined.contains_key("deferred_local_lights.frag"));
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
        settings.geometry[0].techniques = vec![Technique::Deferred];
        settings.geometry[0].depth_prepass = true;
        let deferred = resolve(ShaderFormat::Dxil, [&settings]).unwrap();
        assert!(!deferred.contains_key("depth.vert"));
    }

    #[test]
    fn character_profiles_select_native_modules_for_the_requested_tier() {
        let mut settings: ShaderSettings = serde_json::from_str(
            r#"{"geometry":[{"techniques":["forward_plus","deferred"],"characters":true,
                "local_lights":true,"max_transforms":32}]}"#,
        )
        .unwrap();
        for format in [ShaderFormat::SpirV, ShaderFormat::Dxil] {
            let plan = resolve(format, [&settings]).unwrap();
            for module in [
                "character_small.vert",
                "character.frag",
                "character_forward_plus.frag",
                "character_all_lights.frag",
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
            assert!(modules.contains_key("virtual_shadow/caster.vert"));
            assert_eq!(
                modules.contains_key("virtual_shadow/caster_clipped.vert"),
                format == ShaderFormat::SpirV
            );
        }
    }
}
