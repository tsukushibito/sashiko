//! Prepare a single distance order. Camera and light consumers each walk
//! their own subset, without sorting twice or allocating another array.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Candidate {
    index: usize,
    distance_sq: f32,
    visible: bool,
    casts: bool,
}

impl Candidate {
    fn compare(a: &Self, b: &Self) -> std::cmp::Ordering {
        a.distance_sq
            .total_cmp(&b.distance_sq)
            .then(a.index.cmp(&b.index))
    }
}
fn visible(order: &[Candidate]) -> impl Iterator<Item = &Candidate> {
    order.iter().filter(|t| t.visible)
}

struct Ranks {
    camera: std::ops::RangeFrom<usize>,
    shadow: std::ops::RangeFrom<usize>,
    shadow_wind: usize,
}

impl Ranks {
    // Reserve wind for visible trees first. A shadow-only tree may use a
    // spare sample even if it comes first in the shared distance order.
    fn new(camera_wind: usize) -> Self {
        Self {
            camera: 0..,
            shadow: 0..,
            shadow_wind: NEAR_MOTION - camera_wind,
        }
    }
    fn take(&mut self, tree: Candidate, active: bool) -> (Option<usize>, Option<usize>, bool) {
        let camera = if tree.visible {
            self.camera.next()
        } else {
            None
        };
        let shadow = if tree.casts { self.shadow.next() } else { None };
        let moving = active
            && match camera {
                Some(rank) => rank < NEAR_MOTION,
                None if self.shadow_wind > 0 => {
                    self.shadow_wind -= 1;
                    true
                }
                None => false,
            };
        (camera, shadow, moving)
    }
}

struct TreePose {
    index: usize,
    depth: f32,
    root: Vec3,
    rest: Transform,
    bend: Option<[f32; 2]>,
}

struct Shadows {
    available: usize,
    targets: [usize; BRANCH_SHADOWS],
}

impl Shadows {
    // The branches casting onto a path can belong to a tree beyond
    // both of the nearest trunks. Estimate the distance to the upper
    // crown along the sunlight reaching the first few metres of view.
    // Limit the projection to one tree height and the promotion to 2x.
    fn targets(p: &Prepared, camera: &Camera, sun: Vec3) -> [usize; BRANCH_SHADOWS] {
        let mut best = [(f32::INFINITY, usize::MAX); BRANCH_SHADOWS];
        let forward = camera.forward();
        for c in p.order.iter().filter(|c| c.casts).take(DETAILED) {
            let bound = c.distance_sq * 0.25;
            if bound >= best[BRANCH_SHADOWS - 1].0 {
                break;
            }
            let s = &p.sites[c.index];
            let light = &p.history.current[c.index].light;
            let reach = light.branch_reach(s.height, s.width).powi(2);
            if s.detail <= 0. || bound >= reach {
                continue;
            }
            let crown = s.center + Vec3::Y * (s.lift + 0.2 * s.height) - camera.eye;
            let ahead = crown.dot(forward).clamp(0., 3.).min(0.25 * s.height);
            let delta = crown - forward * ahead;
            let offset = delta - sun * delta.dot(sun).clamp(0., s.height);
            let score = offset.dot(offset).clamp(bound, c.distance_sq);
            if score < reach {
                let mut next = (score, c.index);
                for slot in &mut best {
                    if next.0 < slot.0 {
                        std::mem::swap(slot, &mut next);
                    }
                }
            }
        }
        best.map(|(_, index)| index)
    }

    fn emit(
        &mut self,
        p: &mut Prepared,
        tree: &TreePose,
        rank: usize,
        direction: Vec3,
        counts: &mut WoodlandCounts,
    ) -> Result<()> {
        let TreePose {
            index,
            depth,
            root,
            rest,
            bend,
        } = *tree;
        let site = &p.sites[index];
        let history = &mut p.history.current[index];
        let detailed = rank < DETAILED;
        let moving = bend.is_some();
        let bend = bend.unwrap_or([0.; 2]);
        let group = &p.models[site.key];
        let keys = |j: usize| j * p.models.len() + site.key;
        let [s, c] = site.turn;
        let local = |v: Vec3| Vec3::new(c * v.x() + s * v.z(), v.y(), -s * v.x() + c * v.z());
        // Keep the bole attached to the receiver, including under
        // overhead light. The light-space crown can change
        // representation without disturbing this static caster.
        if detailed && site.detail > 0. {
            let wood = &group[STEM];
            p.batches.push(keys(STEM), wood.draw(0, rest, true));
            counts.shadow_triangles += wood.triangles;
        }
        // Hold the light-space transform until the displacement
        // at the very top exceeds a fraction of a leaf. A small
        // movement of the crown should not invalidate the bole's
        // pages. Colour and motion still follow every wind sample.
        let error = (bend[0] - history.shadow_lean[0]).hypot(bend[1] - history.shadow_lean[1])
            * site.height;
        if !moving || error > (0.005 + depth * 0.0009).min(0.022) {
            history.shadow_lean = bend;
        }
        let pose = if moving {
            rest.shear_xz(root.y(), history.shadow_lean)?
        } else {
            rest
        };
        let nearby = detailed && self.targets.contains(&index);
        let layers = history
            .light
            .update(local(direction), detailed, nearby, &mut self.available);
        for (k, (shape, weight)) in layers.into_iter().enumerate() {
            if weight == 0 {
                continue;
            }
            let t = if weight == 255 {
                pose
            } else if k == 0 {
                pose.with_virtual_shadow_coverage(weight, false)
            } else {
                pose.with_virtual_shadow_coverage(255 - weight, true)
            };
            let (key, part) = match shape {
                facets::Shadow::Branches => {
                    counts.branch_shadows += 1;
                    (MESHES, &group[LEAF_SHADOW])
                }
                facets::Shadow::Projection(view) => {
                    let i = STEM + usize::from(view) + 1;
                    (i, &group[i])
                }
            };
            let mut shade = part.draw(0, t, true);
            if weight < 255 || moving {
                shade.surface.shadow_update = ShadowUpdate::InterleaveFoliage;
            }
            p.batches.push(keys(key), shade);
            counts.shadow_triangles += part.triangles;
        }
        counts.casters += 1;
        Ok(())
    }
}

struct CameraPass {
    camera: Camera,
    wet: usize,
    beam: horizon::Beam,
    budget: detail::Budget,
    reach: f32,
    tips: detail::Tips,
    splits: usize,
}
impl CameraPass {
    fn emit(
        &mut self,
        p: &mut Prepared,
        tree: &TreePose,
        rank: usize,
        counts: &mut WoodlandCounts,
    ) -> Result<()> {
        let TreePose {
            index: i,
            depth,
            root,
            rest,
            bend,
        } = *tree;
        let site = &p.sites[i];
        let history = &mut p.history.current[i];
        let group = &p.models[site.key];
        let keys = |j: usize| j * p.models.len() + site.key;
        let camera = &self.camera;
        let focal = camera.focal;
        let wet = self.wet;
        let moving = bend.is_some();
        let pose = match bend {
            Some(bend) => rest.shear_xz(root.y(), bend)?,
            None => rest,
        };
        // A whole tree inside the view needs no per-branch tests.
        // Reuse local planes for both materials and both sides of a fade.
        let clips = (rank < pages::CLIP_LIMIT
            && !camera.contains_sphere(site.center + Vec3::Y * site.lift, site.radius))
        .then(|| pages::Frustum::new(camera, pose));
        let [sky, direct] = site.horizon.cover(&self.beam, depth);
        // Graph bark stages consume the entire LOD word. Keep the
        // neighbouring-canopy payload on the typed leaf passes only.
        let canopy = pose.with_foliage_occlusion(sky, direct);
        let distance = facets::distance(
            depth,
            site.center.y() + site.lift - camera.eye.y(),
            site.height,
        );
        let errors = if rank < DETAILED {
            let mut errors = self.budget.balance(
                std::array::from_fn(|j| site.errors[j] * site.detail * site.importance),
                group[PARTS + 1].triangles,
                self.reach,
            );
            self.tips.keep(rank, distance / focal, &mut errors);
            errors
        } else {
            // Do not carry a two-part mesh into a single-part budget.
            // Keep the history of the outer pair between frames.
            if history.had_bark {
                history.lod = Default::default();
            }
            [0.; 4]
        };
        let outer = site.errors[4] * site.importance;
        let errors = [errors[0], errors[1], errors[2], errors[3], outer];
        let selection = history.lod.select(errors, focal, distance, 1.);
        history.had_bark = false;
        for layer in selection.layers(255) {
            let level = layer.level;
            history.had_bark |= level < 4;
            if level >= 4
                && !moving
                && p.ridge
                    .hides(root - camera.eye, site.height, p.crowns[site.key])
            {
                counts.behind_ridge += 1;
                continue;
            }
            counts.levels[level] += 1;
            if layer.coverage() < 255 {
                counts.transitions += 1;
            }
            let transform = layer.transform(canopy);
            let (start, end) = if level >= 4 {
                let index = DISTANT + (level - 4);
                (index, index + 1)
            } else {
                (PARTS * level, PARTS * (level + 1))
            };
            for (j, part) in group.iter().enumerate().take(end).skip(start) {
                let surface = if level < 4 && j == start {
                    layer.transform(pose)
                } else {
                    transform
                };
                let motion = MotionId {
                    instance: MOTION_BASE + (((i * MESHES + j) as u64) << 25),
                    generation: 0,
                };
                // Individual near shoots have their own transforms. Their ID
                // follows the bud as neighbours enter and leave the view.
                let exact = |draw: RenderObject, index: usize| {
                    if moving {
                        draw.with_motion(MotionId {
                            instance: motion.instance + index as u64,
                            ..motion
                        })
                    } else {
                        draw
                    }
                };
                let emit = |draw, index: usize| -> Result<RenderObject> {
                    if moving && level < 4 && (level >= 2 || j == start) {
                        Ok(RigidMotion::new(motion).part(draw, index as u32)?)
                    } else {
                        Ok(exact(draw, index))
                    }
                };
                let draw = part.draw(wet, surface, false);
                let leaf = j == start + 1;
                // Preserve the near leaf ranges used for shoot selection
                // even when other parts have spent the split budget.
                let near_leaf = leaf && level < 2 && rank < pages::LIMIT;
                let split = clips.as_ref().filter(|_| self.splits >= pages::RUNS - 1);
                if level < 4 && (near_leaf || split.is_some()) {
                    let pages = if leaf {
                        &p.foliage[site.key][level]
                    } else {
                        &p.bark[site.key][level]
                    };
                    let ranges = split.map_or_else(
                        || pages::Ranges::full((part.triangles * 3) as u32),
                        |frustum| pages.ranges(frustum),
                    );
                    self.splits -= ranges.extra_draws();
                    if leaf
                        && level == 0
                        && rank < pages::LIMIT
                        && layer.coverage() == 255
                        && counts.shoots < needles::BUDGET
                        && let Some(sprigs) = &p.sprigs[site.key]
                    {
                        let view = needles::View {
                            pose,
                            eye: camera.eye,
                            focal,
                            light: [sky, direct],
                            surface: keys(j),
                            wet,
                        };
                        sprigs.draw(view, part, &mut p.batches, &ranges, counts, exact)?;
                        continue;
                    }
                    for (k, indices) in ranges.iter().enumerate() {
                        counts.triangles += indices.len() / 3;
                        p.batches
                            .push(keys(j), emit(draw.with_index_range(indices)?, k)?);
                    }
                } else {
                    p.batches.push(keys(j), emit(draw, 0)?);
                    counts.triangles += part.triangles;
                }
            }
        }
        Ok(())
    }
}

fn cull(
    p: &mut Prepared,
    camera: &Camera,
    sun: Option<Vec3>,
    counts: &mut WoodlandCounts,
) -> (detail::Budget, Shadows) {
    let focal = camera.focal;
    p.order.clear();
    let strip = sun.map(|dir| p.shadows.strip(camera.eye, dir));
    let mut budget = detail::Budget::default();
    let mut available = BRANCH_SHADOWS;
    let forward = camera.forward();
    for (i, s) in p.sites.iter_mut().enumerate() {
        let center = s.center + Vec3::Y * s.lift;
        if s.detail > 0. {
            counts.grounded += 1;
        }
        let visible = camera.depth(center, s.radius).is_some();
        let casts = strip.as_ref().is_some_and(|b| b.covers(center, s.radius))
            && camera.casts(center, s.radius);
        let history = p.history.start(i, visible || casts);
        if !visible && !casts {
            continue;
        }
        if !visible {
            history.lod = Default::default();
            history.had_bark = false;
        }
        if !casts {
            history.light = Default::default();
            history.shadow_lean = [0.; 2];
        } else if history.light.branches() {
            available -= 1;
        }
        let v = center - camera.eye;
        let d2 = v.dot(v);
        if visible {
            let linear = d2.sqrt().max(0.01);
            let depth = facets::distance(linear, v.y(), s.height);
            // Allow a crown at the edge to merge slightly
            // earlier than one under the crosshair. The bound
            // also covers an eye inside a tall tree's crown.
            let weight = (v.dot(forward) / linear + 0.12).clamp(0.45, 1.);
            s.importance = weight + (1. - weight) * (1. - depth / 4.).clamp(0., 1.);
            let scale = s.detail * s.importance * focal / depth;
            budget.observe(s.errors[0] * scale);
            let tree = &p.models[s.key];
            budget.count(s.errors[2] * scale, tree[2 * PARTS + 1].triangles);
        }
        p.order.push(Candidate {
            distance_sq: d2,
            index: i,
            visible,
            casts,
        });
    }
    p.order.sort_unstable_by(Candidate::compare);
    (
        budget,
        Shadows {
            available,
            targets: sun.map_or([usize::MAX; BRANCH_SHADOWS], |d| {
                Shadows::targets(p, camera, d)
            }),
        },
    )
}

fn nearby(p: &Prepared, camera: &Camera) -> Result<(detail::Tips, Ranks)> {
    let focal = camera.focal;
    let mut tips = detail::Tips::default();
    let mut camera_wind = 0;
    for (rank, near) in visible(&p.order)
        .take(NEAR_MOTION.max(pages::LIMIT))
        .enumerate()
    {
        let s = &p.sites[near.index];
        if rank < NEAR_MOTION && near.distance_sq < WIND_RANGE * WIND_RANGE && s.detail > 0. {
            camera_wind += 1;
        }
        if rank >= pages::LIMIT || p.sprigs[s.key].is_some() || s.detail <= 0. {
            continue;
        }
        // The stem can be far off axis while its nearest leaves
        // cover the screen. At twice the usual projected error the
        // two most exposed broadleaf crowns can hold on to LOD 1.
        let range = s.errors[1] * focal * s.detail / 2.;
        if near.distance_sq < (range * 1.25 + s.radius).powi(2) {
            let pose = s
                .pose
                .with_translation((s.root + Vec3::Y * s.lift).to_array())?;
            let near = p.foliage[s.key][1].nearest(camera, pose);
            tips.offer(rank, range / near);
        }
    }
    Ok((tips, Ranks::new(camera_wind)))
}

const WIND_RANGE: f32 = 26.;
pub(super) fn build(
    p: &mut Prepared,
    lens: Lens,
    extent: [u32; 2],
    sun: Option<Vec3>,
    env: &Snapshot,
    wet: f32,
    region: Option<&Region>,
) -> Result<WoodlandCounts> {
    let camera = Camera::new(lens, extent, sun);
    let wet = (wet.clamp(0., 1.) * 2.).round() as usize;
    let seconds = (env.time.wind as f64 / crate::environment::SECOND as f64) as f32;
    let wind = env.background.wind;
    let wind = wind * (0.0115 / wind.dot(wind).max(36.).sqrt());
    let mut counts = WoodlandCounts {
        total: p.sites.len(),
        caster_limit: p.shadows.limit,
        ..Default::default()
    };
    if let Some(region) = region {
        for s in &mut p.sites {
            s.lift = s.parent;
            s.detail = 0.;
        }
        region.forest(camera.eye, |page, weights| {
            counts.resident += page.seat(weights, &mut p.sites);
        });
    } else {
        counts.resident = counts.total;
    }
    p.batches.clear();
    p.ridge.update(region, camera.eye, camera.forward(), extent);
    let (budget, mut shadows) = cull(p, &camera, sun, &mut counts);
    let (tips, mut ranks) = nearby(p, &camera)?;
    let mut view = CameraPass {
        camera,
        wet,
        beam: horizon::Beam::new(sun),
        reach: budget.reach(),
        budget,
        tips,
        splits: p.budget.splits,
    };
    for j in 0..p.order.len() {
        let candidate = p.order[j];
        let index = candidate.index;
        let site = &p.sites[index];
        let depth = candidate.distance_sq.sqrt().max(0.01);
        let activity = ((WIND_RANGE - depth) / 14.).clamp(0., 1.) * site.detail;
        let (visible, caster, moving) = ranks.take(candidate, activity > 0.);
        let root = site.root + Vec3::Y * site.lift;
        let rest = site.pose.with_translation(root.to_array())?;
        let bend = moving.then(|| {
            let t = seconds * 1.3 + site.phase;
            let wave = 0.5 + 0.29 * t.sin() + 0.21 * (1.73 * t + site.phase).cos();
            (wind * (activity * wave)).to_array()
        });
        let tree = TreePose {
            index,
            depth,
            root,
            rest,
            bend,
        };
        if let (Some(direction), Some(rank)) = (sun, caster) {
            shadows.emit(p, &tree, rank, direction, &mut counts)?;
        }
        if let Some(rank) = visible {
            view.emit(p, &tree, rank, &mut counts)?;
        }
    }
    Ok(counts)
}

#[cfg(test)]
mod tests;
