//! Technical invariants are failures. Scene-dependent outliers remain evidence
//! for review. A reprojected sample can legitimately disappear behind an edge.
use crate::{
    Check, Frame, Info, Plane,
    frame::{rgba, u32_at},
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Verdict {
    #[default]
    Pass,
    Review,
    Unverified,
    Fail,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Issue {
    pub frame: u32,
    pub check: Check,
    pub verdict: Verdict,
    pub reason: String,
    pub plane: Plane,
    pub pixel: [u32; 2],
    pub object: Option<String>,
    pub count: u32,
    pub value: Option<f64>,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Metrics {
    pub covered: u32,
    pub black_pixels: u32,
    pub white_pixels: u32,
    pub surface_pairs: u32,
    pub depth_disagreement: u32,
    /// Depth-compatible pairs used for each reprojected error mean.
    pub color_pairs: u32,
    pub sun_pairs: u32,
    pub shadow_samples: u32,
    pub lod_changes: u32,
    pub reused_history: u32,
    /// Set bits per decision. Causes can overlap.
    pub history_reasons: [u32; crate::TAA_FLAGS.len()],
    #[serde(default)]
    pub vsm_levels: [u32; 8],
    #[serde(default)]
    pub vsm_fallback: u32,
    #[serde(default)]
    pub vsm_missing: u32,
    pub cascade_pixels: [u32; 4],
    pub shadow_written: [u32; 4],
    pub max_motion_px: f32,
    pub mean_history_weight: f64,
    pub mean_flicker: f64,
    pub mean_color_error: f64,
    pub mean_sun_change: f64,
    pub ghost_candidates: u32,
}
#[derive(Serialize, Deserialize)]
pub struct Sample {
    pub info: Info,
    pub verdict: Verdict,
    pub metrics: Metrics,
    pub issues: Vec<Issue>,
    pub tracked: Option<Track>,
}

#[derive(Serialize, Deserialize)]
pub struct Track {
    pub object: String,
    pub area: u32,
    pub bounds: Option<[u32; 4]>,
    pub levels: Vec<u8>,
}
impl Track {
    fn see(&mut self, [x, y]: [u32; 2], lod: Option<u8>) {
        self.area += 1;
        let b = self.bounds.get_or_insert([x, y, x, y]);
        b[0] = b[0].min(x);
        b[1] = b[1].min(y);
        b[2] = b[2].max(x);
        b[3] = b[3].max(y);
        if let Some(l) = lod
            && !self.levels.contains(&l)
        {
            self.levels.push(l);
        }
    }
}

#[derive(Default)]
struct Peak {
    count: u32,
    max: f32,
    at: usize,
}
impl Peak {
    fn observe(&mut self, i: usize, value: f32) {
        if value > 0. {
            self.count += 1;
            if value > self.max {
                self.max = value;
                self.at = i;
            }
        }
    }
}

#[derive(Default)]
pub struct Analyzer {
    history: VecDeque<[f64; 5]>,
}

fn unit(x: f32) -> bool {
    (0.0..=1.).contains(&x)
}
fn coord(i: usize, w: u32) -> [u32; 2] {
    [i as u32 % w, i as u32 / w]
}

impl Analyzer {
    pub fn scan(
        &mut self,
        f: &Frame,
        last: Option<&Frame>,
        checks: &[Check],
        track: Option<&str>,
    ) -> Sample {
        use Plane::*;
        let mut issues: Vec<Issue> = Vec::new();
        let mut fail = |check, plane: Plane, i: usize, why: &str| {
            if !checks.contains(&check) {
                return;
            }
            if let Some(e) = issues
                .iter_mut()
                .find(|e| e.plane == plane && e.reason == why)
            {
                e.count += 1;
                return;
            }
            let extent = plane.extent(&f.info).unwrap();
            let part = (extent == f.info.scene
                && !matches!(plane, Shadow0 | Shadow1 | Shadow2 | Shadow3))
            .then(|| f.part(u32_at(f.plane(Identity), i)))
            .flatten();
            issues.push(Issue {
                frame: f.info.frame,
                check,
                verdict: Verdict::Fail,
                reason: why.into(),
                plane,
                pixel: coord(i, extent[0]),
                object: part.map(|p| p.object.clone()),
                count: 1,
                value: None,
            });
        };
        let mut tracked = track.map(|object| Track {
            object: object.into(),
            area: 0,
            bounds: None,
            levels: Vec::new(),
        });
        let mut m = Metrics::default();
        let display = f.plane(Color).as_chunks::<4>().0;
        for c in display {
            m.black_pixels += u32::from(c[..3] == [0; 3]);
            m.white_pixels += u32::from(c[..3] == [255; 3]);
        }
        let mut peaks: [Peak; 5] = Default::default();
        let [w, h] = f.info.scene;
        let n = (w * h) as usize;
        let prior = last.filter(|b| f.info.has_previous && b.info.frame + 1 == f.info.frame);
        // The two ping-pong inputs are exact copies of the last outputs.
        // Skip cuts, gaps in offline archives and changes of history grid.
        if checks.contains(&Check::History)
            && let Some(b) = prior.filter(|b| b.info.history == f.info.history)
        {
            for (input, output, reason) in [
                (Previous, History, "previous_history_mismatch"),
                (
                    PreviousStatistics,
                    Statistics,
                    "previous_statistics_mismatch",
                ),
            ] {
                let (current, last) = (f.plane(input), b.plane(output));
                if current != last {
                    let width = input.bytes();
                    for (i, (a, b)) in current
                        .chunks_exact(width)
                        .zip(last.chunks_exact(width))
                        .enumerate()
                    {
                        if a != b {
                            fail(Check::History, input, i, reason);
                        }
                    }
                }
            }
        }
        let previous = prior.filter(|b| b.info.scene == [w, h]);
        if previous.is_none() {
            self.history.clear();
        }
        let identities: HashMap<_, _> = f.parts.iter().map(|p| (p.token, p)).collect();
        let old_ids: HashMap<_, _> = previous
            .into_iter()
            .flat_map(|b| b.parts.iter().map(|p| (p.token, p)))
            .collect();
        let jitter_delta: [f32; 2] =
            std::array::from_fn(|k| f.info.previous_jitter[k] - f.info.jitter[k]);
        let mut prior_id = 0;
        let mut part = None;
        for i in 0..n {
            let z = f32::from_bits(u32_at(f.plane(Depth), i));
            if !unit(z) {
                fail(Check::Values, Depth, i, "invalid_depth");
            }
            let id = u32_at(f.plane(Identity), i);
            if id != prior_id {
                part = identities.get(&id).copied();
                prior_id = id;
            }
            if id == 0 && z < 1. {
                fail(Check::Identity, Identity, i, "missing_surface_id");
            }
            if id != 0 {
                m.covered += 1;
                if part.is_none() {
                    fail(Check::Identity, Identity, i, "unknown_token");
                }
                if let (Some(t), Some(p)) = (&mut tracked, part)
                    && p.object == t.object
                {
                    t.see(coord(i, w), p.lod);
                }
            }
            let sun = rgba(f.plane(Sun), i);
            let virtual_sun = f.info.vsm.is_some();
            let max_level = if virtual_sun { 7. } else { 3. };
            if !sun.iter().all(|v| v.is_finite())
                || !unit(sun[0])
                || !unit(sun[2])
                || !(matches!(sun[3], 0.0 | 1.0) || virtual_sun && sun[3] == 2.)
                || (virtual_sun && !matches!(sun[2], 0.0 | 1.0))
                || (sun[3] > 0. && (!(0.0..=max_level).contains(&sun[1]) || sun[1].fract() != 0.))
            {
                fail(Check::Shadow, Sun, i, "invalid_sun_sample");
            }
            if virtual_sun && sun[3] == 2. {
                m.vsm_missing += 1;
                fail(Check::Shadow, Sun, i, "vsm_receiver_missing");
            }
            if sun[3] == 1. {
                m.shadow_samples += 1;
                if virtual_sun {
                    if let Some(counter) = m.vsm_levels.get_mut(sun[1] as usize) {
                        *counter += 1;
                    }
                    m.vsm_fallback += u32::from(sun[2] == 1.);
                } else if let Some(counter) = m.cascade_pixels.get_mut(sun[1] as usize) {
                    *counter += 1;
                }
            }
            if !rgba(f.plane(Scene), i).iter().all(|v| v.is_finite()) {
                fail(Check::Values, Scene, i, "nonfinite_radiance");
            }
            let mv = rgba(f.plane(Motion), i);
            if !mv.iter().all(|v| v.is_finite()) || mv[2] < 0. || mv[3] < 0. {
                fail(Check::Motion, Motion, i, "invalid_motion");
                continue;
            }
            if mv[2] <= 0. || mv[3] <= 0. || id == 0 {
                continue;
            }
            m.max_motion_px = m.max_motion_px.max((mv[0] * mv[0] + mv[1] * mv[1]).sqrt());
            let Some(b) = previous else { continue };
            let [x, y] = coord(i, w);
            let ox = (x as f32 + mv[0]).round() as i32;
            let oy = (y as f32 + mv[1]).round() as i32;
            if ox < 0 || oy < 0 || ox >= w as i32 || oy >= h as i32 {
                continue;
            }
            let j = (oy as usize) * (w as usize) + ox as usize;
            let Some(old) = old_ids.get(&u32_at(b.plane(Identity), j)) else {
                continue;
            };
            let Some(cur) = part.filter(|p| p.object == old.object) else {
                continue;
            };
            let old_mv = rgba(b.plane(Motion), j);
            if !old_mv.iter().all(|v| v.is_finite()) || old_mv[2] < 0. || old_mv[3] <= 0. {
                continue;
            }
            m.surface_pairs += 1;
            if old.lod != cur.lod {
                m.lod_changes += 1;
            }
            let old_z = old_mv[3];
            if (old_z - mv[2]).abs() > 0.01f32.max(mv[2] * 0.01) {
                m.depth_disagreement += 1;
                peaks[0].observe(i, (old_z - mv[2]).abs());
                continue;
            }
            let before = rgba(b.plane(Sun), j);
            if sun[3] == 1. && before[3] == 1. {
                let delta = (sun[0] - before[0]).abs();
                if delta.is_finite() {
                    m.sun_pairs += 1;
                    peaks[1].observe(i, delta);
                    m.mean_sun_change += f64::from(delta);
                }
            }
            if f.info.display == [w, h] && b.info.display == [w, h] {
                // Geometry, depth and sunlight live on the jittered raster.
                // The resolved display does not. Match the displacement used
                // by the TAA resolve so a static edge doesn't move every time
                // consecutive jitter offsets differ by more than half a pixel.
                let px = (x as f32 + (mv[0] - jitter_delta[0])).round() as i32;
                let py = (y as f32 + (mv[1] - jitter_delta[1])).round() as i32;
                if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 {
                    continue;
                }
                let display_index = py as usize * w as usize + px as usize;
                let a = &f.plane(Color)[i * 4..][..3];
                let c = &b.plane(Color)[display_index * 4..][..3];
                let error = (0..3).map(|k| f32::from(a[k].abs_diff(c[k]))).sum::<f32>() / 765.;
                m.color_pairs += 1;
                m.mean_color_error += f64::from(error);
                peaks[2].observe(i, error);
            }
        }
        if let Some(v) = f.info.vsm {
            if v.invalid_depth > 0 {
                fail(Check::Shadow, Sun, 0, "invalid_vsm_depth");
            }
            if v.invalid_mapping > 0
                || v.resident != v.requested.min(v.capacity)
                || v.missing != v.requested.saturating_sub(v.resident)
                || v.updated > v.resident
            {
                fail(Check::Shadow, Sun, 0, "invalid_vsm_mapping");
            }
        } else {
            for (cascade, p) in [Shadow0, Shadow1, Shadow2, Shadow3].into_iter().enumerate() {
                for (i, v) in f.plane(p).as_chunks::<4>().0.iter().enumerate() {
                    let value = f32::from_le_bytes(*v);
                    m.shadow_written[cascade] += u32::from(value < 1.);
                    if !unit(value) {
                        fail(Check::Shadow, p, i, "invalid_cascade_depth");
                    }
                }
            }
        }
        let count = f.plane(Decision).len() / 8;
        for i in 0..count {
            if f.info.has_previous && !rgba(f.plane(Previous), i).iter().all(|x| x.is_finite()) {
                fail(Check::History, Previous, i, "nonfinite_previous");
            }
            if !rgba(f.plane(History), i).iter().all(|v| v.is_finite()) {
                fail(Check::History, History, i, "nonfinite_history");
            }
            let [weight, flags, dx, dy] = rgba(f.plane(Decision), i);
            if !unit(weight)
                || !(0.0..=1023.).contains(&flags)
                || flags.fract() != 0.
                || !(-1.0..=1.).contains(&dx)
                || !(-1.0..=1.).contains(&dy)
                || dx.fract() != 0.
                || dy.fract() != 0.
            {
                fail(Check::History, Decision, i, "invalid_decision");
                continue;
            }
            let mut bits = flags as u32;
            while bits != 0 {
                m.history_reasons[bits.trailing_zeros() as usize] += 1;
                bits &= bits - 1;
            }
            if f.info.has_previous == ((flags as u32 & 1) != 0) {
                fail(Check::History, Decision, i, "history_reset_mismatch");
            }
            if weight > 0. {
                if !f.info.has_previous || (flags as u32 & 15 != 0 && flags as u32 & 64 == 0) {
                    fail(Check::History, Decision, i, "weight_without_history");
                }
                m.reused_history += 1;
                m.mean_history_weight += f64::from(weight);
            }
            let stats = &f.plane(Statistics)[4 * i..][..4];
            let flicker = f32::from(stats[2]) / 255.;
            m.mean_flicker += f64::from(flicker);
            peaks[3].observe(i, flicker);
            // Large innovation surviving history blending can be a trail. This
            // is only a candidate, especially on rapidly changing lighting.
            let trail = weight * f32::from(stats[1].abs_diff(128)) / 127.;
            if trail > 0.125 {
                m.ghost_candidates += 1;
                peaks[4].observe(i, trail);
            }
        }
        // A fade may be intentional. Give the reviewer an exact frame
        // without turning scene style into a pass threshold.
        if checks.contains(&Check::Stability)
            && m.black_pixels.max(m.white_pixels) as usize == display.len()
        {
            issues.push(Issue {
                frame: f.info.frame,
                check: Check::Stability,
                verdict: Verdict::Review,
                reason: if m.black_pixels != 0 {
                    "black_frame"
                } else {
                    "white_frame"
                }
                .into(),
                plane: Color,
                pixel: [0, 0],
                object: None,
                count: display.len() as u32,
                value: None,
            });
        }
        let history_pixels = count as f64;
        m.mean_history_weight /= history_pixels;
        m.mean_flicker /= history_pixels;
        let pairs = f64::from(m.surface_pairs.max(1));
        m.mean_color_error /= f64::from(m.color_pairs.max(1));
        m.mean_sun_change /= f64::from(m.sun_pairs.max(1));
        if previous.is_some() {
            let scores = [
                f64::from(m.depth_disagreement) / pairs,
                m.mean_sun_change,
                m.mean_color_error,
                m.mean_flicker,
                f64::from(m.ghost_candidates) / history_pixels,
            ];
            let labels = [
                (Check::Motion, Motion, "reprojection_depth"),
                (Check::Shadow, Sun, "sun_visibility_change"),
                (Check::Stability, Color, "reprojected_color_change"),
                (Check::Stability, Statistics, "flicker"),
                (Check::Stability, Decision, "possible_trail"),
            ];
            if self.history.len() >= 4 {
                for (k, (check, plane, label)) in labels.into_iter().enumerate() {
                    let mut base = [0.; 9];
                    for (slot, v) in base.iter_mut().zip(&self.history) {
                        *slot = v[k];
                    }
                    let base = &mut base[..self.history.len()];
                    base.sort_unstable_by(f64::total_cmp);
                    let peak = &peaks[k];
                    if !checks.contains(&check)
                        || peak.count == 0
                        || scores[k] <= 2. * base[base.len() / 2] + 1. / 1024.
                    {
                        continue;
                    }
                    let size = plane.extent(&f.info).unwrap();
                    let object = (size == f.info.scene)
                        .then(|| f.part(u32_at(f.plane(Identity), peak.at)))
                        .flatten()
                        .map(|p| p.object.clone());
                    issues.push(Issue {
                        frame: f.info.frame,
                        check,
                        verdict: Verdict::Review,
                        reason: label.into(),
                        plane,
                        pixel: coord(peak.at, size[0]),
                        object,
                        count: peak.count,
                        value: Some(scores[k]),
                    });
                }
            }
            if self.history.len() == 9 {
                self.history.pop_front();
            }
            self.history.push_back(scores);
        }
        let verdict = issues.iter().map(|e| e.verdict).max().unwrap_or_default();
        Sample {
            info: f.info.clone(),
            metrics: m,
            verdict,
            issues,
            tracked,
        }
    }
}
