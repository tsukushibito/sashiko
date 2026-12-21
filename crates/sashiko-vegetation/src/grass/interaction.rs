//! Fixed-rate interaction in world metres. Only the raster upload follows the
//! camera; moving it cannot create pressure or erase a footprint.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GrassResponse(pub [f32; 8]);
impl GrassResponse {
    pub const LIMITS: [(f32, f32); 8] = [
        (0., 1.),
        (0., 1.),
        (1., 15.),
        (0., 1.),
        (0., 1.),
        (0.01, 1.),
        (0., 1.),
        (0., 1.),
    ];
    pub fn presets() -> [Self; 2] {
        [
            Self([0.52, 0.72, 4., 0.62, 0.36, 0.18, 0.42, 0.55]),
            Self([0.92, 0.38, 10., 0.35, 0.68, 0.09, 0.92, 0.86]),
        ]
    }
    pub fn standard(x: &[Self; 2]) -> bool {
        *x == Self::presets()
    }
    pub fn valid(&self) -> bool {
        self.0
            .into_iter()
            .zip(Self::LIMITS)
            .all(|(x, (a, b))| (a..=b).contains(&x))
    }
}

#[derive(Clone, Copy)]
pub struct GrassInteractor {
    pub id: u32,
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub foot: Option<[f32; 2]>,
    pub radius: f32,
    pub height: f32,
    pub speed: f32,
    pub grounded: bool,
}

impl GrassInteractor {
    /// A grounded sweep over one 60 Hz tick. Reject cuts, dangling feet and
    /// non-finite input before the same sweep reaches sound and interception.
    pub fn moving(self) -> bool {
        let d = delta(self.to, self.from);
        self.grounded
            && (0.0001..=0.3).contains(&dot(d, d).sqrt())
            && (0.01..=18.).contains(&self.speed)
            && (0.03..=1.).contains(&self.radius)
            && (0.01..=4.).contains(&self.height)
            && self.foot.is_none_or(|p| {
                let offset = delta(p, self.to);
                dot(offset, offset) <= 1.
            })
    }
}

#[derive(Clone, Copy)]
struct Stamp {
    point: [f32; 2],
    dir: [f32; 2],
    size: [f32; 2],
    age: u32,
    life: [f32; 2],
    power: [f32; 2],
    impact: bool,
    foot: bool,
    id: u32,
}
const SIDE: usize = 128;
const COARSE: usize = 64;
const HEADER: usize = 80;
const BYTES: usize = HEADER + 8 * (SIDE * SIDE + COARSE * COARSE);
const TRACKS: usize = 1536;
const HITS: usize = 192;

pub struct GrassInteractionField {
    tracks: Vec<Stamp>,
    hits: Vec<Stamp>,
    bytes: Vec<u8>,
    origin: [i32; 2],
    pub water: [[f32; 2]; 3],
    pub steps: u64,
    pub strikes: u64,
}
impl Default for GrassInteractionField {
    fn default() -> Self {
        Self {
            tracks: Vec::with_capacity(TRACKS),
            hits: Vec::with_capacity(HITS),
            bytes: vec![0; BYTES],
            origin: [0; 2],
            water: [[0.; 2]; 3],
            steps: 0,
            strikes: 0,
        }
    }
}
fn delta(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}
fn push(v: &mut Vec<Stamp>, s: Stamp) {
    if v.len() == v.capacity() {
        v.remove(0);
    }
    v.push(s);
}
impl GrassInteractionField {
    pub fn clear(&mut self) {
        self.tracks.clear();
        self.hits.clear();
        self.water = [[0.; 2]; 3];
        self.steps = 0;
        self.strikes = 0;
        self.bytes.fill(0);
    }
    pub fn invalidate(&mut self) {
        self.tracks.clear();
        self.hits.clear();
    }
    pub fn advance(&mut self, rain: f32, drying: f32, response: [[GrassResponse; 2]; 3]) {
        for (w, r) in self
            .water
            .iter_mut()
            .flatten()
            .zip(response.into_iter().flatten())
        {
            let rate = (rain / 35.).clamp(0., 3.) * (1. - *w) - r.0[5] * drying.clamp(0., 3.) * *w;
            *w = (*w + rate / 60.).clamp(0., 1.);
        }
        for v in [&mut self.tracks, &mut self.hits] {
            v.retain_mut(|s| {
                s.age += 1;
                (s.age as f32) < s.life[0].max(s.life[1])
            });
        }
    }
    pub fn touch(&mut self, p: GrassInteractor, r: [GrassResponse; 2]) {
        let d = delta(p.to, p.from);
        let len = dot(d, d).sqrt();
        if !p.moving() {
            return;
        }
        let dir = d.map(|v| v / len);
        let power = (0.57 + p.speed * 0.095).min(1.);
        let mut body = Stamp {
            point: [p.to[0] - d[0] * 0.5, p.to[1] - d[1] * 0.5],
            dir,
            size: [p.radius + len * 0.5, p.radius],
            age: 0,
            life: r.map(|x| 12. + (1. - x.0[1]) * 42.),
            power: r.map(|x| x.0[0] * power * p.height.min(1.)),
            impact: false,
            foot: false,
            id: p.id,
        };
        if self.tracks.iter().rev().take(6).all(|s| {
            s.id != p.id || s.age > 3 || dot(delta(s.point, p.to), delta(s.point, p.to)) > 0.0036
        }) {
            push(&mut self.tracks, body);
        }
        if let Some(point) = p.foot {
            self.steps += 1;
            body.point = point;
            body.foot = true;
            body.size = [0.192, 0.103];
            for i in 0..2 {
                let repeat = self
                    .tracks
                    .iter()
                    .rev()
                    .filter(|s| s.foot && dot(delta(s.point, point), delta(s.point, point)) < 0.038)
                    .take(4)
                    .count();
                let x = r[i].0;
                body.life[i] = (x[2] * (60. / 0.9) * (1. + repeat as f32 * (1. - x[3]) * 1.9))
                    .min([900., 1800.][i]);
                body.power[i] = (power + 0.26 + repeat as f32 * 0.08 - x[3] * 0.14).min(1.);
            }
            push(&mut self.tracks, body);
        }
    }
    pub fn hit(&mut self, point: [f32; 2], dir: [f32; 2], strength: f32, r: [GrassResponse; 2]) {
        let len = dot(dir, dir).sqrt();
        let dir = if len > 0.001 {
            dir.map(|a| a / len)
        } else {
            [0.6, 0.8]
        };
        self.strikes += 1;
        push(
            &mut self.hits,
            Stamp {
                point,
                dir,
                size: [0.13, 0.13],
                age: 0,
                life: r.map(|x| 10. + 20. * (1. - x.0[1])),
                power: r.map(|x| x.0[6] * strength.clamp(0., 1.) * 0.44),
                impact: true,
                foot: false,
                id: 0,
            },
        );
    }
    pub fn prepare(&mut self, eye: [f32; 2], responses: [[GrassResponse; 2]; 3]) {
        let o = eye.map(|x| x.floor() as i32);
        self.origin = o;
        self.bytes.fill(0);
        let meta = o
            .map(|x| x as f32)
            .into_iter()
            .chain(self.water.into_iter().flatten())
            .chain(
                responses
                    .into_iter()
                    .flatten()
                    .flat_map(|r| [r.0[0], r.0[4]]),
            );
        for (dst, x) in self.bytes[..HEADER]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(meta)
        {
            dst.copy_from_slice(&x.to_le_bytes());
        }
        for s in self.tracks.iter().chain(&self.hits) {
            let mut gain = [0.; 2];
            let foot = s.foot;
            for (i, g) in gain.iter_mut().enumerate() {
                let t = (s.age as f32 / s.life[i]).min(1.);
                *g = s.power[i] * (1. - t) * if foot { 1. } else { 1. - 0.9 * t };
                if s.impact {
                    *g *= (s.age as f32 * 0.67 + 0.7).sin();
                } else if !foot {
                    *g *= if i == 0 { 0.16 } else { 1. };
                    *g *= (t * 4.).cos();
                }
            }
            let center = delta(s.point, o.map(|x| x as f32));
            raster(&mut self.bytes[HEADER..], SIDE, 16., center, s, gain, foot);
            if foot {
                raster(
                    &mut self.bytes[HEADER + 8 * SIDE * SIDE..],
                    COARSE,
                    1.25,
                    center,
                    s,
                    gain,
                    foot,
                );
            }
        }
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn bend(&self, at: [f32; 2], species: usize) -> [f32; 2] {
        let p = delta(at, self.origin.map(|x| x as f32)).map(|x| (x * 16. + 64.).floor());
        if p.iter().any(|x| !(0.0..128.).contains(x)) {
            return [0.; 2];
        }
        let a = HEADER + (p[1] as usize * SIDE + p[0] as usize) * 8 + 4 * species.min(1);
        [
            self.bytes[a] as i8 as f32 / 127.,
            self.bytes[a + 1] as i8 as f32 / 127.,
        ]
    }
}
fn raster(
    dst: &mut [u8],
    n: usize,
    rate: f32,
    c: [f32; 2],
    s: &Stamp,
    power: [f32; 2],
    foot: bool,
) {
    let [cx, cz] = c.map(|x| x * rate + n as f32 * 0.5);
    let [a, b] = s.size.map(|x| (x * rate).max(1.05));
    let pad = a.max(b) + 1.;
    let range = |x: f32| ((x - pad) as usize)..((x + pad) as usize).min(n);
    for z in range(cz) {
        for x in range(cx) {
            let q = [x as f32 + 0.5 - cx, z as f32 + 0.5 - cz];
            let ortho = [-s.dir[1], s.dir[0]];
            let lateral = dot(q, ortho) / b;
            let radius = (dot(q, s.dir) / a).powi(2) + lateral * lateral;
            if radius >= 1. {
                continue;
            }
            let dir = if foot || s.impact {
                s.dir
            } else {
                let side = lateral * 1.65;
                [
                    s.dir[0] * 0.38 + ortho[0] * side,
                    s.dir[1] * 0.38 + ortho[1] * side,
                ]
            };
            for (i, g) in power.iter().enumerate() {
                let j = (z * n + x) * 8 + 4 * i;
                let amp = g * (1. - radius * radius);
                let weight = (amp.abs() * 255.) as u8;
                if weight > dst[j + 2] {
                    dst[j] = (dir[0] * amp * 127.) as i8 as u8;
                    dst[j + 1] = (dir[1] * amp * 127.) as i8 as u8;
                    dst[j + 2] = weight;
                    dst[j + 3] = if foot { weight } else { 0 };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const AT: [f32; 2] = [0.03125; 2];
    fn actor() -> GrassInteractor {
        GrassInteractor {
            id: 0,
            from: [AT[0] - 0.08, AT[1]],
            to: AT,
            foot: Some(AT),
            radius: 0.25,
            height: 1.7,
            speed: 4.8,
            grounded: true,
        }
    }
    #[test]
    fn marks_stay_in_world_space_and_recover_by_species() {
        let r = GrassResponse::presets();
        let mut field = GrassInteractionField::default();
        field.touch(actor(), r);
        field.prepare(AT, [r; 3]);
        let initial = field.bend(AT, 0)[0];
        assert!(initial > 0.8);
        field.prepare([98., -88.], [r; 3]);
        assert_eq!(field.bend(AT, 0), [0.; 2]);
        field.prepare([-1., 1.], [r; 3]);
        assert_eq!(field.bend(AT, 0)[0], initial);
        for _ in 0..240 {
            field.advance(0., 1., [r; 3])
        }
        field.prepare(AT, [r; 3]);
        assert!(field.bend(AT, 0)[0] < 0.12 && field.bend(AT, 1)[0] > 0.5);
        field.touch(actor(), r);
        field.touch(actor(), r);
        for _ in 0..670 {
            field.advance(0., 1., [r; 3])
        }
        field.prepare(AT, [r; 3]);
        assert!(field.bend(AT, 1)[0] > 0.2);
        for _ in 0..1200 {
            field.advance(0., 1., [r; 3])
        }
        assert!(field.tracks.is_empty());
    }
    #[test]
    fn two_walkers_and_three_stands_share_no_clocks_or_foot_ids() {
        let mut r = [GrassResponse::presets(); 3];
        r[1][0].0[5] = 1.;
        let mut f = GrassInteractionField::default();
        let other = [AT[0] + 1., AT[1]];
        let b = GrassInteractor {
            id: 1,
            from: [other[0] + 0.08, other[1]],
            to: other,
            foot: Some(other),
            ..actor()
        };
        f.touch(actor(), r[0]);
        f.touch(b, r[1]);
        f.touch(
            GrassInteractor {
                foot: Some([f32::NAN, 0.]),
                ..b
            },
            r[1],
        );
        assert_eq!(f.steps, 2);
        f.prepare(AT, r);
        assert!(f.bend(AT, 0)[0] > 0.8 && f.bend(other, 0)[0] < -0.8);
        for _ in 0..120 {
            f.advance(25., 1., r);
        }
        assert!(f.water[0][0] > f.water[1][0]);
        assert_eq!(f.water[0], f.water[2]);
        f.invalidate();
        f.prepare(AT, r);
        assert_eq!(f.bend(other, 0), [0.; 2]);
        assert!(f.water[0][0] > 0.);
    }
    #[test]
    fn deterministic_impulses_drying_and_rejected_discontinuities() {
        let r = GrassResponse::presets();
        let run = || {
            let mut f = GrassInteractionField::default();
            f.touch(
                GrassInteractor {
                    grounded: false,
                    ..actor()
                },
                r,
            );
            f.touch(
                GrassInteractor {
                    from: [20.; 2],
                    ..actor()
                },
                r,
            );
            assert_eq!(f.steps, 0);
            for _ in 0..200 {
                f.advance(90., 1., [r; 3]);
                f.hit(AT, [1., 0.], 1., r);
            }
            assert!(f.water.iter().flatten().all(|v| (0.8..=1.).contains(v)));
            f.prepare(AT, [r; 3]);
            assert_ne!(f.bend(AT, 1), [0.; 2]);
            let wet = f.bytes.clone();
            for _ in 0..600 {
                f.advance(0., 1., [r; 3])
            }
            assert!(f.water[0][0] < f.water[0][1] && f.water[0][1] < 0.45);
            assert!(f.hits.is_empty());
            wet
        };
        assert_eq!(run(), run());
    }
}
