//! Directional, depth-fitted coverage for *shadow* passes. A separate
//! volumetric representation is used for the camera at all three coarse levels.
use super::volume::Habit;
use crate::{
    Mesh, Vec3,
    model::{Canopy, VIEW_COUNT as VIEWS},
};
/// Five camera transitions in metres, evaluated once for each prototype.
/// The same broad leaves can grow on a small bush. Its height alone
/// would turn distinct blades into clumps while still tens of pixels
/// across. Use the actual mean spread of the retained L2 leaves.
/// Folded cedar sprays have a different chart and topology; their
/// slender crowns use crown width rather than stem length.
pub(super) fn errors(canopy: &Canopy, sprays: &Mesh, habit: Habit) -> [f32; 5] {
    let span = if habit != Habit::Cedar {
        let leaves = sprays.vertices.as_chunks::<3>().0;
        leaves
            .iter()
            .map(|v| (v[1].position - v[2].position).length())
            .sum::<f32>()
            / leaves.len().max(1) as f32
    } else {
        0.
    };
    let size = canopy.height().min(canopy.size[0]);
    let pixels = [
        50.,
        10.,
        7.2,
        if habit == Habit::Shrub { 2.15 } else { 4.1 },
    ];
    // A tall broadleaf loses individual petioles at the third boundary.
    // Keep those shoots while the crown occupies a large part of the
    // frame even when the individual leaf triangles have become smaller.
    let relative = if habit == Habit::Oak {
        [0.00089, 0.00235, 0.00505, 0.00865]
    } else {
        [0.00089, 0.00210, 0.00354, 0.00865]
    };
    let [e0, e1, e2, e3] = std::array::from_fn(|i| (relative[i] * size).max(span / pixels[i]));
    [
        e0,
        e1,
        e2,
        e3,
        skyline_error(canopy.height(), canopy.size[0], e3),
    ]
}
/// A thin tree covers fewer pixels than a spreading tree of equal height.
/// Switch at the area of a 56 px square, but retain tall silhouettes until
/// their larger extent drops below 80 px. This is independent of residency.
fn skyline_error(height: f32, width: f32, last: f32) -> f32 {
    let footprint = (height * width).sqrt() / 56.;
    footprint.max(height.max(width) / 80.).max(last * 1.5)
}

/// Distance from an eye to the central stem segment. Keep the foot
/// of a tall tree detailed even when its centre is high above the eye.
pub fn distance(center_distance: f32, vertical: f32, height: f32) -> f32 {
    let dy = vertical.abs();
    let edge = (dy - 0.25 * height).max(0.);
    (center_distance * center_distance + (edge - dy) * (edge + dy))
        .max(0.0001)
        .sqrt()
}
pub const GRID: [usize; 2] = [6, 7];
pub const TRIANGLES: usize = 2 * GRID[0] * GRID[1];
use crate::model::{Tile, ViewLayout, axes, grid};

fn tile(c: &Canopy, view: usize) -> Tile {
    ViewLayout::for_size(c.size).tile(view)
}

pub fn surface(c: &Canopy, view: usize) -> Mesh {
    let tile = tile(c, view);
    let [width, height] = tile.extent().map(|v| v / 8);
    let start = (0..3).map(|i| (Canopy::SIDE >> i).pow(2)).sum::<usize>();
    let mut m = Mesh::default();
    // Keep the cap inside the crown when viewed steeply from above.
    let depth = if view == 8 { c.size[1] } else { c.size[0] };
    grid(&mut m, tile, GRID, c.center, c.size, |u, v| {
        let px = (u * width as f32) as usize;
        let py = (v * height as f32) as usize;
        let mut weight = 0.;
        let mut value = 0.;
        for y in py.saturating_sub(2)..(py + 2).min(height) {
            for x in px.saturating_sub(2)..(px + 2).min(width) {
                let offset = 4 * (start + tile.index(3, x, y)) + 3;
                let alpha = f32::from(c.color[offset]) / 255.;
                let k = alpha
                    / (1.
                        + (x as f32 + 0.5 - u * width as f32).powi(2)
                        + (y as f32 + 0.5 - v * height as f32).powi(2));
                value += k * (f32::from(c.normal_depth[offset]) / 255. - 0.5);
                weight += k;
            }
        }
        let gain = if view == 8 { 0.91 } else { 0.59 };
        depth * gain * value / weight.max(0.14)
    });
    m
}

/// The bottom of a side capture includes the trunk, bent onto the
/// depth surface of the crown. Do not project that decal back onto
/// the actual stem. Cut the last row through the first live shoots.
/// Keep the cap intact for light from overhead.
pub fn crown(mut shape: Mesh, view: usize, foliage: &Mesh) -> Mesh {
    if view == VIEWS - 1 {
        return shape;
    }
    let y_min = foliage
        .vertices
        .iter()
        .map(|v| v.position.y())
        .fold(f32::INFINITY, f32::min);
    let stride = GRID[0] + 1;
    for row in 1..=GRID[1] {
        if shape.vertices[row * stride].position.y() >= y_min {
            continue;
        }
        for x in 0..stride {
            let previous = shape.vertices[(row - 1) * stride + x];
            let v = &mut shape.vertices[row * stride + x];
            let t = ((previous.position.y() - y_min) / (previous.position.y() - v.position.y()))
                .clamp(0.01, 1.);
            v.position = previous.position + (v.position - previous.position) * t;
            for (u, base) in v.uv.iter_mut().zip(previous.uv) {
                *u = base + (*u - base) * t;
            }
        }
        shape.indices.truncate(row * GRID[0] * 6);
        shape.vertices.truncate((row + 1) * stride);
        break;
    }
    shape
}

/// The leading sweep of the reduced wood mesh is the bole. The
/// detached limbs are already included with the light-facing crown.
/// The first triangle of the next sweep references only new vertices.
pub fn stem(wood: &Mesh) -> Mesh {
    let mut vertices = 0;
    let mut indices = 0;
    for tri in wood.indices.as_chunks::<3>().0 {
        if indices != 0 && tri.iter().all(|&v| v as usize >= vertices) {
            break;
        }
        vertices = vertices.max(*tri.iter().max().unwrap() as usize + 1);
        indices += 3;
    }
    Mesh {
        vertices: wood.vertices[..vertices].to_vec(),
        indices: wood.indices[..indices].to_vec(),
    }
}

// The standard atlas preserves a fixed alpha-test quantile. A stochastic
// cutoff instead needs the fraction of projected leaf area. Reconstruct
// that independently from unscaled level zero for each aspect. Keep the
// transparent gutter even in the two rotated cedar tiles.
fn projected_area(color: &mut [u8], tile: Tile, start: usize, level: usize) {
    let previous = start - (Canopy::SIDE >> (level - 1)).pow(2);
    let [w, h] = tile.extent().map(|n| n >> level);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let a = |u, v| u16::from(color[4 * (previous + tile.index(level - 1, u, v)) + 3]);
            let (u, v) = (2 * x, 2 * y);
            let sum = a(u, v) + a(u + 1, v) + a(u, v + 1) + a(u + 1, v + 1);
            color[4 * (start + tile.index(level, x, y)) + 3] = ((sum + 2) / 4) as u8;
        }
    }
}

/// Per-texel crown cavity, measured from the 8 surrounding portions of
/// the same front surface. Integrate a narrow hollow and the large lobe
/// separately so the silhouette does not turn into a uniformly bright mass.
/// No incident-light directions or scene colours enter this calculation.
pub fn foliage(c: &Canopy) -> [Vec<u8>; 2] {
    let mut color = c.color.clone();
    let mut detail = c.normal_depth.clone();
    let mut start = 0;
    for level in 0..Canopy::MIPS {
        for view in 0..VIEWS {
            let tile = tile(c, view);
            if level > 0 {
                projected_area(&mut color, tile, start, level);
            }
            let [width, height] = tile.extent().map(|v| (v >> level) as i32);
            let idx = |x, y| 4 * (start + tile.index(level, x as usize, y as usize));
            let mut cavity = vec![0.; (width * height) as usize];
            let reach = (width / 16).max(1);
            for y in 0..height {
                for x in 0..width {
                    let i = idx(x, y);
                    let depth = f32::from(c.normal_depth[i + 3]);
                    if c.color[i + 3] == 0 {
                        continue;
                    }
                    let mut cover = 0.;
                    for (r, weight) in [(1, 0.46), (reach, 0.34), (reach * 2, 0.20)] {
                        let diameter = 255. * r as f32 / width as f32;
                        for (a, b) in [
                            (-r, -r),
                            (0, -r),
                            (r, -r),
                            (-r, 0),
                            (r, 0),
                            (-r, r),
                            (0, r),
                            (r, r),
                        ] {
                            if !(0..width).contains(&(x + a)) || !(0..height).contains(&(y + b)) {
                                continue;
                            }
                            let j = idx(x + a, y + b);
                            let opacity = (f32::from(c.color[j + 3]) / 110.).min(1.);
                            let delta =
                                (f32::from(c.normal_depth[j + 3]) - depth) / (diameter + 3.);
                            cover += weight * opacity * delta.clamp(0., 1.) * 0.125;
                        }
                    }
                    cavity[(y * width + x) as usize] = cover;
                }
            }
            for y in 0..height {
                for x in 0..width {
                    let i = idx(x, y);
                    let px = &mut detail[i..i + 4];
                    let cover = cavity[(y * width + x) as usize];
                    let elevation = if view == 8 {
                        1.
                    } else {
                        1. - y as f32 / height as f32
                    };
                    let opening = (elevation * 0.50 + (f32::from(px[3]) / 255. - 0.43) * 1.17
                        - 1.6 * cover
                        + 0.19)
                        .clamp(0.05, 1.);
                    // In an unresolved clump only the unoccluded part
                    // returns light. Retain a nonzero diffuse contribution
                    // from the lower layers through multiple scattering.
                    let k = 0.714 + 0.314 * opening;
                    // The distant lobes are leaf clusters with only a
                    // fraction of the shoot/stem contribution of a twig.
                    for (channel, gain) in color[i..i + 3].iter_mut().zip([0.987, 1.022, 0.958]) {
                        *channel = (f32::from(*channel) * k * gain).round() as u8;
                    }
                    // Turn the normal along the larger lobes too. Derive slopes
                    // in physical units from the orthographic depth surface,
                    // ignoring gaps and holding the finer leaf normals.
                    let near = (width / 42).max(1);
                    let depth = f32::from(c.normal_depth[i + 3]);
                    let tap = |a: i32, b: i32| {
                        if !(0..width).contains(&a) || !(0..height).contains(&b) {
                            return depth;
                        }
                        let j = idx(a, b);
                        let opacity = (f32::from(c.color[j + 3]) / 176.).min(1.);
                        depth + opacity * (f32::from(c.normal_depth[j + 3]) - depth)
                    };
                    let span = if view == 8 { c.size[0] } else { c.size[1] };
                    let scale =
                        if view == 8 { c.size[1] } else { c.size[0] } / (510. * near as f32);
                    let du =
                        (tap(x - near, y) - tap(x + near, y)) * width as f32 * scale / c.size[0];
                    let dv = (tap(x, y - near) - tap(x, y + near)) * height as f32 * scale / span;
                    let taper = 0.224 / (1. + du * du + dv * dv).sqrt();
                    let n = |b: u8, g: f32, t: f32| {
                        ((f32::from(b) - 127.5) * 0.58 + (g * taper + t) * 127. + 127.5)
                            .clamp(1., 254.) as u8
                    };
                    let upward = if view == 8 {
                        0.
                    } else {
                        -(elevation - 0.29) * 0.46
                    };
                    px[0] = n(px[0], du, 0.);
                    px[1] = n(px[1], dv, upward);
                    px[2] = (87. + 168. * opening) as u8;
                    px[3] = (40. + 29. * opening) as u8;
                }
            }
        }
        start += (Canopy::SIDE >> level).pow(2);
    }
    [color, detail]
}

/// Light-space occlusion, independent of the camera's colour LOD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shadow {
    Projection(u8),
    Branches,
}

const BRANCH_STEPS: u8 = 32;
const TURN_STEPS: u8 = 8;

#[derive(Clone, Copy, Default)]
pub struct Aspect {
    active: Option<Shadow>,
    outgoing: Option<Shadow>,
    steps_left: u8,
}

impl Aspect {
    /// Charge the tree for its slot until the *last* branch draw is gone.
    pub fn branches(&self) -> bool {
        self.active == Some(Shadow::Branches) || self.outgoing == Some(Shadow::Branches)
    }

    /// Start replacing the light-space image while a broad crown still
    /// fits in view. On retreat, only the *target* gets the exit margin:
    /// a fading branch layer still owns its slot, but can't latch itself.
    fn branch_reach(&self, height: f32, width: f32) -> f32 {
        let close = (3. + 0.36 * height).min(9.);
        let enter = close.max(width.min(16.));
        if self.active == Some(Shadow::Branches) {
            1.12 * enter
        } else {
            enter
        }
    }

    /// Called in distance order. A bush below the eye must not prevent
    /// a wide tree behind it from receiving detailed shadows when the
    /// bush itself is outside its shadow range. Desired layers and slots
    /// still occupied by a previous owner are accounted for separately.
    pub fn request_branches(
        &self,
        depth: f32,
        height: f32,
        width: f32,
        requests: &mut usize,
    ) -> bool {
        if *requests == 0 || depth >= self.branch_reach(height, width) {
            return false;
        }
        *requests -= 1;
        true
    }

    /// Keep one complementary pair, even if the sun turns while the
    /// camera enters a tree. The caller withholds the slots of all
    /// previous branch owners before updating any trees this frame.
    pub fn update(
        &mut self,
        local: Vec3,
        detailed: bool,
        nearby: bool,
        available: &mut usize,
    ) -> [(Shadow, u8); 2] {
        let held = self.branches();
        let required = if detailed && nearby && (held || *available != 0) {
            Shadow::Branches
        } else {
            Shadow::Projection(Canopy::view(local) as u8)
        };
        let active = self.active.unwrap_or(required);
        // The outer district is budgeted for exactly one projection.
        if self.active.is_none() || !detailed {
            self.active = Some(required);
            self.outgoing = None;
            self.steps_left = 0;
        } else if self.outgoing.is_some() {
            // Retrace the exact same pair on a U-turn. A new azimuth
            // waits until this pair has released the second draw.
            if held && (active == Shadow::Branches) != nearby {
                std::mem::swap(&mut self.active, &mut self.outgoing);
                self.steps_left = BRANCH_STEPS - self.steps_left;
            }
        } else if active != required {
            let change = match (active, required) {
                // About three degrees of hysteresis on octant boundaries.
                (Shadow::Projection(a), Shadow::Projection(b)) => {
                    let delta = axes(b as usize)[2] - axes(a as usize)[2];
                    delta.dot(local) > 0.039 * local.length()
                }
                _ => true,
            };
            if change {
                self.active = Some(required);
                self.outgoing = Some(active);
                self.steps_left = if held || required == Shadow::Branches {
                    BRANCH_STEPS
                } else {
                    TURN_STEPS
                };
            }
        }
        let chosen = self.active.unwrap_or(required);
        if chosen == Shadow::Branches && !held {
            *available -= 1;
        }
        let Some(other) = self.outgoing else {
            return [(chosen, 255), (chosen, 0)];
        };
        self.steps_left -= 1;
        if self.steps_left == 0 {
            self.outgoing = None;
            return [(chosen, 255), (chosen, 0)];
        }
        // Always give branches the lower ranks of the stable VSM mask,
        // regardless of direction. Ease both ends of the visible change
        // in self-shadowing. Rotations between two projections stay short.
        let (projection, step) = match (chosen, other) {
            (Shadow::Branches, p) => (p, BRANCH_STEPS - self.steps_left),
            (p, Shadow::Branches) => (p, self.steps_left),
            _ => {
                let w = (TURN_STEPS - self.steps_left) * 32;
                return [(chosen, w), (other, 255 - w)];
            }
        };
        let t = f32::from(step) / f32::from(BRANCH_STEPS);
        let w = (255. * t * t * (3. - 2. * t)).round() as u8;
        [(Shadow::Branches, w), (projection, 255 - w)]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_crowns_keep_large_blades_and_scale_with_their_source() {
        let thresholds = |size: f32, width: f32, habit: Habit| {
            let c = Canopy {
                center: Vec3::Y,
                size: [1.6 * size, 2. * size],
                color: vec![],
                normal_depth: vec![],
                relief: Mesh::default(),
            };
            let mut leaves = Mesh::default();
            for span in [width * 0.5, width * 1.5] {
                for position in [Vec3::Y, Vec3::ZERO, Vec3::X * span] {
                    leaves.vertices.push(crate::Vertex {
                        position,
                        normal: Vec3::Z,
                        uv: [0.25, if habit == Habit::Cedar { 0.75 } else { 0.25 }],
                        tangent: [1., 0., 0., 1.],
                        wind: [0.; 2],
                    });
                }
            }
            errors(&c, &leaves, habit)
        };
        let shrub = thresholds(1., 0.11, Habit::Shrub);
        let narrow = thresholds(1., 0.01, Habit::Shrub);
        let cedar = thresholds(1., 0.11, Habit::Cedar);
        assert_eq!(narrow, cedar);
        let area = 1.6 * 2. / crate::model::GUTTER;
        assert!((cedar[4] - area.sqrt() / 56.).abs() < 1e-6);
        assert_eq!(skyline_error(20., 1., 0.02), 0.25);
        assert_eq!(skyline_error(1., 20., 0.02), 0.25);
        assert!(shrub[4] >= 1.5 * shrub[3]);
        assert!(shrub.windows(2).all(|v| v[0] < v[1]));
        assert_eq!(shrub.map(|e| e * 2.), thresholds(2., 0.22, Habit::Shrub));
        assert!(0.11 / narrow[2] > 18.);
        assert!((0.11 / shrub[2] - 7.2).abs() < 0.001);
    }
    #[test]
    fn side_shadow_stops_at_shoots_but_cap_and_colour_stay_whole() {
        for layout in [ViewLayout::Square, ViewLayout::Tall] {
            for view in 0..VIEWS {
                let mut mesh = Mesh::default();
                let tile = layout.tile(view);
                grid(&mut mesh, tile, GRID, Vec3::Y * 6., [7., 14.], |_, _| 0.);
                let mut leaves = mesh.clone();
                for v in &mut leaves.vertices {
                    v.position = Vec3::Y * 4.5;
                }
                let clipped = crown(mesh.clone(), view, &leaves);
                crate::model::validate(&clipped).unwrap();
                if view == 8 {
                    assert_eq!(mesh, clipped);
                } else {
                    assert!(clipped.indices.len() < mesh.indices.len());
                    assert_eq!(clipped.vertices[0], mesh.vertices[0]);
                    let bottom = clipped.vertices.last().unwrap();
                    assert!((bottom.position.y() - 4.5).abs() < 0.001);
                    let top = mesh.vertices[GRID[0]].uv;
                    let end = mesh.vertices.last().unwrap().uv;
                    let expected: [f32; 2] =
                        std::array::from_fn(|i| top[i] + (end[i] - top[i]) * (8.5 / 14.));
                    assert!(
                        bottom
                            .uv
                            .into_iter()
                            .zip(expected)
                            .all(|(a, b)| (a - b).abs() < 0.00001)
                    );
                }
            }
        }
    }
    #[test]
    fn crown_mips_measure_area_without_crossing_an_aspect_boundary() {
        for layout in [ViewLayout::Square, ViewLayout::Tall] {
            let mut color = vec![0; Canopy::map_bytes()];
            for view in 0..VIEWS {
                let tile = layout.tile(view);
                let [w, h] = tile.extent();
                for y in 1..h - 1 {
                    for x in 1..w - 1 {
                        color[4 * tile.index(0, x, y) + 3] = if (x + y) % 2 == 0 {
                            (view + 1) as u8 * 26
                        } else {
                            0
                        };
                    }
                }
            }
            let mut offset = Canopy::SIDE.pow(2);
            for mip in 1..Canopy::MIPS {
                for view in 0..VIEWS {
                    let tile = layout.tile(view);
                    let [w, h] = tile.extent().map(|n| n >> mip);
                    projected_area(&mut color, tile, offset, mip);
                    let sample = |x, y| color[4 * (offset + tile.index(mip, x, y)) + 3];
                    assert_eq!(sample(w / 2, h / 2), (view + 1) as u8 * 13);
                    assert_eq!(sample(0, h / 2), 0);
                    assert_eq!(sample(w - 1, h / 2), 0);
                    assert_eq!(sample(w / 2, h - 1), 0);
                }
                offset += (Canopy::SIDE >> mip).pow(2);
            }
        }
    }
    #[test]
    fn close_shadows_hold_their_slot_through_both_fades() {
        use Shadow::{Branches, Projection};
        let mut tree = Aspect::default();
        let mut next = Aspect::default();
        let mut available = 1;
        assert_eq!(
            tree.update(Vec3::Z, true, false, &mut available)[0],
            (Projection(0), 255)
        );
        // A moving light cannot create a third layer. Coverage changes
        // by at most 5% of the mask on any one frame.
        let mut previous = 0;
        for step in 1..=BRANCH_STEPS {
            let pair = tree.update(Vec3::X, true, true, &mut available);
            assert_eq!(pair[0].0, Branches);
            let weight = pair[0].1;
            assert!(weight > previous && weight - previous <= 12);
            previous = weight;
            if step < BRANCH_STEPS {
                assert_eq!(pair[1], (Projection(0), 255 - weight));
            }
            assert!(tree.branches());
            assert_eq!(available, 0);
            assert_eq!(
                next.update(Vec3::Y, true, true, &mut available)[0],
                (Projection(8), 255)
            );
        }
        assert_eq!(previous, 255);
        for step in 1..=BRANCH_STEPS {
            let pair = tree.update(Vec3::X, true, false, &mut available);
            if step < BRANCH_STEPS {
                assert_eq!(pair[0].0, Branches);
                assert_eq!(pair[1].0, Projection(2));
                assert!(pair[0].1 < previous && previous - pair[0].1 <= 12);
                assert_eq!(pair[0].1 + pair[1].1, 255);
                previous = pair[0].1;
            } else {
                assert_eq!(pair[0], (Projection(2), 255));
                assert_eq!(previous, 1);
            }
            assert_eq!(tree.branches(), step < BRANCH_STEPS);
            assert_eq!(available, 0);
        }
        available = 1;
        assert_eq!(
            next.update(Vec3::Y, true, true, &mut available)[0],
            (Branches, 1)
        );
        assert_eq!(available, 0);
        // The outer ring must immediately fit its single draw.
        assert_eq!(
            next.update(Vec3::Z, false, true, &mut available),
            [(Projection(0), 255), (Projection(0), 0)]
        );
        assert!(!next.branches());
    }

    #[test]
    fn only_eligible_crowns_compete_for_the_near_shadow_budget() {
        let tree = Aspect::default();
        let mut requests = 2;
        assert!(!tree.request_branches(5., 1.7, 3., &mut requests));
        assert!(!tree.request_branches(6., 2., 4., &mut requests));
        assert!(tree.request_branches(7., 18., 6., &mut requests));
        assert!(tree.request_branches(13., 12., 17., &mut requests));
        assert!(!tree.request_branches(14., 12., 17., &mut requests));
        assert_eq!(requests, 0);
    }

    #[test]
    fn approaching_and_retreating_use_the_same_shadow_texels() {
        let mut tree = Aspect::default();
        let mut free = 1;
        let reach = tree.branch_reach(12., 11.);
        assert!(reach > tree.branch_reach(12., 4.));
        assert_eq!(tree.branch_reach(30., 20.), 16.);
        let far = tree.update(Vec3::Z, true, false, &mut free);
        let mut steps = vec![far];
        for _ in 0..BRANCH_STEPS / 2 {
            steps.push(tree.update(Vec3::Z, true, true, &mut free));
        }
        assert_eq!(tree.branch_reach(12., 11.), reach * 1.12);
        assert_eq!(free, 0);
        steps.pop();
        for &pair in steps.iter().rev() {
            assert_eq!(tree.update(Vec3::X, true, false, &mut free), pair);
            assert_eq!(tree.branch_reach(12., 11.), reach);
        }
        assert!(!tree.branches());
    }

    #[test]
    fn hysteresis_and_turns_preserve_a_single_crown() {
        use Shadow::Projection;
        let mut aspect = Aspect::default();
        let mut available = 0;
        let mut turn = |v| aspect.update(v, true, true, &mut available);
        assert_eq!(turn(Vec3::Z)[0], (Projection(0), 255));
        let grazes = Vec3::new(0.42, 0., 1.);
        for _ in 0..30 {
            assert_eq!(turn(grazes)[0], (Projection(0), 255));
        }
        for view in [1, 2, 7, 8, 4] {
            for progress in 1..=8 {
                let pair = turn(axes(view)[2]);
                assert_eq!(
                    pair[0],
                    (Projection(view as u8), (progress * 32).min(255) as u8)
                );
                assert_eq!(pair[0].1 + pair[1].1, 255);
            }
        }
        assert_eq!(
            aspect.update(Vec3::X, false, false, &mut available)[0],
            (Projection(2), 255)
        );
    }
}
