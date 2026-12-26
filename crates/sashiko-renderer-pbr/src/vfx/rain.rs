//! Compact, fixed-capacity inputs for the rain paths of vfx_sim.comp.
//! Four swept drops share one run. A cloud is one run regardless of density.
use super::*;

type Row = [f32; 4];
struct Run {
    count: u32,
    seed: u32,
    rows: [Row; 10],
}

#[derive(Clone, Copy)]
pub struct RainVolume {
    /// Half extent of the periodic world-space cell, in metres.
    pub radius: f32,
    pub inner: f32,
    pub offset: [f32; 3],
    pub velocity: [f32; 3],
    pub diameter_m: f32,
    pub opacity: f32,
    pub front: [f32; 4],
    /// Optional top of an aligned roof and its horizontal bounds.
    pub roof: Option<(f32, [f32; 4])>,
}

#[derive(Clone, Copy)]
pub struct RainSpray {
    pub point: [f32; 3],
    pub normal: [f32; 3],
    pub drift: [f32; 3],
    pub age: f32,
    pub speed: f32,
    pub diameter_m: f32,
    pub sediment: f32,
    pub crown: f32,
    pub jet: f32,
    pub film: f32,
}

/// Prepared CPU staging only. Recording a second view never advances simulation.
#[derive(Default)]
pub struct RainRenderer {
    runs: Vec<Run>,
    particles: u32,
    limit: u32,
    pub shutter_s: f32,
}

fn row([x, y, z]: [f32; 3], w: f32) -> Row {
    [x, y, z, w]
}

impl RainRenderer {
    pub fn prepare(capacity: VfxCapacity) -> Self {
        Self {
            runs: Vec::with_capacity(capacity.batches),
            particles: 0,
            limit: capacity.particles,
            shutter_s: 1. / 120.,
        }
    }
    pub fn clear(&mut self) {
        self.runs.clear();
        self.particles = 0;
    }
    fn push(&mut self, count: u32, seed: u32, kind: f32) -> Result<&mut Run, GraphError> {
        if self.runs.len() == self.runs.capacity()
            || count == 0
            || count > self.limit - self.particles
        {
            return Err(GraphError::invalid_input("rain staging capacity exceeded"));
        }
        self.particles += count;
        let mut rows = [[0.; 4]; 10];
        rows[3][3] = kind;
        self.runs.push(Run { count, seed, rows });
        Ok(self.runs.last_mut().unwrap())
    }
    pub fn volume(&mut self, v: RainVolume, count: u32, seed: u32) -> Result<(), GraphError> {
        let r = self.push(count, seed, 3.)?;
        r.rows[0] = row(v.offset, v.radius);
        r.rows[1] = row(v.velocity, v.inner);
        r.rows[2] = [v.diameter_m, v.opacity, 0., 0.];
        r.rows[6] = v.front;
        if let Some((height, bounds)) = v.roof {
            r.rows[4] = bounds;
            r.rows[5] = [height, 1., 0., 0.];
        }
        Ok(())
    }
    pub fn segment(
        &mut self,
        head: [f32; 3],
        tail: [f32; 3],
        diameter_m: f32,
        exposure: f32,
    ) -> Result<(), GraphError> {
        let run = if self
            .runs
            .last()
            .is_some_and(|r| r.rows[3][3] == 4. && r.count < 4)
        {
            if self.particles == self.limit {
                return Err(GraphError::invalid_input("rain segment capacity exceeded"));
            }
            self.particles += 1;
            let r = self.runs.last_mut().unwrap();
            r.count += 1;
            r
        } else {
            self.push(1, 0, 4.)?
        };
        let [a, b] = [[0, 1], [2, 4], [5, 6], [7, 8]][run.count as usize - 1];
        run.rows[a] = row(head, diameter_m);
        run.rows[b] = row(tail, exposure);
        Ok(())
    }
    pub fn spray(&mut self, s: RainSpray, count: u32, seed: u32) -> Result<(), GraphError> {
        let r = self.push(count, seed, 5.)?;
        r.rows[0] = row(s.point, s.age);
        r.rows[1] = row(s.normal, s.speed);
        r.rows[2] = row(s.drift, s.diameter_m);
        r.rows[4] = [s.sediment, s.crown, s.jet, s.film];
        r.rows[9][0] = count as f32;
        Ok(())
    }
    pub(crate) fn len(&self) -> usize {
        self.runs.len()
    }
    pub(super) fn pack(&self, i: usize, start: u32, offset: u32, out: &mut [u8]) -> (u32, bool) {
        let r = &self.runs[i];
        let n = (LANES - start).min(r.count - offset);
        out[..16].copy_from_slice(
            [start, start + n, r.seed, offset]
                .map(u32::to_le_bytes)
                .as_flattened(),
        );
        out[16..].copy_from_slice(
            r.rows
                .map(|v| v.map(f32::to_le_bytes))
                .as_flattened()
                .as_flattened(),
        );
        (n, offset + n == r.count)
    }
}
