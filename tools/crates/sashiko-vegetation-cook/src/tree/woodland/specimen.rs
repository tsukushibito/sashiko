//! Generate a full terminal shoot first, then simplify that same shoot.
//! One specimen keeps a small collection of different shoot meshes. The
//! fitting height is applied once above the local frames, also in glTF.
use super::flush::{Blade, Twig};
use super::*;
use crate::geometry::tangent_frame;
use sashiko_vegetation::cooked::woodland::branch::needles::{self, Needle, Spur};

pub struct Specimen {
    pub detail: Vec<Mesh>,
    pub library: Library,
    pub leaves: usize,
    /// Per-form control points for geometry experiments. The renderer loads
    /// only the STW2 archive, without this authoring stream.
    pub leaf_controls: Vec<Vec<[f32; 12]>>,
}
impl Specimen {
    pub fn triangles(&self) -> usize {
        self.detail
            .iter()
            .zip(&self.library.branches)
            .map(|(shape, branch)| shape.indices.len() / 3 * branch.placements.len())
            .sum()
    }
    pub(super) fn new(
        d: &Design,
        forms: &[flush::Form],
        clusters: &[flush::Flush],
        cancelled: impl Fn() -> bool,
    ) -> Result<Self, Error> {
        let cedar = d.species == Species::Sugi;
        let mut library = Library {
            height: d.height_m,
            scale_y: 1.,
            branches: Vec::with_capacity(forms.len()),
        };
        let mut detail = Vec::with_capacity(forms.len());
        let mut nodes = vec![Vec::new(); forms.len()];
        for shoot in clusters.iter().flat_map(|f| &f.shoots) {
            nodes[shoot.form].push(shoot.pose);
        }
        let mut leaves = 0;
        let mut leaf_controls = Vec::new();
        for (form, placements) in forms.iter().zip(nodes) {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            if placements.is_empty() {
                continue;
            }
            leaves += form.twigs.iter().map(|t| t.leaves.len()).sum::<usize>() * placements.len();
            let needles;
            if cedar {
                needles = form.twigs.iter().map(Twig::spur).collect::<Vec<_>>();
                detail.push(needles::model(&needles)?);
            } else {
                needles = Vec::new();
                let mut model = Mesh::default();
                for twig in &form.twigs {
                    for blade in &twig.leaves {
                        blade.model(&mut model);
                    }
                }
                sashiko_vegetation::model::validate(&model)?;
                detail.push(model);
            }
            let mut samples = Vec::new();
            let levels = std::array::from_fn(|l| mesh::reduced(form, cedar, l, &mut samples));
            leaf_controls.push(samples);
            library.branches.push(Branch {
                levels,
                placements,
                needles,
            });
        }
        Ok(Self {
            library,
            detail,
            leaves,
            leaf_controls,
        })
    }

    // Heights are linear functionals of a local vertex. No expanded copy
    // or intermediate transformed meshes are needed to fit the specimen.
    pub(super) fn top(&self) -> f32 {
        let mut top = 0f32;
        for (shape, b) in self.detail.iter().zip(&self.library.branches) {
            let points: Vec<_> = shape.vertices.iter().map(|v| v.position).collect();
            for p in &b.placements {
                let n = Vec3::from(p.axes.map(|a| a.y()));
                let y = points
                    .iter()
                    .fold(f32::NEG_INFINITY, |y, v| y.max(v.dot(n)));
                top = top.max(p.base.y() + y);
            }
        }
        top
    }
}

impl Twig {
    fn spur(&self) -> Spur {
        let leaves = self
            .leaves
            .iter()
            .map(|b| Needle {
                base: b.base,
                span: b.span,
                right: b.right,
                roll: b.roll,
                arch: b.arch,
                cell: b.cell,
            })
            .collect();
        Spur {
            base: self.base,
            tip: self.tip,
            leaves,
        }
    }
}

impl Blade {
    fn model(&self, mesh: &mut Mesh) {
        let first = mesh.vertices.len() as u32;
        let along = self.span.normalize_or_zero();
        let across = self.right.normalize_or_zero();
        let up = across.cross(along);
        let length = self.span.length();
        let breadth = self.right.length();
        let cell = self.cell;
        let mut vertex = |s: f32, t: f32| {
            let turn = self.roll * (t - 0.5);
            let tilt = s.abs() * 0.16 - 0.15 * s * s * t;
            let slope = s * 0.32 - 0.30 * s * t;
            let tangent = across + up * (turn + slope);
            let axis = along + up * (4. * self.arch * (1. - 2. * t));
            let normal = tangent.cross(axis).normalize_or_zero();
            let mid = self.base + self.span * t + up * (length * 4. * self.arch * t * (1. - t));
            let p = mid + (across * s + up * (turn * s + tilt)) * breadth;
            let (u, v) = (0.5 + s, ATTACH + 0.01 - 0.94 * t);
            let uv = [
                ((cell % 4) as f32 + u) * 0.25,
                ((cell / 4) as f32 + v) * 0.25,
            ];
            mesh.vertices.push(Vertex {
                position: p,
                normal,
                uv,
                tangent: tangent_frame(normal, tangent, -1.),
                wind: [0., 0.16 + 0.83 * t],
            });
        };
        // Midrib and both half blades, with full-width middle rings.
        for (j, (t, w)) in [
            (0., 0.11),
            (0.12, 0.32),
            (0.34, 0.46),
            (0.57, 0.49),
            (0.78, 0.43),
            (0.92, 0.32),
            (1., 0.095),
        ]
        .into_iter()
        .enumerate()
        {
            for s in [-w, 0., w] {
                vertex(s, t);
            }
            if j == 0 {
                continue;
            }
            for k in 0..2 {
                let i = first + (j as u32 - 1) * 3 + k;
                mesh.indices.extend([i, i + 1, i + 3, i + 1, i + 4, i + 3]);
            }
        }
    }
}
