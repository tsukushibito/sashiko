//! Screen-space surface and world-space bank use the exact same mesh and
//! snapshot. Only the projection and the final fragment operation differ.
use super::*;
use crate::passes::froxel;
use BindingResource::{ImageView as Sample, Sampler};

#[derive(Clone, Copy)]
pub(crate) struct WaterFrame<'a> {
    pub(super) programs: &'a WaterPrograms,
    pub(super) params: BufferHandle,
    pub(super) levels: BufferHandle,
    pub(super) mesh: crate::mesh::Mesh,
    pub(crate) depth: ImageView,
    pub(crate) reactive: ImageView,
    info: ImageView,
    screen_reflections: bool,
    shore: ImageView,
    banks: [ImageView; 2],
    sky: ImageView,
    pub(crate) environment: Option<(ImageView, u32)>,
    terrain: ImageView,
    substrate: [ImageView; 2],
    ripples: ImageView,
    soil: ImageView,
}

pub(super) fn upload(
    g: &mut Graph,
    name: &'static str,
    bytes: &[u8],
) -> Result<BufferHandle, GraphError> {
    let b = g.buffer(
        name,
        BufferDesc {
            size: bytes.len() as u64,
        },
    )?;
    g.upload_buffer(name, b, 0, bytes)?;
    Ok(b)
}
fn image(g: &mut Graph, name: &'static str, desc: ImageDesc) -> Result<ImageView, GraphError> {
    let handle = g.image(name, desc)?;
    g.image_view(handle, 0, 0)
}
pub(super) fn buffer(buffer: BufferHandle, size: u64) -> BindingResource {
    BindingResource::Buffer {
        buffer,
        offset: 0,
        size,
    }
}
fn clear<T>(view: ImageView, value: T) -> Attachment<T> {
    Attachment {
        view,
        load: LoadOp::Clear(value),
        store: StoreOp::Store,
    }
}
pub(super) fn bindings<const N: usize>(resources: [BindingResource; N]) -> [Binding; N] {
    std::array::from_fn(|i| Binding {
        group: 0,
        binding: i as u32,
        resource: resources[i],
    })
}

fn fullscreen(
    g: &mut Graph,
    name: &str,
    program: &ManagedRasterProgram,
    target: ImageView,
    args: &[Binding],
    constants: RasterConstants,
) -> Result<(), GraphError> {
    g.raster(
        name,
        RasterAttachments {
            colors: &[clear(target, [0.; 4])],
            depth: None,
            color_resolves: &[],
        },
        |pass| pass.draw_fullscreen(program, args, constants),
    )?;
    Ok(())
}

impl WaterPrograms {
    fn disturbances(
        &self,
        g: &mut Graph,
        params: BufferHandle,
        impacts: &WaterImpulses,
    ) -> Result<ImageView, GraphError> {
        const XY: [f32; 8] = [-1., -1., 1., -1., 1., 1., -1., 1.];
        const TRIANGLES: [u32; 6] = [0, 1, 2, 0, 2, 3];
        let side = WaterSurface::RIPPLE_SIZE;
        let out = image(g, WAVES, ImageDesc::rgba16_float(side, side))?;
        let records = upload(g, DROPS, impacts.bytes.as_flattened())?;
        let args = bindings([buffer(params, PARAMS), buffer(records, IMPACT_BYTES)]);
        let draw = RasterDraw {
            vertices: upload(g, QUAD, XY.map(f32::to_le_bytes).as_flattened())?,
            indices: upload(g, INDICES, TRIANGLES.map(u32::to_le_bytes).as_flattened())?,
            first_index: 0,
            index_count: 6,
            instance_count: impacts.count.max(1),
            secondary_vertices: None,
            bindings: Some(g.raster_bindings(&self.rings, &args)?),
            parameters: RasterConstants::default(),
        };
        g.raster(
            WAVES,
            RasterAttachments {
                colors: &[clear(out, [0.; 4])],
                depth: None,
                color_resolves: &[],
            },
            |pass| pass.draw(&self.rings, [draw]),
        )?;
        Ok(out)
    }
    pub(crate) fn record(
        &self,
        g: &mut Graph,
        meshes: &Meshes,
        surface: WaterSurface<'_>,
        camera: crate::view::CameraView,
        fog: froxel::FogFrame<'_>,
    ) -> Result<WaterFrame<'_>, GraphError> {
        let [w, h] = camera.extent;
        let bytes = surface
            .params(camera.camera, self.soil_extent)?
            .map(|row| row.map(f32::to_le_bytes));
        let params = upload(g, CONTEXT, bytes.as_flattened().as_flattened())?;
        let levels = upload(g, LEVELS, surface.levels.bytes.as_flattened())?;
        let mesh = meshes.import(g, surface.mesh)?;
        if mesh.vertex_stride != STRIDE {
            return Err(GraphError::invalid_input("water mesh layout mismatch"));
        }
        let terrain = g.import_image(LAND, surface.terrain)?;
        let terrain = if surface.reflection_window.is_some() {
            g.sampled_image_view(terrain, 0, 2)?
        } else {
            g.image_view(terrain, 0, 0)?
        };
        let substrate = if let Some(b) = surface.bank {
            let chart = g.import_image(CHART, b.chart)?;
            let relief = g.import_image(RELIEF, b.relief)?;
            [
                g.image_view(chart, 0, 0)?,
                g.sampled_image_view(relief, 0, b.relief.desc().mip_levels)?,
            ]
        } else {
            [terrain; 2]
        };
        let soil = image(
            g,
            SOIL,
            ImageDesc::rgba8(self.soil_extent[0], self.soil_extent[1]),
        )?;
        g.upload_image(SOIL, soil.image(), surface.soil.as_flattened())?;
        let ripples = self.disturbances(g, params, surface.ripples)?;
        let depth = image(g, HEIGHT, ImageDesc::depth32(w, h))?;
        let info = image(g, INFO, ImageDesc::rgba16_float(w, h))?;
        let shore = image(g, COAST, ImageDesc::rgba16_float(PATCH, PATCH))?;
        let args = bindings([buffer(params, PARAMS), buffer(levels, LEVEL_BYTES)]);
        for (name, program, target, z) in [
            (HEIGHT, &self.surface, info, Some(clear(depth, 1.))),
            (COAST, &self.shore, shore, None),
        ] {
            let draw = RasterDraw {
                vertices: mesh.vertices,
                indices: mesh.indices,
                first_index: mesh.first_index,
                index_count: mesh.index_count,
                instance_count: 1,
                secondary_vertices: None,
                bindings: Some(g.raster_bindings(program, &args)?),
                parameters: RasterConstants::default(),
            };
            g.raster(
                name,
                RasterAttachments {
                    colors: &[clear(target, [0.; 4])],
                    depth: z,
                    color_resolves: &[],
                },
                |p| p.draw(program, [draw]),
            )?;
        }
        let mut reduce = |name, src, n| -> Result<_, GraphError> {
            let dst = image(g, name, ImageDesc::rgba16_float(n, n))?;
            fullscreen(
                g,
                name,
                &self.area,
                dst,
                &bindings([Sample(src), Sampler(LINEAR)]),
                RasterConstants::default(),
            )?;
            Ok(dst)
        };
        let narrow = reduce(NARROW, shore, PATCH / 4)?;
        let broad = reduce(BROAD, narrow, PATCH / 16)?;

        let sky = image(g, SKY, ImageDesc::rgba16_float(SKY_SIZE[0], SKY_SIZE[1]))?;
        let stars = g.image_view(fog.atlas.unwrap_or(terrain.image()), 0, 0)?;
        let air = buffer(fog.params, froxel::PARAM_BYTES);
        fullscreen(
            g,
            SKY,
            &self.sky,
            sky,
            &bindings([air, Sample(stars)]),
            RasterConstants::default(),
        )?;
        let environment = if surface.reflect_sky {
            let chain = g.image(GLOSS, SPECULAR)?;
            let args = bindings([
                air,
                Sample(sky),
                Sampler(SamplerDescriptor::LinearRepeatUClampV),
            ]);
            for level in 0..MIPS {
                // Use single-mip RTVs on both native backends. Populate only
                // the destination subresource that the draw initialized.
                let [x, y] = SPECULAR.mip_extent(level).unwrap();
                let desc = ImageDesc::rgba16_float(x, y);
                let face = image(g, GLOSS, desc)?;
                fullscreen(
                    g,
                    GLOSS,
                    &self.filter,
                    face,
                    &args,
                    RasterConstants::new(&[level])?,
                )?;
                let source = crate::core::graph::ImageRegion::mip(desc, 0)?;
                g.copy_image_region(GLOSS, face.image(), source, chain, level, [0, 0])?;
            }
            Some((g.sampled_image_view(chain, 0, MIPS)?, MIPS - 1))
        } else {
            None
        };
        Ok(WaterFrame {
            programs: self,
            screen_reflections: surface.screen_reflections,
            params,
            levels,
            mesh,
            depth,
            reactive: image(g, REACTIVE, ImageDesc::rgba8(w, h))?,
            info,
            shore,
            terrain,
            ripples,
            soil,
            sky,
            environment,
            substrate,
            banks: [narrow, broad],
        })
    }
}

impl WaterFrame<'_> {
    pub(crate) fn apply(
        self,
        g: &mut Graph,
        lighting: froxel::Lighting<'_>,
        hdr: ImageHandle,
        bed: ImageHandle,
        capture: Option<([ImageHandle; 2], [ImageHandle; 2])>,
    ) -> Result<(ImageHandle, ImageHandle), GraphError> {
        let p = self.programs;
        if p.quality != capture.is_some() {
            return Err(GraphError::invalid_input("water capture pairing"));
        }
        let desc = g.image_desc(hdr)?;
        let (w, h) = (desc.width, desc.height);
        let fog = buffer(lighting.frame.params, froxel::PARAM_BYTES);
        let bed = g.image_view(bed, 0, 0)?;
        let hdr = g.image_view(hdr, 0, 0)?;
        let range = if self.screen_reflections {
            let range = image(
                g,
                RANGE,
                ImageDesc::rgba16_float(w.div_ceil(4), h.div_ceil(4)),
            )?;
            fullscreen(
                g,
                RANGE,
                &p.range,
                range,
                &bindings([fog, Sample(bed)]),
                RasterConstants::default(),
            )?;
            range
        } else {
            // Never sampled on this branch. No hierarchy allocation or draw.
            self.info
        };
        let color = image(g, COLOR, ImageDesc::rgba16_float(w, h))?;
        let depth = image(g, DEPTH, ImageDesc::depth32(w, h))?;
        let mut colors = [clear(color, [0.; 4]); 4];
        colors[1] = clear(self.reactive, [0.; 4]);
        let mut qa = [hdr; 2];
        if let Some((opaque, finals)) = capture {
            for i in 0..2 {
                qa[i] = g.image_view(opaque[i], 0, 0)?;
                colors[i + 2] = clear(g.image_view(finals[i], 0, 0)?, [0.; 4]);
            }
        }
        let args = bindings([
            fog,
            buffer(lighting.camera, crate::pbr::VIEW_BYTES as u64),
            buffer(self.params, PARAMS),
            Sample(hdr),
            Sample(bed),
            Sample(self.info),
            Sample(self.depth),
            Sample(self.shore),
            Sample(self.terrain),
            Sample(self.ripples),
            Sample(self.sky),
            Sample(range),
            Sample(self.soil),
            Sample(lighting.shadows[0]),
            Sample(lighting.shadows[1]),
            Sampler(LINEAR),
            Sampler(SamplerDescriptor::LinearRepeatUClampV),
            Sampler(SamplerDescriptor::ShadowCompare),
            Sample(self.banks[0]),
            Sample(self.banks[1]),
            Sample(self.substrate[0]),
            Sample(self.substrate[1]),
            Sampler(SamplerDescriptor::LinearRepeat),
            Sample(lighting.shadows[2]),
            Sample(qa[0]),
            Sample(qa[1]),
        ]);
        let (outputs, inputs) = if capture.is_some() {
            (4, &args[..])
        } else {
            (2, &args[..args.len() - qa.len()])
        };
        g.raster(
            RESOLVE,
            RasterAttachments {
                colors: &colors[..outputs],
                depth: Some(clear(depth, 1.)),
                color_resolves: &[],
            },
            |pass| pass.draw_fullscreen(&p.resolve, inputs, RasterConstants::default()),
        )?;
        Ok((color.image(), depth.image()))
    }
}
