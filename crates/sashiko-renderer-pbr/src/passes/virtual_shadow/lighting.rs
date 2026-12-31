use super::VirtualShadowPrograms;
use super::{ATLAS_DESC, AssignedPages, PageRequests, TABLE_BYTES, layout};
use crate::core::{
    ImageFormat,
    capacity::Preparation,
    graph::{Binding, BindingResource, Graph, GraphError, ImageDesc, ImageHandle, ImageView},
    program::{BindingType, ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups},
};
#[cfg(test)]
mod tests;

const PASS: &str = "pack virtual shadow table";
const IMAGE: &str = "virtual shadow table texture";
const DESC: ImageDesc = ImageDesc::rgba16_float(32, 1024);

// output dimensions guard each invocation. The source load is
// separately bounded to 32 * 1024 uint4s; every output pixel is written.
pub(super) fn pack_table_layout() -> &'static ComputeProgramDescriptor<'static> {
    static DESC: ComputeProgramDescriptor = ComputeProgramDescriptor {
        entry: "main",
        workgroup_size: [8, 8, 1],
        bindings: &[
            layout(0, BindingType::StorageRead, TABLE_BYTES),
            layout(
                1,
                BindingType::StorageImageWrite(ImageFormat::Rgba16Float),
                0,
            ),
        ],
        dispatch: DispatchContract {
            workgroups: DispatchWorkgroups::Image2d {
                group: 0,
                binding: 1,
            },
            bytes: &[TABLE_BYTES as u64, 0],
        },
        shaders: crate::core::program::ShaderBinaries::metadata_only(),
    };
    &DESC
}

impl VirtualShadowPrograms {
    pub fn reserve_lighting(&self, prep: &mut Preparation) -> Result<(), GraphError> {
        prep.reserve_transient_image(IMAGE, DESC)?;
        prep.reserve_dispatch(PASS, &self.pack_table)
    }
}

/// An orthographic, world-anchored extension to the virtual sun. Each RGBA16F
/// texel holds the highest world Y on four parallel rays, ordered TL, TR,
/// BL, BR. The two affine rows project a world position to normalized UV.
/// Supply only while the caster positions and sun direction match the map.
#[derive(Clone, Copy, Debug)]
pub struct DistantSun {
    uv: [[f32; 4]; 2],
    bias_m: f32,
}

impl DistantSun {
    /// Validate the immutable projection once, independently of per-frame imports.
    pub fn new(uv: [[f32; 4]; 2], bias_m: f32) -> Result<Self, GraphError> {
        if !uv.as_flattened().iter().all(|v| v.is_finite()) || !bias_m.is_finite() || bias_m <= 0. {
            return Err(GraphError::invalid_input("invalid distant sun projection"));
        }
        Ok(Self { uv, bias_m })
    }

    // VSM uses the first three cascade matrices for its clipmap. Replace
    // the fourth even if the input view previously contained cascades.
    fn write_camera(camera: &mut [u8; crate::pbr::VIEW_BYTES], extension: Option<Self>) {
        camera[320..384].fill(0);
        if let Some(map) = extension {
            for (word, v) in camera[320..352]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(map.uv.as_flattened())
            {
                *word = v.to_le_bytes();
            }
            camera[380..384].copy_from_slice(&map.bias_m.to_le_bytes());
        }
    }
}

/// PBR light state for opaque, masked and transparent receivers in this graph.
#[derive(Clone, Copy, Debug)]
pub struct VirtualSun {
    #[cfg(all(
        windows,
        feature = "quality-capture",
        any(feature = "vulkan", feature = "d3d12")
    ))]
    pub(crate) diagnostic: (
        crate::core::graph::BufferHandle,
        crate::core::graph::BufferHandle,
        [[i32; 2]; 8],
    ),
    pub(crate) atlas: ImageView,
    pub(crate) table: ImageView,
    pub(crate) distant: Option<(ImageView, DistantSun)>,
    projection: [[u32; 4]; 12],
    distance: f32,
}

impl VirtualSun {
    pub(crate) fn camera_bytes(
        &self,
        base: &[u8; crate::pbr::VIEW_BYTES],
    ) -> [u8; crate::pbr::VIEW_BYTES] {
        let mut result = *base;
        for (word, value) in result[128..320]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.projection.as_flattened())
        {
            *word = value.to_le_bytes();
        }
        DistantSun::write_camera(&mut result, self.distant.map(|(_, map)| map));
        result[396..400].copy_from_slice(&(-self.distance).to_le_bytes());
        result
    }
}

impl VirtualShadowPrograms {
    pub fn lighting(
        &self,
        graph: &mut Graph,
        requests: &PageRequests,
        pages: &AssignedPages,
        atlas: ImageHandle,
    ) -> Result<VirtualSun, GraphError> {
        if graph.image_desc(atlas)? != ATLAS_DESC {
            return Err(GraphError::invalid_input(
                "invalid virtual shadow lighting atlas",
            ));
        }
        let image = graph.image(IMAGE, DESC)?;
        let table = graph.image_view(image, 0, 0)?;
        graph.dispatch(
            PASS,
            &self.pack_table,
            &[
                Binding {
                    group: 0,
                    binding: 0,
                    resource: BindingResource::Buffer {
                        buffer: pages.table,
                        offset: 0,
                        size: TABLE_BYTES as u64,
                    },
                },
                Binding {
                    group: 0,
                    binding: 1,
                    resource: BindingResource::ImageView(table),
                },
            ],
        )?;
        let mut projection = [[0u32; 4]; 12];
        for (row, axis) in projection[..2].iter_mut().zip(requests.axes) {
            row[..3].copy_from_slice(&axis.map(|v| (v as f32).to_bits()));
        }
        projection[0][3] = requests.lod_distance_scale.to_bits();
        projection[2] = requests.depth_plane.map(f32::to_bits);
        projection[3] = requests.bias.map(f32::to_bits);
        for (row, origin) in projection[4..].iter_mut().zip(requests.origins) {
            row[..2].copy_from_slice(&origin.map(|v| v as u32));
        }
        Ok(VirtualSun {
            #[cfg(all(
                windows,
                feature = "quality-capture",
                any(feature = "vulkan", feature = "d3d12")
            ))]
            diagnostic: (requests.mask, pages.slots, requests.origins),
            atlas: graph.image_view(atlas, 0, 0)?,
            table,
            distant: None,
            projection,
            distance: requests.distance,
        })
    }
}
