//! Contact between the bed and the bottom metre of the outcrops.
//! Rasterise the hull in lattice coordinates, independently of camera and LOD.
//! A high ceiling must not flatten all the vegetation underneath.
use super::{RockField, RockKind, RockMesh, RockPose};
use crate::TerrainSnapshot;

#[derive(Default)]
struct Column {
    below: bool,
    above: bool,
}

fn span(v: [f32; 3], end: usize) -> std::ops::RangeInclusive<usize> {
    let [a, b, c] = v;
    (a.min(b).min(c).ceil() as usize)..=(a.max(b).max(c).floor() as usize).min(end)
}

#[derive(Default)]
struct Raster {
    points: Vec<[f32; 3]>,
    band: Vec<Column>,
}

impl Raster {
    fn project(&mut self, bed: &TerrainSnapshot, mesh: &RockMesh, pose: RockPose, out: &mut [u8]) {
        let grid = bed.grid();
        let [w, h] = grid.dimensions();
        self.points.clear();
        let (mut x0, mut z0, mut x1, mut z1) = (w, h, 0, 0);
        for &v in &mesh.positions {
            let p = pose.point(v);
            let [x, z] = grid.lattice([p.x(), p.z()]);
            x0 = x0.min(x.ceil() as usize);
            z0 = z0.min(z.ceil() as usize);
            x1 = x1.max(x.floor() as usize);
            z1 = z1.max(z.floor() as usize);
            self.points.push([x, z, p.y()]);
        }
        let (x1, z1) = (x1.min(w - 1), z1.min(h - 1));
        if x0 > x1 || z0 > z1 {
            return;
        }
        let stride = x1 - x0 + 1;
        self.band.clear();
        self.band
            .resize_with(stride * (z1 - z0 + 1), Column::default);
        for &face in &mesh.triangles {
            let [[ax, az, ay], [bx, bz, by], [cx, cz, cy]] = face.map(|i| self.points[i as usize]);
            let det = (bx - ax) * (cz - az) - (cx - ax) * (bz - az);
            if det.abs() < 1e-9 {
                continue;
            }
            let scale = det.recip();
            for j in span([az, bz, cz], z1) {
                for i in span([ax, bx, cx], x1) {
                    let (u, v) = (i as f32 - ax, j as f32 - az);
                    let b = (u * (cz - az) - v * (cx - ax)) * scale;
                    let c = ((bx - ax) * v - (bz - az) * u) * scale;
                    if b < -1e-5 || c < -1e-5 || b + c > 1.00001 {
                        continue;
                    }
                    let column = &mut self.band[(j - z0) * stride + i - x0];
                    let gap = ay + b * (by - ay) + c * (cy - ay) - bed.vertex([i, j]).elevation;
                    column.below |= gap <= 0.46;
                    column.above |= gap >= -0.08;
                    if column.below && column.above {
                        out[j * w + i] = 255;
                    }
                }
            }
        }
    }
}

impl RockField {
    /// A full value denotes a solid shell crossing the vertical interval
    /// from 8 cm under the ground to 46 cm above it. Thin blades and granular
    /// deposits share the same linear footprint across ownership boundaries.
    pub fn contacts(&self, bed: &TerrainSnapshot) -> Vec<u8> {
        let mut out = vec![0; bed.grid().sample_count()];
        let mut raster = Raster::default();
        for p in &self.instances {
            if p.kind != RockKind::Scree {
                raster.project(
                    bed,
                    &self.library.prototypes[p.prototype as usize].collision,
                    p.pose,
                    &mut out,
                );
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GridSpec, TerrainSample};
    use sashiko_math::Vec3;

    #[test]
    fn contact_depends_on_height_and_uses_only_the_projected_face() {
        let grid = GridSpec {
            spacing_mm: 500,
            origin: [-4, -4],
            tile_cells: 4,
            tiles: [2, 2],
        }
        .try_into()
        .unwrap();
        let bed = TerrainSnapshot::from_fn(grid, 0, |_| TerrainSample::soil(43.)).unwrap();
        let shape = RockMesh {
            positions: vec![
                Vec3::new(-1., 0., -1.),
                Vec3::new(1., 0., -1.),
                Vec3::new(1., 0., 1.),
            ],
            triangles: vec![[0, 1, 2]],
        };
        let mut raster = Raster::default();
        let mut out = vec![0; 81];
        let pose = |y| RockPose {
            center: Vec3::new(0., y, 0.),
            size: Vec3::new(1., 1., 1.),
            yaw: 0.,
            tilt: 0.,
        };
        for y in [47., 39.] {
            raster.project(&bed, &shape, pose(y), &mut out);
        }
        assert_eq!(out, [0; 81]); // different objects cannot close a gap
        raster.project(&bed, &shape, pose(43.1), &mut out);
        assert_eq!(out.iter().filter(|&&v| v > 0).count(), 15);
        assert_eq!((out[39], out[40], out[41]), (0, 255, 255));
        raster.project(
            &bed,
            &shape,
            RockPose {
                center: Vec3::new(-2., 43., -2.),
                ..pose(43.)
            },
            &mut out,
        );
        assert_eq!(out[0], 255);
    }
}
