//! Physical sky, camera exposure and display response.
pub use sashiko_renderer::passes::output::*;

pub(crate) mod exposure;
#[allow(unsafe_code)]
mod programs;
pub use exposure::{CameraDisplay, ExposureMode, ToneCurve};
pub use programs::{DisplayPrograms, FilmProgram};

/// Perspective ray basis in light space and a linear RGB camera response.
/// Ray coordinates are top-origin pixel centres; the scale is in cd/m²
/// per unit equal-area light texel. The sensor contains three matrix rows.
pub struct FilmOutput<'a> {
    pub sky: &'a crate::core::graph::ImportImage,
    pub ray_corner: [f32; 3],
    pub ray_step_x: [f32; 3],
    pub ray_step_y: [f32; 3],
    /// Interpolate the visible backdrop; physical image lights use nearest texels.
    pub filter_backdrop: bool,
    pub light_scale: f32,
    pub sensor: [[f32; 3]; 3],
}

impl FilmOutput<'_> {
    /// A positive raster shift moves the surface right/down. A fixed
    /// sample then sees the original ray that far to the left/up.
    pub(crate) fn shift_rays(&mut self, [dx, dy]: [f32; 2]) {
        for i in 0..3 {
            self.ray_corner[i] -= dx * self.ray_step_x[i] + dy * self.ray_step_y[i];
        }
    }
}

pub(crate) const BACKDROP_SAMPLER: SamplerDescriptor = SamplerDescriptor::LinearClamp;

pub(crate) fn film_composite(
    graph: &mut Graph,
    name: &str,
    source: ImageView,
    destination: ImageHandle,
    film: FilmOutput<'_>,
    program: &FilmProgram,
) -> Result<PassHandle, GraphError> {
    let color = output_view(graph, name, source, destination, ImageFormat::Rgba16Float)?;
    let sky = crate::material::texture_view(graph, film.sky)?;
    let bindings = [
        Binding {
            group: 0,
            binding: 0,
            resource: BindingResource::ImageView(source),
        },
        Binding {
            group: 0,
            binding: 1,
            resource: BindingResource::ImageView(sky),
        },
        Binding {
            group: 0,
            binding: 2,
            resource: BindingResource::Sampler(BACKDROP_SAMPLER),
        },
    ];
    let rows = [
        film.ray_corner,
        film.ray_step_x,
        film.ray_step_y,
        film.sensor[0],
        film.sensor[1],
        film.sensor[2],
    ];
    let mut words = [0; 24];
    for (src, dst) in rows.into_iter().zip(words.as_chunks_mut::<4>().0) {
        dst[..3].copy_from_slice(&src.map(f32::to_bits));
    }
    words[3] = film.light_scale.to_bits();
    words[7] = f32::from(u8::from(film.filter_backdrop)).to_bits();
    let parameters = RasterConstants::new(&words)?;
    graph.raster(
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
        |pass| pass.draw_fullscreen(&program.0, &bindings, parameters),
    )
}

use crate::core::ImageFormat;
use crate::core::capacity::{GraphRequirements, Preparation};
use crate::core::graph::{
    Attachment, Binding, BindingResource, Graph, GraphError, ImageDesc, ImageHandle, ImageView,
    LoadOp, PassHandle, RasterAttachments, RasterConstants, SampleCount, StoreOp,
};
use crate::core::program::{ManagedRasterProgram, SamplerDescriptor};
