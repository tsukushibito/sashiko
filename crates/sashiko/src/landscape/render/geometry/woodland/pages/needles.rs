//! Replace only the closest complete shoots. The same local geometry
//! serves every instance of a template, including its individual needles.
//! The rest of the tree keeps the ordinary level-zero mesh.
use super::*;
use crate::vegetation::cooked::woodland::branch::{Library, Placement, needles};

pub(in super::super) const BUDGET: usize = 96;
// Splitting one coarse run can add a prefix, a fading core and an
// instance of the unabridged shoot. It always retains a suffix slot.
pub(in super::super) const RESERVE: usize = 3 * BUDGET;

struct Shoot {
    form: usize,
    axis: Placement,
    center: Vec3,
    start: u32,
    end: u32,
}

pub(in super::super) struct Sprigs {
    shoots: Vec<Shoot>,
    forms: Vec<Piece>,
    bucket: usize,
}

impl Sprigs {
    /// Keep one contiguous index range per bud in the same spatial
    /// order as ordinary pages. A single bounding box encloses both
    /// representations, so a tip outside the proxy is never clipped.
    pub(in super::super) fn new(
        library: Library,
        leaf: &mut Mesh,
        c: &Canopy,
        meshes: &mut Meshes,
        materials: [MaterialHandle; 3],
        buckets: &mut usize,
    ) -> Result<(Pages, Self)> {
        let bucket = *buckets;
        let mut forms = Vec::new();
        let mut unsorted = Vec::new();
        let mut start = 0;
        for branch in library.branches {
            let prototype = needles::model(&branch.needles)?;
            let form = forms.len();
            let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
            for v in &prototype.vertices {
                for (i, x) in v.position.to_array().into_iter().enumerate() {
                    lo[i] = lo[i].min(x);
                    hi[i] = hi[i].max(x);
                }
            }
            forms.push(Piece {
                mesh: meshes.create(prototype.render_mesh()?)?,
                triangles: prototype.indices.len() / 3,
                materials,
            });
            let fit = |p: Vec3| Vec3::new(p.x(), p.y() * library.scale_y, p.z());
            for pose in branch.placements {
                let axis = Placement {
                    base: fit(pose.base),
                    axes: pose.axes.map(fit),
                };
                let end = start + branch.levels[0].indices.len() as u32;
                let mut low = [f32::INFINITY; 3];
                let mut high = [f32::NEG_INFINITY; 3];
                let mut add = |p: Vec3| {
                    for (i, x) in p.to_array().into_iter().enumerate() {
                        low[i] = low[i].min(x);
                        high[i] = high[i].max(x);
                    }
                };
                for i in 0..8 {
                    let corner =
                        std::array::from_fn(|k| if (i >> k) & 1 == 0 { lo[k] } else { hi[k] });
                    add(axis.point(Vec3::from(corner)));
                }
                for &index in &leaf.indices[start as usize..end as usize] {
                    add(leaf.vertices[index as usize].position);
                }
                let (a, b) = (Vec3::from(low), Vec3::from(high));
                let center = (a + b) * 0.5;
                let shoot = Shoot {
                    form,
                    axis,
                    center,
                    start,
                    end,
                };
                unsorted.push((cell(center, c), shoot, (b - a) * 0.5));
                start = end;
            }
        }
        *buckets += forms.len();
        unsorted.sort_unstable_by_key(|s| (s.0, s.1.start));
        let mut shoots = Vec::with_capacity(unsorted.len());
        let mut pages = Vec::with_capacity(unsorted.len());
        let mut ordered = Vec::with_capacity(leaf.indices.len());
        for (_, mut shoot, extent) in unsorted {
            let next = ordered.len() as u32;
            ordered.extend_from_slice(&leaf.indices[shoot.start as usize..shoot.end as usize]);
            shoot.start = next;
            shoot.end = ordered.len() as u32;
            pages.push(Page {
                center: shoot.center,
                extent,
                end: shoot.end,
            });
            shoots.push(shoot);
        }
        leaf.indices = ordered;
        Ok((
            Pages(pages),
            Self {
                forms,
                bucket,
                shoots,
            },
        ))
    }

    pub(in super::super) fn register(&self, scene: &mut SceneAssets<'_>) {
        for piece in &self.forms {
            for &h in &piece.materials {
                scene.preload_pair(piece.mesh, h);
            }
        }
    }
}

fn place(tree: Transform, stem: Placement) -> Result<Transform> {
    let [x, y, z, _] = tree.columns().map(|[x, y, z, _]| Vec3::new(x, y, z));
    let [a, b, c] = stem
        .axes
        .map(|p| (x * p.x() + y * p.y() + z * p.z()).to_array());
    let t = tree.transform_point(stem.base.into());
    Ok(Transform::new(std::array::from_fn(|i| {
        [a[i], b[i], c[i], t[i]]
    }))?)
}

#[derive(Default, Clone, Copy)]
struct Pick {
    index: usize,
    distance: f32,
}

struct Nearest {
    count: usize,
    list: [Pick; BUDGET],
    outer: f32,
}
impl Nearest {
    fn consider(&mut self, index: usize, distance: f32, budget: usize) {
        if distance >= self.outer {
            return;
        }
        let k = self.list[..self.count].partition_point(|p| p.distance <= distance);
        if self.count == budget {
            if k == budget {
                self.outer = distance;
                return;
            }
            self.count -= 1;
            self.outer = self.list[self.count].distance;
        }
        self.list.copy_within(k..self.count, k + 1);
        self.list[k] = Pick { index, distance };
        self.count += 1;
    }
    fn finish(&mut self) {
        self.list[..self.count].sort_unstable_by_key(|p| p.index);
    }
    fn coverage(&self, p: Pick) -> u8 {
        // Move the blend interval inwards under pressure. Crossing the
        // budget rank does not suddenly remove a full-weight shoot.
        let f = ((1. - p.distance.sqrt() / self.outer.max(1e-12).sqrt()) * 2.4).clamp(0., 1.);
        (255. * f * f * (3. - 2. * f)).round() as u8
    }
}

// A run can only split at whole shoot boundaries. The cut and replacement
// use complementary coverage values. The slot is stable as other shoots
// enter the budget and never reuses one of the ordinary page slots.
enum Part<'a> {
    Proxy { indices: Range<u32>, cut: u8 },
    Original { shoot: &'a Shoot, coverage: u8 },
}

impl Nearest {
    fn visit(
        &self,
        shoots: &[Shoot],
        ranges: &Ranges,
        mut emit: impl FnMut(usize, Part<'_>) -> Result<()>,
    ) -> Result<()> {
        let mut active = self.list[..self.count].iter().copied().peekable();
        for (run, range) in ranges.iter().enumerate() {
            let mut begin = range.start;
            while let Some(p) = active.next_if(|p| shoots[p.index].end <= range.end) {
                let coverage = self.coverage(p);
                if coverage == 0 {
                    continue;
                }
                let shoot = &shoots[p.index];
                let k = RUNS + 3 * p.index;
                if begin < shoot.start {
                    emit(
                        k,
                        Part::Proxy {
                            indices: begin..shoot.start,
                            cut: 0,
                        },
                    )?;
                }
                if coverage != 255 {
                    emit(
                        k + 1,
                        Part::Proxy {
                            indices: shoot.start..shoot.end,
                            cut: coverage,
                        },
                    )?;
                }
                begin = shoot.end;
                emit(k + 2, Part::Original { shoot, coverage })?;
            }
            if begin < range.end {
                emit(
                    run,
                    Part::Proxy {
                        indices: begin..range.end,
                        cut: 0,
                    },
                )?;
            }
        }
        Ok(())
    }
}

pub(in super::super) struct View {
    pub pose: Transform,
    pub eye: Vec3,
    pub focal: f32,
    pub light: [u8; 2],
    pub surface: usize,
    pub wet: usize,
}

impl Sprigs {
    // Only called when level zero fully owns coverage. Layer transitions
    // keep their own complementary threshold until this point.
    pub(in super::super) fn draw(
        &self,
        view: View,
        coarse: &Piece,
        batch: &mut Draws,
        ranges: &Ranges,
        counts: &mut WoodlandCounts,
        emit: impl Fn(RenderObject, usize) -> RenderObject,
    ) -> Result<()> {
        let budget = BUDGET - counts.shoots;
        let [x, y, z, _] = view.pose.columns()[0];
        let scale = x * x + y * y + z * z;
        let mut picks = Nearest {
            count: 0,
            list: [Pick::default(); BUDGET],
            outer: scale * (view.focal * 0.00182).powi(2),
        };
        for range in ranges.iter() {
            let begin = self.shoots.partition_point(|p| p.end <= range.start);
            for (i, shoot) in self.shoots.iter().enumerate().skip(begin) {
                if shoot.end > range.end {
                    break;
                }
                let d = Vec3::from(view.pose.transform_point(shoot.center.into())) - view.eye;
                picks.consider(i, d.dot(d), budget);
            }
        }
        picks.finish();
        let [sky, beam] = view.light;
        let pose = view.pose.with_foliage_occlusion(sky, beam);
        picks.visit(&self.shoots, ranges, |slot, part| {
            let (key, draw) = match part {
                Part::Proxy { indices, cut } => {
                    let transform = if cut == 0 {
                        pose
                    } else {
                        pose.with_lod_coverage(cut, true)
                    };
                    counts.triangles += indices.len() / 3;
                    (
                        view.surface,
                        coarse
                            .draw(view.wet, transform, false)
                            .with_index_range(indices)?,
                    )
                }
                Part::Original { shoot, coverage } => {
                    let detail = &self.forms[shoot.form];
                    let frame = place(view.pose, shoot.axis)?
                        .with_foliage_occlusion(sky, beam)
                        .with_lod_coverage(coverage, false);
                    counts.triangles += detail.triangles;
                    counts.shoots += 1;
                    (
                        self.bucket + shoot.form,
                        detail.draw(view.wet, frame, false),
                    )
                }
            };
            batch.push(key, emit(draw, slot));
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn originals_replace_only_visible_whole_shoots() {
        // Non-uniform index counts, one fully hidden page, a partial
        // shoot at each edge and a replacement with no leading proxy.
        let ends = [0, 9, 21, 33, 159, 177, 201, 207, 222];
        let shoots = ends
            .windows(2)
            .enumerate()
            .map(|(i, p)| Shoot {
                form: i,
                axis: Placement {
                    base: Vec3::ZERO,
                    axes: [Vec3::X, Vec3::Y, Vec3::Z],
                },
                center: Vec3::ZERO,
                start: p[0],
                end: p[1],
            })
            .collect::<Vec<_>>();
        let mut visible = Ranges::default();
        visible.add(0, 33);
        visible.add(159, 222);
        let mut nearest = Nearest {
            list: [Pick::default(); BUDGET],
            outer: 100.,
            count: 0,
        };
        for (index, distance) in [(7, 64.), (6, 0.1), (1, 0.), (2, 91.), (4, 4.)] {
            nearest.consider(index, distance, BUDGET);
        }
        nearest.finish();
        let mut proxy = [0u16; 222];
        let mut original = [0u16; 222];
        let mut slots = std::collections::BTreeSet::new();
        nearest
            .visit(&shoots, &visible, |id, part| {
                assert!(slots.insert(id));
                let (cells, range, weight) = match part {
                    Part::Proxy { indices, cut } => (&mut proxy, indices, 255 - cut),
                    Part::Original { shoot, coverage } => {
                        (&mut original, shoot.start..shoot.end, coverage)
                    }
                };
                assert!(range.start.is_multiple_of(3) && range.end.is_multiple_of(3));
                for i in range {
                    cells[i as usize] += u16::from(weight);
                }
                Ok(())
            })
            .unwrap();
        assert!(slots.len() <= visible.iter().count() + 3 * nearest.count);
        for i in 0..222 {
            assert_eq!(
                proxy[i] + original[i],
                if (33..159).contains(&i) { 0 } else { 255 }
            );
        }
        assert_eq!(proxy[0], 255);
        assert_eq!(original[159], 255);
        assert_eq!(original[201], 255);
        assert!(original[29] > 0 && original[29] < 255);
        assert!(proxy[221] > 0 && proxy[221] < 255);
    }

    #[test]
    fn nearest_shoots_recede_to_zero_at_the_cut() {
        let mut set = Nearest {
            list: [Pick::default(); BUDGET],
            outer: 10.,
            count: 0,
        };
        for i in (0..30).rev() {
            set.consider(i, (i % 6) as f32, 7);
        }
        set.finish();
        assert_eq!(set.count, 7);
        assert_eq!(set.outer, 1.);
        for p in &set.list[..set.count] {
            assert_eq!(
                set.coverage(*p),
                if p.index.is_multiple_of(6) { 255 } else { 0 }
            );
        }
    }

    #[test]
    fn wind_shear_and_scale_apply_to_attachment_and_spans() {
        let frame = Placement {
            base: Vec3::new(1.2, 8.5, -3.5),
            axes: [Vec3::X * 1.1, Vec3::Y * 1.31, Vec3::Z * 0.74],
        };
        let tree = Transform::new([[0., 0., 2., 5.], [0., 2., 0., 3.], [-2., 0., 0., 1.]])
            .unwrap()
            .shear_xz(3., [0.07, -0.14])
            .unwrap();
        let placed = place(tree, frame).unwrap();
        for p in [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z] {
            let a = Vec3::from(tree.transform_point(frame.point(p).into()));
            let b = Vec3::from(placed.transform_point(p.into()));
            assert!((a - b).length() < 0.00001);
        }
    }
}
