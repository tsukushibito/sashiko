//! Rainfall, unsaturated soil, runoff and connected pools. Distances in the
//! internal ledger are metres. Permanent stream water is an external sink.
use super::{SECOND, Snapshot, Vec2, Vec3, Wetness};
use sashiko_terrain::{DrainageCell, HydrologyMap};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

mod storage;
use storage::Detailed;
pub use storage::{Pond, SoilWater};
const FILM: f64 = 0.00032;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug)]
pub struct RainFlux {
    pub rain_mm_h: f32,
    pub evaporation_mm_h: f32,
}

impl RainFlux {
    pub fn at(snapshot: &Snapshot, p: Vec3) -> Self {
        let w = snapshot.weather_at(p);
        Self::from_weather(w, snapshot.sun.direction.y(), w.wind.length())
    }
    #[inline]
    fn from_weather(w: crate::Weather, sun_height: f32, wind_speed: f32) -> Self {
        let temp = ((w.temperature_c + 5.) / 25.).clamp(0., 3.);
        let sun = sun_height.max(0.) * (1. - w.cloud_cover);
        let evaporation_mm_h =
            (0.11 + 0.32 * temp + 0.65 * sun + 0.055 * wind_speed.min(30.)) * (1. - w.humidity);
        Self {
            rain_mm_h: w.rain_mm_h,
            evaporation_mm_h,
        }
    }
    fn valid(self) -> bool {
        (0. ..=10_000.).contains(&self.rain_mm_h)
            && (0. ..=10_000.).contains(&self.evaporation_mm_h)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaterBalance {
    pub rain_m3: f64,
    pub evaporated_m3: f64,
    pub deep_drainage_m3: f64,
    pub stream_inflow_m3: f64,
    pub outflow_m3: f64,
    /// Internal transfers. Not subtracted again from the balance.
    pub infiltration_m3: f64,
    pub spill_m3: f64,
    pub runoff_m3: f64,
}
impl WaterBalance {
    pub fn retained_m3(self) -> f64 {
        self.rain_m3
            - self.evaporated_m3
            - self.deep_drainage_m3
            - self.stream_inflow_m3
            - self.outflow_m3
    }
    fn valid(self) -> bool {
        [
            self.rain_m3,
            self.evaporated_m3,
            self.deep_drainage_m3,
            self.stream_inflow_m3,
            self.outflow_m3,
            self.infiltration_m3,
            self.spill_m3,
            self.runoff_m3,
        ]
        .into_iter()
        .all(|v| v.is_finite() && v >= 0.)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Column {
    surface: f64,
    soil: f64,
    incoming: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaterCheckpoint {
    version: u32,
    revision: [u8; 32],
    step: u64,
    at: u64,
    columns: Box<[Column]>,
    pools: Box<[f64]>,
    // Overflow travelling to the next depression, indexed by source.
    transit: Box<[f64]>,
    shores: Box<[Pond]>,
    turbidity: f32,
    balance: WaterBalance,
}

impl WaterCheckpoint {
    pub fn time(&self) -> u64 {
        self.at
    }
    pub fn stored_m3(&self, area: f64) -> f64 {
        self.columns
            .iter()
            .map(|c| c.surface + c.soil + c.incoming)
            .sum::<f64>()
            * area
            + self.pools.iter().sum::<f64>()
            + self.transit.iter().sum::<f64>()
    }
}

struct Rates {
    capacity: f64,
    saturation_scale: f32,
    percolation: f64,
    absorption: f64,
    fraction: f64,
}

pub struct TerrainWater {
    map: Arc<HydrologyMap>,
    area: f64,
    time_scale: f64,
    state: WaterCheckpoint,
    rates: Box<[Rates]>,
    incoming: Box<[f64]>,
    levels: Box<[f64]>,
    wet: Box<[Wetness]>,
    detail: Option<Detailed>,
}

impl TerrainWater {
    /// Bind saves to the full terrain revision, not just the dimensions.
    pub fn new(
        map: Arc<HydrologyMap>,
        revision: [u8; 32],
        at: u64,
        seconds: u16,
    ) -> Result<Self, &'static str> {
        if !(1..=60).contains(&seconds) {
            return Err("terrain water step outside 1..60 seconds");
        }
        let n = map.cells().len();
        let k = map.basins().len();
        let dx = map.cell_width() as f64;
        let time_scale = seconds as f64 / 3_600_000.;
        let rates = map
            .cells()
            .iter()
            .map(|c| {
                let p = c.permeability as f64;
                let capacity = (c.soil_depth as f64 * 0.22).min(0.12);
                Rates {
                    capacity,
                    saturation_scale: capacity.max(1e-6).recip() as f32,
                    percolation: time_scale * (0.18 + 1.85 * p),
                    absorption: time_scale * (0.15 + 17. * p),
                    fraction: ((0.15 + 1.35 * (c.slope as f64).sqrt()) * seconds as f64 / dx)
                        .min(1.),
                }
            })
            .collect();
        let mut out = Self {
            map,
            area: dx * dx,
            time_scale,
            rates,
            incoming: vec![0.; n].into(),
            levels: vec![0.; k].into(),
            detail: None,
            wet: vec![Wetness::default(); n].into(),
            state: WaterCheckpoint {
                version: 1,
                revision,
                step: seconds as u64 * SECOND,
                at,
                columns: vec![Column::default(); n].into(),
                pools: vec![0.; k].into(),
                transit: Box::default(),
                shores: Box::default(),
                turbidity: 0.,
                balance: WaterBalance::default(),
            },
        };
        out.refresh();
        Ok(out)
    }
    pub fn time(&self) -> u64 {
        self.state.at
    }
    pub fn map(&self) -> &HydrologyMap {
        &self.map
    }
    pub fn balance(&self) -> WaterBalance {
        self.state.balance
    }
    pub fn stored_m3(&self) -> f64 {
        self.state.stored_m3(self.area)
    }
    pub fn pool_m3(&self) -> f64 {
        self.state.pools.iter().sum()
    }
    pub fn soil_m3(&self) -> f64 {
        self.state.columns.iter().map(|c| c.soil).sum::<f64>() * self.area
    }
    pub fn levels(&self) -> &[Wetness] {
        &self.wet
    }
    pub fn checkpoint(&self) -> &WaterCheckpoint {
        &self.state
    }

    pub fn restore(&mut self, saved: &WaterCheckpoint) -> Result<(), &'static str> {
        if saved.version != self.state.version
            || saved.shores.len() != self.state.shores.len()
            || saved.transit.len() != self.state.transit.len()
            || saved.transit.iter().any(|v| !v.is_finite() || *v < 0.)
            || !(0. ..=1.).contains(&saved.turbidity)
            || saved.revision != self.state.revision
            || saved.step != self.state.step
            || saved.columns.len() != self.rates.len()
            || saved.pools.len() != self.state.pools.len()
            || !saved.balance.valid()
            || saved.columns.iter().zip(&self.rates).any(|(c, r)| {
                !(0. ..=r.capacity).contains(&c.soil)
                    || ![c.surface, c.incoming]
                        .iter()
                        .all(|v| v.is_finite() && *v >= 0.)
            })
            || !self.valid_volumes(saved)
            || !(0. ..1e-6)
                .contains(&(saved.stored_m3(self.area) - saved.balance.retained_m3()).abs())
        {
            return Err("water checkpoint does not match this terrain or ledger");
        }
        self.state.columns.copy_from_slice(&saved.columns);
        self.state.pools.copy_from_slice(&saved.pools);
        self.state.transit.copy_from_slice(&saved.transit);
        self.state.shores.copy_from_slice(&saved.shores);
        self.state.turbidity = saved.turbidity;
        self.state.at = saved.at;
        self.state.balance = saved.balance;
        self.refresh();
        Ok(())
    }

    /// Reproject pooled depths after editing. The next fixed tick routes the
    /// displaced water over the new ground. Do not discard a basin at a seam.
    pub fn transfer_from(&mut self, old: &Self) -> Result<(), &'static str> {
        if self.map.grid() != old.map.grid()
            || self.map.stride() != old.map.stride()
            || self.state.step != old.state.step
        {
            return Err("water transfer needs the same lattice and time step");
        }
        for (i, c) in self.state.columns.iter_mut().enumerate() {
            let p = old.state.columns[i];
            let soil = p.soil.min(self.rates[i].capacity);
            *c = Column {
                soil,
                incoming: p.incoming,
                surface: p.surface + (p.soil - soil) + old.pooled(i),
            };
        }
        self.state.pools.fill(0.);
        self.state.transit.fill(0.);
        self.transfer_ponds(old);
        self.state.at = old.state.at;
        self.state.balance = old.state.balance;
        self.refresh();
        Ok(())
    }

    pub fn reset(&mut self, at: u64) {
        self.state.at = at;
        self.state.balance = WaterBalance::default();
        self.state.columns.fill(Column::default());
        self.state.turbidity = 0.;
        self.clear_shores();
        self.state.pools.fill(0.);
        self.state.transit.fill(0.);
        self.refresh();
    }

    /// Accept exactly one weather tick. Pausing and rendering extra views cost
    /// no water. Rewind via restore, or submit each missing tick in order.
    pub fn advance(&mut self, s: &Snapshot) -> Result<(), &'static str> {
        if s.time.weather == self.time() {
            return Ok(());
        }
        if self.time().checked_add(self.state.step) != Some(s.time.weather) {
            return Err("expected the next terrain water tick");
        }
        let sun = s.sun.direction.y();
        let speed = s.background.wind.length();
        if s.region.is_none() && s.front.plane() == [0.; 4] {
            // A uniform sky still has a temperature lapse with elevation.
            self.integrate(s.time.weather, |_, _, y| {
                let mut w = s.background;
                w.temperature_c -= 0.0065 * y;
                RainFlux::from_weather(w, sun, speed)
            });
        } else {
            self.integrate(s.time.weather, |map, i, y| {
                let [x, z] = map.center(i);
                RainFlux::from_weather(s.weather_at(Vec3::new(x, y, z)), sun, speed)
            });
        }
        Ok(())
    }

    pub fn step(&mut self, flux: RainFlux) -> Result<(), &'static str> {
        if !flux.valid() {
            return Err("invalid rainfall or evaporation rate");
        }
        let at = self
            .time()
            .checked_add(self.state.step)
            .ok_or("water clock exhausted")?;
        self.integrate(at, |_, _, _| flux);
        Ok(())
    }

    fn integrate(&mut self, at: u64, forcing: impl Fn(&HydrologyMap, usize, f32) -> RainFlux) {
        self.incoming.fill(0.);
        let mut b = WaterBalance::default();
        let area = self.area;
        for (i, ((c, s), r)) in self
            .state
            .columns
            .iter_mut()
            .zip(self.map.cells())
            .zip(&self.rates)
            .enumerate()
        {
            let flux = forcing(&self.map, i, s.elevation);
            let rain = flux.rain_mm_h as f64 * self.time_scale;
            let potential = flux.evaporation_mm_h as f64 * self.time_scale;
            b.rain_m3 += rain * area;
            let current = c.surface + rain + c.incoming;
            let pool = self
                .detail
                .as_ref()
                .map_or_else(|| depth(&self.levels, s), |d| d.depth[i]);
            let percolated = c.soil.min(r.percolation);
            c.soil -= percolated;
            b.deep_drainage_m3 += percolated * area;
            let available = current + pool;
            let evaporated = available.min(potential);
            let from_soil = c.soil.min((potential - evaporated) * 0.32);
            c.soil -= from_soil;
            b.evaporated_m3 += (evaporated + from_soil) * area;
            let uptake = (available - evaporated)
                .min(r.absorption)
                .min(r.capacity - c.soil);
            c.soil = (c.soil + uptake).min(r.capacity);
            b.infiltration_m3 += uptake * area;
            let free = current - (evaporated + uptake);
            if free < 0. {
                if let Some(d) = &self.detail {
                    d.remove(i, -free, &mut self.state.pools);
                } else if let Some(j) = s.basin {
                    self.state.pools[j as usize] += free * area;
                }
            }
            if free <= FILM {
                c.surface = free.max(0.);
                continue;
            }
            c.surface = FILM;
            let movable = free - FILM;
            // A channel through a two-metre cell may leave a separate
            // pocket on its bank. Intercept that pocket's catchment first.
            let rest = if let Some(d) = &self.detail {
                d.fill(i, movable * area, &mut self.state.pools) / area
            } else if s.river_depth <= 0.
                && let Some(j) = s.basin
            {
                self.state.pools[j as usize] += movable * area;
                continue;
            } else {
                movable
            };
            if s.river_depth > 0. {
                b.stream_inflow_m3 += rest * area;
            } else {
                let runoff = rest * r.fraction;
                c.surface += rest - runoff;
                if let Some(j) = s.downstream {
                    self.incoming[j as usize] += runoff;
                    b.runoff_m3 += runoff * area;
                } else {
                    b.outflow_m3 += runoff * area;
                }
            }
        }
        if let Some(d) = &self.detail {
            d.spill(&mut self.state.pools, &mut self.state.transit, &mut b);
        } else {
            for (v, basin) in self.state.pools.iter_mut().zip(self.map.basins()) {
                let excess = (*v - basin.capacity_m3()).max(0.);
                *v = v.clamp(0., basin.capacity_m3());
                b.spill_m3 += excess;
                self.incoming[basin.overflow_cell()] += excess / area;
            }
        }
        let total = &mut self.state.balance;
        total.rain_m3 += b.rain_m3;
        total.evaporated_m3 += b.evaporated_m3;
        total.deep_drainage_m3 += b.deep_drainage_m3;
        total.infiltration_m3 += b.infiltration_m3;
        total.spill_m3 += b.spill_m3;
        total.runoff_m3 += b.runoff_m3;
        total.stream_inflow_m3 += b.stream_inflow_m3;
        total.outflow_m3 += b.outflow_m3;
        self.state.at = at;
        self.refresh_with_transfers(true);
        if let Some(d) = &self.detail {
            self.state.age_shores(d, &b);
        }
    }
    fn refresh(&mut self) {
        self.refresh_with_transfers(false);
    }
    fn refresh_with_transfers(&mut self, transfer: bool) {
        if let Some(d) = &mut self.detail {
            d.project(&self.state.pools, self.area);
        } else {
            for ((level, basin), &volume) in self
                .levels
                .iter_mut()
                .zip(self.map.basins())
                .zip(&self.state.pools)
            {
                *level = basin.level_m(volume);
            }
        }
        for (i, (((wet, s), c), &volume)) in self
            .wet
            .iter_mut()
            .zip(self.map.cells())
            .zip(&mut self.state.columns)
            .zip(&self.incoming)
            .enumerate()
        {
            if transfer {
                c.incoming = volume;
            }
            let pooled = self
                .detail
                .as_ref()
                .map_or_else(|| depth(&self.levels, s), |d| d.depth[i]);
            let film = ((c.surface + c.incoming) / FILM).max(c.soil * 50.).min(1.) as f32;
            *wet = Wetness {
                film: if pooled > 0. || s.river_depth > 0. {
                    1.
                } else {
                    film
                },
                pool_mm: (pooled * 1000.) as f32,
            };
        }
    }
    pub fn wetness(&self, p: Vec2) -> Option<Wetness> {
        let grid = self.map.grid();
        if !grid.contains(p.to_array()) {
            return None;
        }
        let dims = self.map.dimensions();
        let local = grid.lattice(p.to_array());
        let [u, v]: [f32; 2] = std::array::from_fn(|k| {
            (local[k] / self.map.stride() as f32 - 0.5).clamp(0., (dims[k] - 1) as f32)
        });
        let (x, z) = (u as usize, v as usize);
        let row = |j: usize| {
            let i = j * dims[0];
            self.wet[i + x].blend(self.wet[i + (x + 1).min(dims[0] - 1)], u - x as f32)
        };
        Some(row(z).blend(row((z + 1).min(dims[1] - 1)), v - z as f32))
    }
}

#[inline]
fn depth(levels: &[f64], cell: &DrainageCell) -> f64 {
    cell.basin
        .map_or(0., |i| (levels[i as usize] - cell.elevation as f64).max(0.))
}
