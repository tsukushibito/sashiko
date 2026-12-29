//! Camera depth is produced by the PBR geometry recipe before the sun
//! resolves any virtual pages. Only single-sample prepasses that do not
//! use previous-frame occlusion can be continued by the colour pass.
use super::{
    Draw, ForwardDraws, GeometryPipeline, GraphError, GraphMaterial, LocalLights, PbrConfig,
    PbrDrawInput, PreparedView, SampleCount, SunShadows, Transform, scene,
};
use crate::{
    core::{
        capacity::Preparation,
        graph::{Graph, ImageView},
    },
    passes::{
        camera_matrix,
        virtual_shadow::{ReceiverBatch, VirtualShadowPrograms},
    },
    pbr::ViewInput,
};

/// All camera inputs available before resolving light-space visibility.
pub(crate) struct ReceiverInput<'a> {
    pub view: &'a PreparedView,
    pub materials: &'a [GraphMaterial],
    pub opaque: &'a [Draw],
    pub lights: LocalLights<'a>,
    pub meadow: Option<crate::meadow::Resolved<'a>>,
    pub forward_draws: Option<&'a ForwardDraws>,
    pub transforms: &'a [Transform],
}

impl<'a> From<&PbrDrawInput<'a>> for ReceiverInput<'a> {
    fn from(frame: &PbrDrawInput<'a>) -> Self {
        Self {
            view: frame.view,
            materials: frame.materials,
            opaque: frame.opaque,
            meadow: frame.meadow,
            lights: frame.lights,
            forward_draws: frame.forward_draws,
            transforms: frame.transforms,
        }
    }
}

impl<'a> ReceiverInput<'a> {
    pub(crate) fn character_draws(&self) -> &[super::CharacterDraw] {
        self.forward_draws
            .map_or(&[], |draws| draws.characters.as_slice())
    }

    pub(crate) fn finish(
        self,
        transparent: &'a [Draw],
        casters: &'a [Draw],
        sun: SunShadows<'a>,
        receivers: Option<scene::ReceiverDepth>,
    ) -> PbrDrawInput<'a> {
        let mut frame = PbrDrawInput::with_sun_shadows(
            self.view,
            self.materials,
            self.opaque,
            transparent,
            casters,
            sun,
        );
        frame.receivers = receivers;
        frame.meadow = self.meadow;
        frame.lights = self.lights;
        frame.forward_draws = self.forward_draws;
        frame.transforms = self.transforms;
        frame
    }
}

/// Preparation and recording use the same choice for every allowed extent.
pub(crate) enum CameraReceivers {
    Shared,
    Dedicated(ReceiverBatch),
}

impl CameraReceivers {
    pub(crate) fn can_share(config: &PbrConfig) -> bool {
        config.depth_prepass
            && config.samples == SampleCount::X1
            && !config.shader_assets.two_pass_occlusion
    }

    pub(crate) fn prepare(
        prep: &mut Preparation,
        config: &PbrConfig,
        extra: &[[u32; 2]],
        limit: usize,
        batch: bool,
        programs: &VirtualShadowPrograms,
    ) -> Result<Self, GraphError> {
        let shared = Self::can_share(config);
        // These camera uploads and pass boundaries are extent-independent.
        // The recipe reserves its colour prepass and motion for each size.
        super::reserve_receivers(prep, config, shared)?;
        if shared {
            return Ok(Self::Shared);
        }
        let sizes = std::iter::once(config.extent).chain(extra.iter().copied());
        let reservations = sizes
            .map(|extent| {
                let mut p = Preparation::new(prep.frames_in_flight());
                programs.reserve_camera_depth(&mut p, extent, limit)?;
                Ok(p)
            })
            .collect::<Result<Vec<_>, GraphError>>()?;
        prep.add_alternatives(&reservations.iter().collect::<Vec<_>>())?;
        Ok(Self::Dedicated(ReceiverBatch::prepare(
            prep, programs, limit, batch,
        )?))
    }

    pub(crate) fn record(
        &mut self,
        graph: &mut Graph,
        recipe: &mut GeometryPipeline,
        frame: &ReceiverInput<'_>,
        camera: ViewInput,
        extent: [u32; 2],
        programs: &VirtualShadowPrograms,
    ) -> Result<(ImageView, Option<scene::ReceiverDepth>), GraphError> {
        match self {
            Self::Shared => {
                let depth = recipe.prime_receivers(graph, frame)?;
                Ok((graph.image_view(depth.image, 0, 0)?, Some(depth)))
            }
            Self::Dedicated(batch) => {
                let matrix = camera_matrix(graph, camera)?;
                let depth = batch.draw(graph, programs, matrix, extent, frame.materials)?;
                recipe.append_meadow_receivers(graph, frame, depth)?;
                Ok((depth, None))
            }
        }
    }
}
