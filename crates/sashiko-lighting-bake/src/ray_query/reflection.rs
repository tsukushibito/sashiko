//! Synchronous level-zero radiance and radial depth capture on the scene TLAS.
use super::{BATCH, Result, Transport};
use crate::{BakeScene, Lighting, SurfaceSample, reflections};
use sashiko_renderer::{
    core::ImageFormat,
    pbr::{ReflectionProbeDesc, ReflectionProbes},
};

pub struct ReflectionTracer {
    transport: Transport<1>,
    pixels: Vec<SurfaceSample>,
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

    pub fn bake(&mut self, probe: ReflectionProbeDesc) -> Result<Vec<u8>> {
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
        let (rgb, depths): (Vec<_>, Vec<_>) = values
            .into_iter()
            .map(|[[r, g, b, d]]| ([r, g, b], d))
            .unzip();
        let mut bytes = Vec::with_capacity(ReflectionProbes::RAW_CAPTURE_BYTES);
        let mut filtered = vec![[0.; 3]; rgb.len() / 2];
        reflections::append_levels(&rgb, &mut filtered, &mut bytes);
        Ok(
            ReflectionProbes::new(vec![probe], 1, ImageFormat::Rgba32Float, bytes)?
                .encode_capture(&depths)?,
        )
    }

    pub fn finish(self) -> Result<()> {
        self.transport.finish()
    }
}
