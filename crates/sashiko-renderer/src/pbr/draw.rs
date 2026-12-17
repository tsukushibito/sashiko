use super::instances::PAGE_RECORDS;
use sashiko_renderer_core::graph::{BufferHandle, ImageView, IndexedIndirectArgs};

/// An indexed triangle list in the standard 48-byte vertex format.
/// Indices are u32 and `material` indexes the current frame's material slice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IndexedDraw {
    pub vertices: BufferHandle,
    pub indices: BufferHandle,
    pub first_index: u32,
    pub index_count: u32,
    pub material: usize,
}

/// Independent mesh UVs and per-placement lighting for a standard PBR draw.
#[derive(Clone, Copy, Debug)]
pub struct DrawLightmap {
    pub vertices: BufferHandle,
    pub image: ImageView,
    pub(crate) auxiliary: Option<ImageView>,
    pub(crate) slot: u32,
    pub(crate) packed: bool,
    pub(crate) transform: Option<u32>,
}
impl DrawLightmap {
    pub const fn new(
        vertices: BufferHandle,
        image: ImageView,
        address: super::LightmapAddress,
    ) -> Self {
        Self {
            vertices,
            image,
            auxiliary: None,
            slot: address.slot,
            packed: false,
            transform: None,
        }
    }
    pub const fn packed(vertices: BufferHandle, image: ImageView) -> Self {
        Self {
            vertices,
            image,
            auxiliary: None,
            slot: 0,
            packed: true,
            transform: None,
        }
    }

    /// Bind the placement table and lossless directional masks paired with a BC6H page.
    pub const fn with_auxiliary(mut self, image: ImageView) -> Self {
        self.auxiliary = Some(image);
        self
    }
}

/// A draw using graph-local handles. Indexed and untransformed indirect
/// draws use world-space vertices. Draws with transforms use model-space
/// vertices.
#[derive(Clone, Copy, Debug)]
pub enum Draw {
    /// World-space static placement. The UV buffer is shared by mesh instances.
    Lightmapped {
        geometry: IndexedDraw,
        surface: DrawLightmap,
    },
    /// Packed opaque draws share one page image; each packed vertex carries
    /// its placement's one-based slot alongside the mesh UV.
    LightmappedIndirect {
        args: IndexedIndirectArgs,
        material: usize,
        surface: DrawLightmap,
    },
    WorldSpaceIndexed(IndexedDraw),
    /// Opaque or alpha-masked geometry. The argument contains its geometry.
    WorldSpaceIndirect {
        args: IndexedIndirectArgs,
        material: usize,
    },
    /// Opaque or alpha-masked model-space geometry. Every active command in
    /// the argument group shares one transform. Supply world-space bounds
    /// when building GPU visibility for these commands.
    TransformedIndirect {
        args: IndexedIndirectArgs,
        material: usize,
        transform: u32,
    },
    /// An ordered nonempty range in [`crate::techniques::PbrDrawInput::transforms`]. Use the same
    /// range in every renderable cascade that contains these instances.
    Instanced {
        geometry: IndexedDraw,
        first_transform: u32,
        instance_count: u32,
    },
}

impl Draw {
    pub(crate) const fn material(self) -> usize {
        match self {
            Self::WorldSpaceIndexed(geometry)
            | Self::Lightmapped { geometry, .. }
            | Self::Instanced { geometry, .. } => geometry.material,
            Self::LightmappedIndirect { material, .. }
            | Self::WorldSpaceIndirect { material, .. }
            | Self::TransformedIndirect { material, .. } => material,
        }
    }
    /// Number of recorded draw commands used against [`super::SceneLimits`].
    /// An instance range crossing transform pages is split in original order.
    pub const fn command_count(&self) -> usize {
        match *self {
            Self::Instanced {
                first_transform,
                instance_count,
                ..
            } => {
                let records = (first_transform % PAGE_RECORDS) as u64 + instance_count as u64;
                records.div_ceil(PAGE_RECORDS as u64) as usize
            }
            _ => 1,
        }
    }

    /// Draw a single model-space mesh using the indexed frame transform.
    pub const fn model(geometry: IndexedDraw, transform_index: u32) -> Self {
        Self::Instanced {
            geometry,
            first_transform: transform_index,
            instance_count: 1,
        }
    }
}
