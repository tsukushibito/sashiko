//! Graph-local resources only. No per-frame descriptor vectors.
use super::*;
use crate::passes::virtual_shadow::{self, PageRequests};

#[derive(Clone, Copy)]
pub(crate) struct FogFrame<'a> {
    pub(super) atlas: Option<ImageHandle>,
    pub(super) programs: &'a FroxelPrograms,
    pub(crate) params: BufferHandle,
    pub(super) volumes: BufferHandle,
    pub(super) depth: ImageHandle,
    pub(super) fields: [ImageHandle; 3],
    pub(super) previous: Option<[ImageHandle; 3]>,
    pub(crate) integrated: ImageHandle,
}

#[derive(Clone, Copy)]
pub(crate) struct Lighting<'a> {
    pub frame: FogFrame<'a>,
    pub camera: BufferHandle,
    pub shadows: [ImageView; 4],
    pub irradiance: ImageView,
    pub lights: Option<ImageView>,
    pub mask: Option<ImageView>,
}

pub(super) fn upload(
    g: &mut Graph,
    name: &'static str,
    bytes: &[u8],
) -> Result<BufferHandle, GraphError> {
    let handle = g.buffer(
        name,
        BufferDesc {
            size: bytes.len() as u64,
        },
    )?;
    g.upload_buffer(name, handle, 0, bytes)?;
    Ok(handle)
}

fn buffer(buffer: BufferHandle, size: u64) -> BindingResource {
    BindingResource::Buffer {
        buffer,
        offset: 0,
        size,
    }
}

fn image(g: &Graph, handle: ImageHandle) -> Result<BindingResource, GraphError> {
    Ok(BindingResource::ImageView(g.image_view(handle, 0, 0)?))
}

fn bindings<const N: usize>(inputs: usize, resources: [BindingResource; N]) -> [Binding; N] {
    std::array::from_fn(|i| Binding {
        group: u32::from(i >= inputs),
        binding: if i >= inputs { i - inputs } else { i } as u32,
        resource: resources[i],
    })
}

impl FogFrame<'_> {
    pub(crate) fn request_pages(
        self,
        g: &mut Graph,
        depth: ImageView,
        requests: PageRequests,
    ) -> Result<(), GraphError> {
        let Some([demand, merge]) = &self.programs.pages else {
            return Ok(());
        };
        let candidates = upload(g, REQUEST, &[0; DEMAND_BYTES as usize])?;
        let mask = buffer(candidates, DEMAND_BYTES);
        let params = buffer(self.params, PARAM_BYTES);
        g.dispatch(
            REQUEST,
            demand,
            &bindings(
                4,
                [
                    buffer(requests.camera, virtual_shadow::CAMERA_BYTES as u64),
                    params,
                    BindingResource::ImageView(depth),
                    mask,
                ],
            ),
        )?;
        g.dispatch(
            MERGE,
            merge,
            &bindings(
                3,
                [
                    params,
                    mask,
                    buffer(requests.mask, virtual_shadow::REQUEST_BYTES as u64),
                ],
            ),
        )?;
        Ok(())
    }
}

impl Lighting<'_> {
    /// The depth already contains all opaque contributors. Alpha blending
    /// subsequently reads the same integrated image at the fragment's own W.
    pub(crate) fn apply(
        self,
        g: &mut Graph,
        hdr: ImageHandle,
        depth: ImageHandle,
    ) -> Result<ImageHandle, GraphError> {
        use BindingResource::{ImageView as Sample, Sampler};
        let frame = self.frame;
        let p = frame.programs;
        let params = buffer(frame.params, PARAM_BYTES);
        let depth = image(g, depth)?;
        let reduced = image(g, frame.depth)?;
        g.dispatch(
            DEPTH,
            &p.depth,
            &bindings(
                3,
                [
                    params,
                    depth,
                    Sampler(SamplerDescriptor::NearestClamp),
                    reduced,
                ],
            ),
        )?;
        let previous = frame.previous.unwrap_or([frame.depth; 3]);
        let [medium, lighting, visibility] = frame.fields;
        let fields = [
            image(g, medium)?,
            image(g, lighting)?,
            image(g, visibility)?,
        ];
        let [s0, s1, s2, s3] = self.shadows.map(Sample);
        g.dispatch(
            INJECT,
            &p.inject,
            &bindings(
                15,
                [
                    params,
                    buffer(frame.volumes, VOLUME_BYTES),
                    self.lights.map(Sample).unwrap_or(reduced),
                    self.mask.map(Sample).unwrap_or(reduced),
                    buffer(self.camera, crate::pbr::VIEW_BYTES as u64),
                    Sample(self.irradiance),
                    s0,
                    s1,
                    s2,
                    s3,
                    reduced,
                    image(g, previous[0])?,
                    image(g, previous[1])?,
                    image(g, previous[2])?,
                    Sampler(LINEAR),
                    fields[0],
                    fields[1],
                    fields[2],
                ],
            ),
        )?;
        let integrated = image(g, frame.integrated)?;
        g.dispatch(
            INTEGRATE,
            &p.integrate,
            &bindings(
                5,
                [params, fields[0], fields[1], fields[2], reduced, integrated],
            ),
        )?;
        let scene = g.image(COMPOSITE, g.image_desc(hdr)?)?;
        g.dispatch(
            COMPOSITE,
            &p.composite,
            &bindings(
                6,
                [
                    params,
                    depth,
                    image(g, hdr)?,
                    integrated,
                    Sampler(LINEAR),
                    image(g, frame.atlas.unwrap_or(hdr))?,
                    image(g, scene)?,
                ],
            ),
        )?;
        Ok(scene)
    }
}
