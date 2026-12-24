//! Plate coordinates wrap once around the trunk and follow arc length in
//! metres. Sample the actual triangulation, including taper and the swell at
//! the roots, so the underside can anchor in the same bed seen in the gaps.
use super::*;
use fracture::{Cell, Grid};
use wood::Ring;

#[cfg(test)]
mod tests;

/// The older mantle fractures into groups of smaller flakes. Work on the
/// unwrapped stem so the fitted sheets and their reduced surface agree.
/// The two nearest growth centres exchange places at a split. A third
/// centre ends the run or turns it into a fork.
#[derive(Default)]
pub(super) struct Mantle {
    pub rise: f32,
    stain: f32,
}

pub(super) fn mantle(id: u64, u: f32, arc: f32) -> Mantle {
    let age = ((3.6 - arc) / 2.).clamp(0., 1.);
    if age == 0. {
        return Mantle::default();
    }
    let age = age * age * (3. - 2. * age);
    let uv = [u.rem_euclid(1.) + unit(id, 69), arc * 0.1 + unit(id, 70)];
    let grain = 0.32 * bark::noise(uv, 8, 12)
        + 0.13 * bark::noise(uv, 21, 35)
        + 0.050 * bark::noise(uv, 62, 117);
    let slip = 0.20 * bark::noise(uv, 12, 18)
        + 0.075 * bark::noise(uv, 39, 53)
        + 0.026 * bark::noise(uv, 94, 131);
    // The 75 cm reference bole has about 11 cm between centres
    // around the stem and 24 cm along it. Use an integral ring count
    // so faces grow with the basal flare without opening a seam.
    const AROUND: i32 = 22;
    let x = uv[0] * AROUND as f32 + grain;
    let y = arc / 0.243 + slip;
    let mut first = f32::INFINITY;
    let mut center = [0.; 2];
    // Include an extra site beyond each corner of the containing cell.
    let mut sites = [[0.; 3]; 16];
    let mut n = 0;
    let mut patch = 0;
    for row in y.floor() as i32 - 1..=y.floor() as i32 + 2 {
        for col in x.floor() as i32 - 1..=x.floor() as i32 + 2 {
            let key = mix(id ^ ((col.rem_euclid(AROUND) as u64 + 1) << 32) ^ row as u32 as u64);
            let dx = col as f32 - x + signed(key, 1) * 0.38;
            let dy = row as f32 - y + signed(key, 2) * 0.38;
            let d = dx * dx + dy * dy;
            sites[n] = [dx, dy, d];
            n += 1;
            if d < first {
                center = [dx, dy];
                first = d;
                patch = key;
            }
        }
    }
    // Distance to the closest bisector. Account for the longer pitch
    // along the grain so cross cuts stay as fine as lengthwise ones.
    let mut gap2 = f32::INFINITY;
    for [x, y, d] in sites {
        let span = (center[0] - x).powi(2) + (0.42 * (center[1] - y)).powi(2);
        if span > 0. {
            gap2 = gap2.min((d - first).powi(2) / span);
        }
    }
    let wear =
        (0.84 + 0.32 * bark::noise(uv, 18, 22) + 0.19 * bark::noise(uv, 31, 49)).clamp(0., 1.);
    let width = 0.205 + 0.050 * bark::noise(uv, 22, 26);
    Mantle {
        rise: -0.015 * age * wear * (-gap2 / (width * width)).exp(),
        stain: age * signed(patch, 3) * (gap2.sqrt() * 5.).min(1.),
    }
}

#[derive(Default)]
pub(super) struct Bed {
    rows: Vec<(f32, Ring)>,
    girths: Vec<f32>,
    points: Vec<Vec3>,
    sides: usize,
    root_exit: Option<f32>,
    root_slot: Option<usize>,
    collars: Vec<f32>,
}

struct Sample {
    p: Vec3,
    n: Vec3,
    du: Vec3,
    plane: Vec3,
}

/// Old, overgrown branch bases on the lower stem. A shallow pit is
/// surrounded by an uneven roll of wood. Both the bed and the cracks use
/// the same coordinates, so the scales part around the swelling.
#[derive(Default)]
pub(super) struct Scar {
    pub rise: f32,
    pub drift: [f32; 2],
}

pub(super) fn scar(id: u64, u: f32, arc: f32) -> Scar {
    let band = (arc / 0.74).floor() as u64;
    if !(1..=5).contains(&band) {
        return Scar::default();
    }
    let tag = seed(id, band as usize + 80);
    let along = arc - (band as f32 + 0.5 + 0.12 * signed(tag, 1)) * 0.74;
    let across = (u - unit(id, 80 + band) + 0.5).rem_euclid(1.) - 0.5;
    let y = along / (0.073 + 0.019 * signed(tag, 2));
    let x = across / (0.026 + 0.007 * signed(tag, 3)) + 0.24 * y;
    let d = (x * x + y * y).sqrt();
    if d >= 2. {
        return Scar::default();
    }
    let r = d * (1. + 0.11 * bark::noise([u, arc], 39, 17));
    let roll = (-4. * (r - 0.87).powi(2)).exp();
    let pit = (-6. * r * r).exp();
    let flow = (1. - d * 0.5).powi(2);
    Scar {
        rise: (0.021 * roll - 0.009 * pit) * (1. - 0.25 * d * d),
        drift: [across * 1.6 * flow, along * 0.52 * flow],
    }
}

impl Bed {
    pub(super) fn collar(&mut self, weights: impl Iterator<Item = f32>) {
        self.collars.extend(weights);
        debug_assert_eq!(self.collars.len(), self.points.len());
    }

    // Unwrap by distance along the bent stem. The same mantle determines
    // which scales stay grey and what is visible in the gaps between them.
    fn weather(&self, id: u64, u: f32, arc: f32) -> bark::Weather {
        let i = self
            .rows
            .partition_point(|r| r.0 < arc)
            .clamp(1, self.rows.len() - 1);
        let (a, lo) = self.rows[i - 1];
        let (b, hi) = self.rows[i];
        let t = ((arc - a) / (b - a)).clamp(0., 1.);
        let h = lo.p.y() + (hi.p.y() - lo.p.y()) * t;
        let r = lo.r + (hi.r - lo.r) * t;
        let collar = if self.collars.is_empty() {
            0.
        } else {
            let x = u.rem_euclid(1.) * self.sides as f32;
            let at = |row: usize, col: usize| self.collars[row * self.sides + col % self.sides];
            let line = |row| {
                let j = x as usize;
                at(row, j) * (1. - x.fract()) + at(row, j + 1) * x.fract()
            };
            line(i - 1) * (1. - t) + line(i) * t
        };
        let knot = scar(id, u, arc);
        let maturity = (r / 0.22).min(1.);
        let age = (0.91 - 0.092 * h + 0.24 * collar + 0.065 * ((h - 3.) / 3.).clamp(0., 1.))
            .clamp(0.10, 0.9)
            * maturity;
        let girth = self.girths[i - 1] + (self.girths[i] - self.girths[i - 1]) * t;
        let uv = [
            u + unit(id, 73) - knot.drift[0],
            // Shorter remnants on the leader. Integrate the pitch along the
            // axis so a swelling never makes the grain run backwards.
            (arc + 0.42 * (arc - 3.8).max(0.) - knot.drift[1] - 0.093 * collar) * 0.1
                + unit(id, 74),
        ];
        let mut w = bark::Weather::stem(uv, girth, age);
        let scar = (knot.rise * 46.).clamp(-0.45, 0.95);
        w.stain = (w.stain - 0.36 * collar + 0.55 * scar).clamp(-1., 1.);
        w.grey *= maturity;
        w.rise *= maturity;
        // Retain the cross-section between the sparse sides of the
        // reduced bole. The height chart is expressed in millimetres.
        let plate = mantle(id, u, arc);
        w.rise += 1000. * plate.rise * maturity;
        w.stain = (w.stain + 0.48 * plate.stain * maturity).clamp(-1., 1.);
        w
    }

    pub(super) fn root(exit: f32, slot: Option<usize>) -> Self {
        Self {
            root_exit: Some(exit),
            root_slot: slot,
            ..Self::default()
        }
    }

    pub(super) fn add(&mut self, arc: f32, ring: Ring, row: &[Vertex]) {
        self.sides = row.len();
        self.rows.push((arc, ring));
        self.girths.push(
            row.iter()
                .zip(row.iter().cycle().skip(1))
                .map(|(a, b)| (a.position - b.position).length())
                .sum(),
        );
        self.points.extend(row.iter().map(|v| v.position));
    }

    fn sample(&self, u: f32, arc: f32) -> Sample {
        let row = self
            .rows
            .partition_point(|r| r.0 < arc)
            .clamp(1, self.rows.len() - 1)
            - 1;
        let (a, lo) = self.rows[row];
        let (b, hi) = self.rows[row + 1];
        let t = ((arc - a) / (b - a)).clamp(0., 1.);
        let x = u.rem_euclid(1.) * self.sides as f32;
        let i = x as usize % self.sides;
        let j = (i + 1) % self.sides;
        let f = x.fract();
        let point = |r: usize, c: usize| self.points[r * self.sides + c];
        let (p, q, r, s) = (
            point(row, i),
            point(row, j),
            point(row + 1, i),
            point(row + 1, j),
        );
        let (p, plane) = if f + t <= 1. {
            (p + (q - p) * f + (r - p) * t, (q - p).cross(r - p))
        } else {
            (
                s + (q - s) * (1. - t) + (r - s) * (1. - f),
                (r - s).cross(q - s),
            )
        };
        let axis = (hi.p - lo.p) / (b - a);
        let outward = (p - blend(lo.p, hi.p, t)).normalize_or_zero();
        let du = axis.cross(outward).normalize_or_zero();
        let n = (outward + axis * ((lo.r - hi.r) / (b - a))).normalize_or_zero();
        Sample {
            p,
            n,
            du,
            plane: plane.normalize_or_zero(),
        }
    }

    pub(super) fn grow(
        &self,
        model: &mut Model,
        id: u64,
        check: &impl Fn() -> Result<(), Error>,
    ) -> Result<(), Error> {
        let (radius, last) = if let Some(exit) = self.root_exit {
            let r = self.rows.iter().map(|(_, r)| r.r).fold(0., f32::max);
            if r < 0.056 {
                return Ok(());
            }
            (
                r,
                (exit + (r * 5.).clamp(0.45, 1.02)).min(self.rows.last().unwrap().0),
            )
        } else {
            let radius = self.rows.iter().find(|r| r.1.p.y() >= 1.3).unwrap().1.r;
            let last = self
                .rows
                .iter()
                .find(|(_, r)| r.p.y() > 6.85 || r.r < 0.05)
                .unwrap_or_else(|| self.rows.last().unwrap())
                .0;
            (radius, last)
        };
        let grid = Grid {
            columns: 2 * (radius * TAU / 0.0146).round().clamp(24., 155.) as usize,
            rows: (last / STEP).floor() as usize,
            tile: false,
        };
        if self.root_exit.is_none()
            && let Some(chart) = &mut model.topology.chart
        {
            use game::Chart;
            chart.weather.reserve(Chart::WIDTH * Chart::HEIGHT);
            for y in 0..Chart::HEIGHT {
                if y.is_multiple_of(64) {
                    check()?;
                }
                let arc = chart.arc(y);
                for x in 0..Chart::WIDTH {
                    let u = (x as f32 + 0.5) / Chart::WIDTH as f32;
                    chart.weather.push(self.weather(id, u, arc));
                }
            }
        }
        let cylinder = Cylinder { grid, id };
        let heights: Vec<_> = (0..grid.rows)
            .map(|j| {
                self.rows[self.rows.partition_point(|r| r.0 < j as f32 * STEP)]
                    .1
                    .p
                    .y()
            })
            .collect();
        // Prescribe a smaller relative increment on wider trunks. Local
        // adhesion varies along the grain and weakens on the upper stem.
        let radial_growth = (0.026 / radius).clamp(0.086, 0.093);
        let mut cells = fracture::grow(
            grid,
            id,
            radial_growth,
            2,
            |i| {
                let u = (i % grid.columns) as f32 / grid.columns as f32;
                let h = heights[i / grid.columns];
                let uv = [u, h * 0.1];
                1.53 * (1.04 - 0.129 * h
                    + 0.274 * bark::noise(uv, 9, 14)
                    + 0.084 * bark::noise(uv, 21, 29))
                .max(0.068)
            },
            check,
        )?;
        check()?;
        if let Some(exit) = self.root_exit {
            // Exposed buttresses retain the lower stem's scales. Break up
            // their ends along the grain and leave buried rootlets bare.
            for (i, c) in cells.iter_mut().enumerate() {
                if c.island == 0 {
                    continue;
                }
                let arc = i.div_euclid(grid.columns) as f32 * STEP;
                let u = (i % grid.columns) as f32 / grid.columns as f32;
                let loss = (arc - exit) / (last - exit);
                let site = self.sample(u, arc);
                let tip =
                    0.82 + 0.46 * bark::noise([u, arc], 9, 2) + 0.1 * bark::noise([u, arc], 29, 6);
                if arc < 0.55 * exit || loss > tip || site.p.y() < -0.04 || site.n.y() < -0.37 {
                    c.island = 0;
                }
            }
        }
        // Reserve an empty ring at each end for the closing contours.
        for i in 0..grid.columns {
            cells[i].island = 0;
            cells[grid.len() - 1 - i].island = 0;
        }
        cylinder.emit(self, &cells, model, check)
    }
}

const STEP: f32 = 0.0180;

struct Cylinder {
    grid: Grid,
    id: u64,
}

impl Cylinder {
    // Place both sides of each fracture in one distorted material chart.
    // Keep unwrapped x while building a scale straddling the seam.
    fn site(&self, i: usize, origin: usize) -> [f32; 2] {
        let w = self.grid.columns;
        let delta = (i % w + w + w / 2 - origin % w) % w;
        [
            (origin % w + delta) as f32 - (w / 2) as f32,
            self.grid.site(i)[1],
        ]
    }

    fn warp(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let arc = y * STEP;
        let w = self.grid.columns as f32;
        let uv = [x / w, arc * 0.1];
        let n = (self.grid.columns / 10) as i32;
        // The grain wanders longitudinally. Adjacent fibres do not all
        // contract by the same amount across a transverse crack.
        let slip = 0.029 * bark::noise(uv, n, 21)
            + 0.0092 * bark::noise(uv, n * 2, 12)
            + 0.0033 * bark::noise(uv, n * 6, 26);
        let t = arc + (arc / 0.19).min(1.) * slip;
        let fine = [uv[0], t * 0.1];
        let u = uv[0]
            + (3.1 * bark::noise(fine, n, 25)
                + 0.80 * bark::noise(fine, 2 * n, 98)
                + 0.29 * bark::noise(fine, 4 * n, 326))
                / w;
        let v = t + 0.0023 * bark::noise([u, t], 8 * n, 16);
        let drift = scar(self.id, u, v).drift;
        [u + drift[0], v + drift[1]]
    }

    // The older layer can hide part of a younger island. Mesh each
    // *connected visible* remnant separately and leave small chips to the
    // normal map. There must be a real attached core under every free lip.
    fn emit(
        &self,
        bed: &Bed,
        cells: &[Cell],
        model: &mut Model,
        check: &impl Fn() -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut seen = vec![false; cells.len()];
        let mut group = Vec::new();
        let mut corners = vec![None; cells.len()];
        for i in 0..cells.len() {
            if seen[i] || cells[i].island == 0 {
                continue;
            }
            seen[i] = true;
            group.clear();
            group.push(i);
            let mut k = 0;
            while k < group.len() {
                for j in self.grid.neighbours(group[k]) {
                    if !seen[j] && cells[j].island == cells[i].island {
                        seen[j] = true;
                        group.push(j);
                    }
                }
                k += 1;
            }
            if group.len() < 7 || group.iter().filter(|&&p| !cells[p].loose).count() < 3 {
                continue;
            }
            check()?;
            let plate = Plate::new(self, bed, &group, cells);
            let part = model.mesh_index(Surface::OuterBark);
            let mesh = &mut model.parts[part].mesh;
            let start = mesh.indices.len();
            let first = mesh.vertices.len();
            let sites = plate.build(self, bed, cells, &group, &mut corners, mesh);
            if let Some(chart) = &mut model.topology.chart {
                chart.sheet(bed.root_slot, mesh, first, start, &sites);
            }
            model.topology.plate(part, start..mesh.indices.len());
            for &j in &group {
                corners[j] = None;
            }
            model.counts.bark_plates += 1;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Corner {
    face: u32,
    rim: [u32; 6],
}

struct Plate {
    depth: f32,
    basal: f32,
    curvature: f32,
    lip: f32,
    wear: f32,
    anchors: Vec<[f32; 2]>,
    center: [f32; 2],
    shift: [f32; 2],
    pitch: f32,
}

impl Plate {
    fn new(cylinder: &Cylinder, bed: &Bed, group: &[usize], cells: &[Cell]) -> Self {
        let id = seed(cylinder.id, group[0]);
        let mut center = [0., 0.];
        let mut anchors = Vec::new();
        let mut age = 0.;
        for &i in group {
            let p = cylinder.site(i, group[0]);
            center[0] += p[0];
            center[1] += p[1];
            if !cells[i].loose {
                anchors.push(p);
            }
            age += cells[i].weathering();
        }
        let center = center.map(|v| v / group.len() as f32);
        // Prefer the released side of an asymmetric attachment. Leave
        // direction to local grain only when the support is centred.
        let support = anchors.iter().map(|p| p[0]).sum::<f32>() / anchors.len() as f32;
        let lip = (center[0] - support + 0.72 * signed(id, 18)).signum();
        let arc = center[1] * STEP;
        let ring = bed.rows[bed.rows.partition_point(|r| r.0 < arc)].1;
        let exposure = age / group.len() as f32;
        let site = [center[0] / cylinder.grid.columns as f32, arc * 0.1];
        let shelter = 0.238 * bark::noise(site, 8, 12) + 0.145 * signed(id, 11);
        let weather = (exposure * (1.065 - ring.p.y() * 0.139 + shelter)).clamp(0., 1.);
        let remnant = if bed.root_exit.is_some() {
            0.
        } else {
            let upper = ((ring.p.y() - 1.7) / 1.7).clamp(0., 1.);
            upper * bed.weather(cylinder.id, site[0], arc).grey
        };
        let loss = (1.42 * bark::noise(site, 8, 27) + 0.27 * signed(id, 14)).clamp(0., 1.);
        let depth = (0.00082 + 0.00178 * weather) * (0.65 + 0.69 * unit(id, 7));
        // Older cork near the foot stays wider and builds up in thickness.
        // Use the actual elevation, including for roots running sideways.
        // One value per sheet keeps its outline coherent through the bend.
        let t = (1. - ring.p.y() / 3.2).clamp(0., 1.);
        let basal = t * t * (3. - 2. * t);
        Self {
            depth,
            basal,
            curvature: (13. + 46. * unit(id, 8).powi(2)) * (0.6 + 0.4 * exposure),
            lip,
            wear: (0.165 + 0.082 * (1. - weather) + 0.21 * loss)
                * (1. - basal * (1.25 - 0.41 * basal)),
            anchors,
            center,
            shift: [
                (0.20
                    + (arc * 0.096).min(0.17)
                    + 0.28 * (1. - weather)
                    + 0.107 * signed(id, 9)
                    + 0.28 * loss
                    - 0.44 * remnant)
                    .clamp(0.09, 0.815),
                unit(id, 6),
            ],
            pitch: ring.r * TAU / cylinder.grid.columns as f32,
        }
    }

    // A strip released over length d follows an arc of spontaneous
    // curvature k. Limit long unsupported tips before they fold over.
    fn lift(&self, [x, y]: [f32; 2]) -> f32 {
        let d2 = self
            .anchors
            .iter()
            .map(|&[a, b]| ((x - a) * self.pitch).powi(2) + ((y - b) * STEP).powi(2))
            .fold(f32::INFINITY, f32::min);
        let angle = (d2.sqrt() * self.curvature).min(1.26);
        ((1. - angle.cos()) / self.curvature).min(0.011)
    }

    fn build(
        &self,
        cylinder: &Cylinder,
        bed: &Bed,
        cells: &[Cell],
        group: &[usize],
        corners: &mut [Option<Corner>],
        mesh: &mut Mesh,
    ) -> Vec<[f32; 2]> {
        let first = mesh.vertices.len() as u32;
        let start = mesh.indices.len();
        // There is one material sample per front/back pair. Extra vertices
        // along chipped rims are never fitted as interior faces.
        let mut sites = Vec::with_capacity(group.len() * 2);
        for &i in group {
            let c = cells[i];
            let p = cylinder.site(i, group[0]);
            let mut pair = |site: [f32; 2], edge: bool| {
                let dx = site[0] - self.center[0];
                let [u, arc] = cylinder.warp([
                    site[0] - dx * self.wear,
                    site[1] - (0.038 - 0.023 * self.basal) * (site[1] - self.center[1]),
                ]);
                let hit = bed.sample(u, arc);
                let release = if c.loose {
                    (0.55 + 0.42 * self.lip * dx).clamp(0., 1.)
                } else {
                    0.
                };
                let lift = if c.loose {
                    self.lift(site) * (0.12 + 0.88 * release * release)
                } else {
                    0.
                };
                // Both surfaces meet at a paper-thin rim. Free lips
                // rise together. The back of the bonded core stays buried.
                let height = if edge {
                    let sink = if c.loose {
                        0.11
                    } else {
                        0.15 + 0.50 * unit(cylinder.id, i as u64)
                    };
                    // Keep the bevel visible down to the floor of the cleft
                    // even on the thickest sheets. Still bury bonded tips.
                    // The detached lip thins from below and turns up past
                    // the outer face. Do not raise the whole perimeter.
                    let thickness = self.depth + 0.0033 * self.basal;
                    let roll = release * release * (thickness + 0.0035) * (lift / 0.002).min(1.);
                    [lift + roll - self.depth * sink * (1. - 0.70 * self.basal); 2]
                } else {
                    let margin = cylinder
                        .grid
                        .neighbours(i)
                        .iter()
                        .filter(|&&j| cells[j].island != c.island)
                        .count();
                    let taper = if c.loose { 0.032 } else { 0.067 };
                    // Thicken the outside only. Moving the back or increasing
                    // curl here would detach the plate from its supporting bed.
                    let face = (self.depth + 0.0033 * self.basal)
                        * (1. - taper * margin as f32 + 0.11 * signed(cylinder.id, i as u64));
                    [lift + face, lift - 0.00079]
                };
                let s = self.shift[0] + (site[0] - self.center[0]) * self.pitch / 0.307;
                let t = (site[1] - self.center[1]) * STEP / 0.527;
                let index = mesh.vertices.len() as u32;
                for (h, side) in height.into_iter().zip([1., -1.]) {
                    mesh.vertices.push(vertex(
                        hit.p + hit.n * h,
                        hit.n * side,
                        hit.du,
                        [s, self.shift[1] + side * t],
                        1.,
                    ));
                }
                sites.push([u, arc]);
                index
            };
            let face = pair(p, false);
            let mut rim = [0; 6];
            for (d, j) in cylinder.grid.neighbours(i).into_iter().enumerate() {
                if cells[j].island == c.island {
                    continue;
                }
                let [x, y] = [
                    [1., 0.5],
                    [0., 1.],
                    [-1., 0.5],
                    [-1., -0.5],
                    [0., -1.],
                    [1., -0.5],
                ][d];
                let slip = x * c.slip[0] + y * c.slip[1];
                let f =
                    (0.275 + 0.58 * slip + 0.126 * signed(i as u64, d as u64)).clamp(0.130, 0.448);
                // Retain a slit between the two edges of each fracture.
                let f = f + (0.47 - f) * self.basal * (1.22 - 0.35 * self.basal);
                let q = [p[0] + f * x, p[1] + f * y];
                rim[d] = pair(q, true);
            }
            corners[i] = Some(Corner { face, rim });
        }
        // Insert the bend before the chipped vertices, while the UV chart
        // still has one site per vertex pair.
        let mut bends = std::collections::BTreeMap::new();
        for &i in group {
            let Corner { face, rim } = corners[i].unwrap();
            if cells[i].loose {
                for end in rim.into_iter().filter(|&end| end != 0) {
                    if let Some(k) = bend(mesh, face, end) {
                        let site = |i| sites[((i - first) / 2) as usize];
                        let [a, b] = [face, end].map(site);
                        sites.push([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]);
                        bends.insert((face, end), k);
                    }
                }
            }
        }
        for &i in group {
            contour(i, cylinder.grid, corners, mesh);
        }
        fit_face(
            bed,
            &mut mesh.vertices[first as usize..],
            &mesh.indices[start..],
            first,
            &sites,
        );
        if !bends.is_empty() {
            // A clipped triangle starts at the core and has up to two
            // outgoing spokes. Both neighbours share each new bend.
            for k in (start..mesh.indices.len()).step_by(6) {
                let [p, mut q, mut r] = [mesh.indices[k], mesh.indices[k + 1], mesh.indices[k + 2]];
                if let Some(&mid) = bends.get(&(p, q)) {
                    triangle(mesh, mid, q, r);
                    q = mid;
                }
                if let Some(&mid) = bends.get(&(p, r)) {
                    triangle(mesh, mid, q, r);
                    r = mid;
                }
                mesh.indices[k..k + 6].copy_from_slice(&[p, q, r, p + 1, r + 1, q + 1]);
            }
        }
        shade(
            &mut mesh.vertices[first as usize..],
            &mesh.indices[start..],
            first,
            self.basal,
        );
        sites
    }
}

// Add a curved profile only where a tip rises visibly above its face.
// Bend both sides by the same amount to preserve the taper to zero.
fn bend(mesh: &mut Mesh, face: u32, end: u32) -> Option<u32> {
    let a = mesh.vertices[face as usize];
    let b = mesh.vertices[end as usize];
    let n = (a.normal + b.normal).normalize_or_zero();
    let rise = (b.position - a.position).dot(n);
    if rise < 0.002 {
        return None;
    }
    let mid = mesh.vertices.len() as u32;
    for side in 0..2 {
        let mut v = mesh.vertices[face as usize + side];
        let tip = mesh.vertices[end as usize + side];
        v.position = blend(v.position, tip.position, 0.5) - n * (0.22 * rise);
        v.uv = std::array::from_fn(|j| (v.uv[j] + tip.uv[j]) * 0.5);
        mesh.vertices.push(v);
    }
    Some(mid)
}

fn triangle(mesh: &mut Mesh, p: u32, q: u32, r: u32) {
    mesh.indices.extend([p, q, r, p + 1, r + 1, q + 1]);
}

// Long, exposed cuts fray partway back along a fibre. Interpolate both
// sides of the same notch inside the triangle so even an acute, curling
// edge cannot flip its UVs or open a gap between the front and back.
fn fray(mesh: &mut Mesh, core: u32, a: u32, b: u32, id: u64) {
    let [p, q, r] = [core, a, b].map(|k| mesh.vertices[k as usize].position);
    if q.distance_squared(r) < (0.008 + 0.0044 * unit(id, 1)).powi(2) {
        triangle(mesh, core, a, b);
        return;
    }
    let t = 0.23 + 0.54 * unit(id, 2);
    let bite = 0.087 + 0.31 * unit(id, 3).powi(2);
    let mid = blend(q, r, t);
    let point = blend(
        mid,
        blend(p, mesh.vertices[core as usize + 1].position, 0.63),
        bite,
    );
    let i = mesh.vertices.len() as u32;
    for side in 0..2 {
        let [u, v, w] = [core, a, b].map(|j| mesh.vertices[j as usize + side].uv);
        let mut tip = mesh.vertices[a as usize + side];
        tip.position = point;
        tip.uv = std::array::from_fn(|k| u[k] * bite + (v[k] * (1. - t) + w[k] * t) * (1. - bite));
        mesh.vertices.push(tip);
    }
    triangle(mesh, core, a, i);
    triangle(mesh, core, i, b);
}

// Clip each triangle against the connected sheet. A lone surviving
// site gives a triangle, two give a quadrilateral. The back ends at
// the same edge with mirror reversed UVs and separate shading.
fn contour(i: usize, grid: Grid, corners: &[Option<Corner>], mesh: &mut Mesh) {
    let c = corners[i].unwrap();
    let adjacent = grid.neighbours(i);
    for d in 0..6 {
        let e = (d + 1) % 6;
        let key = seed(i as u64, d);
        match (corners[adjacent[d]], corners[adjacent[e]]) {
            (None, None) => fray(mesh, c.face, c.rim[d], c.rim[e], key),
            (Some(a), None) => {
                triangle(mesh, c.face, a.face, c.rim[e]);
                fray(mesh, a.face, a.rim[(d + 2) % 6], c.rim[e], key);
            }
            (Some(a), Some(b)) if d < 2 => triangle(mesh, c.face, a.face, b.face),
            _ => {} // Emitted at another corner.
        }
    }
}

// Fit the interior to the triangles the viewer sees under the sheets,
// including the flare and healed collars. Use the local triangle's plane:
// radial estimates miss steep buttresses. Never move the shared rim.
fn fit_face(bed: &Bed, vertices: &mut [Vertex], indices: &[u32], first: u32, sites: &[[f32; 2]]) {
    for tri in indices.as_chunks::<6>().0 {
        let [i, j, k] = [tri[0], tri[1], tri[2]].map(|i| (i - first) as usize);
        if [i, j, k]
            .iter()
            .any(|&n| vertices[n].position == vertices[n + 1].position)
        {
            continue;
        }
        let [a, b, c] = [i, j, k].map(|n| sites[n / 2]);
        let hit = bed.sample((a[0] + b[0] + c[0]) / 3., (a[1] + b[1] + c[1]) / 3.);
        let center = (vertices[i].position + vertices[j].position + vertices[k].position) / 3.;
        let delta = (hit.p - center).dot(hit.plane) + 0.00086;
        if delta > 0. {
            for n in [i, j, k] {
                vertices[n].position += hit.plane * delta;
            }
        }
    }
}

fn shade(vertices: &mut [Vertex], indices: &[u32], first: u32, basal: f32) {
    let triangles = || {
        indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|tri| tri.map(|i| (i - first) as usize))
    };
    for v in &mut *vertices {
        v.normal = Vec3::ZERO;
    }
    for tri in triangles() {
        let [a, b, c] = tri.map(|i| vertices[i].position);
        let n = (b - a).cross(c - a).normalize_or_zero();
        let sides = [(b - a), (c - b), (a - c)].map(Vec3::normalize_or_zero);
        for k in 0..3 {
            let angle = (-sides[k].dot(sides[(k + 2) % 3])).clamp(-1., 1.).acos();
            vertices[tri[k]].normal += n * angle;
        }
    }
    for v in &mut *vertices {
        v.normal = v.normal.normalize_or_zero();
    }
    // Each rim closes to zero thickness. Shade the rolled cut as a
    // narrow bevel, using the outward normal of the free edge.
    for pair in indices.as_chunks::<6>().0 {
        let tri = [pair[0], pair[1], pair[2]].map(|x| (x - first) as usize);
        for d in 0..3 {
            let (a, b) = (tri[d], tri[(d + 1) % 3]);
            if vertices[a].position != vertices[a + 1].position
                || vertices[b].position != vertices[b + 1].position
            {
                continue;
            }
            let along = vertices[b].position - vertices[a].position;
            let inwards = vertices[tri[(d + 2) % 3]].position - vertices[a].position;
            let cut = along.cross(along.cross(inwards)).normalize_or_zero();
            for k in [a, b, a + 1, b + 1] {
                vertices[k].normal += cut * (0.20 + 0.35 * basal);
            }
        }
    }
    for v in &mut *vertices {
        v.normal = v.normal.normalize_or_zero();
    }
    limit_folds(vertices, triangles);
    refit_tangents(vertices);
}

pub(super) fn refit_tangents(vertices: &mut [Vertex]) {
    for v in vertices {
        let [x, y, z, sign] = v.tangent;
        v.tangent = tangent_frame(v.normal, Vec3::new(x, y, z), sign);
    }
}

/// Keep normals on the visible side of narrow cuts, both on the
/// underlying sweep and on curled flakes. Only modify affected frames.
pub(super) fn limit_folds<I: Iterator<Item = [usize; 3]>>(
    vertices: &mut [Vertex],
    triangles: impl Fn() -> I,
) -> bool {
    // Limit the smoothing across acute folds. Project the three normals
    // toward their common face if their interpolant would point inside.
    // A sharp tip may put two neighbouring faces almost back to back.
    // Reduce the correction there to avoid overshooting on alternate passes.
    for pass in 0..24 {
        let mut adjusted = false;
        let (limit, target) = match pass {
            0..6 => (0.04, 0.18),
            6..18 => (0.04, 0.05),
            _ => (0.006, 0.009),
        };
        for tri in triangles() {
            let [a, b, c] = tri.map(|i| vertices[i].position);
            let n = (b - a).cross(c - a).normalize_or_zero();
            let [u, v, w] = tri.map(|i| vertices[i].normal);
            let alignment = (u + v + w).dot(n) / 3.;
            if alignment < limit {
                let shift = target - alignment;
                for i in tri {
                    vertices[i].normal = (vertices[i].normal + n * shift).normalize_or_zero();
                }
                adjusted = true;
            }
        }
        if !adjusted {
            return pass > 0;
        }
    }
    true
}
