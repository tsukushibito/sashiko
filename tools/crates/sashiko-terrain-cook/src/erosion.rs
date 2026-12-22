//! Offline erosion on the unduplicated lattice. Closed boundaries and a final
//! settling pass distinguish transport from losses at an open outlet.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Erosion {
    pub steps: u16,
    pub rain_m: f32,
    pub evaporation: f32,
    pub weathering_m: f32,
    pub capacity: f32,
    pub erosion_rate: f32,
    pub deposition_rate: f32,
    pub collapse_rate: f32,
    pub talus_tangent: f32,
}

impl Default for Erosion {
    fn default() -> Self {
        Self {
            steps: 0,
            rain_m: 0.018,
            evaporation: 0.23,
            weathering_m: 0.001,
            capacity: 1.3,
            erosion_rate: 0.38,
            deposition_rate: 0.55,
            collapse_rate: 0.32,
            talus_tangent: 0.72,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct ErosionReport {
    pub soil_before_m3: f64,
    pub soil_after_m3: f64,
    pub weathered_m3: f64,
    pub eroded_m3: f64,
    pub deposited_m3: f64,
    pub slumped_m3: f64,
    /// Residual of the double-precision transport ledger.
    pub residual_m3: f64,
    /// Net surface volume change after converting elevations back to f32.
    pub stored_drift_m3: f64,
}

#[derive(Clone, Copy, Default)]
struct Cell {
    elevation: f64,
    soil: f64,
    water: f64,
    load: f64,
}
#[derive(Clone, Copy, Default)]
struct Delta {
    earth: f64,
    water: f64,
    load: f64,
}

impl Erosion {
    pub(crate) fn validate(self, g: TerrainGrid) -> io::Result<()> {
        if self.steps > 512
            || g.sample_count() as u64 * u64::from(self.steps) > 512_000_000
            || ![
                self.evaporation,
                self.erosion_rate,
                self.deposition_rate,
                self.collapse_rate,
            ]
            .iter()
            .all(|v| (0. ..=1.).contains(v))
            || !(0. ..=1.).contains(&self.rain_m)
            || !(0. ..=0.25).contains(&self.weathering_m)
            || !(0. ..=20.).contains(&self.capacity)
            || !(0. ..=10.).contains(&self.talus_tangent)
        {
            return Err(invalid("erosion parameters outside preparation budget"));
        }
        Ok(())
    }

    pub(crate) fn run(
        &self,
        g: TerrainGrid,
        samples: &mut [TerrainSample],
        mut history: Option<&mut [bedrock::Transport]>,
    ) -> io::Result<ErosionReport> {
        let [w, d] = g.dimensions();
        let dx = f64::from(g.spacing());
        let area = dx * dx;
        let mut result = ErosionReport {
            soil_before_m3: samples.iter().map(|s| s.soil_depth as f64).sum::<f64>() * area,
            ..Default::default()
        };
        if self.steps == 0 {
            result.soil_after_m3 = result.soil_before_m3;
            return Ok(result);
        }
        let mut cells: Vec<_> = samples
            .iter()
            .map(|s| Cell {
                elevation: s.elevation as f64,
                soil: s.soil_depth as f64,
                ..Cell::default()
            })
            .collect();
        let mut delta = vec![Delta::default(); cells.len()];
        for _ in 0..self.steps {
            for (i, (c, s)) in cells.iter_mut().zip(samples.iter()).enumerate() {
                // Weathering converts exposed rock to loose soil at constant height.
                let loose = self.weathering_m as f64 * (1. - s.hardness as f64) / (1. + c.soil);
                c.soil += loose;
                result.weathered_m3 += loose * area;
                if let Some(sites) = &mut history {
                    sites[i].weathered += loose as f32;
                }
                c.water += self.rain_m as f64 * (1. - 0.65 * s.permeability as f64);
            }
            for z in 0..d {
                for x in 0..w {
                    let i = z * w + x;
                    let c = cells[i];
                    let mut drain = i;
                    let mut slide = i;
                    let mut slope = 0.;
                    let mut drop = 0.;
                    let mut excess = 0.;
                    let talus =
                        dx * self.talus_tangent as f64 * (0.82 + 0.42 * samples[i].hardness as f64);
                    for j in z.saturating_sub(1)..=(z + 1).min(d - 1) {
                        for k in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                            let neighbor = j * w + k;
                            if neighbor == i {
                                continue;
                            }
                            let b = cells[neighbor];
                            let len = if j != z && k != x {
                                std::f64::consts::SQRT_2
                            } else {
                                1.
                            };
                            let dz = c.elevation - b.elevation;
                            let head = dz + c.water - b.water;
                            if head / len > slope {
                                slope = head / len;
                                drain = neighbor;
                                drop = head;
                            }
                            let unstable = dz - len * talus;
                            if unstable > excess {
                                excess = unstable;
                                slide = neighbor;
                            }
                        }
                    }
                    let flux = (0.66 * c.water).min(0.44 * drop);
                    let capacity = self.capacity as f64 * (slope / dx).min(4.) * flux;
                    let detach = ((capacity - c.load).max(0.)
                        * self.erosion_rate as f64
                        * (1. - 0.88 * samples[i].hardness as f64))
                        .min(c.soil)
                        .min(drop * 0.25);
                    let settle = (c.load - capacity).max(0.) * self.deposition_rate as f64;
                    let mobile = c.load - settle + detach;
                    let suspended = if c.water > 0. {
                        mobile * (flux / c.water)
                    } else {
                        0.
                    };
                    let slump = (excess * 0.25 * self.collapse_rate as f64).min(c.soil - detach);
                    result.slumped_m3 += slump * area;
                    result.eroded_m3 += detach * area;
                    result.deposited_m3 += settle * area;
                    if let Some(sites) = &mut history {
                        sites[i].eroded += (detach + slump) as f32;
                        sites[i].deposited += settle as f32;
                        sites[slide].deposited += slump as f32;
                    }
                    delta[i].earth += settle - detach - slump;
                    delta[slide].earth += slump;
                    delta[i].water -= flux;
                    delta[drain].water += flux;
                    delta[i].load += detach - settle - suspended;
                    delta[drain].load += suspended;
                }
            }
            for (c, a) in cells.iter_mut().zip(&mut delta) {
                c.soil = (c.soil + a.earth).max(0.);
                c.elevation += a.earth;
                c.water = (c.water + a.water) * (1. - self.evaporation as f64);
                c.load = (c.load + a.load).max(0.);
                *a = Delta::default();
            }
        }
        for (i, (s, c)) in samples.iter_mut().zip(cells).enumerate() {
            if let Some(sites) = &mut history {
                sites[i].deposited += c.load as f32;
            }
            let elevation = (c.elevation + c.load) as f32;
            result.stored_drift_m3 += (elevation as f64 - s.elevation as f64) * area;
            result.deposited_m3 += c.load * area;
            result.soil_after_m3 += (c.soil + c.load) * area;
            s.elevation = elevation;
            s.soil_depth = (c.soil + c.load) as f32;
            if !s.valid() {
                return Err(invalid("erosion outside representable terrain range"));
            }
        }
        result.residual_m3 = result.soil_after_m3 - result.soil_before_m3 - result.weathered_m3;
        Ok(result)
    }
}
