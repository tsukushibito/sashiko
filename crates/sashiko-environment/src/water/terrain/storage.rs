//! Sub-cell pools share the coarse rain/soil ledger. All water below the
//! free surface is owned by the depression. Project it into the coarse cells
//! only to limit their evaporation, infiltration and edit-time transfer.
use super::*;
use sashiko_terrain::{PoolNetwork, PoolOutlet};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pond {
    pub level_m: f32,
    pub damp_line_m: f32,
    pub stain: f32,
    pub turbidity: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct SoilWater {
    pub saturation: f32,
    pub film_mm: f32,
    pub standing_mm: f32,
    /// Projected fraction of the cell covered by open water, including
    /// the river. Coarse simulations only resolve a wet or dry centre.
    pub coverage: f32,
}

pub(super) struct Detailed {
    network: Arc<PoolNetwork>,
    samples: Box<[sashiko_terrain::PoolSample]>,
    share_volume: Box<[f64]>,
    pub depth: Box<[f64]>,
    coverage: Box<[f32]>,
    release: Box<[f64]>,
}

impl TerrainWater {
    pub fn detailed(
        network: Arc<PoolNetwork>,
        revision: [u8; 32],
        at: u64,
        seconds: u16,
    ) -> Result<Self, &'static str> {
        let mut water = Self::new(network.map().clone(), revision, at, seconds)?;
        let count = network.pools().len();
        water.state.version = 2;
        water.state.pools = vec![0.; count].into();
        water.state.transit = vec![0.; count].into();
        water.state.shores = vec![Pond::default(); count].into();
        water.levels = Box::default();
        // Route by distance and slope. A pair of hollows one grain apart
        // must not impose the same delay as a spill across a whole field.
        // Backward Euler with residence time distance / flow speed is
        // conservative even for coarse weather steps.
        let release = network
            .pools()
            .iter()
            .map(|p| {
                let PoolOutlet::Pool(j) = p.outlet else {
                    return 1.;
                };
                let downstream = &network.pools()[j as usize];
                let distance = (p.center[0] - downstream.center[0])
                    .hypot(p.center[1] - downstream.center[1])
                    .max(0.001);
                let slope = ((p.spill - downstream.spill) / distance).max(0.);
                let speed = 0.15 + 1.35 * slope.sqrt();
                let step = f64::from(seconds);
                step / (step + f64::from(distance / speed))
            })
            .collect();
        water.detail = Some(Detailed {
            release,
            depth: vec![0.; network.map().cells().len()].into(),
            coverage: vec![0.; network.map().cells().len()].into(),
            samples: vec![Default::default(); count].into(),
            share_volume: vec![0.; network.shares().len()].into(),
            network,
        });
        water.reset(at);
        Ok(water)
    }
    pub fn ponds(&self) -> &[Pond] {
        &self.state.shores
    }
    pub fn turbidity(&self) -> f32 {
        self.state.turbidity
    }
    #[inline]
    pub fn soil_water(&self) -> impl ExactSizeIterator<Item = SoilWater> + '_ {
        self.state
            .columns
            .iter()
            .zip(&self.rates)
            .zip(&self.wet)
            .enumerate()
            .map(|(i, ((c, r), wet))| SoilWater {
                saturation: (c.soil as f32 * r.saturation_scale).min(1.),
                film_mm: ((c.surface + c.incoming).min(FILM) * 1000.) as f32,
                standing_mm: wet.pool_mm,
                coverage: self.detail.as_ref().map_or_else(
                    || u8::from(wet.pool_mm > 0. || self.map.cells()[i].river_depth > 0.) as f32,
                    |d| d.coverage[i].min(1.),
                ),
            })
    }
    pub(super) fn pooled(&self, i: usize) -> f64 {
        self.detail
            .as_ref()
            .map_or_else(|| depth(&self.levels, &self.map.cells()[i]), |d| d.depth[i])
    }
    pub(super) fn valid_volumes(&self, saved: &WaterCheckpoint) -> bool {
        if let Some(d) = &self.detail {
            saved
                .pools
                .iter()
                .zip(d.network.pools())
                .zip(&saved.shores)
                .enumerate()
                .all(|(i, ((&v, b), s))| {
                    (0. ..=b.capacity_m3()).contains(&v)
                        && s.level_m == d.network.sample(i, v).level_m
                        && (b.bottom..=b.spill).contains(&s.damp_line_m)
                        && [s.stain, s.turbidity]
                            .iter()
                            .all(|v| (0. ..=1.).contains(v))
                })
        } else {
            saved
                .pools
                .iter()
                .zip(self.map.basins())
                .all(|(&v, b)| (0. ..=b.capacity_m3()).contains(&v))
        }
    }
    pub(super) fn transfer_ponds(&mut self, old: &Self) {
        let Some(d) = &self.detail else {
            if let Some(src) = &old.detail {
                for (b, &v) in src.network.pools().iter().zip(&old.state.transit) {
                    let i = self.map.index(b.center).expect("mapped spill");
                    self.state.columns[i].incoming += v / self.area;
                }
            }
            return;
        };
        self.state.turbidity = old.state.turbidity;
        // Keep the old volumes at their world positions, even if the IDs changed.
        let retained: std::collections::BTreeMap<_, _> = old
            .detail
            .iter()
            .flat_map(|o| o.network.pools())
            .enumerate()
            .map(|(i, b)| (b.center.map(f32::to_bits), i))
            .collect();
        let mut unassigned = old.state.transit.clone();
        for (j, b) in d.network.pools().iter().enumerate() {
            let s = &mut self.state.shores[j];
            *s = Pond {
                damp_line_m: b.bottom,
                ..Default::default()
            };
            if let Some(&k) = retained.get(&b.center.map(f32::to_bits)) {
                self.state.transit[j] = std::mem::take(&mut unassigned[k]);
                *s = old.state.shores[k];
                s.damp_line_m = s.damp_line_m.clamp(b.bottom, b.spill);
                self.state.pools[j] = old.state.pools[k].min(b.capacity_m3());
                // Remove only the portion still held in this basin from
                // the amounts placed back on the coarse grid by transfer_from.
            }
            s.level_m = d.network.sample(j, self.state.pools[j]).level_m;
        }
        if let Some(src) = &old.detail {
            // A deleted depression returns its travelling volume to the
            // column at its old location, exactly once.
            for (b, &v) in src.network.pools().iter().zip(&unassigned) {
                let i = self.map.index(b.center).expect("mapped spill");
                self.state.columns[i].incoming += v / self.area;
            }
            let mut ratio = vec![0.; src.network.pools().len()];
            for (b, &volume) in d.network.pools().iter().zip(&self.state.pools) {
                if let Some(&k) = retained.get(&b.center.map(f32::to_bits))
                    && volume > 0.
                {
                    ratio[k] = volume / old.state.pools[k];
                }
            }
            for (i, c) in self.state.columns.iter_mut().enumerate() {
                for k in src.network.cell(i) {
                    let p = src.network.shares()[k].pool as usize;
                    c.surface = (c.surface - src.share_volume[k] * ratio[p] / self.area).max(0.);
                }
            }
        }
    }
    pub(super) fn clear_shores(&mut self) {
        if let Some(d) = &self.detail {
            for (s, b) in self.state.shores.iter_mut().zip(d.network.pools()) {
                *s = Pond {
                    level_m: b.bottom,
                    damp_line_m: b.bottom,
                    ..Default::default()
                };
            }
        }
    }
}
impl Detailed {
    pub fn project(&mut self, volumes: &[f64], area: f64) {
        for (i, (s, &v)) in self.samples.iter_mut().zip(volumes).enumerate() {
            *s = self.network.sample(i, v);
        }
        self.depth.fill(0.);
        self.coverage
            .copy_from_slice(self.network.channel_coverage());
        let inverse = area.recip();
        for (i, (out, share)) in self
            .share_volume
            .iter_mut()
            .zip(self.network.shares())
            .enumerate()
        {
            let (volume, coverage) = self
                .network
                .projection(i, self.samples[share.pool as usize]);
            *out = volume;
            self.depth[share.cell as usize] += volume * inverse;
            self.coverage[share.cell as usize] += coverage;
        }
    }
    pub fn remove(&self, i: usize, depth: f64, volumes: &mut [f64]) {
        let fraction = (depth / self.depth[i]).min(1.);
        for k in self.network.cell(i) {
            volumes[self.network.shares()[k].pool as usize] -= fraction * self.share_volume[k];
        }
    }
    pub fn fill(&self, i: usize, amount: f64, volumes: &mut [f64]) -> f64 {
        let mut remaining = amount;
        for k in self.network.cell(i) {
            let s = &self.network.shares()[k];
            let take = amount * s.intake;
            volumes[s.pool as usize] += take;
            remaining -= take;
        }
        remaining.max(0.)
    }
    pub fn spill(&self, volumes: &mut [f64], transit: &mut [f64], b: &mut WaterBalance) {
        // Route downhill. The in-flight part belongs to the outgoing link,
        // never to the free surfaces of either of the two depressions.
        for (j, basin) in self.network.pools().iter().enumerate().rev() {
            let excess = (volumes[j] - basin.capacity_m3()).max(0.);
            volumes[j] = volumes[j].clamp(0., basin.capacity_m3());
            b.spill_m3 += excess;
            let pending = transit[j] + excess;
            // Flush the last nanolitres downstream rather than keeping
            // denormals in an otherwise dry catchment indefinitely.
            let arriving = if pending < 1e-12 {
                pending
            } else {
                pending * self.release[j]
            };
            transit[j] = pending - arriving;
            match basin.outlet {
                PoolOutlet::Pool(i) => volumes[i as usize] += arriving,
                PoolOutlet::Edge => b.outflow_m3 += arriving,
                PoolOutlet::River => b.stream_inflow_m3 += arriving,
            }
        }
    }
}

impl WaterCheckpoint {
    pub(super) fn age_shores(&mut self, d: &Detailed, flux: &WaterBalance) {
        let dt = self.step as f32 / SECOND as f32;
        let area = d.network.map().cell_width().powi(2) * self.columns.len() as f32;
        let rate = 3.6e6 / (dt * area);
        // Visual suspended sediment concentration. Storm runoff clouds the
        // water quickly. Settling and exposed damp soil have different clocks.
        let rain = flux.rain_m3 as f32 * rate;
        let runoff = (flux.stream_inflow_m3 + flux.runoff_m3) as f32 * rate;
        let target = ((0.42 * rain + 0.58 * runoff) / 85.).clamp(0., 1.);
        let lag = if target > self.turbidity { 420. } else { 1500. };
        self.turbidity += (target - self.turbidity) * (1. - (-dt / lag).exp());
        let fade = (-dt / 2400. - (flux.evaporated_m3 as f32 / area) * 28.).exp();
        let mix = 1. - (-dt / 270.).exp();
        for ((s, b), &v) in self.shores.iter_mut().zip(&d.samples).zip(&self.pools) {
            let level = b.level_m;
            if v > 0. && (level >= s.damp_line_m || s.stain < 0.05) {
                s.damp_line_m = level;
                s.stain = 1.;
            } else {
                s.stain *= fade;
            }
            s.level_m = level;
            s.turbidity += ((rain / 95.).min(1.) - s.turbidity) * mix;
        }
    }
}
