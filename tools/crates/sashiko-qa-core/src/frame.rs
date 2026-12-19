//! Exchange planes use top-left coordinates, tightly packed rows and little
//! endian channels. The display and native scene need not share a pixel grid.
use crate::Result;
use half::f16;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Plane {
    Color,
    Scene,
    Depth,
    Motion,
    Identity,
    Sun,
    History,
    Statistics,
    Decision,
    Previous,
    PreviousStatistics,
    Shadow0,
    Shadow1,
    Shadow2,
    Shadow3,
}

impl Plane {
    pub const ALL: [Self; 15] = [
        Self::Color,
        Self::Scene,
        Self::Depth,
        Self::Motion,
        Self::Identity,
        Self::Sun,
        Self::History,
        Self::Statistics,
        Self::Decision,
        Self::Previous,
        Self::PreviousStatistics,
        Self::Shadow0,
        Self::Shadow1,
        Self::Shadow2,
        Self::Shadow3,
    ];

    pub fn bytes(self) -> usize {
        match self {
            Self::Scene
            | Self::Motion
            | Self::Sun
            | Self::History
            | Self::Decision
            | Self::Previous => 8,
            _ => 4,
        }
    }

    pub fn extent(self, info: &Info) -> Option<[u32; 2]> {
        Some(match self {
            Self::Color => info.display,
            Self::Shadow0 | Self::Shadow1 | Self::Shadow2 | Self::Shadow3 if info.vsm.is_some() => {
                return None;
            }
            Self::Shadow0 | Self::Shadow1 | Self::Shadow2 | Self::Shadow3 => info.shadow,
            Self::History | Self::Statistics | Self::Decision => info.history,
            Self::Previous | Self::PreviousStatistics if !info.has_previous => return None,
            Self::Previous | Self::PreviousStatistics => info.history,
            _ => info.scene,
        })
    }
}

/// Capture-time identity. A short pixel token is only meaningful with this
/// frame's table. The stable object is independent of draw ordering and LOD.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Part {
    pub token: u32,
    pub object: String,
    pub source: String,
    pub part: String,
    pub lod: Option<u8>,
    pub coverage: u8,
    pub casts_shadow: bool,
    pub morph: Option<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Info {
    pub frame: u32,
    pub tick: u32,
    pub clock: String,
    pub display: [u32; 2],
    pub scene: [u32; 2],
    pub shadow: [u32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vsm: Option<crate::VirtualShadow>,
    pub history: [u32; 2],
    pub has_previous: bool,
    pub view_projection: [[f32; 4]; 4],
    pub eye: [f32; 3],
    pub jitter: [f32; 2],
    pub previous_jitter: [f32; 2],
    pub exposure: f32,
    pub reused: [bool; 4],
    pub state: Value,
}

pub fn pixels([w, h]: [u32; 2]) -> Result<usize> {
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return Err("invalid QA plane extent".into());
    }
    Ok(w as usize * h as usize)
}

/// Owned CPU copy. The host returns the renderer's slot without waiting for IO.
pub struct Frame {
    pub(crate) info: Info,
    pub(crate) parts: Vec<Part>,
    pub(crate) data: [Vec<u8>; Plane::ALL.len()],
}

impl Frame {
    pub fn info(&self) -> &Info {
        &self.info
    }

    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    pub fn copy<'a>(
        info: Info,
        parts: Vec<Part>,
        source: impl Fn(Plane) -> &'a [u8],
    ) -> Result<Self> {
        Self::reuse(None, info, parts, source)
    }

    pub(crate) fn reuse<'a>(
        spare: Option<Self>,
        info: Info,
        mut parts: Vec<Part>,
        source: impl Fn(Plane) -> &'a [u8],
    ) -> Result<Self> {
        parts.sort_unstable_by_key(|p| p.token);
        let mut frame = Self {
            info,
            parts,
            data: spare.map(|s| s.data).unwrap_or_default(),
        };
        frame.check_table()?;
        for p in Plane::ALL {
            frame.data[p as usize].clear();
            let Some(size) = p.extent(&frame.info) else {
                continue;
            };
            let src = source(p);
            if src.len() != pixels(size)? * p.bytes() {
                return Err(format!("missing or malformed {p:?}").into());
            }
            frame.data[p as usize].try_reserve_exact(src.len())?;
            frame.data[p as usize].extend_from_slice(src);
        }
        Ok(frame)
    }

    pub(crate) fn check_table(&self) -> Result<()> {
        let i = &self.info;
        if !(1..=crate::MAX_TICKS).contains(&i.frame)
            || i.frame != i.tick
            || !i
                .view_projection
                .iter()
                .flatten()
                .chain(&i.eye)
                .chain(&i.jitter)
                .chain(&i.previous_jitter)
                .chain([&i.exposure])
                .all(|v| v.is_finite())
        {
            return Err("invalid QA frame header".into());
        }
        let mut total = 0u64;
        for p in Plane::ALL {
            if let Some(size) = p.extent(i) {
                total += (pixels(size)? * p.bytes()) as u64;
            }
        }
        if total > 1024 * 1024 * 1024 {
            return Err("excessive QA frame size".into());
        }
        if self.parts.first().is_some_and(|p| p.token == 0)
            || self.parts.windows(2).any(|p| p[0].token >= p[1].token)
            || self.parts.iter().any(|p| p.object.is_empty())
        {
            return Err("invalid frame identity table".into());
        }
        Ok(())
    }

    pub fn plane(&self, p: Plane) -> &[u8] {
        &self.data[p as usize]
    }
    pub fn part(&self, token: u32) -> Option<&Part> {
        self.parts
            .binary_search_by_key(&token, |p| p.token)
            .ok()
            .map(|i| &self.parts[i])
    }

    /// Pick the opaque/masked sample at a scene raster coordinate. Also report
    /// the TAA tap, which may belong to another surface at a silhouette.
    pub fn pick(&self, [x, y]: [u32; 2]) -> Result<Value> {
        let [w, h] = self.info.scene;
        if x >= w || y >= h {
            return Err("pixel outside the scene".into());
        }
        let idx = (y * w + x) as usize;
        let token = u32_at(self.plane(Plane::Identity), idx);
        let [hw, hh] = self.info.history;
        let map = |c: u32, j: f32, n: u32, m: u32| {
            (((c as f32 + 0.5 - j) * m as f32 / n as f32).floor() as u32).min(m - 1)
        };
        let [jx, jy] = self.info.jitter;
        let hx = map(x, jx, w, hw);
        let hy = map(y, jy, h, hh);
        let hist = (hy * hw + hx) as usize;
        let [weight, flags, dx, dy] = rgba(self.plane(Plane::Decision), hist);
        let tap = |c: u32, j: f32, d: f32, n: u32, m: u32| {
            (((c as f32 + 0.5) * n as f32 / m as f32 + j + d).floor() as u32).min(n - 1)
        };
        let tx = tap(hx, jx, dx, w, hw);
        let ty = tap(hy, jy, dy, h, hh);
        let reference = u32_at(self.plane(Plane::Identity), (ty * w + tx) as usize);
        let sun = rgba(self.plane(Plane::Sun), idx);
        let stats = &self.plane(Plane::Statistics)[hist * 4..][..4];
        let reasons: Vec<_> = TAA_FLAGS
            .iter()
            .enumerate()
            .filter_map(|(i, &s)| ((flags as u32) & (1 << i) != 0).then_some(s))
            .collect();
        let part = self.part(token);
        let [dw, dh] = self.info.display;
        let px = map(x, jx, w, dw);
        let py = map(y, jy, h, dh);
        let display = (py * dw + px) as usize;
        let previous = self.info.has_previous.then(|| {
            json!({
                "history":rgba(self.plane(Plane::Previous),hist),
                "statistics_rgba8":&self.plane(Plane::PreviousStatistics)[hist*4..][..4]
            })
        });
        Ok(json!({
            "frame":self.info.frame,"tick":self.info.tick,"pixel":[x,y],"space":"scene",
            "token":token,"part":part,"object":part.map(|p|&p.object),
            "display_pixel":[px,py],"display_linear_rgba8":&self.plane(Plane::Color)[display*4..][..4],
            "scene_rgba":rgba(self.plane(Plane::Scene),idx),"pre_exposure":self.info.exposure,
            "depth":f32::from_bits(u32_at(self.plane(Plane::Depth),idx)),
            "motion":rgba(self.plane(Plane::Motion),idx),
            "sun":if self.info.vsm.is_some(){json!({"visibility":sun[0],"level":sun[1],"fallback":sun[2]>0.,"sampled":sun[3]==1.,"missing":sun[3]==2.})}else{json!({"visibility":sun[0],"cascade":sun[1],"blend":sun[2],"sampled":sun[3]>0.0})},
            "taa":{"pixel":[hx,hy],"weight":weight,"reasons":reasons,"motion_tap":[tx,ty],
                "tap_part":self.part(reference),"history":rgba(self.plane(Plane::History),hist),
                "statistics_rgba8":stats,"previous_at_same_pixel":previous}
        }))
    }
}

pub const TAA_FLAGS: [&str; 10] = [
    "no_history",
    "invalid_depth",
    "offscreen",
    "depth_rejection",
    "reactive",
    "clamped",
    "recovered",
    "lighting_change",
    "divergence",
    "partial_coverage",
];

#[inline]
pub(crate) fn u32_at(a: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(a[4 * i..][..4].try_into().unwrap())
}

#[inline]
pub(crate) fn rgba(a: &[u8], i: usize) -> [f32; 4] {
    let v = &a[8 * i..][..8];
    std::array::from_fn(|n| f16::from_le_bytes([v[n * 2], v[n * 2 + 1]]).to_f32())
}
