//! Projected error and distance fades for region-local props.
use super::*;
use sashiko_renderer::model::{LodSelection, ScreenLod};

pub(super) fn fade(distance: f32, limit: f32) -> u8 {
    (((limit - distance) / (limit * 0.14).max(1.)).clamp(0., 1.) * 255.).round() as u8
}

/// Streamed state per prop, independent of material count or mesh handles.
pub(super) struct Instance {
    transform: Transform,
    scale: f32,
    history: ScreenLod,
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
        let delta = pos - view.eye;
        let depth = delta.dot(view.forward);
        match prop.kind {
            Prop::Tree | Prop::Fir => unreachable!("trees use the independent forest hierarchy"),
            Prop::Boulder => {
                let (lod, near, limit) = if prop.size.x() < 5. {
                    (
                        LodSelection::select(
                            std::array::from_mut(&mut self.history),
                            [0.025 * self.scale],
                            view.focal,
                            depth,
                            view.tolerance,
                        ),
                        palette.rock,
                        174.,
                    )
                } else {
                    (LodSelection::FINEST, palette.ridge, 410.)
                };
                let levels = [near, palette.ridge];
                for layer in lod.layers(fade(distance, limit * view.scale)) {
                    let mut object = levels[layer.level].object(layer.transform(self.transform));
                    object.casts_shadow = layer.casts_shadow;
                    visible.push(object);
                }
            }
            Prop::Bush => {
                let coverage = fade(distance, 59. * view.scale);
                if coverage > 0 {
                    let t = view
                        .sway(pos, self.transform, 0.07)
                        .with_lod_coverage(coverage, false);
                    for part in palette.bushes {
                        visible.push(moving(part, t, pos));
                    }
                }
            }
            Prop::Fern => palette.herbs.placed_fern(self.transform, visible),
        }
    }
}

pub(super) struct LodView<'a> {
    #[cfg(feature = "visual-qa")]
    pub(super) parts: Option<&'a quality::Parts>,
    pub(super) snapshot: &'a LodSnapshot,
}

impl std::ops::Deref for LodView<'_> {
    type Target = LodSnapshot;
    fn deref(&self) -> &Self::Target {
        self.snapshot
    }
}

/// Workers need only immutable projection, lighting and animation inputs.
/// The game and per-list QA records stay with their respective owners.
pub(super) struct LodSnapshot {
    eye: Vec3,
    forward: Vec3,
    clock: u64,
    pub(super) focus: Vec3,
    pub(super) scale: f32,
    pub(super) focal: f32,
    #[cfg(feature = "review")]
    pub(super) review: bool,
    pub(super) tolerance: f32,
    pub(super) forest: Option<forest::Visibility>,
}

impl LodSnapshot {
    pub(super) fn new(
        game: &Game,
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
            eye: game.view.eye,
            forward: game.view.forward,
            clock: game.clock,
            focus,
            scale: if high { 1.45 } else { 1. },
            #[cfg(feature = "review")]
            review,
            forest: forest::Visibility::new(camera, sun),
            focal: camera.extent[1] as f32 * 0.5 / (fov_y * 0.5).to_radians().tan(),
            tolerance: if high { 1.4 } else { 2. },
        }
    }

    pub(super) fn view(&self) -> LodView<'_> {
        LodView {
            snapshot: self,
            #[cfg(feature = "visual-qa")]
            parts: None,
        }
    }
}

impl LodView<'_> {
    pub(super) fn append(&self, item: &Placement, visible: &mut Vec<RenderObject>) {
        let distance = (item.pos - self.focus).length();
        let coverage = fade(distance, item.far * self.scale);
        if coverage > 0 {
            let mut object = item.o;
            object.transform = object.transform.with_lod_coverage(coverage, false);
            visible.push(object);
        }
    }

    pub(super) fn intersects(&self, pos: Vec3, radius: f32) -> bool {
        self.forest
            .as_ref()
            .is_none_or(|f| f.intersects(pos, radius))
    }
    pub(super) fn casts(&self, pos: Vec3, radius: f32) -> bool {
        self.forest
            .as_ref()
            .is_none_or(|f| f.test(pos, radius) == forest::Contribution::Caster)
    }
    pub(super) fn herb_lod(
        &self,
        pos: Vec3,
        errors: [f32; 2],
        history: &mut [ScreenLod; 2],
    ) -> LodSelection {
        #[cfg(feature = "review")]
        if self.review {
            *history = Default::default();
        }
        let delta = pos - self.eye;
        let depth = delta.dot(self.forward).max(delta.length() * 0.75);
        LodSelection::select(history, errors, self.focal, depth, self.tolerance)
    }
    pub(super) fn gust(&self, pos: Vec3) -> f32 {
        (0.037 * self.clock as f32 + pos.x() * 0.53 + pos.z() * 0.3).sin()
    }
    fn sway(&self, pos: Vec3, transform: Transform, amplitude: f32) -> Transform {
        let axis = |a: Vec3| Vec3::from_array(transform.transform_point(a.to_array())) - pos;
        let y = axis(Vec3::Y);
        basis(
            pos,
            axis(Vec3::X),
            y + Vec3::X * y.length() * (self.gust(pos) * amplitude),
            axis(Vec3::Z),
        )
    }
}

pub(super) fn moving(part: Piece, transform: Transform, pos: Vec3) -> RenderObject {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut object = part.object(transform);
    object.casts_shadow = false;
    let mut key = DefaultHasher::new();
    (pos.to_array().map(f32::to_bits), object.mesh).hash(&mut key);
    object.motion = Some(sashiko_renderer::scene::MotionId {
        instance: key.finish(),
        generation: 1,
    });
    object
}

pub(super) fn caster(piece: Piece, transform: Transform) -> RenderObject {
    let mut object = piece.object(transform);
    object.camera_visible = false;
    object.indirect_shadow_source = sashiko_renderer::scene::IndirectShadowSource::Disabled;
    object
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_remains_represented_across_the_old_cutoff_and_into_the_distance() {
        use sashiko::forest::View;
        let view = View::new(Vec3::ZERO, Vec3::Z, 1080, 58_f32.to_radians());
        let mut history = Default::default();
        for distance in [144., 145., 146., 200., 500., 1000.] {
            let lod = view.select(&mut history, Vec3::Z * distance, 15.);
            assert_eq!(
                lod.layers(255).filter(|layer| layer.casts_shadow).count(),
                1
            );
        }
    }
}
