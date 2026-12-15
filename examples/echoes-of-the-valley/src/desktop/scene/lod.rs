//! Projected error, distance fade and complementary draws for rocks and trees.
use super::*;
use sashiko_renderer::model::{LodBlend, ScreenLod};

pub(super) fn fade(distance: f32, limit: f32) -> u8 {
    (((limit - distance) / (limit * 0.14).max(1.)).clamp(0., 1.) * 255.).round() as u8
}

#[derive(Clone, Copy)]
struct Step {
    proxy: Piece,
    error: f32,
    state: ScreenLod,
}
impl Step {
    fn new(proxy: Piece, error: f32) -> Self {
        Self {
            proxy,
            error,
            state: ScreenLod::default(),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ModelLod {
    first: Step,
    tree: Option<TreeLevel>,
}

#[derive(Clone, Copy)]
struct TreeLevel {
    far: Step,
    radius: f32,
}

impl ModelLod {
    pub(super) fn rock(coarse: Piece, error: f32) -> Self {
        Self {
            first: Step::new(coarse, error),
            tree: None,
        }
    }
    pub(super) fn tree(mid: Piece, far: Piece, scale: f32, radius: f32) -> Self {
        // Artistic screen-error estimates in metres. The bands are disjoint,
        // so at most two levels contribute to either part of a tree.
        Self {
            first: Step::new(mid, scale * 0.012),
            tree: Some(TreeLevel {
                far: Step::new(far, scale * 0.038),
                radius: scale * radius,
            }),
        }
    }

    fn select(
        &mut self,
        view: &LodView<'_>,
        pos: Vec3,
        object: &mut RenderObject,
    ) -> Option<(Piece, LodBlend)> {
        let delta = pos - view.game.view.eye;
        let mut depth = delta.dot(view.game.view.forward);
        if self.tree.is_some() {
            // A tree beside/behind the camera can still cast a distant shadow.
            depth = depth.max(delta.length() * 0.75);
        }
        for step in
            std::iter::once(&mut self.first).chain(self.tree.iter_mut().map(|tree| &mut tree.far))
        {
            #[cfg(feature = "review")]
            if view.review {
                step.state = ScreenLod::default();
            }
            let blend = step
                .state
                .select(step.error, view.focal, depth, view.tolerance);
            if blend.fine != 0 {
                return Some((step.proxy, blend));
            }
            object.mesh = step.proxy.mesh;
            object.material = step.proxy.mat;
        }
        None
    }
}

fn sway(o: &mut RenderObject, pos: Vec3, clock: u64) {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut key = DefaultHasher::new();
    (pos.to_array().map(f32::to_bits), o.mesh).hash(&mut key);
    o.motion = Some(temporal::MotionId {
        instance: key.finish(),
        generation: 1,
    });
    let t = 0.037 * clock as f32 + pos.x() * 0.53 + pos.z() * 0.3;
    let p = o.transform.transform_point([0.; 3]);
    let axis =
        |a: Vec3| Vec3::from_array(o.transform.transform_point(a.to_array())) - Vec3::from_array(p);
    let y = axis(Vec3::Y);
    o.transform = basis(
        p.into(),
        axis(Vec3::X),
        y + Vec3::X * y.length() * (t.sin() * 0.07),
        axis(Vec3::Z),
    );
}

pub(super) struct LodView<'a> {
    pub(super) game: &'a Game,
    pub(super) focus: Vec3,
    pub(super) scale: f32,
    focal: f32,
    #[cfg(feature = "review")]
    pub(super) review: bool,
    tolerance: f32,
    forest: Option<forest::Visibility>,
}

impl<'a> LodView<'a> {
    pub(super) fn new(
        game: &'a Game,
        focus: Vec3,
        camera: CameraView,
        high: bool,
        sun: Sun,
        #[cfg(feature = "review")] review: bool,
    ) -> Self {
        let fov_y = match camera.camera.projection() {
            sashiko_renderer::pbr::Projection::SymmetricPerspective {
                vertical_fov_degrees,
                ..
            } => vertical_fov_degrees,
            _ => super::super::VERTICAL_FOV,
        };
        Self {
            game,
            focus,
            scale: if high { 1.45 } else { 1. },
            #[cfg(feature = "review")]
            review,
            forest: forest::Visibility::new(camera, sun),
            focal: camera.extent[1] as f32 * 0.5 / (fov_y * 0.5).to_radians().tan(),
            tolerance: if high { 1.4 } else { 2. },
        }
    }

    pub(super) fn append(&self, item: &mut Placement, visible: &mut Vec<RenderObject>) {
        let mut object = item.o;
        let transition = item
            .lod
            .as_mut()
            .and_then(|lod| lod.select(self, item.pos, &mut object));
        let distance = (item.pos - self.focus).length();
        let far = item.far * self.scale;
        if distance < item.near * self.scale || distance > far {
            return;
        }
        // Keep LOD history even when no part of the tree can contribute.
        if let Some(tree) = item.lod.as_ref().and_then(|lod| lod.tree.as_ref())
            && let Some(forest) = &self.forest
        {
            match forest.test(item.pos, tree.radius) {
                forest::Contribution::None => return,
                forest::Contribution::CameraOnly => object.casts_shadow = false,
                forest::Contribution::Caster => {}
            }
        }
        if item.sway {
            if !self.game.world.active(id(item.pos)) {
                return;
            }
            sway(&mut object, item.pos, self.game.clock);
        }
        if let Some((coarse, LodBlend { fine, fine_shadow })) = transition
            && fine < 255
        {
            let mut detail = object;
            detail.transform = detail.transform.with_lod_coverage(fine, false);
            detail.casts_shadow &= fine_shadow;
            visible.push(detail);
            let mut proxy = coarse.object(object.transform.with_lod_coverage(fine, true));
            proxy.casts_shadow = object.casts_shadow && !fine_shadow;
            visible.push(proxy);
            return;
        }
        let coverage = fade(distance, far);
        if coverage > 0 {
            object.transform = object.transform.with_lod_coverage(coverage, false);
            visible.push(object);
        }
    }
}
