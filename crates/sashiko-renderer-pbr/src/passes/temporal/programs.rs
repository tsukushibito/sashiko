//! Immutable program selection and per-view resource planning.
use super::{history::SIZE, *};
use crate::core::capacity::{ResourceClass, WorkingSet};

pub const DOWNSAMPLE_MODULE: &str = crate::passes::bloom::Downsample.module();
pub const CLOUD_MODULE: &str = "temporal_clouds.comp";
pub const MOTION_MODULE: &str = "temporal_motion.comp";

pub(super) fn cloud_desc(w: u32, h: u32) -> ImageDesc {
    ImageDesc::rgba16_float(w.div_ceil(2), h.div_ceil(2))
}

/// Optional perspective, single-sample reconstruction before camera display.
/// The default atmosphere is transparent. Both constructors take
/// [`MOTION_MODULE`] and [`CLOUD_MODULE`] so that clouds can be enabled per
/// frame. Frames with no contributing cloud layer skip its dispatch.
#[derive(Clone)]
pub struct TemporalPrograms {
    pub(super) geometry: Option<geometry::GeometryProgram>,
    pub(super) motion: ManagedProgram,
    pub(super) clouds: ManagedProgram,
    pub(super) reduce: Option<ManagedProgram>,
    pub(super) resolve: Option<TemporalResolve>,
}
impl TemporalPrograms {
    pub const OBJECT_MOTION_MODULES: (&str, &str) = ("object_motion.vert", "object_motion.frag");

    pub fn import(
        format: ShaderFormat,
        motion: &[u8],
        clouds: &[u8],
        resolve: &[u8],
    ) -> Result<Self, ShaderImportError> {
        Ok(Self {
            geometry: None,
            reduce: None,
            motion: kernels::motion(format, motion)?,
            clouds: kernels::clouds(format, clouds)?,
            resolve: Some(TemporalResolve::import(format, resolve)?),
        })
    }
    /// Run the depth-based atmospheric pass without jitter, history images or
    /// temporal resolve. Suitable for spatial anti-aliasing such as FXAA.
    pub fn atmosphere_only(
        format: ShaderFormat,
        motion: &[u8],
        clouds: &[u8],
    ) -> Result<Self, ShaderImportError> {
        Ok(Self {
            geometry: None,
            reduce: None,
            motion: kernels::motion(format, motion)?,
            clouds: kernels::clouds(format, clouds)?,
            resolve: None,
        })
    }
    /// Choose the quality before preparing the view. Atmosphere-only
    /// programs retain no images at any quality level.
    #[cfg(all(
        windows,
        feature = "quality-capture",
        any(feature = "vulkan", feature = "d3d12")
    ))]
    pub(crate) fn enable_capture(&mut self, format: ShaderFormat) -> Result<(), ShaderImportError> {
        let resolve = self
            .resolve
            .as_mut()
            .ok_or(ShaderImportError::InvalidDescriptor(
                "quality capture requires temporal reconstruction",
            ))?;
        if self.reduce.is_some() {
            return Err(ShaderImportError::InvalidDescriptor(
                "quality capture requires native history size",
            ));
        }
        resolve.program = kernels::capture(format)?;
        resolve.capture = true;
        Ok(())
    }

    pub fn with_quality(mut self, quality: TemporalQuality) -> Self {
        self.resolve = self.resolve.map(|r| r.with_quality(quality));
        self
    }

    /// Keep color and statistics at twice the output dimensions, then
    /// integrate each 2x2 footprint in linear HDR. This increases history
    /// storage and reconstruction work by a factor of four. Supply the
    /// ordinary unthresholded [DOWNSAMPLE_MODULE] kernel.
    pub fn with_supersampled_history(
        mut self,
        format: ShaderFormat,
        bytes: &[u8],
    ) -> Result<Self, ShaderImportError> {
        if self.resolve.is_none() {
            return Err(ShaderImportError::InvalidDescriptor(
                "supersampled history requires temporal resolve",
            ));
        }
        self.reduce = Some(crate::passes::bloom::Downsample.import(format, bytes)?);
        Ok(self)
    }

    pub(super) fn history_extent(&self, output: [u32; 2]) -> Result<[u32; 2], GraphError> {
        if self.reduce.is_none() {
            return Ok(output);
        }
        let [Some(w), Some(h)] = output.map(|x| x.checked_mul(2)) else {
            return Err(GraphError::invalid_input("temporal history size overflow"));
        };
        Ok([w, h])
    }

    pub(super) fn retains_frame(&self) -> bool {
        self.resolve
            .as_ref()
            .is_some_and(|r| r.quality == TemporalQuality::High)
    }

    /// Enable per-triangle reprojection. Reserve one 48-byte-layout vertex count per distinct
    /// simultaneous skinned stream. Rigid objects need no stream copies.
    pub fn with_object_motion(
        self,
        format: ShaderFormat,
        vertex: &[u8],
        fragment: &[u8],
        max_objects: usize,
        posed_vertex_counts: &[u32],
    ) -> Result<Self, ShaderImportError> {
        self.with_motion_streams(
            format,
            vertex,
            fragment,
            max_objects,
            posed_vertex_counts
                .iter()
                .map(|&n| crate::core::graph::BufferDesc {
                    size: u64::from(n) * u64::from(crate::pbr::PbrVertex::STRIDE),
                }),
        )
    }

    /// Reserve exact per-pose buffers for mixed layouts and compute padding.
    /// Supply one [crate::mesh::Meshes::pose_buffer] per simultaneous pose.
    pub fn with_motion_streams(
        mut self,
        format: ShaderFormat,
        vertex: &[u8],
        fragment: &[u8],
        max_objects: usize,
        poses: impl IntoIterator<Item = crate::core::graph::BufferDesc>,
    ) -> Result<Self, ShaderImportError> {
        self.geometry = Some(geometry::GeometryProgram::import(
            format,
            vertex,
            fragment,
            max_objects,
            poses.into_iter().collect(),
        )?);
        Ok(self)
    }
    pub(crate) fn prepare_materials(
        &mut self,
        assets: &crate::passes::pbr::PbrShaderAssets,
    ) -> Result<(), GraphError> {
        if let Some(g) = self.geometry.as_mut() {
            g.prepare_materials(assets)?;
        }
        Ok(())
    }
    pub(crate) fn reconstructs(&self) -> bool {
        self.resolve.is_some()
    }

    #[cfg(feature = "vfx")]
    pub(crate) fn outputs_history(&self) -> bool {
        self.reconstructs() && self.reduce.is_none()
    }

    /// Preserve the spatial downsampling path for supersampled scenes.
    pub(crate) fn resolved_extent(&self, render: [u32; 2], display: [u32; 2]) -> [u32; 2] {
        if self.resolve.is_some() && render[0] <= display[0] && render[1] <= display[1] {
            display
        } else {
            render
        }
    }

    pub(crate) fn reserve(
        &self,
        p: &mut Preparation,
        [w, h]: [u32; 2],
        [ow, oh]: [u32; 2],
    ) -> Result<(), GraphError> {
        if let Some(geometry) = &self.geometry {
            geometry.reserve(p)?;
        }
        p.add_graph_requirements(GraphRequirements::imports("celestial atlas", 1, 1)?)?;
        let desc = ImageDesc::rgba16_float(w, h);
        p.reserve_buffer(BufferDesc { size: SIZE }, 1)?;
        p.add_graph_requirements(GraphRequirements {
            resources: 1,
            passes: 1,
            accesses: 1,
            upload_bytes: SIZE as usize,
            name_bytes: 2 * CAMERA.len(),
            ..Default::default()
        })?;
        for name in [MOTION, HAZE] {
            p.reserve_transient_image(name, desc)?;
        }
        p.reserve_transient_image(CLOUD_LAYER, cloud_desc(w, h))?;
        p.reserve_dispatch(CLOUD_LAYER, &self.clouds)?;
        p.reserve_dispatch(MOTION, &self.motion)?;
        let Some(resolve) = &self.resolve else {
            return Ok(());
        };
        if let Some(reduce) = &self.reduce {
            p.reserve_transient_image(REDUCE, ImageDesc::rgba16_float(ow, oh))?;
            p.reserve_dispatch(REDUCE, reduce)?;
        }
        let [ow, oh] = self.history_extent([ow, oh])?;
        // The persistent ring is shared by consecutive submissions.
        // Creating a slot and re-importing it are mutually exclusive. Each
        // reused image is ordered by the runtime's imported resource state.
        let retain = self.retains_frame();
        p.add_working_set(WorkingSet {
            resources: &[
                ResourceClass::Image {
                    desc: ImageDesc::rgba16_float(ow, oh),
                    count: 2 + usize::from(retain),
                },
                ResourceClass::Image {
                    desc: ImageDesc::rgba8(ow, oh),
                    count: 2,
                },
            ],
            ..Default::default()
        })?;
        for name in [HISTORY, NEXT, STATISTICS, NEXT_STATISTICS] {
            p.add_graph_requirements(GraphRequirements::imports(name, 1, 1)?)?;
        }
        if retain {
            p.add_graph_requirements(GraphRequirements::imports(archive::NAME, 1, 1)?)?;
        }
        #[cfg(feature = "quality-capture")]
        if resolve.capture {
            p.reserve_transient_image(crate::quality::DECISION, ImageDesc::rgba16_float(ow, oh))?;
        }
        resolve.reserve(p)
    }
}
