//! Persistent surface materials shared by mesh draws. Create and edit them
//! outside graph construction. Cloning a snapshot retains that exact revision.
mod bindings;
mod character;
mod compiled;
mod definition;
mod lod;
mod residency;
mod streaming;
mod terrain;
mod uniform;
mod variant;
use crate::core::graph::{Graph, GraphError, ImageDesc, ImageView, ImportImage};
use crate::core::program::SamplerDescriptor;
pub use bindings::GraphMaterial;
pub(crate) use bindings::SpecialTextures;
pub use character::{CharacterControls, EyeParams, SkinParams};
pub(crate) use compiled::RasterMaterialKey;
pub use compiled::graph_sampler;
pub use compiled::{ArgumentLayout, MAX_MATERIAL_MAPS, MaterialArguments, MaterialProjection};
pub use definition::{CustomMaterial, MaterialDefinition, Parameter, Value};
pub(crate) use residency::{MaterialCheckpoint, MaterialReservations};
pub use sashiko_material as graph;
use std::{collections::HashMap, sync::Arc};
pub use streaming::StreamingImage;
pub use terrain::TerrainParams;
pub use uniform::{MaterialUniform, ResidentMaterialUniform, SPECIAL_ARGUMENT_BYTES};
pub use variant::{MaterialPass, MaterialVariant};

pub use sashiko_material::{AlphaMode, DiffuseModel, NormalEncoding};

/// Retain the texture contract through uniform uploads and resident snapshots.
/// This is CPU metadata only. Character and terrain use their own flag words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MaterialMode {
    Graph(AlphaMode),
    Terrain,
    Character,
    LeafCluster,
}

impl MaterialMode {
    pub(crate) const fn alpha(self) -> AlphaMode {
        match self {
            Self::Graph(alpha) => alpha,
            Self::Terrain | Self::Character => AlphaMode::Opaque,
            Self::LeafCluster => AlphaMode::Mask,
        }
    }
}

/// Registered image and the mip levels that this material can sample.
/// The loader keeps the registration owner until the last using graph is submitted.
#[derive(Clone, Debug)]
pub struct MaterialTexture {
    image: TextureImage,
    mips: std::ops::Range<u32>,
}

#[derive(Clone, Debug)]
enum TextureImage {
    Fixed(ImportImage),
    Atlas(StreamingImage, u8, u8),
    Frame(ImageDesc, Box<[[u8; 4]]>),
}

const FRAME_MAP: &str = "material frame map";

impl MaterialTexture {
    fn is_leaf_detail(&self) -> bool {
        use crate::core::ImageFormat::*;
        matches!(
            self.desc().format,
            Rgba8Unorm | Rgba16Float | Rgba32Float | Bc3RgbaUnorm | Bc7RgbaUnorm
        )
    }

    fn snapshot(&self) -> Option<ImportImage> {
        match &self.image {
            TextureImage::Fixed(image) => Some(image.clone()),
            TextureImage::Atlas(atlas, ..) => Some(atlas.snapshot()),
            TextureImage::Frame(..) => None,
        }
    }

    fn desc(&self) -> ImageDesc {
        match &self.image {
            TextureImage::Fixed(image) => image.desc(),
            TextureImage::Atlas(atlas, ..) => atlas.snapshot().desc(),
            TextureImage::Frame(desc, _) => *desc,
        }
    }

    /// Single-level, linear RGBA8 data owned by one material binding.
    /// Edit with Materials::frame_pixels_mut before recording. Each view
    /// uploads a snapshot to a transient image in its own graph.
    pub fn frame_rgba8([w, h]: [u32; 2]) -> Result<Self, GraphError> {
        let desc = ImageDesc::rgba8(w, h);
        let count = desc
            .byte_len()
            .and_then(|n| usize::try_from(n / 4).ok())
            .filter(|&n| n != 0)
            .ok_or_else(|| GraphError::invalid_input("invalid material frame extent"))?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(count)
            .map_err(|_| GraphError::invalid_input("material map too large"))?;
        pixels.resize(count, [0; 4]);
        Ok(Self {
            image: TextureImage::Frame(desc, pixels.into_boxed_slice()),
            mips: 0..1,
        })
    }

    pub fn new(image: ImportImage, mips: std::ops::Range<u32>) -> Result<Self, GraphError> {
        let map = Self {
            image: TextureImage::Fixed(image),
            mips,
        };
        map.validate()?;
        Ok(map)
    }

    fn validate(&self) -> Result<(), GraphError> {
        let Some(image) = self.snapshot() else {
            return Ok(());
        };
        definition::check_texture(&image)?;
        if !image.contains_mips(self.mips.clone()) {
            return Err(GraphError::invalid_input(
                "material requires an initialized mip range",
            ));
        }
        Ok(())
    }

    /// Validate the actual image against the typed input port.
    fn check_format(
        format: crate::core::ImageFormat,
        binding: &sashiko_material::MapBinding,
    ) -> Result<(), GraphError> {
        use crate::core::ImageFormat::*;
        use sashiko_material::SampleKind;
        if format == Bc5RgUnorm && (binding.needs_normal_z || binding.kind != SampleKind::Normal) {
            return Err(GraphError::invalid_input(
                "BC5 requires a two-channel normal map",
            ));
        }
        if binding.kind != SampleKind::Srgb
            && matches!(format, Rgba8Srgb | Bc1RgbaSrgb | Bc3RgbaSrgb | Bc7RgbaSrgb)
        {
            return Err(GraphError::invalid_input(
                "normal and data maps require linear views",
            ));
        }
        Ok(())
    }
    fn check_replacement(&self, new: &Self) -> Result<bool, GraphError> {
        let (TextureImage::Fixed(a), TextureImage::Fixed(b)) = (&self.image, &new.image) else {
            return Err(GraphError::invalid_input("expected ordinary mip chains"));
        };
        if a.desc().format != b.desc().format {
            return Err(GraphError::invalid_input("mip chain format changed"));
        }
        new.validate()?;
        Ok(a != b || self.mips != new.mips)
    }

    fn view(&self, graph: &mut Graph) -> Result<ImageView, GraphError> {
        let image = if let TextureImage::Frame(desc, pixels) = &self.image {
            let image = graph.image(FRAME_MAP, *desc)?;
            graph.upload_image(FRAME_MAP, image, pixels.as_flattened())?;
            image
        } else {
            graph.import_image(
                "material texture",
                &self.snapshot().expect("registered map"),
            )?
        };
        graph.sampled_image_view(image, self.mips.start, self.mips.end - self.mips.start)
    }
}

impl From<ImportImage> for MaterialTexture {
    fn from(image: ImportImage) -> Self {
        let mips = 0..image.desc().mip_levels;
        Self {
            image: TextureImage::Fixed(image),
            mips,
        }
    }
}

/// Masked, two-sided leaf cards with an outward canopy normal. RGBA detail
/// stores tangent XY, occlusion and back-light transmission.
pub struct LeafCluster {
    pub color: MaterialTexture,
    pub detail: MaterialTexture,
    pub cutoff: f32,
    pub tint: [f32; 4],
    pub fill_nits: [f32; 3],
}

impl LeafCluster {
    pub fn new(color: MaterialTexture, detail: MaterialTexture, cutoff: f32) -> Self {
        Self {
            color,
            detail,
            cutoff,
            tint: [1.; 4],
            fill_nits: [0.; 3],
        }
    }

    pub fn material(self) -> Result<PbrMaterial, GraphError> {
        self.bind_leaf(None, 0., LeafMode::Cluster)
    }
    /// Cutout carrying a signed mean needle direction (RGB) and the
    /// projected needle fraction (A). Detail packs cross-section XY,
    /// ambient visibility and transmission. Both textures are linear.
    /// The lower half of the pine atlas (v >= 0.5) uses base alpha as
    /// the probability of passing a UV-anchored test. Near cards in the
    /// upper half keep the material cutoff.
    pub fn needles(self, axes: MaterialTexture) -> Result<PbrMaterial, GraphError> {
        if !axes.is_leaf_detail() {
            return Err(GraphError::invalid_input(
                "expected linear RGBA needle axes",
            ));
        }
        self.bind_leaf(Some(axes), 0., LeafMode::NeedleCard)
    }
    /// Broadleaf or cedar sprays. The lower half contains compound
    /// shoots with straight, area-filtered alpha. Both halves use the
    /// outward canopy normal on either side. Supply dry colour and tint.
    /// `film` is the exposed wetness (0..=1). The shader adjusts it for
    /// inclination, local cavities and neighbouring crowns.
    pub fn sprays(self, film: f32) -> Result<PbrMaterial, GraphError> {
        if !(0.0..=1.0).contains(&film) {
            return Err(GraphError::invalid_input("invalid spray wetness"));
        }
        self.bind_leaf(None, film, LeafMode::BranchCard)
    }
    /// A depth-fitted, area-filtered view of the complete crown. Its
    /// coverage has the same meaning on every tile and at every mip.
    /// Uses the dry tint and exposed wetness convention of [Self::sprays]
    /// with a mean inclination independent of the selected view.
    pub fn crown_view(self, film: f32) -> Result<PbrMaterial, GraphError> {
        if !(0.0..=1.0).contains(&film) {
            return Err(GraphError::invalid_input("invalid crown wetness"));
        }
        self.bind_leaf(None, film, LeafMode::CrownView)
    }
    /// A real, thin blade. The two faces follow the geometric orientation.
    /// ORM contains occlusion, roughness and a wetting mask in blue.
    pub fn blade(
        self,
        orm: MaterialTexture,
        wetness: f32,
        diagnostic: u32,
    ) -> Result<PbrMaterial, GraphError> {
        if !(0.0..=1.).contains(&wetness) {
            return Err(GraphError::invalid_input("invalid blade parameters"));
        }
        self.bind_leaf(Some(orm), wetness, LeafMode::blade(diagnostic)?)
    }
    fn bind_leaf(
        self,
        orm: Option<MaterialTexture>,
        wetness: f32,
        mode: LeafMode,
    ) -> Result<PbrMaterial, GraphError> {
        if !self.detail.is_leaf_detail()
            || !self.cutoff.is_finite()
            || self.cutoff < 0.
            || self.tint.iter().any(|v| !(0.0..=1.0).contains(v))
            || self.fill_nits.iter().any(|v| !v.is_finite() || *v < 0.)
        {
            return Err(GraphError::invalid_input(
                "invalid leaf atlas, cutoff, tint or fill",
            ));
        }
        PbrMaterial::special(
            mode.arguments(self.tint, self.fill_nits, wetness, self.cutoff),
            MaterialMode::LeafCluster,
            SpecialTextures {
                base_color: Some(self.color),
                normal: Some(self.detail),
                orm,
                ..Default::default()
            },
            mode.fill(self.fill_nits),
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub struct UnlitParams {
    pub color: [f32; 4],
}
impl Default for UnlitParams {
    fn default() -> Self {
        Self { color: [1.; 4] }
    }
}

pub use crate::instance::MaterialSlot as MaterialHandle;

#[derive(Clone, Debug)]
pub struct PbrMaterial {
    source: PbrSource,
    mode: MaterialMode,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum LeafFill {
    Meadow([f32; 3]),
    Crown([f32; 3]),
}
/// MaterialData.flags.w in material_sampling.hlsli. The encoder and the
/// compact foliage routing use the same mode even after upload promotion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum LeafMode {
    Cluster = 0,
    Blade = 1,
    BaseColor = 2,
    Normal = 3,
    Roughness = 4,
    Transmission = 5,
    Occlusion = 6,
    NeedleCard = 7,
    BranchCard = 8,
    CrownView = 9,
}

impl LeafMode {
    fn blade(diagnostic: u32) -> Result<Self, GraphError> {
        match diagnostic {
            0 => Ok(Self::Blade),
            1 => Ok(Self::BaseColor),
            2 => Ok(Self::Normal),
            3 => Ok(Self::Roughness),
            4 => Ok(Self::Transmission),
            5 => Ok(Self::Occlusion),
            _ => Err(GraphError::invalid_input("invalid blade diagnostic")),
        }
    }

    fn arguments(
        self,
        tint: [f32; 4],
        fill: [f32; 3],
        wetness: f32,
        cutoff: f32,
    ) -> [u8; SPECIAL_ARGUMENT_BYTES] {
        let mut bytes = [0; SPECIAL_ARGUMENT_BYTES];
        let words = tint
            .into_iter()
            .chain(fill)
            .chain([1., wetness, 0.84, 1., cutoff])
            .map(f32::to_bits)
            .chain([1, 1, 1, self as u32]);
        for (out, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *out = word.to_le_bytes();
        }
        bytes
    }

    // Match both specializations of meadow_surface.frag. Inspection
    // channels and directional needle lobes need forward shading.
    fn fill(self, nits: [f32; 3]) -> Option<LeafFill> {
        match self {
            Self::Cluster | Self::Blade => Some(LeafFill::Meadow(nits)),
            Self::BranchCard | Self::CrownView => Some(LeafFill::Crown(nits)),
            Self::BaseColor
            | Self::Normal
            | Self::Roughness
            | Self::Transmission
            | Self::Occlusion
            | Self::NeedleCard => None,
        }
    }
}

#[derive(Clone, Debug)]
struct SpecialSurface {
    leaf_fill: Option<LeafFill>,
    textures: SpecialTextures<Option<MaterialTexture>>,
    arguments: compiled::Arguments,
}

#[derive(Clone, Debug)]
enum PbrSource {
    PendingGraph {
        template: graph::MaterialTemplate,
        resident_bytes: Option<usize>,
    },
    Special(Box<SpecialSurface>),
    Compiled(Box<compiled::Compiled>),
}

#[derive(Clone, Debug)]
struct ResidentArguments {
    buffer: Arc<crate::core::graph::ImportBuffer>,
    uploaded_by: Option<crate::core::runtime::FrameId>,
}

impl PbrMaterial {
    /// A mutable graph instance is encoded directly into the frame. Only
    /// immutable blocks participate in the asset upload transaction.
    fn upload_bytes(&self) -> Option<&[u8]> {
        match &self.source {
            PbrSource::Special(s) => match &s.arguments {
                compiled::Arguments::Inline(bytes) => Some(bytes),
                _ => None,
            },
            PbrSource::Compiled(c) => c.upload_bytes(),
            _ => None,
        }
    }

    pub(crate) fn upload_size(&self) -> Option<usize> {
        self.upload_bytes().map(<[u8]>::len)
    }

    fn resident_arguments(&self) -> Option<&ResidentArguments> {
        match &self.source {
            PbrSource::Special(s) => match &s.arguments {
                compiled::Arguments::Resident(resident) => Some(resident),
                _ => None,
            },
            PbrSource::Compiled(c) => match &c.arguments {
                compiled::Arguments::Resident(resident) => Some(resident),
                compiled::Arguments::Inline(_) => None,
            },
            _ => None,
        }
    }

    pub(crate) fn uploaded_by(&self) -> Option<crate::core::runtime::FrameId> {
        self.resident_arguments()?.uploaded_by
    }
    pub(crate) fn coverage_image(&self) -> Option<ImportImage> {
        if let PbrSource::Compiled(c) = &self.source {
            return (self.mode.alpha() == AlphaMode::Mask
                && c.instance.template().coverage().maps != 0)
                .then(|| c.maps[0].0.snapshot())
                .flatten();
        }
        if let PbrSource::Special(s) = &self.source
            && self.mode == MaterialMode::LeafCluster
        {
            return s
                .textures
                .base_color
                .as_ref()
                .and_then(MaterialTexture::snapshot);
        }
        None
    }
    pub(crate) fn is_character(&self) -> bool {
        self.mode == MaterialMode::Character
    }

    fn special(
        bytes: [u8; SPECIAL_ARGUMENT_BYTES],
        mode: MaterialMode,
        textures: SpecialTextures<Option<MaterialTexture>>,
        leaf_fill: Option<LeafFill>,
    ) -> Result<Self, GraphError> {
        for texture in [
            &textures.base_color,
            &textures.normal,
            &textures.orm,
            &textures.emissive,
        ]
        .into_iter()
        .flatten()
        {
            texture.validate()?;
            if !matches!(texture.image, TextureImage::Fixed(_)) {
                return Err(GraphError::invalid_input(
                    "typed surface requires ordinary textures",
                ));
            }
        }
        Ok(Self {
            source: PbrSource::Special(Box::new(SpecialSurface {
                textures,
                arguments: compiled::Arguments::Inline(bytes.to_vec()),
                leaf_fill,
            })),
            mode,
        })
    }

    /// Resolve this instance in the current frame. Only the typed leaf and
    /// character resources need default views for unused descriptor slots.
    pub fn resolve(
        &self,
        graph: &mut Graph,
        name: &str,
        defaults: Option<&crate::pbr::DefaultViews>,
    ) -> Result<GraphMaterial, GraphError> {
        self.resolve_for_draw(graph, name, defaults, 0)
    }

    pub(crate) fn resolve_for_draw(
        &self,
        graph: &mut Graph,
        name: &str,
        defaults: Option<&crate::pbr::DefaultViews>,
        argument_capacity: usize,
    ) -> Result<GraphMaterial, GraphError> {
        let special = match &self.source {
            PbrSource::PendingGraph { .. } => {
                return Err(GraphError::invalid_input(
                    "material images have not been uploaded",
                ));
            }
            PbrSource::Compiled(c) => return c.resolve(graph, name, self.mode, argument_capacity),
            PbrSource::Special(s) => s,
        };
        let uniform = special.arguments.resolve(graph, name, self.mode, 0)?;
        let mut import =
            |image: &Option<MaterialTexture>| image.as_ref().map(|map| map.view(graph)).transpose();
        let textures = SpecialTextures {
            base_color: import(&special.textures.base_color)?,
            normal: import(&special.textures.normal)?,
            orm: import(&special.textures.orm)?,
            emissive: import(&special.textures.emissive)?,
        }
        .resolve(defaults.and_then(crate::pbr::DefaultViews::special_textures))
        .ok_or_else(|| GraphError::invalid_input("missing specialized texture defaults"))?;
        Ok(GraphMaterial::special(uniform, textures, special.leaf_fill))
    }
}
pub(crate) fn texture_view(
    graph: &mut Graph,
    image: &ImportImage,
) -> Result<ImageView, GraphError> {
    let handle = graph.import_image("material texture", image)?;
    graph.sampled_image_view(handle, 0, image.desc().mip_levels)
}

#[derive(Clone, Debug)]
pub enum MaterialInstance {
    Pbr(PbrMaterial),
    Unlit(UnlitParams),
    Custom(CustomMaterial),
}
impl MaterialInstance {
    pub(crate) fn visit_samplers(&self, mut visit: impl FnMut(SamplerDescriptor)) {
        match self {
            Self::Pbr(material) => {
                if let PbrSource::PendingGraph { template, .. } = &material.source {
                    for map in template.maps() {
                        visit(graph_sampler(map.texture.sampler));
                    }
                    return;
                }
                if let PbrSource::Compiled(c) = &material.source {
                    for (_, sampler) in &c.maps {
                        visit(*sampler);
                    }
                    return;
                }
                visit(SamplerDescriptor::LinearRepeat);
            }
            Self::Custom(material) => {
                for parameter in material.definition().parameters() {
                    if let Some(Value::Sampler(sampler)) = material.value(parameter.name()) {
                        visit(*sampler);
                    }
                }
            }
            Self::Unlit(_) => {}
        }
    }

    pub(crate) fn is_leaf_cluster(&self) -> bool {
        matches!(self, Self::Pbr(p) if p.mode==MaterialMode::LeafCluster)
    }
    pub fn alpha_mode(&self) -> AlphaMode {
        match self {
            Self::Pbr(p) => p.mode.alpha(),
            Self::Unlit(_) => AlphaMode::Opaque,
            Self::Custom(p) => p.definition().alpha_mode(),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct MaterialRevision {
    pub id: u64,
    pub lod_caster: Option<MaterialHandle>,
}

impl MaterialRevision {
    // Two registries can intentionally bind the same slot. Their versions must
    // still differ, including after removal and re-registration in one registry.
    fn fresh() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .expect("material revisions exhausted");
        Self {
            id,
            lod_caster: None,
        }
    }
}

/// The registry allocates fresh slots by default and can also fill slots
/// selected by the application before a rendering technique is chosen.
#[derive(Default)]
pub struct Materials {
    revisions: HashMap<MaterialHandle, MaterialRevision>,
    entries: HashMap<MaterialHandle, Arc<MaterialInstance>>,
    dirty: std::collections::BTreeSet<MaterialHandle>,
    owned_uniforms: Vec<(
        std::sync::Weak<crate::core::graph::ImportBuffer>,
        ResidentMaterialUniform,
    )>,
}
impl Materials {
    fn insert(&mut self, instance: Arc<MaterialInstance>) -> MaterialHandle {
        let handle = MaterialHandle::fresh();
        self.insert_at(handle, instance);
        handle
    }
    fn insert_at(&mut self, handle: MaterialHandle, instance: Arc<MaterialInstance>) {
        if matches!(instance.as_ref(), MaterialInstance::Pbr(p) if p.upload_size().is_some()) {
            self.dirty.insert(handle);
        }
        self.entries.insert(handle, instance);
        self.revisions.insert(handle, MaterialRevision::fresh());
    }
    pub(crate) fn revision(&self, handle: MaterialHandle) -> Result<u64, GraphError> {
        Ok(self.revision_info(handle)?.id)
    }
    pub(crate) fn revision_info(
        &self,
        handle: MaterialHandle,
    ) -> Result<MaterialRevision, GraphError> {
        self.revisions
            .get(&handle)
            .copied()
            .ok_or_else(invalid_handle)
    }
    fn bump_revision(&mut self, handle: MaterialHandle) {
        let rev = self
            .revisions
            .get_mut(&handle)
            .expect("registered material");
        *rev = MaterialRevision::fresh();
    }
    /// Compile the typed CPU description at an asset boundary and bind the
    /// images it names. GPU programs must already have been cooked.
    pub fn create_pbr(
        &mut self,
        graph: impl Into<graph::MaterialGraph>,
        images: &[(&str, MaterialTexture)],
    ) -> Result<MaterialHandle, GraphError> {
        let p = PbrMaterial::bind(graph, images)?;
        Ok(self.insert_pbr(p))
    }
    pub fn update_pbr(
        &mut self,
        handle: MaterialHandle,
        graph: impl Into<graph::MaterialGraph>,
        images: &[(&str, MaterialTexture)],
    ) -> Result<(), GraphError> {
        self.replace_pbr(handle, PbrMaterial::bind(graph, images)?)
    }

    pub fn insert_pbr(&mut self, pbr: PbrMaterial) -> MaterialHandle {
        self.insert(Arc::new(MaterialInstance::Pbr(pbr)))
    }
    /// Register a validated material under an application slot. Use
    /// [`Self::replace_pbr`] to edit an existing binding.
    pub fn insert_pbr_at(
        &mut self,
        slot: MaterialHandle,
        material: PbrMaterial,
    ) -> Result<(), GraphError> {
        self.bind_vacant(slot, MaterialInstance::Pbr(material))
    }
    fn bind_vacant(
        &mut self,
        slot: MaterialHandle,
        value: MaterialInstance,
    ) -> Result<(), GraphError> {
        if self.entries.contains_key(&slot) {
            return Err(GraphError::invalid_input("material slot is already bound"));
        }
        self.insert_at(slot, Arc::new(value));
        Ok(())
    }
    pub fn replace_pbr(
        &mut self,
        handle: MaterialHandle,
        pbr: PbrMaterial,
    ) -> Result<(), GraphError> {
        let slot = self.entries.get_mut(&handle).ok_or_else(invalid_handle)?;
        if !matches!(slot.as_ref(), MaterialInstance::Pbr(_)) {
            return Err(GraphError::invalid_input("expected PBR material"));
        }
        if pbr.upload_size().is_none() {
            self.dirty.remove(&handle);
        } else {
            self.dirty.insert(handle);
        }
        *slot = Arc::new(MaterialInstance::Pbr(pbr));
        self.bump_revision(handle);
        Ok(())
    }
    pub fn create_unlit(&mut self, params: UnlitParams) -> Result<MaterialHandle, GraphError> {
        check_color(params.color)?;
        Ok(self.insert(Arc::new(MaterialInstance::Unlit(params))))
    }
    /// Register a vertex-color material in an application-owned slot.
    pub fn create_unlit_at(
        &mut self,
        slot: MaterialHandle,
        params: UnlitParams,
    ) -> Result<(), GraphError> {
        check_color(params.color)?;
        self.bind_vacant(slot, MaterialInstance::Unlit(params))
    }
    pub fn create_custom(
        &mut self,
        definition: &MaterialDefinition,
        values: &[(&str, Value)],
    ) -> Result<MaterialHandle, GraphError> {
        Ok(
            self.insert(Arc::new(MaterialInstance::Custom(CustomMaterial::new(
                definition, values,
            )?))),
        )
    }
    pub fn get(&self, handle: MaterialHandle) -> Result<&MaterialInstance, GraphError> {
        Ok(self.entry(handle)?.as_ref())
    }
    fn entry(&self, handle: MaterialHandle) -> Result<&Arc<MaterialInstance>, GraphError> {
        self.entries.get(&handle).ok_or_else(invalid_handle)
    }
    pub fn snapshot(&self, handle: MaterialHandle) -> Result<Arc<MaterialInstance>, GraphError> {
        self.entry(handle).cloned()
    }
    pub fn duplicate(&mut self, handle: MaterialHandle) -> Result<MaterialHandle, GraphError> {
        if let MaterialInstance::Pbr(p) = self.get(handle)?
            && p.graph_instance().is_some()
        {
            return Ok(self.insert(Arc::new(MaterialInstance::Pbr(p.clone()))));
        }
        Ok(self.insert(self.snapshot(handle)?))
    }
    pub fn remove(&mut self, handle: MaterialHandle) -> Result<(), GraphError> {
        self.dirty.remove(&handle);
        self.revisions.remove(&handle);
        self.entries
            .remove(&handle)
            .map(|_| ())
            .ok_or_else(invalid_handle)
    }
    pub fn update_unlit(
        &mut self,
        handle: MaterialHandle,
        params: UnlitParams,
    ) -> Result<(), GraphError> {
        let slot = self.entries.get_mut(&handle).ok_or_else(invalid_handle)?;
        if !matches!(slot.as_ref(), MaterialInstance::Unlit(_)) {
            return Err(GraphError::invalid_input("expected Unlit material"));
        }
        check_color(params.color)?;
        *slot = Arc::new(MaterialInstance::Unlit(params));
        self.bump_revision(handle);
        Ok(())
    }
    pub fn update_custom(
        &mut self,
        handle: MaterialHandle,
        values: &[(&str, Value)],
    ) -> Result<(), GraphError> {
        let slot = self.entries.get_mut(&handle).ok_or_else(invalid_handle)?;
        let MaterialInstance::Custom(old) = slot.as_ref() else {
            return Err(GraphError::invalid_input("expected custom material"));
        };
        let mut next = old.clone();
        next.apply(values)?;
        *slot = Arc::new(MaterialInstance::Custom(next));
        self.bump_revision(handle);
        Ok(())
    }
}
fn check_color(color: [f32; 4]) -> Result<(), GraphError> {
    if color.iter().all(|x| x.is_finite()) {
        Ok(())
    } else {
        Err(GraphError::invalid_input("non-finite material color"))
    }
}
fn invalid_handle() -> GraphError {
    GraphError::invalid_input("material handle was removed or belongs to another registry")
}

#[cfg(test)]
mod leaf_tests {
    use super::{LeafFill, LeafMode};

    #[test]
    fn compact_leaf_programs_only_accept_the_atlases_they_decode() {
        let light = [0.02, 0.07, 0.04];
        for mode in [LeafMode::Cluster, LeafMode::Blade] {
            assert_eq!(mode.fill(light), Some(LeafFill::Meadow(light)));
        }
        for mode in [LeafMode::BranchCard, LeafMode::CrownView] {
            assert_eq!(mode.fill(light), Some(LeafFill::Crown(light)));
        }
        for mode in 1..=5 {
            assert_eq!(LeafMode::blade(mode).unwrap().fill(light), None);
        }
        assert_eq!(LeafMode::NeedleCard.fill(light), None);
        assert!(LeafMode::blade(6).is_err());
    }

    #[test]
    fn encoded_leaf_modes_match_shader_flags() {
        let source = include_str!("../shaders/material/material_sampling.hlsli");
        for (mode, symbol) in [
            (LeafMode::Cluster, "LEAF_CLUSTER"),
            (LeafMode::blade(0).unwrap(), "LEAF_BLADE"),
            (LeafMode::blade(1).unwrap(), "LEAF_BASE_COLOR"),
            (LeafMode::blade(2).unwrap(), "LEAF_NORMAL"),
            (LeafMode::blade(3).unwrap(), "LEAF_ROUGHNESS"),
            (LeafMode::blade(4).unwrap(), "LEAF_TRANSMISSION"),
            (LeafMode::blade(5).unwrap(), "LEAF_OCCLUSION"),
            (LeafMode::NeedleCard, "NEEDLE_CARD"),
            (LeafMode::BranchCard, "BRANCH_CARD"),
            (LeafMode::CrownView, "CROWN_VIEW"),
        ] {
            let bytes = mode.arguments([1.; 4], [0.; 3], 0., 0.5);
            let encoded = u32::from_le_bytes(bytes[60..64].try_into().unwrap());
            assert!(
                source.contains(&format!("static const uint {symbol} = {encoded}u;")),
                "{symbol}"
            );
        }
    }
}
