//! Opt-in wet surfaces and rain effects. The host supplies receiver geometry,
//! fixed simulation ticks, and the same lighting it uses for the rest of the scene.
use crate::environment::water::{WaterGrid, Wetness};
use crate::math::Vec2;
use sashiko_renderer_pbr::{
    core::graph::GraphError,
    material::{MaterialHandle, MaterialTexture, Materials, graph as ir},
};

#[cfg(feature = "vfx")]
mod drops;
#[cfg(feature = "vfx")]
mod model;
#[cfg(feature = "vfx")]
pub use drops::{Rain, RainSettings, RainStats};
#[cfg(feature = "vfx")]
pub use model::{RainClass, RainContact, RainImpact, RainModel, RainSurface};
#[cfg(feature = "vfx")]
pub use sashiko_renderer_pbr::vfx::rain::RainRenderer;

/// A dielectric and its saturated appearance. The shader interpolates
/// substrate properties before lighting so that the surface remains one BRDF.
#[derive(Clone, Copy)]
pub struct WetMaterial {
    pub dry: [f32; 3],
    pub wet: [f32; 3],
    pub dry_roughness: f32,
    pub wet_roughness: f32,
}

impl WetMaterial {
    fn graph(self, weight: ir::Scalar) -> ir::MaterialGraph {
        let mut graph = ir::Material::dielectric()
            .base_color(self.dry)
            .roughness(self.dry_roughness)
            .with_coverage(ir::Coverage {
                double_sided: true,
                ..Default::default()
            });
        let b = graph.push(
            ir::Material::dielectric()
                .base_color(self.wet)
                .roughness(self.wet_roughness),
        );
        graph.output = graph.push(ir::Node::Blend {
            a: graph.output,
            b,
            weight,
        });
        graph
    }

    /// One independent film amount per handle. Share it across draws with the same exposure.
    pub fn create(self, materials: &mut Materials) -> Result<MaterialHandle, GraphError> {
        materials.create_pbr(
            self.graph(ir::Scalar::parameter("film", ir::Scope::Instance, 0.)),
            &[],
        )
    }

    pub fn set(
        materials: &mut Materials,
        handle: MaterialHandle,
        wetness: Wetness,
    ) -> Result<(), GraphError> {
        materials.set_parameter(handle, ir::Scope::Instance, "film", &[wetness.film])
    }
}

/// Water layer reflectance relative to the saturated substrate.
pub const WATER_REFLECTANCE: f32 = 0.36;
const WATER: &str = "water";
const WAVES: &str = "ripples";
fn texture(name: &str) -> ir::Texture {
    let mut t = ir::texture(name);
    t.sampler.u = ir::Address::Clamp;
    t.sampler.v = ir::Address::Clamp;
    t.sampler.mip = None;
    t
}

/// Horizontal patch. UV0 and the tangent basis must point along +X and -Z.
/// The water grid can extend beyond this patch. UVs clamp at its border.
#[derive(Clone, Copy)]
pub struct Patch {
    pub center: Vec2,
    pub size: Vec2,
}
impl Patch {
    pub fn uv(self, p: Vec2) -> [f32; 2] {
        let d = p - self.center;
        [0.5 + d.x() / self.size.x(), 0.5 - d.y() / self.size.y()]
    }
    #[cfg(feature = "vfx")]
    fn at(self, u: f32, v: f32) -> Vec2 {
        self.center + Vec2::new((u - 0.5) * self.size.x(), (0.5 - v) * self.size.y())
    }
}

/// Input only resolved, grounded horizontal motion. Camera changes and
/// teleports do not participate in stride integration.
#[derive(Default)]
pub struct Footsteps {
    distance: f32,
    right: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct Footfall {
    pub position: Vec2,
    pub speed_m_s: f32,
}
impl Footsteps {
    /// Fixed 60 Hz motion. Reject discontinuities (cuts, spawns, and warps).
    pub fn walk(&mut self, from: Vec2, to: Vec2) -> Option<Footfall> {
        let d = to - from;
        let length = d.length();
        if !length.is_finite() || length > 0.30 {
            *self = Self::default();
            return None;
        }
        if length < 0.0001 {
            return None;
        }
        let speed = length * 60.;
        let stride = 0.48 + 0.22 * (speed * 0.28).min(1.);
        self.distance += length;
        if self.distance < stride {
            return None;
        }
        self.distance -= stride;
        self.right = !self.right;
        let dir = d * (1. / length);
        let offset = Vec2::new(-dir.y(), dir.x()) * if self.right { 0.105 } else { -0.105 };
        Some(Footfall {
            position: to + offset + dir * (0.13 - self.distance),
            speed_m_s: speed,
        })
    }
}
impl Footfall {
    /// Thin films do not displace a visible volume of water.
    pub fn energy(self, depth_m: f32) -> f32 {
        let depth = ((depth_m - 0.0008) / 0.055).clamp(0., 1.).sqrt();
        depth * (0.18 + 0.82 * (self.speed_m_s / 3.4).min(1.))
    }
}

struct Ring {
    hit: Vec2,
    foot: bool,
    current: Vec2,
    strength: f32,
    lifetime: u32,
    age: u32,
}

/// The coarser two-channel mask drives the wet substrate and pooling.
/// The normal map is cleared and stamped from an independent real-time clock.
pub struct Puddles {
    handle: MaterialHandle,
    field: RippleField,
}

/// Fixed-capacity ring normals for an arbitrary wet surface. Impact tests
/// belong to the caller, which can use local receivers or a terrain basin.
pub struct RippleField {
    patch: Patch,
    extent: [u32; 2],
    rings: Vec<Ring>,
    limit: usize,
}

impl Puddles {
    pub fn new(
        materials: &mut Materials,
        surface: WetMaterial,
        patch: Patch,
        extent: [u32; 2],
        max_rings: usize,
    ) -> Result<Self, GraphError> {
        let field = RippleField::new(patch, extent, max_rings)?;
        let mask = |channel| ir::Scalar::Map {
            texture: texture(WATER),
            channel,
            factor: ir::Factor::Fixed { fixed: 1. },
        };
        let mut graph = surface.graph(mask(ir::Channel::R));
        let water = ir::Material::dielectric()
            .base_color(surface.wet.map(|x| x * WATER_REFLECTANCE))
            .roughness(0.055)
            .ior(1.333)
            .normal(ir::NormalMap {
                encoding: ir::NormalEncoding::Xy,
                ..texture(WAVES).into()
            });
        let b = graph.push(water);
        graph.output = graph.push(ir::Node::Blend {
            a: graph.output,
            b,
            weight: mask(ir::Channel::G),
        });
        let handle = materials.create_pbr(
            graph,
            &[
                (WATER, MaterialTexture::frame_rgba8(extent.map(|n| n / 4))?),
                (WAVES, MaterialTexture::frame_rgba8(extent)?),
            ],
        )?;
        Ok(Self { handle, field })
    }

    pub fn material(&self) -> MaterialHandle {
        self.handle
    }
    /// Borrow the same completed linear RGBA8 frame used by the raster pass.
    /// R is water film, G is standing water coverage.
    pub fn mask<'a>(&self, materials: &'a mut Materials) -> Result<&'a [[u8; 4]], GraphError> {
        Ok(materials.frame_pixels_mut(self.handle, WATER)?)
    }

    pub fn active_rings(&self) -> usize {
        self.field.active_rings()
    }
    pub fn clear(&mut self) {
        self.field.clear()
    }

    /// One 60 Hz simulation tick. Never call from a view or a retry.
    pub fn tick(&mut self) {
        self.field.tick()
    }
    pub fn impact(&mut self, hit: Vec2, grid: &WaterGrid) -> bool {
        grid.wetness(hit).is_some_and(|w| w.pool_mm > 0.02) && self.field.impact(hit)
    }

    /// Encode one frame. Ring normals only affect the water component of the blend.
    pub fn update(&self, materials: &mut Materials, grid: &WaterGrid) -> Result<(), GraphError> {
        let [w, h] = self.field.extent.map(|n| n as usize);
        let mask = materials.frame_pixels_mut(self.handle, WATER)?;
        if mask.len() != (w / 4) * (h / 4) {
            return Err(GraphError::invalid_input("water map changed"));
        }
        let [cx, cz] = self.field.patch.center.to_array();
        let [sx, sz] = self.field.patch.size.to_array();
        for (y, row) in mask.chunks_exact_mut(w / 4).enumerate() {
            let v = (y as f32 + 0.5) / (h / 4) as f32;
            let sample = grid.wetness_row(cz + (0.5 - v) * sz);
            for (x, pixel) in row.iter_mut().enumerate() {
                let u = (x as f32 + 0.5) / (w / 4) as f32;
                let water = sample(cx + (u - 0.5) * sx).unwrap_or_default();
                let edge = ((water.pool_mm - 0.02) / 0.105).clamp(0., 1.);
                *pixel = [
                    (255. * water.film + 0.5) as u8,
                    (255. * edge * edge * (3. - 2. * edge) + 0.5) as u8,
                    0,
                    255,
                ];
            }
        }
        let pixels = materials.frame_pixels_mut(self.handle, WAVES)?;
        self.field.write(pixels)
    }
}

impl RippleField {
    pub fn new(patch: Patch, extent: [u32; 2], max_rings: usize) -> Result<Self, GraphError> {
        if patch
            .size
            .to_array()
            .iter()
            .any(|s| !(0.01..=10000.).contains(s))
            || !patch.center.length().is_finite()
            || extent.iter().any(|n| !(4..=4096).contains(n))
        {
            return Err(GraphError::invalid_input("invalid puddle map"));
        }
        let mut rings = Vec::new();
        rings
            .try_reserve_exact(max_rings)
            .map_err(|_| GraphError::invalid_input("too many puddle rings"))?;
        Ok(Self {
            patch,
            extent,
            rings,
            limit: max_rings,
        })
    }
    pub fn active_rings(&self) -> usize {
        self.rings.len()
    }
    pub fn clear(&mut self) {
        self.rings.clear()
    }
    pub fn tick(&mut self) {
        self.rings.retain_mut(|r| {
            r.hit += r.current * (1. / 60.);
            r.age += 1;
            r.age < r.lifetime
        });
    }
    /// Re-centre the raster patch. Existing disturbances remain in world
    /// space and may move with their own local current.
    pub fn follow(&mut self, center: Vec2) -> Result<(), GraphError> {
        if !center.length().is_finite() {
            return Err(GraphError::invalid_input("invalid ripple centre"));
        }
        self.patch.center = center;
        Ok(())
    }
    pub fn center(&self) -> Vec2 {
        self.patch.center
    }
    pub fn impact(&mut self, hit: Vec2) -> bool {
        self.disturb(hit, Vec2::ZERO, 1., false)
    }
    /// Pass the same world-space impacts to the optical water pass
    /// without rasterizing normals on the CPU.
    pub fn waves(
        &self,
    ) -> impl ExactSizeIterator<Item = sashiko_renderer_pbr::passes::water::WaterImpact> + '_ {
        self.rings
            .iter()
            .map(|ring| sashiko_renderer_pbr::passes::water::WaterImpact {
                center: ring.hit.to_array(),
                age: ring.age as f32 / ring.lifetime as f32,
                strength: ring.strength,
                foot: ring.foot,
            })
    }
    pub fn disturb(&mut self, hit: Vec2, current: Vec2, strength: f32, foot: bool) -> bool {
        if !current.length().is_finite()
            || !(strength > 0. && strength <= 4.)
            || self.rings.len() == self.limit
            || (!foot && self.rings.len() >= self.limit - (self.limit / 8).min(76))
            || !self.patch.uv(hit).iter().all(|u| (0.0..=1.).contains(u))
        {
            return false;
        }
        self.rings.push(Ring {
            hit,
            foot,
            age: 0,
            current,
            strength,
            lifetime: if foot { 76 } else { 36 },
        });
        true
    }
    pub fn write(&self, pixels: &mut [[u8; 4]]) -> Result<(), GraphError> {
        let [w, h] = self.extent.map(|n| n as usize);
        if pixels.len() != w * h {
            return Err(GraphError::invalid_input("normal map changed"));
        }
        pixels.fill([128, 128, 255, 255]);
        for ring in &self.rings {
            let [u, v] = self.patch.uv(ring.hit);
            let cx = u * w as f32 - 0.5;
            let cy = v * h as f32 - 0.5;
            let dx = self.patch.size.x() / w as f32;
            let dy = self.patch.size.y() / h as f32;
            let t = ring.age as f32 / ring.lifetime as f32;
            let radius = if ring.lifetime > 36 {
                0.07 + 0.79 * t
            } else {
                0.025 + 0.31 * t
            };
            let reach = radius + 0.08;
            let range = |center: f32, step: f32, n: usize| {
                (center - reach / step).ceil() as usize
                    ..((center + reach / step).floor() as usize + 1).min(n)
            };
            for y in range(cy, dy, h) {
                for x in range(cx, dx, w) {
                    let rx = (x as f32 - cx) * dx;
                    let ry = (y as f32 - cy) * dy;
                    let dist = (rx * rx + ry * ry).sqrt();
                    let k = (dist - radius) / 0.08;
                    if k.abs() >= 1. {
                        continue;
                    }
                    // The derivative of a compact crest changes sign across the ring.
                    let slope = 78. * ring.strength * (1. - t).powi(2) * k * (1. - k * k).powi(2)
                        / dist.max(0.001);
                    let p = &mut pixels[y * w + x];
                    p[0] = (p[0] as f32 + slope * rx + 0.5) as u8;
                    p[1] = (p[1] as f32 + slope * ry + 0.5) as u8;
                }
            }
        }
        Ok(())
    }
}
