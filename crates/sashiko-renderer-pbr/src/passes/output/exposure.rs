//! Camera display processing. Scene-linear film measurements bypass these passes.
use super::*;
use crate::core::{
    graph::{GraphPool, ImportImage},
    runtime::{ExecutionError, FrameSubmission, ManagedImage, Runtime, TextureUploadError},
};
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown", feature = "webgpu")))]
use std::time::Instant;
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "webgpu"))]
use web_time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "profile-serde",
    derive(serde::Deserialize),
    serde(rename_all = "lowercase")
)]
pub enum ToneCurve {
    #[default]
    /// Khronos PBR Neutral, with linear Rec.709 input and output.
    Neutral,
    /// Blender 4.5 Base sRGB, with no additional look. Supply SceneAssets::agx_lut.
    AgX,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ExposureMode {
    #[default]
    Auto,
    /// Display gain in stops relative to unity, before compensation.
    Fixed(f32),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CameraDisplay {
    pub curve: ToneCurve,
    pub mode: ExposureMode,
    pub compensation_ev: f32,
}
impl CameraDisplay {
    pub fn validate(self) -> Result<(), GraphError> {
        let valid = |ev: f32| ev.is_finite() && (-24.0..=24.0).contains(&ev);
        if !valid(self.compensation_ev) || matches!(self.mode,ExposureMode::Fixed(ev) if !valid(ev))
        {
            return Err(GraphError::invalid_input(
                "camera display EV outside [-24,24]",
            ));
        }
        Ok(())
    }

    fn lut(self) -> Option<(&'static str, ImageDesc)> {
        (self.curve == ToneCurve::AgX).then_some((LUT, ImageDesc::rgba16_float(57 * 57, 57)))
    }
}

const METER: &str = "exposure histogram";
const ADAPT: &str = "camera adaptation";
const HISTORY: &str = "previous camera exposure";
const OUTPUT: &str = "camera display";
pub(crate) const FILM: &str = "unmapped camera film";
const AGX_DIGEST: [u8; 32] = [
    207, 8, 70, 92, 37, 165, 1, 153, 230, 65, 83, 143, 144, 44, 47, 206, 143, 133, 44, 246, 67, 16,
    125, 215, 84, 67, 146, 178, 198, 209, 129, 49,
];
const LUT: &str = "AgX Base sRGB";
fn scalar() -> ImageDesc {
    ImageDesc::rgba16_float(1, 1)
}

/// Reserve the display passes and report the persistent texture for the caller's upload budget.
pub(crate) fn prepare(
    p: &mut Preparation,
    settings: CameraDisplay,
    programs: &DisplayPrograms,
) -> Result<Option<(&'static str, ImageDesc)>, GraphError> {
    settings.validate()?;
    if settings.curve != programs.tone_curve {
        return Err(GraphError::invalid_input(
            "camera display curve differs from the imported program",
        ));
    }
    let lut = settings.lut();
    if let Some((name, _)) = lut {
        p.add_graph_requirements(GraphRequirements::imports(name, 1, 1)?)?;
    }
    // Reserve both modes so changing camera policy never allocates during play.
    p.reserve_transient_image(METER, scalar())?;
    p.reserve_dispatch(METER, &programs.meter)?;
    p.reserve_transient_image(ADAPT, scalar())?;
    p.reserve_image(scalar(), 2)?;
    p.add_graph_requirements(GraphRequirements::imports(HISTORY, 1, 1)?)?;
    p.add_graph_requirements(GraphRequirements::imports(ADAPT, 1, 1)?)?;
    p.reserve_raster_pass(ADAPT, SampleCount::X1, |pass| {
        pass.attachment()?;
        pass.draws(&programs.adapt, 1)
    })?;
    p.reserve_raster_pass(OUTPUT, SampleCount::X1, |pass| {
        pass.attachment()?;
        pass.draws(&programs.curve, 1)
    })?;
    Ok(lut)
}

pub(crate) struct Eye {
    programs: DisplayPrograms,
    pub settings: CameraDisplay,
    images: [Option<ImportImage>; 2],
    last: usize,
    feedback: Option<(u64, f32)>,
    pub(crate) sequence: u64,
    pub cut: bool,
    pub locked: bool,
    clock: Option<Instant>,
    lut: Option<ManagedImage>,
}
#[derive(Clone, Copy)]
pub(crate) struct Update {
    pub image: ImageHandle,
    slot: usize,
    now: Instant,
}
impl Eye {
    pub fn new(
        pool: &mut GraphPool,
        rt: &mut Runtime,
        settings: CameraDisplay,
        agx_lut: Option<&[u8]>,
        programs: &DisplayPrograms,
    ) -> Result<Self, TextureUploadError> {
        let lut = if let Some((name, desc)) = settings.lut() {
            use sha2::{Digest, Sha256};
            let invalid = |message| TextureUploadError::Graph(GraphError::invalid_input(message));
            let bytes = agx_lut
                .ok_or_else(|| invalid("AgX requires the cooked Blender 4.5 Base sRGB LUT"))?;
            if Sha256::digest(bytes)[..] != AGX_DIGEST {
                return Err(invalid("AgX LUT does not match Blender 4.5 Base sRGB"));
            }
            let (id, image) = rt.upload_texture(pool, name, desc, bytes)?;
            while rt
                .wait_for_frame(id, std::time::Duration::from_secs(1))
                .map_err(TextureUploadError::Execution)?
                .is_none()
            {}
            Some(image)
        } else {
            None
        };
        Ok(Self {
            programs: programs.clone(),
            settings,
            images: [None, None],
            last: 0,
            feedback: None,
            sequence: 0,
            cut: true,
            locked: false,
            clock: None,
            lut,
        })
    }
    pub(crate) fn receive(&mut self, sequence: u64, base_ev: f32) {
        if self.feedback.is_none_or(|(last, _)| sequence > last) {
            self.feedback = Some((sequence, base_ev));
        }
    }

    #[cfg(all(
        windows,
        feature = "presentation",
        any(feature = "vulkan", feature = "d3d12")
    ))]
    pub(crate) fn adapted_ev(&self) -> Option<f32> {
        match self.settings.mode {
            ExposureMode::Auto => self.feedback.map(|(_, ev)| ev),
            ExposureMode::Fixed(ev) => Some(ev),
        }
    }
    pub(crate) fn pre_exposure(
        &self,
        scale: f32,
        sun: crate::pbr::Sun,
        estimate: Option<f32>,
    ) -> f32 {
        let base = match self.settings.mode {
            ExposureMode::Fixed(ev) => ev,
            ExposureMode::Auto => {
                // Nonlinear grading works on pre-exposed values. Use the
                // camera's incident-light estimate until its meter retires.
                let seed = || {
                    if let Some(ev) = estimate {
                        return ev;
                    }
                    let [r, g, b] = sun.rgb_lux();
                    let lux = r * 0.2126 + g * 0.7152 + b * 0.0722;
                    -(lux / std::f32::consts::PI).max(1.).log2()
                };
                if self.cut && !self.locked {
                    seed()
                } else {
                    self.feedback.map_or_else(seed, |(_, ev)| ev)
                }
            }
        };
        (scale.log2() + self.settings.compensation_ev + base)
            .clamp(-24., 24.)
            .exp2()
    }

    pub fn close(&mut self, rt: &mut Runtime) -> Result<(), ExecutionError> {
        for entry in &mut self.images {
            if let Some(image) = entry {
                rt.delete(image.key())?;
                *entry = None;
            }
        }
        self.lut.take();
        Ok(())
    }
    pub fn accept(
        &mut self,
        submission: &FrameSubmission,
        update: Update,
    ) -> Result<(), ExecutionError> {
        self.images[update.slot] = Some(submission.export_image(update.image)?);
        self.last = update.slot;
        self.clock = Some(update.now);
        self.sequence += 1;
        self.cut = false;
        Ok(())
    }
    pub fn meter(&self, g: &mut Graph, hdr: ImageHandle) -> Result<ImageHandle, GraphError> {
        let meter = g.image(METER, scalar())?;
        g.dispatch(
            METER,
            &self.programs.meter,
            &[binding(g, hdr, 0, 0)?, binding(g, meter, 1, 0)?],
        )?;
        Ok(meter)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        g: &mut Graph,
        hdr: ImageHandle,
        target: ImageHandle,
        scale: f32,
        pre_exposure: f32,
        delta: Option<f32>,
        metered: Option<ImageHandle>,
        effects: Option<crate::passes::post::CameraEffects>,
    ) -> Result<Option<Update>, GraphError> {
        let scale = (scale * self.settings.compensation_ev.exp2()) / pre_exposure;
        let mut update = None;
        let (gain, adapted) = match self.settings.mode {
            ExposureMode::Fixed(ev) => (scale * ev.exp2(), hdr),
            ExposureMode::Auto => {
                let now = Instant::now();
                let meter = match metered {
                    Some(image) => image,
                    None => self.meter(g, hdr)?,
                };
                let slot = 1 - self.last;
                let previous = if let Some(p) = &self.images[self.last] {
                    g.import_image(HISTORY, p)?
                } else {
                    meter
                };
                let destination = if let Some(p) = &self.images[slot] {
                    g.import_image(ADAPT, p)?
                } else {
                    g.image(ADAPT, scalar())?
                };
                let dt = delta.unwrap_or_else(|| {
                    self.clock
                        .map_or(0., |t| now.duration_since(t).as_secs_f32())
                });
                let settings = effects.map(|p| p.settings()).unwrap_or_default();
                let limits = settings.adaptation;
                let reset = if self.clock.is_none() {
                    2u32
                } else {
                    u32::from(self.cut && !self.locked)
                };
                raster(
                    g,
                    ADAPT,
                    destination,
                    &self.programs.adapt,
                    &[binding(g, meter, 0, 0)?, binding(g, previous, 0, 1)?],
                    &[
                        dt.to_bits(),
                        // Bits 0–1 distinguish a cut from the uninitialized
                        // history. Bit 2 locks metering after the first frame.
                        reset | (u32::from(self.locked) << 2),
                        settings.highlight_protection_ev.to_bits(),
                        pre_exposure.log2().to_bits(),
                        limits[0].to_bits(),
                        limits[1].to_bits(),
                        limits[2].to_bits(),
                        limits[3].to_bits(),
                    ],
                )?;
                g.export_image(destination)?;
                update = Some(Update {
                    image: destination,
                    slot,
                    now,
                });
                (scale, destination)
            }
        };
        let constants = [gain.to_bits(), u32::from(update.is_some())];
        let source = binding(g, hdr, 0, 0)?;
        let exposure = binding(g, adapted, 0, 1)?;
        if let Some(lut) = &self.lut {
            let lut = g.import_image(LUT, lut.snapshot())?;
            raster(
                g,
                OUTPUT,
                target,
                &self.programs.curve,
                &[source, exposure, binding(g, lut, 0, 2)?],
                &constants,
            )?;
        } else {
            raster(
                g,
                OUTPUT,
                target,
                &self.programs.curve,
                &[source, exposure],
                &constants,
            )?;
        }
        Ok(update)
    }
}
fn binding(g: &Graph, image: ImageHandle, group: u32, binding: u32) -> Result<Binding, GraphError> {
    Ok(Binding {
        group,
        binding,
        resource: BindingResource::ImageView(g.image_view(image, 0, 0)?),
    })
}
fn raster(
    g: &mut Graph,
    name: &str,
    target: ImageHandle,
    program: &ManagedRasterProgram,
    bindings: &[Binding],
    words: &[u32],
) -> Result<(), GraphError> {
    let color = g.image_view(target, 0, 0)?;
    let constants = RasterConstants::new(words)?;
    g.raster(
        name,
        RasterAttachments {
            colors: &[Attachment {
                view: color,
                load: LoadOp::Clear([0., 0., 0., 1.]),
                store: StoreOp::Store,
            }],
            depth: None,
            color_resolves: &[],
        },
        |p| p.draw_fullscreen(program, bindings, constants),
    )?;
    Ok(())
}
