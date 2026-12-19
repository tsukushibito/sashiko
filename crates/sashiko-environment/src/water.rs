//! Rain stored on fixed receivers. The simulation owns the grid, so a camera,
//! shadow pass or unloaded render tile cannot advance or erase the water.
use crate::{PreparedPoints, SECOND, Sample, Snapshot};
use sashiko_math::{Vec2, Vec3};
#[cfg(feature = "terrain")]
mod terrain;
#[cfg(feature = "terrain")]
pub use terrain::{Pond, RainFlux, SoilWater, TerrainWater, WaterBalance, WaterCheckpoint};

/// First fill the thin film. Excess rain collects only in authored depressions.
/// All depths are millimetres of liquid per unit horizontal area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Response {
    pub film_mm: f32,
    pub drain_mm_h: f32,
    pub drying: f32,
}

impl Response {
    pub const SOIL: Self = Self {
        film_mm: 0.32,
        drain_mm_h: 0.18,
        drying: 0.72,
    };
    pub const ROCK: Self = Self {
        film_mm: 0.16,
        drain_mm_h: 0.06,
        drying: 1.1,
    };
    pub const LEAF: Self = Self {
        film_mm: 0.085,
        drain_mm_h: 0.2,
        drying: 1.3,
    };
    pub const GRASS: Self = Self {
        film_mm: 0.12,
        drain_mm_h: 0.15,
        drying: 0.9,
    };
}

/// A ground sample or a separate receiver such as foliage above it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Receiver {
    pub response: Response,
    /// Fraction open to the sky. A solid roof leaves zero.
    pub exposure: f32,
    /// Upward component of the unit normal.
    pub up: f32,
    /// Maximum pond depth on level ground. Leave zero for freely draining surfaces.
    pub basin_mm: f32,
}

impl Receiver {
    pub const fn open(response: Response) -> Self {
        Self {
            response,
            exposure: 1.,
            up: 1.,
            basin_mm: 0.,
        }
    }

    fn valid(self) -> bool {
        (0.001..=100.).contains(&self.response.film_mm)
            && (0.0..=10000.).contains(&self.response.drain_mm_h)
            && (0.0..=100.).contains(&self.response.drying)
            && (0.0..=1.).contains(&self.exposure)
            && (0.0..=1.).contains(&self.up)
            && (0.0..=1000.).contains(&self.basin_mm)
    }
}

/// Interpolated shading inputs. The authored moisture never contributes to water volume.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Wetness {
    pub film: f32,
    pub pool_mm: f32,
}

impl Wetness {
    #[inline]
    fn blend(self, other: Self, w: f32) -> Self {
        if w >= 1. {
            return other;
        }
        Self {
            film: self.film + (other.film - self.film) * w,
            pool_mm: self.pool_mm + (other.pool_mm - self.pool_mm) * w,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SurfaceWater {
    receiver: Receiver,
    capacity: f64,
    // Preserve evaporation smaller than one FP32 ulp per tick in a deep pool.
    water_mm: f64,
}

impl SurfaceWater {
    pub fn new(receiver: Receiver) -> Result<Self, &'static str> {
        if !receiver.valid() {
            return Err("invalid rain receiver");
        }
        // Steep surfaces shed all free water.
        let level = crate::smooth((receiver.up - 0.98) * 50.);
        Ok(Self {
            capacity: f64::from(receiver.response.film_mm) + f64::from(receiver.basin_mm * level),
            receiver,
            water_mm: 0.,
        })
    }

    pub fn water_mm(&self) -> f64 {
        self.water_mm
    }

    /// Clear the accumulated film and pool without changing the receiver.
    pub fn reset(&mut self) {
        self.water_mm = 0.;
    }

    pub fn wetness(&self) -> Wetness {
        let film = f64::from(self.receiver.response.film_mm);
        Wetness {
            film: (self.water_mm / film).min(1.) as f32,
            pool_mm: (self.water_mm - film).max(0.) as f32,
        }
    }

    /// Integrate one accepted interval at the supplied local conditions. Fluxes are
    /// a bounded game model. Runoff leaves this patch.
    pub fn advance(&mut self, sample: Sample, sun_up: f32, elapsed: u64) {
        if elapsed == 0 {
            return;
        }
        let r = self.receiver;
        let w = sample.weather;
        let received = w.rain_mm_h * r.exposure * r.up;
        if self.water_mm == 0. && received == 0. {
            return;
        }
        let temp = ((w.temperature_c + 5.) / 25.).clamp(0., 3.);
        let sun = sun_up.clamp(0., 1.) * r.exposure * (1. - w.cloud_cover);
        let wind = sample.velocity.dot(sample.velocity).sqrt().min(30.);
        let evaporation = (0.11 + 0.32 * temp + 0.65 * sun + 0.055 * wind)
            * (1. - w.humidity)
            * r.response.drying;
        let loss = evaporation + r.response.drain_mm_h + (1. - r.up) * 2.;
        let hours = elapsed as f64 / (3600 * SECOND) as f64;
        self.water_mm =
            (self.water_mm + f64::from(received - loss) * hours).clamp(0., self.capacity);
    }
}

/// A row-major lattice including its boundary. Neighbouring tiles can share
/// their boundary row by using the same absolute positions and receiver data.
pub struct WaterGrid {
    origin: Vec2,
    end: Vec2,
    spacing: f32,
    size: [usize; 2],
    points: PreparedPoints,
    samples: Box<[Sample]>,
    cells: Box<[SurfaceWater]>,
    // Convert each f64 water depth to its two shading inputs once per
    // weather tick, not four times per texel and view.
    levels: Box<[Wetness]>,
    at: u64,
}

impl WaterGrid {
    pub fn new(
        initial: &Snapshot,
        origin: Vec2,
        spacing: f32,
        size: [usize; 2],
        mut surface: impl FnMut(Vec2) -> (f32, Receiver),
    ) -> Result<Self, &'static str> {
        let [width, depth] = size;
        let count = width.checked_mul(depth).ok_or("water grid too large")?;
        if !spacing.is_normal() || spacing <= 0. || width < 2 || depth < 2 || count > 1 << 20 {
            return Err("invalid water lattice");
        }
        let end = origin + Vec2::new((width - 1) as f32, (depth - 1) as f32) * spacing;
        if !origin.length().is_finite()
            || !end.length().is_finite()
            || end.x() <= origin.x()
            || end.y() <= origin.y()
        {
            return Err("invalid water lattice bounds");
        }
        let mut positions = Vec::with_capacity(count);
        let mut cells = Vec::with_capacity(count);
        for z in 0..depth {
            for x in 0..width {
                let p = origin + Vec2::new(x as f32, z as f32) * spacing;
                let (height, receiver) = surface(p);
                if !height.is_finite() {
                    return Err("invalid water receiver position");
                }
                cells.push(SurfaceWater::new(receiver)?);
                positions.push(Vec3::new(p.x(), height, p.y()));
            }
        }
        Ok(Self {
            origin,
            end,
            spacing,
            size,
            points: PreparedPoints::new(initial, &positions),
            samples: vec![Sample::default(); count].into_boxed_slice(),
            cells: cells.into_boxed_slice(),
            levels: vec![Wetness::default(); count].into_boxed_slice(),
            at: initial.time.weather,
        })
    }

    pub fn advance(&mut self, snapshot: &Snapshot) -> Result<(), &'static str> {
        let elapsed = snapshot
            .time
            .weather
            .checked_sub(self.at)
            .ok_or("restore or reset water before rewinding weather")?;
        if elapsed == 0 {
            return Ok(());
        }
        self.points.sample_into(snapshot, &mut self.samples)?;
        let sun = snapshot.sun.direction.y();
        for ((cell, sample), level) in self
            .cells
            .iter_mut()
            .zip(&self.samples)
            .zip(&mut self.levels)
        {
            cell.advance(*sample, sun, elapsed);
            *level = cell.wetness();
        }
        self.at = snapshot.time.weather;
        Ok(())
    }

    pub fn reset(&mut self, at: u64) {
        self.at = at;
        self.levels.fill(Wetness::default());
        for cell in &mut self.cells {
            cell.reset();
        }
    }

    /// Save alongside the weather recipe and clock. Restore into the same grid layout.
    pub fn save(&self, depths_mm: &mut [f64]) -> Result<u64, &'static str> {
        if self.cells.len() != depths_mm.len() {
            return Err("expected one depth per cell");
        }
        for (dst, cell) in depths_mm.iter_mut().zip(&self.cells) {
            *dst = cell.water_mm;
        }
        Ok(self.at)
    }

    pub fn restore(&mut self, at: u64, depths_mm: &[f64]) -> Result<(), &'static str> {
        if self.cells.len() != depths_mm.len()
            || self
                .cells
                .iter()
                .zip(depths_mm)
                .any(|(cell, &v)| !(0.0..=cell.capacity).contains(&v))
        {
            return Err("invalid water checkpoint");
        }
        for ((cell, &mm), level) in self.cells.iter_mut().zip(depths_mm).zip(&mut self.levels) {
            cell.water_mm = mm;
            *level = cell.wetness();
        }
        self.at = at;
        Ok(())
    }

    #[inline]
    pub fn wetness(&self, xz: Vec2) -> Option<Wetness> {
        self.wetness_row(xz.y())(xz.x())
    }

    /// Reuse the pair of bracketing rows for a line of samples along X.
    /// Like wetness(), the sampler returns None outside the closed lattice.
    #[inline]
    pub fn wetness_row(&self, z: f32) -> impl Fn(f32) -> Option<Wetness> + '_ {
        let locate = |x: f32, origin: f32, end: f32, n: usize| {
            if !(origin..=end).contains(&x) {
                return None;
            }
            // The inverse transform can round to either side of a shared
            // vertex for non-binary grid steps. Preserve the exact boundary.
            if x == end {
                return Some((n - 2, 1.));
            }
            let t = (x - origin) / self.spacing;
            let left = (t as usize).min(n - 2);
            Some((left, t - left as f32))
        };
        let [w, h] = self.size;
        let rows = locate(z, self.origin.y(), self.end.y(), h).map(|(row, f)| {
            let (a, b) = self.levels[row * w..(row + 2) * w].split_at(w);
            (a, b, f)
        });
        move |x| {
            let (a, b, v) = rows?;
            let (i, u) = locate(x, self.origin.x(), self.end.x(), w)?;
            let top = a[i].blend(a[i + 1], u);
            let bottom = b[i].blend(b[i + 1], u);
            Some(top.blend(bottom, v))
        }
    }
}

#[cfg(test)]
mod tests;
