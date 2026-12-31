//! Surface marks for a fixed landscape. Placement uses the same stationing
//! and contact triangles as the small debris. No per-frame scatter or LOD.
use super::{
    Ground, Result, Vec3,
    geometry::{hash, unit},
    ir::decal,
    verge,
};
use crate::terrain::{GroundTrack, RockKind};
use decal::Projector;
use std::f32::consts::TAU;

mod tiles;
pub use super::textures::noise as value_noise;
pub use tiles::{Pigment, relief_tile};

pub const SOIL: u8 = 1;
pub const ROCK: u8 = 2;
pub const STRUCTURES: u8 = 4;
pub const EDGE: usize = 256;

/// Extra game tiles may be appended after the landscape layers. The last
/// visible mark is uppermost. No indices are remapped during packing.
#[derive(Default)]
pub struct Set {
    pub tiles: Vec<Vec<decal::Texel>>,
    pub marks: Vec<Projector>,
}

#[derive(Clone, Copy)]
enum Finish {
    Rut,
    Litter,
    Moss,
    Seep,
    Silt,
    Carpet,
    Socket,
}
use Finish::*;

impl Finish {
    const ALL: [Self; 7] = [Rut, Litter, Moss, Seep, Silt, Carpet, Socket];
    fn tile(self, seed: u32) -> u8 {
        self as u8 * 3 + (seed % 3) as u8
    }
}

impl Set {
    pub fn landscape(land: &Ground) -> Result<Self> {
        let mut set = Self::default();
        if land.scene.tracks.is_empty() {
            return Ok(set);
        }
        for finish in Finish::ALL {
            for variant in 0..3 {
                set.tiles.push(tiles::paint(finish, variant));
            }
        }
        verge::stations(land, |lane, at, dir, key| {
            set.wear(land, lane, at, dir, key);
            Ok(())
        })?;
        set.banks(land);
        set.contacts(land)?;
        set.rock_faces(land);
        Ok(set)
    }

    pub fn pack(self) -> Result<Option<decal::Atlas>> {
        if self.marks.is_empty() {
            return Ok(None);
        }
        Ok(Some(decal::Atlas::pack(
            EDGE,
            &self.tiles,
            &self.marks,
            1.0,
        )?))
    }

    // The same sparse sites drive the relief in the dirt and the geometry
    // above. Restrict contacts to soil so a stone by a rock face cannot
    // stain the face. Hoof water, when present, is drawn last.
    fn contacts(&mut self, land: &Ground) -> Result<()> {
        use verge::Kind;
        verge::clusters(land, |cluster| {
            cluster.scatter(land, |at, _, seed, kind| {
                let base = Projector {
                    center: at.to_array(),
                    right: verge::across(verge::axis(TAU * unit(seed ^ 49))).to_array(),
                    receivers: SOIL,
                    relief: 1.,
                    stain: 1.,
                    ..Default::default()
                };
                let mark = match kind {
                    Kind::Pebble(chip) if chip.radius >= 0.029 => Projector {
                        tile: Socket.tile(seed),
                        size: [3.65 * chip.width, 3.65 * chip.radius],
                        opacity: 0.81,
                        ..base
                    },
                    Kind::Moss { spread } if spread > 0.072 => Projector {
                        tile: Carpet.tile(seed),
                        size: [3.6 * spread, 4.9 * spread],
                        half_depth: 0.41,
                        opacity: 0.73,
                        stain: 0.43,
                        ..base
                    },
                    _ => return Ok(()),
                };
                self.marks.push(mark);
                Ok(())
            })
        })
    }

    fn wear(&mut self, land: &Ground, lane: &GroundTrack, at: Vec3, dir: Vec3, seed: u32) {
        let cross = dir.cross(Vec3::Y);
        let ground_mark = |pos: Vec3| {
            let xz = [pos.x(), pos.z()];
            let hit = land.detail.hit(xz)?;
            let y = hit.ground.elevation;
            if land
                .pools
                .river()
                .visible_height(hit, 0.)
                .is_some_and(|water| water > y)
            {
                return None;
            }
            Some(Projector {
                center: [pos.x(), y, pos.z()],
                receivers: SOIL | ROCK,
                right: cross.to_array(),
                ..Default::default()
            })
        };
        if lane.cart {
            for (i, sign) in [(17, -1.), (29, 1.)] {
                let s = hash(seed ^ i);
                let offset = GroundTrack::wheel_offset(lane.radius);
                let pos = at + cross * (sign * offset + 0.08 * (unit(s) - 0.5));
                if let Some(p) = ground_mark(pos) {
                    self.marks.push(Projector {
                        tile: Rut.tile(s),
                        size: [0.52 + 0.26 * unit(s ^ 7), 2.2 + 1.1 * unit(s ^ 11)],
                        half_depth: 0.59,
                        stain: 1.,
                        relief: 0.69,
                        opacity: 0.52 + 0.35 * unit(s ^ 23),
                        ..p
                    });
                }
            }
        }
        if let Some(p) = verge::pocket(land, lane, at, dir, seed) {
            self.marks.push(Projector {
                center: p.at.to_array(),
                right: p.right.to_array(),
                receivers: SOIL,
                tile: if p.moss { Carpet } else { Litter }.tile(seed),
                size: p.size,
                half_depth: 0.46,
                relief: 0.82,
                opacity: 0.72 + 0.22 * unit(seed ^ 21),
                stain: if p.moss { 0.39 } else { 0.35 },
                ..Default::default()
            });
        }
    }

    fn banks(&mut self, land: &Ground) {
        let Some(reach) = land.scene.stream else {
            return;
        };
        let [x0, z0] = reach.min;
        let [w, h] = [reach.max[0] - x0, reach.max[1] - z0];
        let spacing = (w * h / 12000.).sqrt().max(0.64);
        let stage = |x, z| {
            let hit = land.detail.hit([x, z])?;
            land.pools
                .river()
                .visible_height(hit, 0.)
                .filter(|y| *y > hit.ground.elevation)
        };
        for j in 0..(h / spacing) as u32 {
            for i in 0..(w / spacing) as u32 {
                let seed = hash(reach.seed ^ hash(j) ^ i);
                let x = x0 + spacing * (i as f32 + unit(seed));
                let z = z0 + spacing * (j as f32 + unit(seed ^ 7));
                let Some(y) = land.detail.height([x, z]) else {
                    continue;
                };
                if stage(x, z).is_some() {
                    continue;
                }
                // Point across the local shoreline, even on a bend.
                let mut inward = Vec3::ZERO;
                for k in 0..8 {
                    let (s, c) = (k as f32 * TAU / 8.).sin_cos();
                    if stage(x + 0.85 * c, z + 0.85 * s)
                        .is_some_and(|level| (y - level).abs() < 0.38)
                    {
                        inward += Vec3::new(c, 0., s);
                    }
                }
                if inward.length() < 0.1 {
                    continue;
                }
                self.marks.push(Projector {
                    center: [x, y, z],
                    right: inward.normalize_or_zero().to_array(),
                    receivers: SOIL | ROCK,
                    tile: Silt.tile(seed),
                    size: [1.1, 1.65 + unit(seed ^ 18)],
                    half_depth: 0.36,
                    opacity: 0.78,
                    relief: 0.65,
                    stain: 0.92,
                    f0: 0.02,
                    ..Default::default()
                });
            }
        }
    }

    fn rock_faces(&mut self, land: &Ground) {
        let Some(field) = land.rocks.as_deref().filter(|f| f.mineral_surface) else {
            return;
        };
        for rock in &field.instances {
            let pose = rock.pose;
            if rock.kind == RockKind::Scree || pose.size.y() < 1.1 {
                continue;
            }
            let mesh = &field.library.prototypes[rock.prototype as usize].lods[0];
            let runs = if rock.kind == RockKind::Wall { 8 } else { 2 };
            for i in 0..runs {
                let seed = hash((rock.id as u32) ^ hash(i));
                let f = mesh.triangles[seed as usize % mesh.triangles.len()];
                let [a, b, c] = f.map(|k| pose.point(mesh.positions[k as usize]));
                let face = (b - a).cross(c - a).normalize_or_zero();
                let at = (a + b + c) * (1. / 3.);
                if !(-0.32..0.94).contains(&face.y())
                    || face.length() < 0.9
                    || land
                        .detail
                        .height([at.x(), at.z()])
                        .is_none_or(|y| at.y() < y - 0.15)
                {
                    continue;
                }
                let long = face.y().abs() < 0.46 && seed & 2 == 0;
                let length = (pose.size.y() * 0.65).min(2. + 3.2 * unit(seed ^ 3));
                let width = if long { 0.4 } else { 0.91 };
                self.marks.push(Projector {
                    center: at.to_array(),
                    normal: face.to_array(),
                    right: Vec3::Y.cross(face).to_array(),
                    receivers: ROCK,
                    tile: if long { Seep } else { Moss }.tile(seed),
                    size: [length * width, length],
                    half_depth: 0.23 * length,
                    opacity: 0.61 + 0.31 * unit(seed ^ 14),
                    relief: 0.77,
                    stain: if long { 1. } else { 0.11 },
                    ..Default::default()
                });
            }
        }
    }
}
