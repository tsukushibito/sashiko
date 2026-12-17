//! Typed uploads for the standard PBR material ABI.

use sashiko_renderer_core::{
    graph::{
        Binding, BindingResource, BufferDesc, BufferHandle, Graph, GraphError, ImportBuffer,
        PassHandle, RasterBindings, ResourceKey,
    },
    program::{BindingType, MAX_RASTER_BINDINGS, ManagedRasterProgram},
    runtime::{ExecutionError, FrameSubmission, Runtime},
};

use super::{AlphaMode, MaterialMode};

/// Byte size of the standard material uniform shared with PBR shaders.
pub const MATERIAL_BYTES: usize = 64;

const SIZE: u64 = MATERIAL_BYTES as u64;

/// Tangent-space normal channels delivered by the sampled view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum NormalEncoding {
    #[default]
    Xyz = 0,
    /// glTF tangent-space XY; reconstruct the positive Z component.
    Xy = 1,
    /// Authored DirectX XY; invert Y and reconstruct positive Z.
    XyDirectX = 2,
}

/// Direct diffuse lobe. Indirect diffuse uses preintegrated irradiance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum DiffuseModel {
    #[default]
    Lambert,
    Burley2012,
    Chan2018,
    Eon,
}

/// Material constants encoded at asset creation or update. Pass them to
/// [`super::MaterialUniform::upload`] before using the material in a recipe.
/// The default is a white dielectric with unit normal and AO strengths.
#[derive(Clone, Copy, Debug)]
pub struct MaterialFactors {
    pub base_color: [f32; 4],
    /// Linear Rec.709 emission for a white emissive texel, with luminance Y in cd/m².
    pub emissive_nits: [f32; 3],
    pub normal_scale: f32,
    pub metallic: f32,
    pub roughness: f32,
    pub diffuse_model: DiffuseModel,
    /// None follows the per-pixel, texture-modulated specular roughness.
    pub diffuse_roughness: Option<f32>,
    pub occlusion_strength: f32,
    pub alpha_cutoff: f32,
    pub alpha_mode: AlphaMode,
    pub double_sided: bool,
    /// Masked, two-sided sprays with outward canopy normals. The linear normal
    /// texture contains tangent XY, occlusion and sun transmission (RGBA).
    /// Leaves use scalar roughness and albedo-tinted studio fill, no ORM/emission maps.
    pub leaf_cluster: bool,
    pub normal_encoding: NormalEncoding,
}

impl Default for MaterialFactors {
    fn default() -> Self {
        Self {
            base_color: [1.0; 4],
            emissive_nits: [0.0; 3],
            normal_scale: 1.0,
            metallic: 0.0,
            roughness: 1.0,
            diffuse_model: DiffuseModel::Lambert,
            diffuse_roughness: None,
            occlusion_strength: 1.0,
            alpha_cutoff: 0.5,
            alpha_mode: AlphaMode::Opaque,
            double_sided: false,
            leaf_cluster: false,
            normal_encoding: NormalEncoding::Xyz,
        }
    }
}

impl MaterialFactors {
    pub(crate) fn mode(self) -> MaterialMode {
        if self.leaf_cluster {
            MaterialMode::LeafCluster
        } else {
            MaterialMode::Standard(self.alpha_mode)
        }
    }

    /// Set the emitted luminance of a white emissive texel (linear Rec.709 tint).
    pub fn with_emission_nits(mut self, tint: [f32; 3], nits: f32) -> Result<Self, GraphError> {
        self.emissive_nits = crate::color::photometric_rgb(tint, nits)?;
        Ok(self)
    }

    /// Decode a cooked standard material at an asset import or change boundary.
    pub fn decode(bytes: &[u8; MATERIAL_BYTES]) -> Result<Self, GraphError> {
        let block = bytes.as_chunks::<4>().0;
        let alpha_mode = match u32::from_le_bytes(block[12]) {
            0 => AlphaMode::Opaque,
            1 => AlphaMode::Mask,
            2 => AlphaMode::Blend,
            _ => return Err(GraphError::invalid_input("invalid PBR material alpha mode")),
        };
        let floats = |index: usize| f32::from_le_bytes(block[index]);
        let diffuse = u32::from_le_bytes(block[15]);
        let factors = MaterialFactors {
            base_color: std::array::from_fn(floats),
            emissive_nits: std::array::from_fn(|index| floats(4 + index)),
            normal_scale: floats(7),
            metallic: floats(8),
            roughness: floats(9),
            diffuse_model: match diffuse & 3 {
                0 => DiffuseModel::Lambert,
                1 => DiffuseModel::Burley2012,
                2 => DiffuseModel::Chan2018,
                _ => DiffuseModel::Eon,
            },
            diffuse_roughness: (diffuse & 4 != 0).then(|| (diffuse >> 8) as f32 / 65535.),
            occlusion_strength: floats(10),
            alpha_cutoff: floats(11),
            alpha_mode,
            normal_encoding: match u32::from_le_bytes(block[14]) {
                0 => NormalEncoding::Xyz,
                1 => NormalEncoding::Xy,
                2 => NormalEncoding::XyDirectX,
                _ => return Err(GraphError::invalid_input("invalid normal encoding")),
            },
            double_sided: u32::from_le_bytes(block[13]) != 0,
            leaf_cluster: diffuse & 8 != 0,
        };
        if factors.encode()? != *bytes {
            return Err(GraphError::invalid_input(
                "invalid PBR material flags or padding",
            ));
        }
        Ok(factors)
    }

    /// Encode the standard shader ABI for a custom Graph or cooked asset.
    pub fn encode(self) -> Result<[u8; MATERIAL_BYTES], GraphError> {
        if self
            .base_color
            .into_iter()
            .chain([self.metallic, self.roughness, self.occlusion_strength])
            .chain(self.diffuse_roughness)
            .any(|value| !(0.0..=1.0).contains(&value))
            || self
                .emissive_nits
                .into_iter()
                .any(|value| !value.is_finite() || value < 0.0)
            || !self.normal_scale.is_finite()
            || !self.alpha_cutoff.is_finite()
            || self.alpha_cutoff < 0.0
        {
            return Err(GraphError::invalid_input("invalid PBR material factors"));
        }
        if self.leaf_cluster
            && (!self.double_sided
                || self.alpha_mode != AlphaMode::Mask
                || self.normal_encoding != NormalEncoding::Xy
                || self.metallic != 0.)
        {
            return Err(GraphError::invalid_input(
                "leaf clusters require two-sided, masked dielectric and packed XY detail",
            ));
        }
        let floats = self
            .base_color
            .into_iter()
            .chain(self.emissive_nits)
            .chain([
                self.normal_scale,
                self.metallic,
                self.roughness,
                self.occlusion_strength,
                self.alpha_cutoff,
            ]);
        let mode: u32 = match self.alpha_mode {
            AlphaMode::Opaque => 0,
            AlphaMode::Mask => 1,
            AlphaMode::Blend => 2,
        };
        let mut bytes = [0; MATERIAL_BYTES];
        let words = floats.map(f32::to_le_bytes).chain(
            [
                mode,
                u32::from(self.double_sided),
                self.normal_encoding as u32,
                self.diffuse_model as u32
                    | (u32::from(self.leaf_cluster) << 3)
                    | self
                        .diffuse_roughness
                        .map_or(0, |r| 4 | (((r * 65535.).round() as u32) << 8)),
            ]
            .map(u32::to_le_bytes),
        );
        for (out, value) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *out = value;
        }
        Ok(bytes)
    }
}

/// PBR material constants uploaded into the current Graph. The buffer and its
/// alpha classification originate from the same checked CPU input.
#[derive(Clone, Copy, Debug)]
pub struct MaterialUniform {
    buffer: BufferHandle,
    bytes: u64,
    graph: u64,
    mode: MaterialMode,
}

impl MaterialUniform {
    /// Graph-local buffer containing the encoded PBR factors.
    pub const fn buffer(self) -> BufferHandle {
        self.buffer
    }

    /// Buffer class used for material uploads and resident registrations.
    pub const DESC: BufferDesc = BufferDesc { size: SIZE };

    /// Upload factors into a new buffer dedicated to this material.
    /// Reserve one Graph resource, pass and access, `DESC.size` upload bytes,
    /// and room for two copies of the name.
    pub fn upload(
        graph: &mut Graph,
        name: &str,
        factors: MaterialFactors,
    ) -> Result<Self, GraphError> {
        Self::append(graph, name, &factors.encode()?, factors.mode())
    }

    /// Import a cooked standard material block without changing its bytes.
    /// Check the same field constraints as a typed upload before declaring work.
    pub fn upload_encoded(
        graph: &mut Graph,
        name: &str,
        bytes: &[u8; MATERIAL_BYTES],
    ) -> Result<Self, GraphError> {
        let factors = MaterialFactors::decode(bytes)?;
        Self::append(graph, name, bytes, factors.mode())
    }

    pub(crate) fn append(
        graph: &mut Graph,
        name: &str,
        bytes: &[u8; MATERIAL_BYTES],
        mode: MaterialMode,
    ) -> Result<Self, GraphError> {
        Self::append_arguments(graph, name, bytes, mode)
    }

    pub(super) fn append_arguments(
        graph: &mut Graph,
        name: &str,
        bytes: &[u8],
        mode: MaterialMode,
    ) -> Result<Self, GraphError> {
        let size = bytes.len() as u64;
        let buffer = graph.buffer(name, BufferDesc { size })?;
        graph.upload_buffer(name, buffer, 0, bytes)?;
        Ok(Self {
            buffer,
            bytes: size,
            graph: graph.graph_id(),
            mode,
        })
    }

    pub(crate) fn import_snapshot(
        graph: &mut Graph,
        name: &str,
        snapshot: &ImportBuffer,
        mode: MaterialMode,
    ) -> Result<Self, GraphError> {
        Ok(Self {
            buffer: graph.import_buffer(name, snapshot)?,
            bytes: snapshot.desc().size,
            graph: graph.graph_id(),
            mode,
        })
    }
    pub const fn alpha_mode(self) -> AlphaMode {
        self.mode.alpha()
    }

    /// Keep the uploaded data available to later Graphs.
    pub fn export(self, graph: &mut Graph) -> Result<(), GraphError> {
        self.check_graph(graph)?;
        graph.export_buffer(self.buffer)
    }

    /// Acquire the export from the matching accepted submission.
    pub fn accept(
        self,
        submission: &FrameSubmission,
    ) -> Result<ResidentMaterialUniform, ExecutionError> {
        let snapshot = submission.export_buffer(self.buffer)?;
        Ok(ResidentMaterialUniform {
            key: snapshot.key(),
            snapshot: Some(snapshot),
            mode: self.mode,
        })
    }

    /// Request a CPU copy while keeping the Graph buffer private.
    pub fn readback(self, graph: &mut Graph, name: &str) -> Result<PassHandle, GraphError> {
        self.check_graph(graph)?;
        graph.readback_buffer(name, self.buffer, 0, self.bytes)
    }

    /// Construct read-only Raster bindings with this uniform at group 0, slot
    /// 1. Supply the Program's remaining operands in `other`.
    pub fn raster_bindings(
        self,
        graph: &mut Graph,
        program: &ManagedRasterProgram,
        other: &[Binding],
    ) -> Result<RasterBindings, GraphError> {
        let uniform = self.binding(graph)?;
        let factors = program
            .bindings()
            .iter()
            .zip(program.binding_bytes())
            .find(|(layout, _)| (layout.group, layout.binding) == (0, 1));
        if !factors.is_some_and(|(layout, &bytes)| {
            layout.kind == BindingType::Uniform
                && layout.min_size == self.bytes
                && bytes == self.bytes
        }) || other.len() >= MAX_RASTER_BINDINGS
        {
            return Err(GraphError::invalid_input(
                "PBR material argument range differs from group 0, slot 1",
            ));
        }
        let mut bindings = [uniform; MAX_RASTER_BINDINGS];
        let count = 1 + other.len();
        bindings[1..count].copy_from_slice(other);
        graph.raster_bindings(program, &bindings[..count])
    }

    pub(crate) fn binding(self, graph: &Graph) -> Result<Binding, GraphError> {
        self.check_graph(graph)?;
        Ok(Binding {
            group: 0,
            binding: 1,
            resource: BindingResource::Buffer {
                buffer: self.buffer,
                offset: 0,
                size: self.bytes,
            },
        })
    }

    fn check_graph(self, graph: &Graph) -> Result<(), GraphError> {
        if self.graph == graph.graph_id() {
            Ok(())
        } else {
            Err(GraphError::invalid_input(
                "PBR material uniform belongs to another Graph",
            ))
        }
    }
}

/// Accepted immutable material data. Replace it by uploading and accepting a
/// new material, then release the old registration.
#[derive(Debug)]
#[must_use = "release the registration when the material is no longer needed"]
pub struct ResidentMaterialUniform {
    key: ResourceKey,
    snapshot: Option<ImportBuffer>,
    pub(crate) mode: MaterialMode,
}

impl ResidentMaterialUniform {
    pub const fn alpha_mode(&self) -> AlphaMode {
        self.mode.alpha()
    }

    /// Import the scheduled contents of this material without waiting for GPU
    /// completion. The Runtime retains them through every accepted consumer.
    pub fn import(&self, graph: &mut Graph, name: &str) -> Result<MaterialUniform, GraphError> {
        MaterialUniform::import_snapshot(graph, name, self.snapshot()?, self.mode)
    }
    pub(crate) fn snapshot(&self) -> Result<&ImportBuffer, GraphError> {
        self.snapshot
            .as_ref()
            .ok_or_else(|| GraphError::invalid_input("PBR material snapshot is not available"))
    }

    /// Unregister the material. Previously accepted work keeps its leases.
    /// On failure, the registration remains available for a retry.
    pub fn release(&mut self, runtime: &mut Runtime) -> Result<(), ExecutionError> {
        runtime.delete(self.key)?;
        self.snapshot = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diffuse_policy_roundtrips_and_rejects_reserved_bits() {
        for model in [
            DiffuseModel::Lambert,
            DiffuseModel::Burley2012,
            DiffuseModel::Chan2018,
            DiffuseModel::Eon,
        ] {
            for roughness in [None, Some(0.), Some(0.314), Some(1.)] {
                let material = MaterialFactors {
                    diffuse_model: model,
                    diffuse_roughness: roughness,
                    ..Default::default()
                };
                let mut bytes = material.encode().unwrap();
                let decoded = MaterialFactors::decode(&bytes).unwrap();
                assert_eq!(decoded.diffuse_model, model);
                assert_eq!(roughness.is_some(), decoded.diffuse_roughness.is_some());
                assert!(
                    (roughness.unwrap_or(0.) - decoded.diffuse_roughness.unwrap_or(0.)).abs()
                        <= 0.5 / 65535.
                );
                bytes[63] |= 1;
                assert!(MaterialFactors::decode(&bytes).is_err());
            }
        }
        assert!(
            MaterialFactors {
                diffuse_roughness: Some(1.1),
                ..Default::default()
            }
            .encode()
            .is_err()
        );
    }

    #[test]
    fn leaf_transfer_is_opt_in_and_cannot_override_a_regular_two_sided_surface() {
        let factors = MaterialFactors {
            double_sided: true,
            alpha_mode: AlphaMode::Mask,
            normal_encoding: NormalEncoding::Xy,
            ..Default::default()
        };
        let mut bytes = factors.encode().unwrap();
        assert!(!MaterialFactors::decode(&bytes).unwrap().leaf_cluster);
        let leaf = MaterialFactors {
            leaf_cluster: true,
            ..factors
        };
        bytes[60] |= 8;
        assert_eq!(leaf.encode().unwrap(), bytes);
        assert!(MaterialFactors::decode(&bytes).unwrap().leaf_cluster);
        for invalid in [
            MaterialFactors {
                double_sided: false,
                ..leaf
            },
            MaterialFactors {
                alpha_mode: AlphaMode::Blend,
                ..leaf
            },
            MaterialFactors {
                normal_encoding: NormalEncoding::Xyz,
                ..leaf
            },
            MaterialFactors {
                metallic: 1.,
                ..leaf
            },
        ] {
            assert!(invalid.encode().is_err());
        }
        bytes[60] |= 16;
        assert!(MaterialFactors::decode(&bytes).is_err());
    }

    #[test]
    fn material_packing_matches_float_and_flag_slots() {
        let values = MaterialFactors {
            base_color: [0.1, 0.2, 0.3, 0.4],
            emissive_nits: [1.0, 2.0, 3.0],
            normal_scale: -1.0,
            metallic: 0.5,
            roughness: 0.6,
            occlusion_strength: 0.9,
            alpha_cutoff: 2.0,
            alpha_mode: AlphaMode::Mask,
            double_sided: true,
            normal_encoding: NormalEncoding::XyDirectX,
            ..Default::default()
        };
        let bytes = values.encode().unwrap();
        assert_eq!(
            MaterialFactors::decode(&bytes).unwrap().normal_encoding,
            NormalEncoding::XyDirectX
        );
        let words = bytes.as_chunks::<4>().0;
        assert_eq!(
            words[..12],
            [
                0.1f32, 0.2, 0.3, 0.4, 1.0, 2.0, 3.0, -1.0, 0.5, 0.6, 0.9, 2.0
            ]
            .map(f32::to_le_bytes)
        );
        assert_eq!(words[12..], [1u32, 1, 2, 0].map(u32::to_le_bytes));
        assert!(
            MaterialFactors {
                roughness: f32::NAN,
                ..values
            }
            .encode()
            .is_err()
        );
    }
}
