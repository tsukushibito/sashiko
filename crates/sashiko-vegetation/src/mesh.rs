//! Continuous sweeps within a branch, flared overlapping collars at forks.
//! Coarser levels collapse descendants onto their closest surviving ancestor.
mod canopy;
use crate::{growth::radial, *};
use canopy::Canopy;
use std::f32::consts::{FRAC_PI_2, TAU};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub uv: [f32; 2],
    /// Height-weighted trunk sway and higher-frequency branch motion.
    pub wind: [f32; 2],
}

#[derive(Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Level {
    pub wood: Mesh,
    pub foliage: Mesh,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct TrunkCollider {
    pub base: Vec3,
    pub top: Vec3,
    pub radius: f32,
}

#[derive(Debug, PartialEq)]
pub struct VegetationAsset {
    pub material: String,
    pub lods: [Level; 3],
    pub collider: TrunkCollider,
    pub height: f32,
}

pub fn build_asset(tree: &TreeSkeleton) -> Result<VegetationAsset, Error> {
    let height = tree.segments.iter().map(|s| s.tip.y()).fold(0., f32::max);
    let root = tree.segments[0];
    let top = tree
        .segments
        .iter()
        .take_while(|s| s.year <= tree.species.first_branch)
        .filter(|s| s.order == 0)
        .last();
    let collider = TrunkCollider {
        base: Vec3::ZERO,
        top: top.unwrap_or(&root).tip,
        radius: root.radius * 1.12,
    };
    let topology = Topology::new(tree);
    Ok(VegetationAsset {
        material: tree.species.material.clone(),
        height,
        collider,
        lods: [
            build_level(tree, &topology, 0, height)?,
            build_level(tree, &topology, 1, height)?,
            build_level(tree, &topology, 2, height)?,
        ],
    })
}

/// Preserve every branch junction. Along the last retained order, connect
/// longer runs with a single sweep and transfer the omitted sprays to the
/// nearest surviving axis. The original skeleton and its IDs stay untouched.
struct Topology {
    terminal: Vec<bool>,
    continues: Vec<bool>,
    canopy: Canopy,
}

impl Topology {
    fn new(tree: &TreeSkeleton) -> Self {
        let mut terminal = vec![true; tree.segments.len()];
        let mut continues = vec![false; terminal.len()];
        for s in &tree.segments {
            if let Some(p) = s.parent {
                terminal[p] = false;
                continues[p] |= s.order == tree.segments[p].order;
            }
        }
        let canopy = Canopy::fit(tree, &terminal);
        Self {
            terminal,
            continues,
            canopy,
        }
    }
}

fn simplify(
    source: &TreeSkeleton,
    topology: &Topology,
    lod: usize,
) -> (TreeSkeleton, Vec<Cluster>) {
    let segments = &source.segments;
    let last_order = 3 - lod as u8;
    let mut reduced = TreeSkeleton {
        segments: Vec::with_capacity(segments.len()),
        config: source.config,
        species: source.species.clone(),
    };
    let mut clusters = Vec::<Cluster>::new();
    let mut retained = Vec::with_capacity(segments.len());
    let stride = [1, 3, 4][lod];
    for (i, &s) in segments.iter().enumerate() {
        let parent = s.parent.map(|p| retained[p]);
        let fork = s.parent.is_some_and(|p| s.order != segments[p].order);
        let keep = s.order < last_order
            || (s.order == last_order && (fork || !topology.continues[i] || s.year % stride == 0));
        let attachment = if keep {
            let index = reduced.segments.len();
            reduced.segments.push(Segment { parent, ..s });
            clusters.push(Cluster {
                source: i,
                ..Cluster::default()
            });
            index
        } else {
            parent.expect("trunk is always retained")
        };
        retained.push(attachment);
        if topology.terminal[i] && (s.bud != Bud::Dead || lod == 0) {
            let group = &mut clusters[attachment];
            group.sum += s.tip;
            group.direction += (s.tip - source.start(&s)).normalize_or_zero();
            group.count += 1;
        }
    }
    (reduced, clusters)
}

fn build_level(
    source: &TreeSkeleton,
    topology: &Topology,
    lod: usize,
    height: f32,
) -> Result<Level, Error> {
    let mut level = Level::default();
    let (tree, crown) = simplify(source, topology, lod);
    let segments = &tree.segments;
    let mut child = vec![None; segments.len()];
    for (i, s) in segments.iter().enumerate() {
        if let Some(p) = s.parent
            && s.order == segments[p].order
        {
            child[p] = Some(i);
        }
    }
    let mut rings = vec![None; segments.len()];
    let path = Sweep {
        tree: &tree,
        canopy: &topology.canopy,
        height,
        lod,
    };
    for (i, s) in segments.iter().enumerate() {
        let previous = s.parent.and_then(|p| rings[p]);
        rings[i] = Some(path.append(&mut level.wood, s, previous, child[i])?);
        if crown[i].count > 0 {
            path.leaves(&mut level, s, crown[i])?;
        }
    }
    Ok(level)
}

#[derive(Debug, Clone, Copy, Default)]
struct Cluster {
    source: usize,
    sum: Vec3,
    direction: Vec3,
    count: u32,
}

#[derive(Clone, Copy)]
struct Ring {
    base: u32,
    right: Vec3,
    distance: f32,
    u_scale: f32,
}

struct Section {
    origin: Vec3,
    axis: Vec3,
    radius: f32,
    step: f32,
}

struct Sweep<'a> {
    tree: &'a TreeSkeleton,
    canopy: &'a Canopy,
    height: f32,
    lod: usize,
}

impl Sweep<'_> {
    fn sides(&self, order: u8) -> u32 {
        [[16, 7, 4, 3], [9, 4, 3, 3], [5, 3, 3, 3]][self.lod][order as usize]
    }

    fn wind(&self, p: Vec3, s: &Segment) -> [f32; 2] {
        let h = (p.y() / self.height).clamp(0., 1.);
        [h * h, (s.order as f32 / 3.).min(1.) * h.sqrt()]
    }

    fn append(
        &self,
        mesh: &mut Mesh,
        s: &Segment,
        previous: Option<Ring>,
        next: Option<usize>,
    ) -> Result<Ring, Error> {
        let start = self.tree.start(s);
        let delta = s.tip - start;
        let axis = delta.normalize_or_zero();
        let end_axis = next.map_or(axis, |i| {
            let forward = (self.tree.segments[i].tip - s.tip).normalize_or_zero();
            (axis + forward).normalize_or_zero()
        });
        let sides = self.sides(s.order);
        let parent = s.parent.map(|i| &self.tree.segments[i]);
        let fork = parent.is_some_and(|p| p.order != s.order);
        let mut remaining = 1.;
        let mut ring = if let Some(ring) = previous.filter(|_| !fork) {
            ring
        } else {
            let tile = self.tree.species.bark_tile_m;
            let root = parent.is_none();
            let r = if let Some(p) = parent {
                (s.radius * 1.35).min(p.radius * 0.89)
            } else {
                s.radius * 1.65
            };
            let pivot = if root {
                start - Vec3::Y * (0.5 * r)
            } else {
                start
            };
            let frame = Ring {
                base: 0,
                right: radial(axis, 0.),
                distance: 0.,
                u_scale: (TAU * r / tile).round().max(1.),
            };
            let base = self.ring(
                mesh,
                s,
                frame,
                Section {
                    origin: pivot,
                    axis,
                    radius: r,
                    step: 0.,
                },
            )?;
            if self.lod == 0 && (root || s.order == 1) {
                let step = if root { 0.38 } else { 0.26 };
                remaining -= step;
                let collar = self.ring(
                    mesh,
                    s,
                    base,
                    Section {
                        origin: start + delta * step,
                        axis,
                        radius: s.radius * 1.09,
                        step: delta.length() * step,
                    },
                )?;
                join(mesh, base, collar, sides)?;
                collar
            } else {
                base
            }
        };
        let end = self.ring(
            mesh,
            s,
            ring,
            Section {
                origin: s.tip,
                axis: end_axis,
                radius: if next.is_none() {
                    s.radius * 0.48
                } else {
                    s.radius
                },
                step: delta.length() * remaining,
            },
        )?;
        join(mesh, ring, end, sides)?;
        ring = end;
        if next.is_none() {
            let center = mesh.vertices.len() as u32;
            let pos = s.tip + axis * (0.66 * s.radius);
            mesh.vertices.push(Vertex {
                position: pos,
                normal: axis,
                uv: [0.5, ring.distance],
                wind: self.wind(pos, s),
            });
            for j in 0..sides {
                mesh.triangle(ring.base + j, ring.base + j + 1, center)?;
            }
        }
        Ok(ring)
    }

    fn ring(
        &self,
        mesh: &mut Mesh,
        s: &Segment,
        prev: Ring,
        section: Section,
    ) -> Result<Ring, Error> {
        let Section {
            origin,
            axis,
            radius: r,
            step,
        } = section;
        let count = self.sides(s.order);
        mesh.check_space(count as usize + 2)?;
        let mut right = prev.right - axis * prev.right.dot(axis);
        if right.dot(right) < 0.001 {
            right = radial(axis, 0.);
        }
        let right = right.normalize_or_zero();
        let forward = axis.cross(right);
        let distance = prev.distance + step / self.tree.species.bark_tile_m;
        let base = mesh.vertices.len() as u32;
        for j in 0..=count {
            let angle = (j % count) as f32 * TAU / count as f32;
            let n = right * angle.cos() + forward * angle.sin();
            let ripple = if s.order == 0 {
                (5. * angle).sin() * (if origin.y() <= 0. { 0.22 } else { 0.042 })
                    + (3. * angle + distance * 0.4).sin() * 0.035
            } else {
                0.
            };
            let position = origin + n * (r * (1. + ripple));
            let normal = if step == 0.
                && let Some(i) = s.parent
            {
                let p = &self.tree.segments[i];
                let stem = (p.tip - self.tree.start(p)).normalize_or_zero();
                (n + (axis - stem * stem.dot(axis)) * 0.65).normalize_or_zero()
            } else {
                n
            };
            mesh.vertices.push(Vertex {
                position,
                normal,
                uv: [prev.u_scale * j as f32 / count as f32, -distance],
                wind: self.wind(position, s),
            });
        }
        Ok(Ring {
            base,
            right,
            distance,
            u_scale: prev.u_scale,
        })
    }

    // A tapered, triangular twig bridges the gap left by removing an axis.
    // The spray can stay at its original centre instead of stretching from
    // the trunk to the outer canopy.
    fn twig(&self, wood: &mut Mesh, s: &Segment, tip: Vec3) -> Result<(), Error> {
        let axis = (tip - s.tip).normalize_or_zero();
        let r = (self.tree.species.twig_radius_m * 1.45).min(s.radius);
        let base = wood.vertices.len() as u32;
        wood.check_space(6)?;
        for i in 0..3 {
            let normal = radial(axis, i as f32 * TAU / 3.);
            for (center, scale) in [(s.tip, 1.), (tip, 0.55)] {
                let position = center + normal * (scale * r);
                wood.vertices.push(Vertex {
                    position,
                    normal,
                    uv: [i as f32 * 0.33, scale],
                    wind: self.wind(position, s),
                });
            }
        }
        for i in 0..3 {
            let j = base + 2 * i;
            let k = base + 2 * ((i + 1) % 3);
            wood.triangle(j, k, k + 1)?;
            wood.triangle(j, k + 1, j + 1)?;
        }
        Ok(())
    }

    fn leaves(&self, level: &mut Level, s: &Segment, cluster: Cluster) -> Result<(), Error> {
        let p = &self.tree.species;
        let start = self.tree.start(s);
        let center = cluster.sum / cluster.count as f32;
        let reach = (center - s.tip).length();
        let branch = if cluster.direction.length() > 0.05 {
            cluster.direction.normalize_or_zero()
        } else {
            (s.tip - start).normalize_or_zero()
        };
        let span = p.leaf_span_m * (0.76 + 0.44 * unit(s.id, 201));
        let count = if s.bud == Bud::Dead {
            1
        } else {
            ((p.leaf_density * (1. + 0.18 * cluster.count.min(8) as f32) + unit(s.id, 203))
                as usize)
                .clamp(1, 5)
        };
        // Approximate the total leaf area of the tips represented by this
        // cluster. A long shoot must not also inflate the card's width.
        let area = if cluster.count == 1 {
            span * span
        } else {
            span * span * (cluster.count as f32 * p.leaf_density * 1.18 / count as f32).max(1.)
        };
        let length = area.sqrt();
        let half_width = length * 0.52;
        let origin = if reach > length * 0.44 {
            self.twig(&mut level.wood, s, center)?;
            center
        } else {
            s.tip
        };
        let mesh = &mut level.foliage;
        mesh.check_space(count * 4)?;
        for k in 0..count {
            let turn = unit(s.id, 202) * TAU + k as f32 * p.divergence_deg.to_radians();
            let outward = radial(branch, turn);
            let axis =
                (branch * 0.64 + outward * 0.56 + (center - origin) / length + Vec3::Y * 0.18)
                    .normalize_or_zero();
            let tangent = radial(axis, turn + FRAC_PI_2 * k as f32);
            let side = tangent * half_width;
            let bottom =
                origin - branch * ((s.tip - start).length().min(length * 0.64) * (0.14 * k as f32));
            let top = bottom + axis * length;
            let face = tangent.cross(axis).normalize_or_zero();
            let card = self.canopy.card(cluster.source, (top + bottom) * 0.5, face);
            let cell = if s.bud == Bud::Dead {
                3
            } else if k > 1 && self.lod == 0 {
                2
            } else {
                usize::from(unit(s.id, 300 + k as u64) > 0.48)
            };
            let u = (cell % 2) as f32 * 0.5;
            let v = (cell / 2) as f32 * 0.5;
            let first = mesh.vertices.len() as u32;
            for (position, du, dv) in [
                (bottom - side, 0., 0.5),
                (bottom + side, 0.5, 0.5),
                (top + side, 0.5, 0.),
                (top - side, 0., 0.),
            ] {
                let mut wind = self.wind(position, s);
                wind[1] = if dv == 0. { 1. } else { wind[1] };
                mesh.vertices.push(Vertex {
                    position,
                    normal: card.normal(position),
                    uv: [u + du, v + dv],
                    wind,
                });
            }
            let (a, b) = if card.reversed { (3, 1) } else { (1, 3) };
            mesh.triangle(first, first + a, first + 2)?;
            mesh.triangle(first, first + 2, first + b)?;
        }
        Ok(())
    }
}

impl Mesh {
    fn check_space(&self, count: usize) -> Result<(), Error> {
        if self.vertices.len() + count > 1_000_000 {
            Err(Error::Capacity("vertices"))
        } else {
            Ok(())
        }
    }
    fn triangle(&mut self, a: u32, b: u32, c: u32) -> Result<(), Error> {
        let p = |i: u32| self.vertices[i as usize].position;
        let n = (p(b) - p(a)).cross(p(c) - p(a));
        if !n.dot(n).is_finite() || n.dot(n) < 1e-24 {
            return Err(Error::Invalid("degenerate mesh"));
        }
        self.indices.extend([a, b, c]);
        Ok(())
    }
}

fn join(mesh: &mut Mesh, a: Ring, b: Ring, count: u32) -> Result<(), Error> {
    for j in 0..count {
        let (i, k) = (a.base + j, b.base + j);
        mesh.triangle(i, i + 1, k + 1)?;
        mesh.triangle(i, k + 1, k)?;
    }
    Ok(())
}
