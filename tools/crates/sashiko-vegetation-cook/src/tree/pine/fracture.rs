//! A triangular spring network in material space. Cork grains run
//! along the axis and are staggered by half a spacing between fibres.
use super::{seed, unit};

#[derive(Clone, Copy)]
pub(super) struct Grid {
    pub columns: usize,
    pub rows: usize,
    /// A material tile repeats vertically. A stem has two free ends.
    pub tile: bool,
}

impl Grid {
    pub fn len(self) -> usize {
        self.columns * self.rows
    }

    // Axial grain is along Y. Order begins with the upper right edge,
    // then up, then upper left. The other three point back along them.
    pub fn neighbours(self, i: usize) -> [usize; 6] {
        let w = self.columns;
        let x = i % w;
        let up = |p: usize| {
            if p + w < self.len() {
                p + w
            } else {
                p + w - self.len()
            }
        };
        let down = |p: usize| if p >= w { p - w } else { p + self.len() - w };
        let left = if x == 0 { i + w - 1 } else { i - 1 };
        let right = if x + 1 == w { i + 1 - w } else { i + 1 };
        if x.is_multiple_of(2) {
            [right, up(i), left, down(left), down(i), down(right)]
        } else {
            [up(right), up(i), up(left), left, down(i), right]
        }
    }

    pub fn site(self, i: usize) -> [f32; 2] {
        let x = i % self.columns;
        [x as f32, (i / self.columns) as f32 + 0.5 * (x % 2) as f32]
    }
}

// Epochs are relative exposure times, independent of the integration step.
const STEPS: u8 = 16;
pub(super) const NOW: u8 = 24;

#[derive(Clone, Copy, Default)]
struct Point {
    slip: [f32; 2],
    // Store each undirected spring once, at its lower endpoint.
    cut: [bool; 3],
    // Zero while attached, then the first epoch without adhesion.
    loose: u8,
}

struct Strength {
    tension: [f32; 3],
    bond: f32,
}

struct Sheet {
    points: Vec<Point>,
    links: Vec<[usize; 6]>,
}

// Rest directions in an equilateral material grid. The mesh will
// stretch this space along the grain and wrap it around the stem.
const DIR: [[f32; 2]; 3] = [[0.8660254, 0.5], [0., 1.], [-0.8660254, 0.5]];

// A broad flake has stronger fibres inside it and weak interfaces
// between neighbouring bundles. Vary the *breaking load*, leaving the
// growth solver to decide which bonds open and which edges stay attached.
fn bundle(grid: Grid, key: u64, i: usize) -> u64 {
    let [x, y] = grid.site(i);
    let count = (grid.columns as f32 / 5.).round().max(1.) as i32;
    let u = x * count as f32 / grid.columns as f32;
    let v = y / 8.;
    let mut distance = f32::INFINITY;
    let mut best = 0;
    for row in v.round() as i32 - 1..=v.round() as i32 + 1 {
        for col in u.round() as i32 - 1..=u.round() as i32 + 1 {
            let id =
                super::mix(key ^ ((col.rem_euclid(count) as u64 + 1) << 32) ^ row as u32 as u64);
            let dx = col as f32 - u + super::signed(id, 1) * 0.44;
            let dy = row as f32 - v + super::signed(id, 2) * 0.44;
            let d = dx * dx + dy * dy;
            if d < distance {
                (best, distance) = (id, d);
            }
        }
    }
    best
}

impl Sheet {
    fn grow<E>(
        grid: Grid,
        key: u64,
        expansion: f32,
        birth: u8,
        adhesion: impl Fn(usize) -> f32,
        check: &impl Fn() -> Result<(), E>,
    ) -> Result<Self, E> {
        let links: Vec<_> = (0..grid.len()).map(|i| grid.neighbours(i)).collect();
        let mut points = vec![Point::default(); grid.len()];
        if !grid.tile {
            for i in grid.len() - grid.columns..grid.len() {
                for (cut, &j) in points[i].cut.iter_mut().zip(&links[i]) {
                    *cut = j < grid.columns;
                }
            }
        }
        let mut strengths: Vec<_> = (0..grid.len())
            .map(|i| {
                let id = seed(key, i);
                Strength {
                    tension: [
                        0.039 + 0.048 * unit(id, 1),
                        0.035 + 0.041 * unit(id, 2),
                        0.039 + 0.048 * unit(id, 3),
                    ],
                    bond: (0.14 + 0.18 * unit(id, 4)) * adhesion(i),
                }
            })
            .collect();
        if !grid.tile {
            let grain: Vec<_> = (0..grid.len()).map(|i| bundle(grid, key, i)).collect();
            for (i, strength) in strengths.iter_mut().enumerate() {
                for (dir, limit) in strength.tension.iter_mut().enumerate() {
                    *limit *= if grain[i] == grain[links[i][dir]] {
                        1.18
                    } else {
                        0.676
                    };
                }
            }
        }
        let mut force = vec![[0.; 2]; grid.len()];
        let mut cuts = Vec::new();
        let mut sheet = Self { points, links };
        for step in 1..=STEPS {
            check()?;
            let time =
                birth + ((u16::from(NOW - birth) * u16::from(step)) / u16::from(STEPS)) as u8;
            // Expansion stretches the hoop. Drying shortens the natural
            // length along the fibres. Resolve both strains along each
            // spring. Diagonal links have squared direction (3/4, 1/4).
            let hoop = expansion * f32::from(step) / f32::from(STEPS);
            const DRYING: f32 = 0.445;
            let diagonal = hoop * (0.75 + 0.25 * DRYING);
            let strain = [diagonal, hoop * DRYING, diagonal];
            sheet.relax(&strengths, strain, &mut force, &mut cuts);
            sheet.detach(&mut strengths, time);
        }
        Ok(sheet)
    }

    // The two triangles sharing this link have four other edges.
    // A crack reaching either triangle concentrates stress at the link.
    fn crack_tip(&self, i: usize, j: usize, a: usize) -> bool {
        let p = &self.points;
        if a == 1 {
            let [right, _, left, ..] = self.links[i];
            p[i].cut[0] || p[i].cut[2] || p[right].cut[2] || p[left].cut[0]
        } else {
            let opposite = 2 - a;
            let below = self.links[j][4];
            p[i].cut[1] || p[j].cut[opposite] || p[below].cut[opposite] || p[below].cut[1]
        }
    }

    fn relax(
        &mut self,
        strengths: &[Strength],
        strain: [f32; 3],
        force: &mut [[f32; 2]],
        cuts: &mut Vec<(usize, usize)>,
    ) {
        // Resolve all spring forces against the same positions. Break
        // links in batches after each pair of relaxation passes, so a
        // crack cannot run to the end of a row in a single sweep.
        for pass in 0..8 {
            for (f, p) in force.iter_mut().zip(&self.points) {
                let k = if p.loose > 0 { 0. } else { -0.084 };
                *f = [k * p.slip[0], k * p.slip[1]];
            }
            for (i, p) in self.points.iter().enumerate() {
                for a in 0..3 {
                    if p.cut[a] {
                        continue;
                    }
                    let j = self.links[i][a];
                    let q = &self.points[j];
                    let [x, y] = DIR[a];
                    let du = q.slip[0] - p.slip[0];
                    let dv = q.slip[1] - p.slip[1];
                    let load = strain[a] + x * du + y * dv;
                    force[i][0] += x * load;
                    force[i][1] += y * load;
                    force[j][0] -= x * load;
                    force[j][1] -= y * load;
                    if pass % 2 == 1 {
                        let shear = (y * du - x * dv).abs();
                        let limit = strengths[i].tension[a]
                            * if self.crack_tip(i, j, a) { 0.43 } else { 1. };
                        if load + 0.15 * shear > limit {
                            cuts.push((i, a));
                        }
                    }
                }
            }
            for (i, a) in cuts.drain(..) {
                self.points[i].cut[a] = true;
            }
            for (p, f) in self.points.iter_mut().zip(&*force) {
                p.slip[0] += 0.29 * f[0];
                p.slip[1] += 0.29 * f[1];
            }
        }
    }

    // The edge of a crack dries and loses adhesion first. Record the
    // first irreversible loss. Subsequent passes leave it free to slip.
    fn detach(&mut self, strengths: &mut [Strength], time: u8) {
        for (i, (p, s)) in self.points.iter().zip(&mut *strengths).enumerate() {
            if (0..3).any(|a| p.cut[a] || self.points[self.links[i][a + 3]].cut[a]) {
                s.bond *= 0.91;
            }
        }
        for (p, s) in self.points.iter_mut().zip(strengths) {
            let [u, v] = p.slip;
            if p.loose == 0 && u * u + v * v > s.bond * s.bond {
                p.loose = time;
            }
        }
    }

    // Flood along intact springs, including the connection across U=0.
    // Reuse the queue for each component.
    fn islands(&self, mut visit: impl FnMut(&[usize])) {
        let mut used = vec![false; self.points.len()];
        let mut group = Vec::new();
        for i in 0..used.len() {
            if used[i] {
                continue;
            }
            used[i] = true;
            group.clear();
            group.push(i);
            let mut k = 0;
            while k < group.len() {
                let n = group[k];
                for (a, j) in self.links[n].into_iter().enumerate() {
                    let start = if a < 3 { n } else { j };
                    if !used[j] && !self.points[start].cut[a % 3] {
                        used[j] = true;
                        group.push(j);
                    }
                }
                k += 1;
            }
            visit(&group);
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Cell {
    /// Zero denotes the continuous, youngest wood-facing layer.
    pub island: usize,
    pub layer: u8,
    pub exposed: u8,
    pub loose: bool,
    pub slip: [f32; 2],
}

impl Cell {
    pub fn weathering(self) -> f32 {
        f32::from(NOW - self.exposed) / f32::from(NOW)
    }
}

/// Resolve the stack from its oldest surface inward. Each cohort has its
/// own cracks. Sites vacated by a shed island expose the next younger
/// layer. Keep that date even if several layers fall in quick succession.
pub(super) fn grow<E>(
    grid: Grid,
    key: u64,
    expansion: f32,
    layers: u8,
    strength: impl Fn(usize) -> f32,
    check: &impl Fn() -> Result<(), E>,
) -> Result<Vec<Cell>, E> {
    let mut cells = vec![Cell::default(); grid.len()];
    let mut count = 0;
    let mut failures = Vec::new();
    for layer in 0..layers {
        let age = f32::from(layer);
        let sheet = Sheet::grow(
            grid,
            seed(key, layer as usize),
            expansion * (1. - 0.063 * age),
            layer * 4,
            |i| strength(i) * (1. - 0.18 * age),
            check,
        )?;
        sheet.islands(|group| {
            // Once a sufficient fraction of its interlayer bonds have
            // failed, shed the entire flake, including any surviving core.
            failures.clear();
            failures.extend(
                group
                    .iter()
                    .map(|&i| sheet.points[i].loose)
                    .filter(|&t| t > 0),
            );
            let critical = (group.len() * 49).div_ceil(100);
            let release = if failures.len() >= critical {
                *failures.select_nth_unstable(critical - 1).1
            } else {
                0
            };
            count += 1;
            for &i in group {
                let c = &mut cells[i];
                if c.island != 0 {
                    continue;
                }
                if release != 0 {
                    c.exposed = c.exposed.max(release);
                } else {
                    let p = sheet.points[i];
                    c.layer = layers - layer;
                    c.island = count;
                    c.slip = p.slip;
                    c.loose = p.loose != 0;
                }
            }
        });
    }
    Ok(cells)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uninterrupted() -> Result<(), std::convert::Infallible> {
        Ok(())
    }

    const TILE: Grid = Grid {
        columns: 48,
        rows: 36,
        tile: true,
    };

    #[test]
    fn the_same_spring_reaches_each_end_through_the_periodic_seam() {
        for i in 0..TILE.len() {
            for (d, k) in TILE.neighbours(i).into_iter().enumerate() {
                assert_eq!(TILE.neighbours(k)[(d + 3) % 6], i);
            }
        }
        let tube = Grid {
            tile: false,
            ..TILE
        };
        let sheet = Sheet::grow(tube, 42, 0., 0, |_| 1., &uninterrupted).unwrap();
        for (i, point) in sheet.points.iter().enumerate() {
            for d in 0..3 {
                let j = sheet.links[i][d];
                assert_eq!(point.cut[d], tube.site(j)[1] < tube.site(i)[1]);
            }
        }
    }

    #[test]
    fn a_new_edit_can_interrupt_a_growing_layer() {
        let step = std::cell::Cell::new(0);
        let check = || {
            step.set(step.get() + 1);
            if step.get() == 3 {
                Err(crate::Error::Cancelled)
            } else {
                Ok(())
            }
        };
        let result = grow(TILE, 42, 0.09, 2, |_| 1., &check);
        assert!(matches!(result, Err(crate::Error::Cancelled)));
        assert_eq!(step.get(), 3);
    }

    #[test]
    fn strain_splits_the_sheet_and_interlayer_strength_controls_shedding() {
        let count = |s: &Sheet| {
            let mut n = 0;
            s.islands(|_| n += 1);
            n
        };
        let still = Sheet::grow(TILE, 7, 0., 0, |_| 1., &uninterrupted).unwrap();
        assert_eq!(count(&still), 1);
        assert!(
            still
                .points
                .iter()
                .all(|p| p.slip == [0.; 2] && p.loose == 0)
        );
        let stressed = Sheet::grow(TILE, 7, 0.09, 0, |_| 1., &uninterrupted).unwrap();
        assert!(count(&stressed) > 10);
        assert!(stressed.points.iter().any(|p| p.loose != 0));
        let fraction = |bond| {
            let cells = grow(TILE, 7, 0.09, 2, |_| bond, &uninterrupted).unwrap();
            cells.iter().filter(|c| c.layer == 0).count()
        };
        assert!(fraction(0.22) > fraction(1.1) + TILE.len() / 2);
    }

    #[test]
    fn exposing_a_younger_cohort_preserves_the_time_of_loss() {
        let adhesion = |i| 0.26 + 0.75 * (i % TILE.columns) as f32 / TILE.columns as f32;
        let old = grow(TILE, 51, 0.09, 1, adhesion, &uninterrupted).unwrap();
        let stack = grow(TILE, 51, 0.09, 3, adhesion, &uninterrupted).unwrap();
        let mut counts = [0; 4];
        for (a, b) in old.iter().zip(stack) {
            counts[b.layer as usize] += 1;
            if a.island != 0 {
                assert_eq!((b.island, b.layer, b.exposed), (a.island, 3, 0));
                assert_eq!(b.weathering(), 1.);
            } else {
                assert!(b.exposed >= a.exposed && b.exposed > 0);
                assert!((0.0..1.0).contains(&b.weathering()));
            }
        }
        assert!(counts.iter().all(|&n| n != 0), "{counts:?}");
    }
}
