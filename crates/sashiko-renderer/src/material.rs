//! Persistent surface materials shared by mesh draws. Create and edit them
//! outside graph construction. Cloning a snapshot retains that exact revision.
mod bindings;
mod character;
mod compiled;
mod definition;
mod lod;
mod residency;
mod standard;
mod streaming;
pub use standard::StandardProjection;
mod terrain;
mod uniform;
mod variant;
pub use bindings::{GraphMaterial, MaterialSamplers, MaterialTextures};
pub use character::{CharacterControls, EyeParams, SkinParams};
pub(crate) use compiled::RasterMaterialKey;
pub use compiled::graph_sampler;
pub use compiled::{ArgumentLayout, MAX_MATERIAL_MAPS, MaterialProjection};
pub use definition::{CustomMaterial, MaterialDefinition, Parameter, Value};
pub(crate) use residency::{MaterialCheckpoint, MaterialReservations};
pub use sashiko_material as graph;
use sashiko_renderer_core::graph::{Graph, GraphError, ImageView, ImportImage};
use sashiko_renderer_core::program::SamplerDescriptor;
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
pub use streaming::StreamingImage;
pub use terrain::TerrainParams;
pub use uniform::{
    DiffuseModel, MATERIAL_BYTES, MaterialFactors, MaterialUniform, NormalEncoding,
    ResidentMaterialUniform,
};
pub use variant::{MaterialPass, MaterialVariant};

pub use sashiko_material::AlphaMode;

/// Retain the texture contract through uniform uploads and resident snapshots.
/// This is CPU metadata only. Character and terrain use their own flag words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MaterialMode {
    Standard(AlphaMode),
    LeafCluster,
}

impl MaterialMode {
    pub(crate) const fn alpha(self) -> AlphaMode {
        match self {
            Self::Standard(alpha) => alpha,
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
    Atlas(StreamingImage, u8),
}

impl MaterialTexture {
    fn is_leaf_detail(&self) -> bool {
        use sashiko_renderer_core::ImageFormat::*;
        matches!(
            self.snapshot().desc().format,
            Rgba8Unorm | Rgba16Float | Rgba32Float | Bc3RgbaUnorm | Bc7RgbaUnorm
        )
    }

    fn snapshot(&self) -> ImportImage {
        match &self.image {
            TextureImage::Fixed(image) => image.clone(),
            TextureImage::Atlas(atlas, _) => atlas.snapshot(),
        }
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
        let image = self.snapshot();
        definition::check_texture(&image)?;
        if !image.contains_mips(self.mips.clone()) {
            return Err(GraphError::invalid_input(
                "material requires an initialized mip range",
            ));
        }
        Ok(())
    }

    /// The same authored map must work on both standard and generated paths.
    fn check_binding(&self, binding: &sashiko_material::MapBinding) -> Result<(), GraphError> {
        use sashiko_material::SampleKind;
        use sashiko_renderer_core::ImageFormat::*;
        let format = self.snapshot().desc().format;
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
    fn check_replacement(&self, new: &Self) -> Result<(), GraphError> {
        let (TextureImage::Fixed(a), TextureImage::Fixed(b)) = (&self.image, &new.image) else {
            return Err(GraphError::invalid_input("expected ordinary mip chains"));
        };
        if a.desc().format != b.desc().format {
            return Err(GraphError::invalid_input("mip chain format changed"));
        }
        new.validate()
    }

    fn view(&self, graph: &mut Graph) -> Result<ImageView, GraphError> {
        let image = graph.import_image("material texture", &self.snapshot())?;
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

#[derive(Clone, Debug, Default)]
pub struct PbrParams {
    pub factors: MaterialFactors,
    pub textures: MaterialTextures<Option<MaterialTexture>>,
    pub samplers: MaterialSamplers,
}

impl PbrParams {
    /// Alpha-tested leaf clusters. UVs and tangents must match both atlases.
    /// Detail is linear RGBA (normal X/Y, occlusion, transmission).
    pub fn leaf_cluster(base: MaterialTexture, detail: MaterialTexture, cutoff: f32) -> Self {
        let mut params = Self {
            factors: MaterialFactors {
                alpha_mode: AlphaMode::Mask,
                double_sided: true,
                leaf_cluster: true,
                normal_encoding: NormalEncoding::Xy,
                roughness: 0.84,
                alpha_cutoff: cutoff,
                ..Default::default()
            },
            ..Default::default()
        };
        params.textures.base_color = Some(base);
        params.textures.normal = Some(detail);
        params
    }

    /// Start with the standard dielectric and override its linear base color.
    pub fn color(base_color: [f32; 4]) -> Self {
        Self {
            factors: MaterialFactors {
                base_color,
                ..Default::default()
            },
            ..Default::default()
        }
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

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct MaterialHandle(std::num::NonZeroU64);

impl MaterialHandle {
    // Registry entries and shared coverage identities must never collide.
    fn fresh() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .expect("material handle space exhausted");
        Self(std::num::NonZeroU64::new(id).expect("nonzero material identity"))
    }
}

#[derive(Clone, Debug)]
pub struct PbrMaterial {
    pub(crate) character: bool,
    source: PbrSource,
    textures: MaterialTextures<Option<MaterialTexture>>,
    samplers: MaterialSamplers,
    mode: MaterialMode,
}
#[derive(Clone, Debug)]
enum PbrSource {
    PendingStandard,
    PendingGraph {
        template: graph::MaterialTemplate,
        resident_bytes: Option<usize>,
    },
    Inline([u8; MATERIAL_BYTES]),
    Compiled(Box<compiled::Compiled>),
    Imported(ResidentArguments),
}

#[derive(Clone, Debug)]
struct ResidentArguments {
    buffer: Arc<sashiko_renderer_core::graph::ImportBuffer>,
    uploaded_by: Option<sashiko_renderer_core::runtime::FrameId>,
}

impl PbrMaterial {
    /// A mutable graph instance is encoded directly into the frame. Only
    /// immutable blocks participate in the asset upload transaction.
    fn upload_bytes(&self) -> Option<&[u8]> {
        match &self.source {
            PbrSource::Inline(bytes) => Some(bytes),
            PbrSource::Compiled(c) => c.upload_bytes(),
            _ => None,
        }
    }

    pub(crate) fn upload_size(&self) -> Option<usize> {
        self.upload_bytes().map(<[u8]>::len)
    }

    fn resident_arguments(&self) -> Option<&ResidentArguments> {
        match &self.source {
            PbrSource::Imported(resident) => Some(resident),
            PbrSource::Compiled(c) => match &c.arguments {
                compiled::Arguments::Resident(resident) => Some(resident),
                compiled::Arguments::Inline(_) => None,
            },
            _ => None,
        }
    }

    pub(crate) fn uploaded_by(&self) -> Option<sashiko_renderer_core::runtime::FrameId> {
        self.resident_arguments()?.uploaded_by
    }
    pub(crate) fn coverage_image(&self) -> Option<ImportImage> {
        if let PbrSource::Compiled(c) = &self.source {
            return (self.mode.alpha() == AlphaMode::Mask
                && c.instance.template().coverage().maps != 0)
                .then(|| c.maps[0].0.snapshot());
        }
        self.textures
            .base_color
            .as_ref()
            .filter(|_| self.mode.alpha() == AlphaMode::Mask)
            .map(MaterialTexture::snapshot)
    }

    fn new(mut params: PbrParams) -> Result<Self, GraphError> {
        // A BC5 atlas carries just XY. Match the glTF cooker's default
        // reconstruction while preserving explicit DirectX orientation.
        if params.factors.normal_encoding == NormalEncoding::Xyz
            && params
                .textures
                .normal
                .as_ref()
                .is_some_and(MaterialTexture::is_virtual_bc5)
        {
            params.factors.normal_encoding = NormalEncoding::Xy;
        }
        let mut encoded = params.factors.encode()?;
        // The upper nibble of flags.w's low byte records absent standard
        // maps. A zero nibble (also used by user-provided uniforms) samples
        // every binding. These flags are independent of virtual texture tags.
        let maps = &params.textures;
        encoded[60] |= (u8::from(maps.base_color.is_none()) << 4)
            | (u8::from(maps.normal.is_none()) << 5)
            | (u8::from(maps.orm.is_none()) << 6)
            | (u8::from(maps.emissive.is_none()) << 7);
        Self::from_source(
            PbrSource::Inline(encoded),
            params.factors.mode(),
            params.textures,
            params.samplers,
        )
    }
    fn from_source(
        mut source: PbrSource,
        mode: MaterialMode,
        textures: MaterialTextures<Option<MaterialTexture>>,
        samplers: MaterialSamplers,
    ) -> Result<Self, GraphError> {
        if mode == MaterialMode::LeafCluster
            && (textures.base_color.is_none()
                || textures.normal.as_ref().is_none_or(|t| !t.is_leaf_detail())
                || textures.orm.is_some()
                || textures.emissive.is_some())
        {
            return Err(GraphError::invalid_input(
                "leaf clusters require only color and linear RGBA detail atlases",
            ));
        }
        for (slot, texture) in [
            &textures.base_color,
            &textures.normal,
            &textures.orm,
            &textures.emissive,
        ]
        .into_iter()
        .enumerate()
        {
            let Some(texture) = texture else { continue };
            texture.validate()?;
            if let TextureImage::Atlas(_, tag) = &texture.image {
                let PbrSource::Inline(bytes) = &mut source else {
                    return Err(GraphError::invalid_input(
                        "virtual images require PbrParams",
                    ));
                };
                // Low byte retains the normal encoding. The other bits hold
                // four independent atlas formats and wrap modes.
                let mut flags = u32::from_le_bytes(bytes[56..60].try_into().unwrap());
                flags |= u32::from(*tag) << (8 + 5 * slot);
                bytes[56..60].copy_from_slice(&flags.to_le_bytes());
            }
        }
        Ok(Self {
            character: false,
            source,
            mode,
            textures,
            samplers,
        })
    }
    /// Keep a snapshot of an accepted resident uniform and its four texture maps.
    /// The asset owner retains their runtime registrations while building future frames.
    /// For leaf clusters the normal binding carries detail, and ORM and emission are unused.
    pub fn resident(
        uniform: &ResidentMaterialUniform,
        textures: MaterialTextures<impl Into<MaterialTexture>>,
        samplers: MaterialSamplers,
    ) -> Result<Self, GraphError> {
        Self::from_source(
            PbrSource::Imported(ResidentArguments {
                buffer: Arc::new(uniform.snapshot()?.clone()),
                uploaded_by: None,
            }),
            uniform.mode,
            MaterialTextures {
                base_color: Some(textures.base_color.into()),
                normal: Some(textures.normal.into()),
                orm: (uniform.mode != MaterialMode::LeafCluster).then(|| textures.orm.into()),
                emissive: (uniform.mode != MaterialMode::LeafCluster)
                    .then(|| textures.emissive.into()),
            },
            samplers,
        )
    }
    /// Import this revision in a graph. Omitted maps have neutral values.
    /// Supply DefaultViews::material_textures for their unused descriptors.
    /// For graph-local images use MaterialUniform::upload and GraphMaterial::sampled.
    /// When using a prepared PBR recipe, use `PbrShaderAssets::resolve_material`
    /// to share its transient argument buffer class across graph layouts.
    pub fn resolve(
        &self,
        graph: &mut Graph,
        name: &str,
        defaults: Option<MaterialTextures>,
    ) -> Result<GraphMaterial, GraphError> {
        self.resolve_for_draw(graph, name, defaults, 0)
    }

    pub(crate) fn resolve_for_draw(
        &self,
        graph: &mut Graph,
        name: &str,
        defaults: Option<MaterialTextures>,
        argument_capacity: usize,
    ) -> Result<GraphMaterial, GraphError> {
        let uniform = match &self.source {
            PbrSource::PendingStandard | PbrSource::PendingGraph { .. } => {
                return Err(GraphError::invalid_input(
                    "material images have not been uploaded",
                ));
            }
            PbrSource::Compiled(c) => return c.resolve(graph, name, self.mode, argument_capacity),
            PbrSource::Inline(bytes) => MaterialUniform::append(graph, name, bytes, self.mode)?,
            PbrSource::Imported(args) => {
                MaterialUniform::import_snapshot(graph, name, &args.buffer, self.mode)?
            }
        };
        let mut import =
            |image: &Option<MaterialTexture>| image.as_ref().map(|map| map.view(graph)).transpose();
        let textures = MaterialTextures {
            base_color: import(&self.textures.base_color)?,
            normal: import(&self.textures.normal)?,
            orm: import(&self.textures.orm)?,
            emissive: import(&self.textures.emissive)?,
        }
        .resolve(defaults)
        .ok_or_else(|| GraphError::invalid_input("missing material texture defaults"))?;
        Ok(GraphMaterial::sampled(uniform, textures, self.samplers))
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
#[cfg_attr(
    target_arch = "wasm32",
    expect(
        clippy::large_enum_variant,
        reason = "keep prepared material registry slots inline on 32-bit Wasm"
    )
)]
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
                let maps = material.samplers;
                for sampler in [maps.base_color, maps.normal, maps.orm, maps.emissive] {
                    visit(sampler);
                }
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

/// Handles are unique across registries, including after removal.
#[derive(Default)]
pub struct Materials {
    revisions: HashMap<MaterialHandle, MaterialRevision>,
    entries: HashMap<MaterialHandle, Arc<MaterialInstance>>,
    dirty: std::collections::BTreeSet<MaterialHandle>,
    owned_uniforms: Vec<(
        std::sync::Weak<sashiko_renderer_core::graph::ImportBuffer>,
        ResidentMaterialUniform,
    )>,
}
impl Materials {
    fn insert(&mut self, instance: Arc<MaterialInstance>) -> MaterialHandle {
        let handle = MaterialHandle::fresh();
        if matches!(instance.as_ref(), MaterialInstance::Pbr(p) if p.upload_size().is_some()) {
            self.dirty.insert(handle);
        }
        self.entries.insert(handle, instance);
        self.revisions.insert(
            handle,
            MaterialRevision {
                id: 1,
                lod_caster: None,
            },
        );
        handle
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
        rev.id = rev.id.checked_add(1).expect("material revisions exhausted");
        rev.lod_caster = None;
    }
    pub fn create_pbr(&mut self, params: PbrParams) -> Result<MaterialHandle, GraphError> {
        Ok(self.insert(Arc::new(MaterialInstance::Pbr(PbrMaterial::new(params)?))))
    }
    /// Rebind conventional mip chains without invalidating a prepared uniform.
    /// A live snapshot pins this revision. Retry after its last consumer or
    /// create a separate material at an asset change boundary.
    pub fn rebind_mips(
        &mut self,
        handle: MaterialHandle,
        replacements: MaterialTextures<Option<MaterialTexture>>,
    ) -> Result<(), GraphError> {
        let entry = self.entries.get_mut(&handle).ok_or_else(invalid_handle)?;
        let MaterialInstance::Pbr(material) = Arc::get_mut(entry)
            .ok_or_else(|| GraphError::invalid_input("material revision is still shared"))?
        else {
            return Err(GraphError::invalid_input("expected PBR material"));
        };
        let maps = &mut material.textures;
        let updates = [
            (&mut maps.base_color, replacements.base_color),
            (&mut maps.normal, replacements.normal),
            (&mut maps.orm, replacements.orm),
            (&mut maps.emissive, replacements.emissive),
        ];
        for (old, new) in &updates {
            let Some(new) = new else { continue };
            let Some(old) = old.as_ref() else {
                return Err(GraphError::invalid_input("missing mip chain"));
            };
            old.check_replacement(new)?;
        }
        for (old, new) in updates {
            if new.is_some() {
                *old = new;
            }
        }
        self.bump_revision(handle);
        Ok(())
    }

    pub fn create_resident_pbr(&mut self, pbr: PbrMaterial) -> MaterialHandle {
        self.insert(Arc::new(MaterialInstance::Pbr(pbr)))
    }
    pub fn update_resident_pbr(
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
    pub fn update_pbr(
        &mut self,
        handle: MaterialHandle,
        params: PbrParams,
    ) -> Result<(), GraphError> {
        self.update_resident_pbr(handle, PbrMaterial::new(params)?)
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
