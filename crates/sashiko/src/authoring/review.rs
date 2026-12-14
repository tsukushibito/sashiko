//! Snapshot picking for an authoring camera. Compare the actual opaque depth
//! with projected editable geometry. Keep the terrain depth separately so that
//! a human can explicitly select a slope behind a tree. No per-frame ID pass.
use glam::{Mat4, Vec3, Vec4};
use sashiko_renderer::{
    mesh::Meshes,
    pipeline::{CameraView, PipelineResult, RenderObject},
};
use serde::{Deserialize, Serialize};
use std::io::{self, Write};

/// Portable camera controls. Angles are radians except the vertical FOV.
/// Projects choose a streaming center from the eye and record it with the shot.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Viewpoint {
    pub eye: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y: f32,
    pub extent: [u32; 2],
    pub tick: u64,
    pub terrain_only: bool,
}

impl Viewpoint {
    pub fn forward(self) -> [f32; 3] {
        let (s, c) = self.yaw.sin_cos();
        let (up, horizontal) = self.pitch.sin_cos();
        [s * horizontal, up, -c * horizontal]
    }

    pub fn validate(self) -> Result<(), &'static str> {
        if self.eye.iter().all(|v| v.is_finite())
            && self.yaw.is_finite()
            && (-1.55..=1.55).contains(&self.pitch)
            && (15.0..=110.0).contains(&self.fov_y)
            && self.extent.iter().all(|&n| (64..=8192).contains(&n))
        {
            Ok(())
        } else {
            Err("invalid viewpoint")
        }
    }

    pub fn fly(&mut self, local: [f32; 3], look: [f32; 2]) {
        self.yaw = (self.yaw + look[0]) % std::f32::consts::TAU;
        self.pitch = (self.pitch + look[1]).clamp(-1.55, 1.55);
        let forward = Vec3::from_array(self.forward());
        let right = forward.cross(Vec3::Y).normalize();
        self.eye = (Vec3::from_array(self.eye)
            + right * local[0]
            + Vec3::Y * local[1]
            + forward * local[2])
            .to_array();
    }
}

const SKY: u16 = 0;
const TERRAIN: u16 = 1;
const SCENERY: u16 = 2;
const FIRST_MANUAL: u16 = 3;

struct Pixel {
    depth: f32,
    ground: f32,
    id: u16,
}

pub struct Selection {
    width: usize,
    height: usize,
    matrix: Mat4,
    pixels: Vec<Pixel>,
    projected: Vec<Vec4>,
}

impl Selection {
    /// The matrix, viewport and D32 must come from one non-jittered frame.
    pub fn new(camera: CameraView, d32: &[u8]) -> PipelineResult<Self> {
        let [width, height] = camera.extent.map(|n| n as usize);
        if width == 0
            || height == 0
            || width.checked_mul(height).and_then(|n| n.checked_mul(4)) != Some(d32.len())
        {
            return Err("depth extent mismatch".into());
        }
        let mut pixels = Vec::with_capacity(width * height);
        for &word in d32.as_chunks::<4>().0 {
            let depth = f32::from_le_bytes(word);
            if !(0.0..=1.0).contains(&depth) {
                return Err("invalid D32".into());
            }
            pixels.push(Pixel {
                depth,
                ground: 1.,
                id: if depth == 1. { SKY } else { SCENERY },
            });
        }
        Ok(Self {
            width,
            height,
            matrix: Mat4::from_cols_array_2d(&camera.camera.clip_from_world()),
            pixels,
            projected: Vec::new(),
        })
    }

    /// Call for every detailed height patch. Coarse fallback meshes are
    /// deliberately never promoted to editable terrain.
    pub fn terrain(
        &mut self,
        vertices: impl Iterator<Item = [f32; 3]>,
        faces: &[[u32; 3]],
    ) -> PipelineResult<()> {
        let matrix = self.matrix;
        self.projected.clear();
        self.projected
            .extend(vertices.map(|p| matrix * Vec3::from_array(p).extend(1.)));
        for &face in faces {
            self.face(face, TERRAIN)?;
        }
        Ok(())
    }

    /// Project rigid PBR parts of one manual placement. The project's
    /// ordered ID table maps the small per-shot ordinal back to a stable ID.
    pub fn placement(
        &mut self,
        ordinal: u16,
        meshes: &Meshes,
        parts: &[RenderObject],
    ) -> PipelineResult<()> {
        let id = FIRST_MANUAL
            .checked_add(ordinal)
            .ok_or("too many manual placements")?;
        for part in parts {
            if !part.camera_visible {
                continue;
            }
            let data = meshes.geometry(part.mesh)?;
            let stride = data.vertex_stride() as usize;
            if stride < 12 || part.pose.is_some() || part.index_range.is_some() {
                return Err("expected whole rigid mesh with xyz at byte zero".into());
            }
            let m = self.matrix * Mat4::from_cols_array_2d(&part.transform.columns());
            self.projected.clear();
            self.projected
                .extend(data.vertex_bytes().chunks_exact(stride).map(|v| {
                    let [x, y, z] = words(&v[..12]).map(f32::from_bits);
                    m * Vec4::new(x, y, z, 1.)
                }));
            for triangle in data.index_bytes().as_chunks::<12>().0 {
                self.face(words(triangle), id)?;
            }
        }
        Ok(())
    }

    fn face(&mut self, indices: [u32; 3], id: u16) -> PipelineResult<()> {
        let [Some(a), Some(b), Some(c)] = indices.map(|i| self.projected.get(i as usize).copied())
        else {
            return Err("invalid triangle index".into());
        };
        if (a.z >= 0.) && (b.z >= 0.) && (c.z >= 0.) {
            self.raster([a, b, c], id);
        } else {
            // Clip against the near plane before dividing by w.
            let mut polygon = [Vec4::ZERO; 4];
            let mut n = 0;
            for (p, q) in [(a, b), (b, c), (c, a)] {
                if p.z >= 0. {
                    polygon[n] = p;
                    n += 1;
                }
                if (p.z >= 0.) != (q.z >= 0.) {
                    polygon[n] = p.lerp(q, p.z / (p.z - q.z));
                    n += 1;
                }
            }
            for i in 2..n {
                self.raster([polygon[0], polygon[i - 1], polygon[i]], id);
            }
        }
        Ok(())
    }

    fn raster(&mut self, triangle: [Vec4; 3], id: u16) {
        let w = self.width as f32;
        let h = self.height as f32;
        let [a, b, c] = triangle.map(|p| {
            let v = p.truncate() / p.w;
            Vec3::new((v.x + 1.) * w * 0.5 - 0.5, (v.y + 1.) * h * 0.5 - 0.5, v.z)
        });
        let lo = a.min(b).min(c);
        let hi = a.max(b).max(c);
        if hi.x < 0. || hi.y < 0. || lo.x >= w || lo.y >= h || lo.z >= 1. {
            return;
        }
        let ab = b - a;
        let ac = c - a;
        let cross = |p: Vec3, q: Vec3| p.x * q.y - p.y * q.x;
        let area = cross(ab, ac);
        if area.abs() < 1e-8 {
            return;
        }
        for y in (lo.y.ceil() as usize)..=(hi.y as usize).min(self.height - 1) {
            for x in (lo.x.ceil() as usize)..=(hi.x as usize).min(self.width - 1) {
                let delta = Vec3::new(x as f32, y as f32, 0.) - a;
                let u = cross(delta, ac) / area;
                let v = cross(ab, delta) / area;
                if u < -1e-5 || v < -1e-5 || u + v > 1.00001 {
                    continue;
                }
                let z = a.z + u * ab.z + v * ac.z;
                let pixel = &mut self.pixels[y * self.width + x];
                if id == TERRAIN && z < pixel.ground {
                    pixel.ground = z;
                }
                // D32 is authoritative for occlusion, cutouts and scenery.
                if pixel.depth < 1. && (pixel.depth - z).abs() <= 8. * f32::EPSILON {
                    pixel.id = match pixel.id {
                        SCENERY | TERRAIN => id,
                        previous if previous == id || id == TERRAIN => previous,
                        _ => SCENERY,
                    };
                }
            }
        }
    }

    /// Top-down rows of little-endian (u16 class, f32 terrain NDC depth).
    /// Classes 0/1/2 are sky, terrain and read-only scenery. Depth 1 means
    /// no detailed ground at this pixel.
    pub fn write(&self, mut output: impl Write) -> io::Result<()> {
        for p in &self.pixels {
            output.write_all(&p.id.to_le_bytes())?;
            output.write_all(&p.ground.to_le_bytes())?;
        }
        output.flush()
    }
}

fn words(bytes: &[u8]) -> [u32; 3] {
    std::array::from_fn(|i| u32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foreground_depth_wins_but_ground_survives_manual_correction() {
        let mut selection = Selection {
            width: 2,
            height: 2,
            matrix: Mat4::IDENTITY,
            projected: vec![],
            pixels: [0.25, 0.5, 0.5, 1.]
                .map(|depth| Pixel {
                    depth,
                    ground: 1.,
                    id: SCENERY,
                })
                .into(),
        };
        selection
            .terrain(
                [
                    [-1., -1., 0.5],
                    [1., -1., 0.5],
                    [-1., 1., 0.5],
                    [1., 1., 0.5],
                ]
                .into_iter(),
                &[[0, 1, 2], [1, 2, 3]],
            )
            .unwrap();
        assert_eq!(selection.pixels[0].id, SCENERY);
        assert_eq!(selection.pixels[0].ground, 0.5);
        assert_eq!(selection.pixels[1].id, TERRAIN);
        selection.raster(
            [
                Vec4::new(-1., -1., 0.25, 1.),
                Vec4::new(1., -1., 0.25, 1.),
                Vec4::new(-1., 1., 0.25, 1.),
            ],
            FIRST_MANUAL,
        );
        assert_eq!(selection.pixels[0].id, FIRST_MANUAL);
        assert_eq!(selection.pixels[1].id, TERRAIN);
        let mut out = Vec::new();
        selection.write(&mut out).unwrap();
        assert_eq!(out.len(), 24);
        assert_eq!(&out[2..6], &0.5f32.to_le_bytes());
    }
}
