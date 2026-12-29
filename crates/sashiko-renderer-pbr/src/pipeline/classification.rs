//! Pure per-object camera and shadow decisions, shared by history and drawing.
use super::*;
use crate::core::jobs::SharedJobs;
use crate::scene::ObjectLighting;
use std::{num::NonZeroUsize, sync::Mutex};

#[derive(Clone, Copy, Default)]
pub(super) struct Visibility {
    pub bounds: Option<Bounds>,
    pub camera: bool,
    pub caster: bool,
    pub cascades: [bool; pbr::CASCADE_COUNT],
    pub rectangle: bool,
    pub sort_depth: Option<f64>,
}

impl Visibility {
    pub(super) fn camera_or_cascade(&self) -> bool {
        self.camera || self.cascades.contains(&true)
    }
}

struct Classify<'a> {
    view: &'a PreparedView,
    materials: &'a Materials,
    lights: LocalLights<'a>,
    cascades: bool,
}

impl Classify<'_> {
    fn object(&self, draw: &Draw) -> Result<Visibility, GraphError> {
        let instance = self.materials.get(draw.material)?;
        let blend = instance.alpha_mode() == AlphaMode::Blend;
        let caster = draw.casts_shadow
            && material_casts_shadow(instance, self.view.virtual_input.is_some())?;
        let bounds = draw.world_bounds(instance);
        let camera = draw.camera_visible && bounds.is_none_or(|b| self.view.visible(b));
        let cascades = std::array::from_fn(|i| {
            self.cascades
                && caster
                && bounds.is_none_or(|b| self.view.cascade_overlaps(i, b) != Some(false))
        });
        let rectangle = caster
            && self
                .lights
                .shadow_emitters()
                .any(|light| bounds.is_none_or(|b| pbr::rect_shadows::affects(light, b)));
        let sort_depth = (camera && blend)
            .then(|| draw.view_depth(self.view))
            .transpose()?;
        Ok(Visibility {
            bounds,
            camera,
            caster,
            cascades,
            rectangle,
            sort_depth,
        })
    }
}

/// Preflight scene setup, replacement and late registration at the same
/// boundary. A skinned mesh using an ordinary PBR material is not a character
/// material and can use either directional shadow path.
pub(crate) fn check_object_material(
    object: &RenderObject,
    material: &MaterialInstance,
    virtual_sun: bool,
) -> Result<bool, GraphError> {
    let character = matches!(material, MaterialInstance::Pbr(p) if p.is_character());
    if character && (virtual_sun || object.placement().is_some()) {
        return Err(GraphError::invalid_input(
            "character materials require dynamic lighting and cascaded or disabled sun shadows",
        ));
    }
    if virtual_sun && object.casts_shadow {
        material_casts_shadow(material, true)?;
    }
    Ok(character)
}

fn material_casts_shadow(
    instance: &MaterialInstance,
    virtual_sun: bool,
) -> Result<bool, GraphError> {
    match instance {
        MaterialInstance::Pbr(_) => Ok(instance.alpha_mode() != AlphaMode::Blend),
        MaterialInstance::Custom(m) if m.definition().shadow().is_none() => Ok(false),
        _ if !virtual_sun => Ok(true),
        _ => Err(GraphError::invalid_input(
            "virtual sun shadows require PBR casters; use cascaded shadows for Unlit or custom shadow programs, or disable shadow casting on this object",
        )),
    }
}

pub(super) struct Classification {
    pub results: Box<[Visibility]>,
    jobs: Option<(SharedJobs, NonZeroUsize)>,
}

impl Classification {
    pub(super) fn team(&self, count: usize) -> Option<&SharedJobs> {
        let (team, min) = self.jobs.as_ref()?;
        (count >= min.get() && team.parallelism().get() > 1).then_some(team)
    }

    pub fn new(capacity: usize) -> Self {
        Self {
            results: vec![Visibility::default(); capacity].into_boxed_slice(),
            jobs: None,
        }
    }

    pub fn run(
        &mut self,
        draws: &[Draw],
        materials: &Materials,
        view: &PreparedView,
        cascades: bool,
        lights: LocalLights<'_>,
        allow_jobs: bool,
    ) -> Result<(), GraphError> {
        #[cfg(feature = "tracy")]
        let _span = tracy_client::Client::running()
            .map(|client| client.span(tracy_client::span_location!("renderer.scene.classify"), 0));
        let team = self.team(draws.len()).filter(|_| allow_jobs).cloned();
        let capacity = self.results.len();
        let out = self.results.get_mut(..draws.len()).ok_or_else(|| {
            GraphError::capacity_error(
                crate::core::graph::GraphCapacityKind::Draws,
                capacity,
                Some(draws.len()),
            )
        })?;
        let classify = Classify {
            view,
            materials,
            lights,
            cascades,
        };
        if let Some(team) = team {
            let first_error = Mutex::new(None::<(usize, GraphError)>);
            team.with(|jobs| {
                let pieces = jobs.parallelism().get().saturating_mul(4);
                let width = NonZeroUsize::new(draws.len().div_ceil(pieces)).unwrap();
                jobs.scope(|scope| {
                    scope.for_each_chunk_mut(out, width, |start, chunk| {
                        #[cfg(feature = "tracy")]
                        let _span = tracy_client::Client::running().map(|client| {
                            client.span(
                                tracy_client::span_location!("renderer.scene.classify_chunk"),
                                0,
                            )
                        });
                        for (i, output) in chunk.iter_mut().enumerate() {
                            let index = start + i;
                            match classify.object(&draws[index]) {
                                Ok(result) => *output = result,
                                Err(error) => {
                                    let mut prior = first_error.lock().unwrap();
                                    if prior.as_ref().is_none_or(|(first, _)| index < *first) {
                                        *prior = Some((index, error));
                                    }
                                    break;
                                }
                            }
                        }
                    })
                });
            });
            if let Some((_, error)) = first_error.into_inner().unwrap() {
                return Err(error);
            }
        } else {
            for (output, draw) in out.iter_mut().zip(draws) {
                *output = classify.object(draw)?;
            }
        }
        Ok(())
    }
}

impl StandardPipeline {
    /// Prepare visibility and eligible cascaded-shadow draw order with a shared
    /// CPU team at `min_objects`. Graph imports and recording stay on the host.
    pub fn set_scene_jobs(&mut self, jobs: SharedJobs, min_objects: NonZeroUsize) {
        self.explicit_scene_jobs = true;
        self.classification.jobs = Some((jobs, min_objects));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::core::{
        graph::{BufferDesc, GraphPool, ImageDesc},
        jobs::JobSystem,
    };
    use crate::{material::graph, pbr::Projection, view::IDENTITY};

    #[test]
    fn jobs_match_serial_visibility_and_recover_after_invalid_input() -> Result<(), GraphError> {
        let mut pool = GraphPool::new(Default::default(), 1)?;
        let mut graph = pool.begin()?;
        let image = graph.image("environment", ImageDesc::rgba16_float(1, 1))?;
        let map = graph.image_view(image, 0, 0)?;
        let buffer = graph.buffer("geometry", BufferDesc { size: 64 })?;
        let view = PreparedView::prepare(
            ViewInput::new(
                IDENTITY,
                [0., 0., -1.],
                [0., 0., 1.],
                [1., 2.],
                Projection::Orthographic,
            )?,
            Sun::from_lux([0.4, 1., 0.3], [1.; 3], 1.)?,
            Some(Bounds::new([-8.; 3], [8.; 3])?),
            Environment {
                irradiance: map,
                reflection_metadata: buffer,
                local_reflections: None,
                diffuse_lighting: Default::default(),
                reflection: map,
                brdf_lut: map,
                nits_per_unit: 1.,
                yaw_radians: 0.,
                max_prefilter_lod: 0,
            },
            [32, 32],
            crate::pbr::DirectionalShadows::Cascades(ShadowSettings {
                resolution: 32,
                ..Default::default()
            }),
        )?;
        let mut materials = Materials::default();
        let opaque = materials.create_pbr(graph::Material::dielectric(), &[])?;
        let glass = materials.create_pbr(
            graph::Material::dielectric().with_coverage(graph::Coverage {
                mode: AlphaMode::Blend,
                ..Default::default()
            }),
            &[],
        )?;
        let base = Draw::new(
            Mesh {
                bounds: Bounds::new([0., 0., 0.4], [0.1, 0.1, 0.6])?,
                vertex_stride: 16,
                vertices: buffer,
                indices: buffer,
                first_index: 0,
                index_count: 3,
            },
            opaque,
        );
        let mut draws = [base; 64];
        draws[0].material = glass;
        draws[2].material = glass;
        draws[2].sort_center = Some([0., 0., 0.75]);
        // Only visible transparent objects read their optional sort center.
        draws[1].sort_center = Some([f32::NAN; 3]);
        draws[3].camera_visible = false;
        draws[5].camera_visible = false;
        draws[5].casts_shadow = false;
        draws[9].transform = Some(Transform::new([
            [1., 0., 0., 4.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
        ])?);
        let mut reference = Classification::new(draws.len());
        let mut candidate = Classification::new(draws.len());
        candidate.jobs = Some((
            SharedJobs::new(JobSystem::new(4.try_into().unwrap()).unwrap()),
            NonZeroUsize::MIN,
        ));
        reference.run(
            &draws,
            &materials,
            &view,
            true,
            LocalLights::default(),
            true,
        )?;
        assert_eq!(reference.results[0].sort_depth, Some(0.5));
        assert_eq!(reference.results[2].sort_depth, Some(0.75));
        assert_eq!(reference.results[1].sort_depth, None);
        assert!(!reference.results[0].caster);
        assert!(!reference.results[3].camera);
        assert!(reference.results[3].cascades.contains(&true));
        assert!(!reference.results[9].camera);
        draws[0].sort_center = Some([f32::NAN, 0., 0.]);
        draws[63].material = materials.create_pbr(graph::Material::dielectric(), &[])?;
        materials.remove(draws[63].material)?;
        assert_eq!(
            candidate
                .run(
                    &draws,
                    &materials,
                    &view,
                    true,
                    LocalLights::default(),
                    true
                )
                .unwrap_err()
                .message,
            "nonfinite transparent sort center"
        );
        draws[0].sort_center = base.sort_center;
        draws[63] = base;
        candidate.run(
            &draws,
            &materials,
            &view,
            true,
            LocalLights::default(),
            true,
        )?;
        for (expected, actual) in reference.results.iter().zip(candidate.results.iter()) {
            assert_eq!(expected.camera, actual.camera);
            assert_eq!(expected.cascades, actual.cascades);
            assert_eq!(expected.sort_depth, actual.sort_depth);
            assert_eq!(
                expected.bounds.map(|b| (b.min(), b.max())),
                actual.bounds.map(|b| (b.min(), b.max()))
            );
        }
        // Speculative order must be a stable superset even for equal-depth
        // geometry. Reuse can remove only shadow-only entries at the join.
        let mut early = record::DrawOrder::new(draws.len(), true);
        early.prepare(
            &view,
            &draws,
            None,
            &candidate.results,
            Visibility::camera_or_cascade,
        );
        assert!(early.opaque.iter().any(|k| k.index == 3));
        assert!(!early.opaque.iter().any(|k| k.index == 5));
        assert_eq!(
            early.transparent.iter().map(|p| p.1).collect::<Vec<_>>(),
            [0, 2]
        );
        let mut late = record::DrawOrder::new(draws.len(), true);
        for mask in 0..(1 << pbr::CASCADE_COUNT) {
            let active = |r: &Visibility| {
                r.camera
                    || r.cascades
                        .iter()
                        .enumerate()
                        .any(|(i, &hit)| hit && mask & (1 << i) != 0)
            };
            late.prepare(&view, &draws, None, &reference.results, active);
            assert_eq!(early.transparent, late.transparent);
            assert!(
                early
                    .opaque
                    .iter()
                    .filter(|k| active(&candidate.results[k.index]))
                    .eq(&late.opaque)
            );
        }
        Ok(())
    }
}
