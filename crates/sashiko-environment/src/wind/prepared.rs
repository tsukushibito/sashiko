use super::{Vec2, Vec3, WindField, eddy_offsets};
use crate::{Sample, Snapshot};

/// Fixed receivers, e.g. a patch of ground. Precompute the spatial part of
/// the travelling waves once. No dependence on the clock, rain band or region.
pub struct PreparedPoints {
    gust: [f32; 3],
    points: Box<[Point]>,
}

struct Point {
    position: Vec3,
    offset: [f32; 4],
    value: [f32; 4],
    slope: [f32; 4],
    direct: bool,
}

fn shape(wind: WindField) -> [f32; 3] {
    let [dx, dz, k, _] = wind.wave;
    [dx, dz, k]
}

impl PreparedPoints {
    pub fn new(snapshot: &Snapshot, positions: &[Vec3]) -> Self {
        let gust = shape(snapshot.wind);
        let [dx, dz, k] = gust;
        let points = positions
            .iter()
            .map(|&p| {
                let [u, v, swirl] = eddy_offsets(p);
                let offset = [
                    Vec2::new(dx, dz).dot(Vec2::new(p.x(), p.z())) * k,
                    u,
                    v,
                    swirl,
                ];
                let direct = offset.iter().any(|x| x.abs() > 4096.);
                let mut value = offset.map(f32::sin);
                let mut slope = offset.map(f32::cos);
                // The first wave is a cosine. Store each wave and its derivative.
                (value[0], slope[0]) = (slope[0], -value[0]);
                Point {
                    position: p,
                    offset,
                    value,
                    slope,
                    direct,
                }
            })
            .collect();
        Self { gust, points }
    }

    /// Refresh all receivers in input order. May differ from direct sampling
    /// by floating-point roundoff. Changing the gust axis or wavelength is safe
    /// and selects direct evaluation until the points are prepared again.
    pub fn sample_into(
        &self,
        snapshot: &Snapshot,
        output: &mut [Sample],
    ) -> Result<(), &'static str> {
        if self.points.len() != output.len() {
            return Err("one output per prepared point required");
        }
        let wind = snapshot.wind;
        if self.gust != shape(wind) || (wind.mean[2] == 0. && wind.mean[3] == 0.) {
            for (p, dst) in self.points.iter().zip(output) {
                *dst = snapshot.sample(p.position);
            }
            return Ok(());
        }
        let [a, b, c, _] = wind.eddies;
        let phase = [wind.wave[3], a, b, c];
        let sin = phase.map(f32::sin);
        let cos = phase.map(f32::cos);
        for (p, dst) in self.points.iter().zip(output) {
            if p.direct {
                *dst = snapshot.sample(p.position);
                continue;
            }
            let wave = std::array::from_fn(|i| {
                let v = p.value[i] * cos[i] + p.slope[i] * sin[i];
                let d = p.slope[i] * cos[i] - p.value[i] * sin[i];
                // Reproduce the rounded FP32 angle used by wind_at and sample.
                // Near 4096 rad a lost fraction of phase can reach 2^-12 rad.
                // Its first-order correction leaves at most 2^-25 from curvature.
                let delta = ((p.offset[i] + phase[i]) - p.offset[i]) - phase[i];
                v + delta * d
            });
            *dst = Sample {
                weather: snapshot.weather_at(p.position),
                velocity: wind.velocity(p.position, wave),
            };
        }
        Ok(())
    }
}
