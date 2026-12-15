//! Projected error, distance fade and complementary draws for rocks and trees.
use super::*;
use sashiko_renderer::model::{LodSelection, ScreenLod};

pub(super) fn fade(distance: f32, limit: f32) -> u8 {
    (((limit - distance) / (limit * 0.14).max(1.)).clamp(0., 1.) * 255.).round() as u8
}

/// Streamed state per prop, independent of material count or mesh handles.
pub(super) struct Instance {
    transform: Transform,
    scale: f32,
    history: [ScreenLod; 2],
}

impl Instance {
    pub(super) fn new(prop: &Scenery) -> Self {
        let size = prop.size;
        Self {
            transform: pose(prop.position, size, prop.yaw),
            scale: size.x().max(size.y()).max(size.z()),
            history: Default::default(),
        }
    }

    pub(super) fn append(
        &mut self,
        prop: &Scenery,
        palette: &landscape::Palette,
        view: &LodView<'_>,
        visible: &mut Vec<RenderObject>,
    ) {
        #[cfg(feature = "review")]
        if view.review {
            self.history = Default::default();
        }
        let pos = prop.position;
        let distance = (pos - view.focus).length();
        let delta = pos - view.game.view.eye;
        let depth = delta.dot(view.game.view.forward);
        match prop.kind {
            Prop::Tree | Prop::Fir => {
                // Keep history up to date even when no part can contribute.
                // Trees behind the eye can still cast distant shadows.
                let lod = LodSelection::select(
                    &mut self.history,
                    tree_errors(self.scale),
                    view.focal,
                    depth.max(delta.length() * 0.75),
                    view.tolerance,
                );
                let coverage = fade(distance, TREE_RANGE * view.scale);
                if coverage == 0 {
                    return;
                }
                let tree = palette.tree(prop.tree);
                let casts_shadow = match &view.forest {
                    Some(forest) => match forest.test(pos, tree.radius * self.scale) {
                        forest::Contribution::None => return,
                        forest::Contribution::CameraOnly => false,
                        forest::Contribution::Caster => true,
                    },
                    None => true,
                };
                self.emit(&tree.levels, lod, coverage, casts_shadow, visible);
            }
            Prop::Boulder if prop.size.x() < 5. => {
                let lod = LodSelection::select(
                    std::array::from_mut(&mut self.history[0]),
                    [0.025 * self.scale],
                    view.focal,
                    depth,
                    view.tolerance,
                );
                self.emit(
                    &[[palette.rock], [palette.ridge]],
                    lod,
                    fade(distance, 174. * view.scale),
                    true,
                    visible,
                );
            }
            Prop::Boulder => self.emit(
                &[[palette.ridge]],
                LodSelection::FINEST,
                fade(distance, 410. * view.scale),
                true,
                visible,
            ),
            Prop::Bush | Prop::Fern => {
                let (limit, parts): (_, &[Piece]) = match prop.kind {
                    Prop::Fern => (43., std::slice::from_ref(&palette.fern)),
                    _ => (59., &palette.bushes),
                };
                let coverage = fade(distance, limit * view.scale);
                let shadow = prop.kind == Prop::Fern && distance < 24. * view.scale;
                view.sway(pos, self.transform, coverage, parts, shadow, visible);
            }
        }
    }

    fn emit<const PARTS: usize>(
        &self,
        levels: &[[Piece; PARTS]],
        lod: LodSelection,
        coverage: u8,
        casts_shadow: bool,
        visible: &mut Vec<RenderObject>,
    ) {
        for layer in lod.layers(coverage) {
            let transform = layer.transform(self.transform);
            for part in levels[layer.level] {
                let mut object = part.object(transform);
                object.casts_shadow = casts_shadow && layer.casts_shadow;
                visible.push(object);
            }
        }
    }
}

const TREE_RANGE: f32 = 145.;

// Artistic error estimates in metres, with disjoint transition bands.
fn tree_errors(scale: f32) -> [f32; 2] {
    [0.012 * scale, 0.038 * scale]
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

    pub(super) fn append(&self, item: &Placement, visible: &mut Vec<RenderObject>) {
        let distance = (item.pos - self.focus).length();
        let coverage = fade(distance, item.far * self.scale);
        if coverage > 0 {
            let mut object = item.o;
            object.transform = object.transform.with_lod_coverage(coverage, false);
            visible.push(object);
        }
    }

    pub(super) fn sway(
        &self,
        pos: Vec3,
        transform: Transform,
        coverage: u8,
        parts: &[Piece],
        casts_shadow: bool,
        visible: &mut Vec<RenderObject>,
    ) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        if coverage == 0 || !self.game.world.active(id(pos)) {
            return;
        }
        let t = 0.037 * self.game.clock as f32 + pos.x() * 0.53 + pos.z() * 0.3;
        let axis = |a: Vec3| Vec3::from_array(transform.transform_point(a.to_array())) - pos;
        let y = axis(Vec3::Y);
        let transform = basis(
            pos,
            axis(Vec3::X),
            y + Vec3::X * y.length() * (t.sin() * 0.07),
            axis(Vec3::Z),
        )
        .with_lod_coverage(coverage, false);
        for part in parts {
            let mut object = part.object(transform);
            object.casts_shadow = casts_shadow;
            let mut key = DefaultHasher::new();
            (pos.to_array().map(f32::to_bits), object.mesh).hash(&mut key);
            object.motion = Some(temporal::MotionId {
                instance: key.finish(),
                generation: 1,
            });
            visible.push(object);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_metre_of_a_4k_tree_fades_during_the_second_transition() {
        let focal = 1080. / 29_f32.to_radians().tan();
        let lod = LodSelection::select(&mut Default::default(), tree_errors(3.7), focal, 148.6, 2.);
        let coverage = fade(144., TREE_RANGE);
        assert_eq!(coverage, 13);
        let mut layers = lod.layers(coverage);
        let mid = layers.next().unwrap();
        let far = layers.next().unwrap();
        assert_eq!((mid.level, far.level), (1, 2));
        let t = Transform::IDENTITY;
        assert_eq!(mid.transform(t), t.with_lod_coverage(252, true));
        assert_eq!(far.transform(t), t.with_lod_coverage(10, false));
        assert_ne!(mid.casts_shadow, far.casts_shadow);
        assert_eq!(lod.layers(fade(145., TREE_RANGE)).count(), 0);
    }
}
