use super::{Error, Vec3, valid_point};
use std::sync::Arc;

/// Distances are in metres. Zero range attaches a particle to its animated target.
#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub rest: Vec3,
    pub max_distance: f32,
    /// Maximum depth (m) behind the animated tangent plane, measured at the centre.
    pub backstop: Option<f32>,
}

/// Distance compliance (m/N) for edges, diagonals and second neighbours.
#[derive(Clone, Copy, Debug)]
pub struct Fabric {
    pub kg_per_m2: f32,
    pub radius: f32,
    pub stretch: f32,
    pub shear: f32,
    pub bend: f32,
    /// Optional spacing (m) for extra body contacts on long triangle edges.
    /// Bounded to seven interior samples per edge. Does not add dynamic masses.
    pub contact_spacing: Option<f32>,
}
impl Default for Fabric {
    fn default() -> Self {
        Self {
            kg_per_m2: 0.25,
            radius: 0.006,
            stretch: 0.0001,
            shear: 0.006,
            bend: 0.12,
            contact_spacing: None,
        }
    }
}

#[derive(Clone)]
pub(super) struct Link {
    pub a: usize,
    pub b: usize,
    pub length: f32,
    pub min_length: f32,
    pub compliance: f32,
    pub wa: f32,
    pub wb: f32,
}

pub(super) struct EdgeContact {
    pub a: usize,
    pub b: usize,
    pub t: f32,
    pub wa: f32,
    pub wb: f32,
}

#[derive(Clone)]
pub(super) struct Tether {
    pub pin: usize,
    pub end: usize,
    pub limit: f32,
}

#[derive(Clone)]
pub(super) struct Constraints {
    pub links: Vec<Link>,
    pub stretch_start: usize,
    pub tethers: Vec<Tether>,
}

/// Immutable, row-major garment. Each column runs from the attachment to the hem.
pub struct ClothAsset {
    pub(super) particles: Box<[Particle]>,
    pub(super) inverse_mass: Vec<f32>,
    pub(super) radius: f32,
    pub(super) triangles: Vec<[usize; 3]>,
    pub(super) width: f32,
    pub(super) constraints: Constraints,
    pub(super) has_backstop: bool,
    pub(super) contacts: Vec<EdgeContact>,
}

impl ClothAsset {
    pub fn particles(&self) -> &[Particle] {
        &self.particles
    }
    pub fn triangles(&self) -> &[[usize; 3]] {
        &self.triangles
    }
    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// A single ribbon with the given aerodynamic and mass width in metres.
    pub fn chain(points: &[Particle], width: f32, fabric: Fabric) -> Result<Arc<Self>, Error> {
        if !width.is_finite() || width <= 0. {
            return Err(Error::Asset);
        }
        Self::grid(points, 1, false, width, fabric)
    }
    pub fn strip(points: &[Particle], columns: usize, fabric: Fabric) -> Result<Arc<Self>, Error> {
        if columns < 2 {
            return Err(Error::Asset);
        }
        Self::grid(points, columns, false, 0., fabric)
    }
    /// A closed ring per row, without duplicating the seam. Also suits flared skirts.
    pub fn tube(points: &[Particle], columns: usize, fabric: Fabric) -> Result<Arc<Self>, Error> {
        if columns < 3 {
            return Err(Error::Asset);
        }
        Self::grid(points, columns, true, 0., fabric)
    }
    fn grid(
        points: &[Particle],
        n: usize,
        closed: bool,
        width: f32,
        f: Fabric,
    ) -> Result<Arc<Self>, Error> {
        let count = points.len();
        if count / n < 2
            || !count.is_multiple_of(n)
            || f.contact_spacing.is_some_and(|x| !x.is_finite() || x <= 0.)
            || ![f.radius, f.stretch, f.shear, f.bend]
                .into_iter()
                .all(|x| x.is_finite() && x >= 0.)
            || !f.kg_per_m2.is_finite()
            || f.kg_per_m2 <= 0.
            || points.iter().any(|p| {
                !valid_point(p.rest)
                    || !p.max_distance.is_finite()
                    || p.max_distance < 0.
                    || p.backstop.is_some_and(|d| !d.is_finite() || d < 0.)
            })
        {
            return Err(Error::Asset);
        }
        let mut mass = vec![0.; count];
        let mut triangles = Vec::new();
        let mut soft = Vec::new();
        let mut edges = Vec::new();

        let link = |a: usize, b: usize, compliance: f32| {
            let length = points[a].rest.distance_squared(points[b].rest).sqrt();
            if !length.is_normal() {
                return Err(Error::Asset);
            }
            Ok(Link {
                a,
                b,
                length,
                min_length: length,
                compliance,
                wa: 0.,
                wb: 0.,
            })
        };
        for i in 0..count {
            let c = i % n;
            let next = |offset| i - c + (c + offset) % n;
            if i >= n {
                let edge = link(i - n, i, f.stretch)?;
                if n == 1 {
                    let half = 0.5 * f.kg_per_m2 * width * edge.length;
                    mass[i - n] += half;
                    mass[i] += half;
                }

                edges.push(edge);
            }

            if i / n >= 2 {
                soft.push(link(i - 2 * n, i, f.bend)?);
            }
            if c + 2 < n || (closed && (n > 4 || (n == 4 && c < 2))) {
                // Three-sided rings have no distinct second neighbour.
                if !closed || n > 3 {
                    soft.push(link(i, next(2), f.bend)?);
                }
            }
            if c + 1 < n || closed {
                let j = next(1);
                edges.push(link(i, j, f.stretch)?);
                if i >= n {
                    soft.push(link(i - n, j, f.shear)?);
                    soft.push(link(j - n, i, f.shear)?);
                    for tri in [[i - n, j - n, i], [i, j - n, j]] {
                        let [a, b, c] = tri.map(|k| points[k].rest);
                        let third = (b - a).cross(c - a).length() * f.kg_per_m2 / 6.;
                        if !third.is_normal() {
                            return Err(Error::Asset);
                        }
                        for k in tri {
                            mass[k] += third;
                        }
                        triangles.push(tri);
                    }
                }
            }
        }
        for (m, p) in mass.iter_mut().zip(points) {
            *m = m.recip();
            if !m.is_normal() {
                return Err(Error::Asset);
            }
            if p.max_distance == 0. {
                *m = 0.;
            }
        }
        // Multi-source breadth first search also handles sleeves attached
        // along the top seam, and pins in the middle of a panel.
        let mut adjacent = vec![Vec::new(); count];
        for e in &edges {
            adjacent[e.a].push((e.b, e.length));
            adjacent[e.b].push((e.a, e.length));
        }
        let mut tethers = Vec::new();
        let mut level = vec![usize::MAX; count];
        let mut queue = std::collections::VecDeque::new();
        for (i, &m) in mass.iter().enumerate() {
            if m == 0. {
                level[i] = 0;
                queue.push_back((i, i, 0.));
            }
        }
        while let Some((i, pin, d)) = queue.pop_front() {
            for &(end, length) in &adjacent[i] {
                if level[end] == usize::MAX {
                    level[end] = level[i] + 1;
                    let distance = d + length;
                    tethers.push(Tether {
                        pin,
                        end,
                        limit: distance * 1.015,
                    });
                    queue.push_back((end, pin, distance));
                }
            }
        }
        for e in &mut edges {
            if level[e.a] > level[e.b] {
                std::mem::swap(&mut e.a, &mut e.b);
            }
        }
        edges.sort_by_key(|e| level[e.b]);
        let mut contacts = Vec::new();
        if let Some(spacing) = f.contact_spacing {
            // Structural edges and the one diagonal used by each rendered quad.
            let diagonals = triangles
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| (pair[0][1], pair[0][2]));
            for (a, b) in edges.iter().map(|e| (e.a, e.b)).chain(diagonals) {
                let divisions = ((points[a].rest - points[b].rest).length() / spacing)
                    .ceil()
                    .min(8.) as u8;
                for k in 1..divisions {
                    let t = f32::from(k) / f32::from(divisions);
                    let wa = mass[a] * (1. - t);
                    let wb = mass[b] * t;
                    let denom = wa * (1. - t) + wb * t;
                    if denom > 0. {
                        contacts.push(EdgeContact {
                            a,
                            b,
                            t,
                            wa: wa / denom,
                            wb: wb / denom,
                        });
                    }
                }
            }
        }
        // Pins still contribute to topology and contacts, but never need a solve.
        let movable = |e: &Link| mass[e.a] != 0. || mass[e.b] != 0.;
        soft.retain(movable);
        let stretch_start = soft.len();
        soft.extend(edges.into_iter().filter(movable));
        for e in &mut soft {
            e.wa = mass[e.a];
            e.wb = mass[e.b];
        }
        Ok(Arc::new(Self {
            particles: points.into(),
            inverse_mass: mass,
            radius: f.radius,
            triangles,
            width,
            constraints: Constraints {
                links: soft,
                stretch_start,
                tethers,
            },
            has_backstop: points.iter().any(|p| p.backstop.is_some()),
            contacts,
        }))
    }
}
