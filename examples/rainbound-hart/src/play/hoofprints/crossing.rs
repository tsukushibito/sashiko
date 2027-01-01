//! The first time across, individual pools lead the hunter. On the
//! return the stag wets each board in order, even if the hunter stops.
use super::*;
use sashiko::terrain::TerrainBlock;

// Use the upper half of the projector IDs for the returning stag.
// A decimetre gives a short continuous onset at the advancing edge.
const CENTRE: f32 = 32768.;

pub(super) struct Passage(Mark);

impl From<&Trail> for Passage {
    fn from(trail: &Trail) -> Self {
        Self(trail.marks[trail.goal(Chapter::Crossing)])
    }
}

impl Passage {
    fn station(&self, p: Vec3) -> f32 {
        CENTRE + 10. * (p - self.0.feet).dot(self.0.direction)
    }

    pub fn order(&self, p: Vec3) -> u16 {
        self.station(p).round() as u16
    }

    pub fn passed(&self, feet: Vec3) -> [f32; 2] {
        let limit = f32::from(u16::MAX);
        [
            (self.station(feet) + 0.65).clamp(CENTRE * 0.5, limit),
            limit,
        ]
    }

    pub fn supports(&self, b: &TerrainBlock, p: Vec3) -> bool {
        let d = p - Vec3::from(b.base);
        let [w, h, l] = b.size;
        (d.y() - h).abs() < 0.024
            && d.dot(self.0.direction).abs() <= 0.5 * w + 0.001
            && d.dot(self.0.direction.cross(Vec3::Y)).abs() <= 0.5 * l
    }

    pub fn soak(&self, set: &mut decals::Set, blocks: &[TerrainBlock]) -> Result<()> {
        let boards = blocks
            .iter()
            .filter(|b| matches!(b.finish, BlockFinish::CrossPlank(_)));
        if boards.clone().next().is_none() {
            return Ok(());
        }
        let first = u8::try_from(set.tiles.len())?;
        for key in [5.4, 33.5, 80.7] {
            set.tiles.push(relief_tile(|x, y| water(x, y, key)));
        }
        for (i, b) in boards.enumerate() {
            let [w, h, l] = b.size;
            let p = Vec3::from(b.base) + Vec3::Y * h;
            let phase = 2.399963 * i as f32;
            let right = self.0.direction.cross(Vec3::Y);
            set.marks.push(Projector {
                center: (p + right * (0.065 * phase.cos())).to_array(),
                right: right.to_array(),
                size: [l * (0.71 + 0.083 * phase.sin()), w * 1.09],
                half_depth: 0.037,
                tile: first + (i % 3) as u8,
                receivers: decals::STRUCTURES,
                sequence: self.order(p),
                relief: 0.86,
                stain: 1.,
                f0: 0.0204,
                ..Default::default()
            });
        }
        Ok(())
    }
}

fn water(x: f32, y: f32, key: f32) -> Pigment {
    // Stagger the ragged edge with the grain. Knots and split fibres
    // still show through the damp wood.
    let run = value_noise(9. * x + key, 1.4 * y);
    let grain = value_noise(37. * x, 13. * y - key);
    let spray = value_noise(83. * x + key, 20. * y);
    let edge = 1. - x.abs() + 0.17 * run + 0.08 * grain + 0.055 * spray;
    let film = fade(edge * 1.67 - 0.22) * fade((1. - y.abs()) * 10.);
    Pigment {
        rgb: [0.43 + 0.08 * run + 0.039 * grain; 3],
        coverage: film * (0.82 + 0.091 * grain + 0.067 * spray),
        relief: 0.008 * grain + 0.004 * spray,
        roughness: 0.29 + 0.09 * grain + 0.057 * run,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rehearsal::CLEAR;
    #[test]
    fn returning_water_stays_on_the_wood_and_never_runs_ahead() {
        let route = Trail::read(&CLEAR).unwrap();
        let bridge = Passage::from(&route);
        let x = bridge.0.feet;
        let a = bridge.0.direction;
        let mut set = decals::Set::default();
        let plank = TerrainBlock {
            base: (x - Vec3::Y * 0.1).to_array(),
            size: [0.31, 0.1, 3.6],
            top: [0.31, 3.6],
            yaw: 0.,
            tint: [133, 112, 95],
            finish: BlockFinish::CrossPlank(21),
        };
        assert!(bridge.supports(&plank, x));
        assert!(!bridge.supports(&plank, x + a * 0.3));
        assert!(!bridge.supports(&plank, x + Vec3::Y * 0.1));
        bridge.soak(&mut set, &[plank]).unwrap();
        let mark = set.marks[0];
        assert_eq!(mark.receivers, decals::STRUCTURES);
        assert!(bridge.passed(x + a * 0.2)[0] > f32::from(mark.sequence) + 1.);
        assert!(bridge.passed(x - a * 0.2)[0] < f32::from(mark.sequence));
        assert!(route.marks.len() * 2 < CENTRE as usize / 2);
        for texel in set.tiles.iter().flatten() {
            let [r, g, b, _] = texel.color;
            assert_eq!([r, g, b], [r; 3]);
        }
        set.pack().unwrap().unwrap();
    }
}
