//! Synchronous level-zero radiance and radial depth capture on the scene TLAS.
use super::{BATCH, Result, Transport};
use crate::{BakeScene, Lighting, SurfaceSample, reflections};
use sashiko_renderer_pbr::{
    core::ImageFormat,
    pbr::{ReflectionProbeDesc, ReflectionProbes},
};

pub struct ReflectionTracer {
    transport: Transport<1>,
    pixels: Vec<SurfaceSample>,
}

/// Completed level-zero readback. Filtering and encoding can run on another worker.
pub struct ReflectionReadback {
    probe: ReflectionProbeDesc,
    values: Vec<[[f32; 4]; 1]>,
}

impl ReflectionTracer {
    /// Prepare the scene once for all captures under this lighting condition.
    pub fn prepare(scene: &BakeScene, light: Lighting) -> Result<Option<Self>> {
        light.validate(scene)?;
        let shader =
            include_bytes!("../../shaders/transport/generated/vulkan/bake_reflection_rt.comp.spv");
        let Some(transport) = Transport::prepare_scene(scene, [light], 8, shader)? else {
            return Ok(None);
        };
        let (w, h) = (ReflectionProbes::WIDTH, ReflectionProbes::HEIGHT);
        let pixels = (0..w * h)
            .map(|i| SurfaceSample {
                position: [0.; 3],
                normal: reflections::direction(i % w, i / w, w, h),
            })
            .collect();
        Ok(Some(Self { transport, pixels }))
    }

    pub fn capture(&mut self, probe: ReflectionProbeDesc) -> Result<ReflectionReadback> {
        probe.validate()?;
        let far = reflections::capture_range(probe);
        self.pixels
            .iter_mut()
            .for_each(|p| p.position = probe.position);
        let mut values = Vec::with_capacity(self.pixels.len());
        for (index, batch) in self.pixels.chunks(BATCH).enumerate() {
            self.transport.trace_with_parameters(
                batch,
                &mut values,
                [far.to_bits(), (index * BATCH) as u32],
            )?;
        }
        Ok(ReflectionReadback { probe, values })
    }

    pub fn finish(self) -> Result<()> {
        self.transport.finish()
    }
}

impl ReflectionReadback {
    pub fn encode(
        self,
    ) -> std::result::Result<Vec<u8>, sashiko_renderer_pbr::core::graph::GraphError> {
        let Self { probe, values } = self;
        let (rgb, depths): (Vec<_>, Vec<_>) = values
            .into_iter()
            .map(|[[r, g, b, d]]| ([r, g, b], d))
            .unzip();
        let mut bytes = Vec::with_capacity(ReflectionProbes::RAW_CAPTURE_BYTES);
        let mut filtered = vec![[0.; 3]; rgb.len() / 2];
        reflections::append_levels(&rgb, &mut filtered, &mut bytes);
        ReflectionProbes::new(vec![probe], 1, ImageFormat::Rgba32Float, bytes)?
            .encode_capture(&depths)
    }
}

/// Receiver line-of-sight and four level-zero radial depths used for placement.
pub(crate) struct PlacementTracer(Transport<1>);

impl PlacementTracer {
    pub(crate) fn prepare(scene: &BakeScene, light: Lighting) -> Result<Option<Self>> {
        let shader =
            include_bytes!("../../shaders/transport/generated/vulkan/bake_visibility_rt.comp.spv");
        Ok(Transport::prepare_scene(scene, [light], 1, shader)?.map(Self))
    }

    pub(crate) fn depths(
        &mut self,
        capture: crate::Vec3,
        receivers: &[SurfaceSample],
    ) -> Result<Vec<[f32; 4]>> {
        let mut depths = Vec::with_capacity(receivers.len());
        for batch in receivers.chunks(BATCH - 1) {
            let mut jobs = Vec::with_capacity(batch.len() + 1);
            jobs.push(SurfaceSample {
                position: capture,
                normal: [0.; 3],
            });
            jobs.extend_from_slice(batch);
            let mut output = Vec::with_capacity(jobs.len());
            self.0.trace(&jobs, &mut output)?;
            depths.extend(output.into_iter().skip(1).map(|[d]| d));
        }
        Ok(depths)
    }
    pub(crate) fn finish(self) -> Result<()> {
        self.0.finish()
    }
}
