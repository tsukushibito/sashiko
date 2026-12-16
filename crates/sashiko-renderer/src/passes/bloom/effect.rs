//! Shared Graph declarations for the standard HDR Bloom effect.

use sashiko_renderer_core::graph::{
    Binding, BindingResource, Graph, GraphError, ImageDesc, ImageHandle,
};
use sashiko_renderer_core::program::ManagedProgram;

use super::programs::Kernel;

/// Choose the quarter-resolution Bloom blur kernel, or bypass Bloom.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(
    feature = "shader-planning",
    derive(serde::Deserialize),
    serde(rename_all = "lowercase")
)]
pub enum Bloom {
    #[default]
    Off,
    Tent,
    Box,
}

pub(super) const FILTER_PASSES: [&str; 3] = [
    "Bloom extract and downsample half",
    "Bloom downsample quarter",
    "Bloom blur",
];
pub(super) const COMBINE_PASS: &str = "Bloom combine";
pub(super) const RESULT_IMAGE: &str = "Bloom HDR";

/// Immutable compute programs shared by Bloom preparation and frame recording.
#[derive(Clone, Debug, Default)]
pub struct BloomPrograms {
    kernels: Option<[ManagedProgram; 4]>,
}

impl BloomPrograms {
    /// Import only the kernels needed for this blur mode. Disabled Bloom performs no reads.
    pub fn import<E: From<sashiko_renderer_core::program::ShaderImportError>>(
        mode: Bloom,
        format: crate::shader_assets::ShaderFormat,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, E>,
    ) -> Result<Self, E> {
        let Some([extract, downsample, blur, combine]) = mode.kernels() else {
            return Ok(Self::default());
        };
        let mut load = |kernel: Kernel| -> Result<_, E> {
            let bytes = read(kernel.module())?;
            kernel.import(format, &bytes).map_err(E::from)
        };
        Ok(Self {
            kernels: Some([
                load(extract)?,
                load(downsample)?,
                load(blur)?,
                load(combine)?,
            ]),
        })
    }

    pub fn programs(&self) -> &[ManagedProgram] {
        self.kernels
            .as_ref()
            .map_or(&[], |programs| programs.as_slice())
    }
}

impl Bloom {
    /// A short identifier suitable for display and settings.
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Tent => "tent",
            Self::Box => "box",
        }
    }

    /// Extra scratch images per execution, in declaration order. Equal descriptions
    /// can occur at small sizes and still consume separate slots.
    pub fn images(self, input: ImageDesc) -> Option<[ImageDesc; 4]> {
        (self != Self::Off).then(|| scratch_images(input))
    }

    fn kernels(self) -> Option<[Kernel; 4]> {
        let blur = match self {
            Self::Off => return None,
            Self::Tent => Kernel::Tent,
            Self::Box => Kernel::Box,
        };
        Some([Kernel::Extract, Kernel::Downsample, blur, Kernel::Combine])
    }

    #[cfg(feature = "shader-planning")]
    pub(crate) fn modules(self) -> impl Iterator<Item = &'static str> {
        self.kernels().into_iter().flatten().map(Kernel::module)
    }

    /// Describe the passes for a CPU-only graph without loading GPU programs.
    pub fn metadata(self) -> BloomPrograms {
        BloomPrograms {
            kernels: self.kernels().map(|kernels| kernels.map(Kernel::metadata)),
        }
    }
}

impl BloomPrograms {
    pub fn add_passes(
        &self,
        graph: &mut Graph,
        input: ImageHandle,
    ) -> Result<ImageHandle, GraphError> {
        let desc = graph.image_desc(input)?;
        match self.images(desc) {
            Some(images) if desc == ImageDesc::rgba16_float(desc.width, desc.height) => {
                self.append(graph, input, images)
            }
            Some(_) => Err(GraphError::invalid_input(
                "Bloom input must be single-subresource 1× RGBA16F scene color",
            )),
            None => Ok(input),
        }
    }

    pub(super) fn images(&self, input: ImageDesc) -> Option<[ImageDesc; 4]> {
        self.kernels.as_ref().map(|_| scratch_images(input))
    }

    pub(super) fn append(
        &self,
        graph: &mut Graph,
        input: ImageHandle,
        [half, quarter, blur, output]: [ImageDesc; 4],
    ) -> Result<ImageHandle, GraphError> {
        let [half_name, quarter_name, blur_name] = FILTER_PASSES;
        let [extract, downsample, blur_kernel, combine] =
            self.kernels.as_ref().expect("active Bloom kernels");
        let down_half = filter(graph, half_name, extract, half, input)?;
        let down_quarter = filter(graph, quarter_name, downsample, quarter, down_half)?;
        let blurred = filter(graph, blur_name, blur_kernel, blur, down_quarter)?;
        let result = graph.image(RESULT_IMAGE, output)?;
        graph.dispatch(
            COMBINE_PASS,
            combine,
            &[
                image_binding(graph, 0, 0, input)?,
                image_binding(graph, 0, 1, blurred)?,
                image_binding(graph, 1, 0, result)?,
            ],
        )?;
        Ok(result)
    }
}

fn scratch_images(input: ImageDesc) -> [ImageDesc; 4] {
    let half = ImageDesc::rgba16_float(input.width.div_ceil(2), input.height.div_ceil(2));
    let quarter = ImageDesc::rgba16_float(input.width.div_ceil(4), input.height.div_ceil(4));
    [half, quarter, quarter, input]
}

pub(in crate::passes) fn filter(
    graph: &mut Graph,
    name: &'static str,
    program: &ManagedProgram,
    desc: ImageDesc,
    input: ImageHandle,
) -> Result<ImageHandle, GraphError> {
    let output = graph.image(name, desc)?;
    graph.dispatch(
        name,
        program,
        &[
            image_binding(graph, 0, 0, input)?,
            image_binding(graph, 1, 0, output)?,
        ],
    )?;
    Ok(output)
}

fn image_binding(
    graph: &Graph,
    group: u32,
    binding: u32,
    image: ImageHandle,
) -> Result<Binding, GraphError> {
    Ok(Binding {
        group,
        binding,
        resource: BindingResource::ImageView(graph.image_view(image, 0, 0)?),
    })
}
