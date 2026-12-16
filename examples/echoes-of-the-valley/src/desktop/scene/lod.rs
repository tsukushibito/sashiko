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
            Prop::Tree | Prop::Fir => unreachable!("trees use the independent forest hierarchy"),
            Prop::Boulder if prop.size.x() < 5. => {
                let lod = LodSelection::select(
                    std::array::from_mut(&mut self.history[0]),
                    [0.025 * self.scale],
                    view.focal,
                    depth,
                    view.tolerance,
                );
                emit(
                    self.transform,
                    &[[palette.rock], [palette.ridge]],
                    lod,
                    fade(distance, 174. * view.scale),
                    true,
                    None,
                    visible,
                );
            }
            Prop::Boulder => emit(
                self.transform,
                &[[palette.ridge]],
                LodSelection::FINEST,
                fade(distance, 410. * view.scale),
                true,
                None,
                visible,
            ),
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

impl landscape::Prototype {
    pub(super) fn emit(
        &self,
        transform: Transform,
        lod: LodSelection,
        coverage: u8,
        casts_shadow: bool,
        visible: &mut Vec<RenderObject>,
    ) {
        emit(
            transform,
            &self.levels,
            lod,
            coverage,
            casts_shadow,
            self.shadow,
            visible,
        );
    }
}

fn emit<const PARTS: usize>(
    base: Transform,
    levels: &[[Piece; PARTS]],
    lod: LodSelection,
    coverage: u8,
    casts_shadow: bool,
    proxy: Option<landscape::TreeShadow>,
    visible: &mut Vec<RenderObject>,
) {
    let mut caster = None;
    for layer in lod.layers(coverage) {
        let transform = layer.transform(base);
        let owns = casts_shadow && layer.casts_shadow;
        if owns {
            caster = proxy.filter(|p| layer.level >= p.first_lod);
        }
        for part in levels[layer.level] {
            let mut object = part.object(transform);
            object.casts_shadow = owns && caster.is_none();
            visible.push(object);
        }
    }
    if let Some(shadow) = caster {
        // Keep camera dither and LOD switches out of the shadow cache key.
        visible.push(self::caster(shadow.piece, base));
    }
}

#[cfg(test)]
fn tree_errors(scale: f32) -> [f32; 2] {
    [0.012 * scale, 0.038 * scale]
}

pub(super) struct LodView<'a> {
    pub(super) game: &'a Game,
    pub(super) focus: Vec3,
    pub(super) scale: f32,
    pub(super) focal: f32,
    #[cfg(feature = "review")]
    pub(super) review: bool,
    pub(super) tolerance: f32,
    pub(super) forest: Option<forest::Visibility>,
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
        let delta = pos - self.game.view.eye;
        let depth = delta.dot(self.game.view.forward).max(delta.length() * 0.75);
        LodSelection::select(history, errors, self.focal, depth, self.tolerance)
    }
    pub(super) fn gust(&self, pos: Vec3) -> f32 {
        (0.037 * self.game.clock as f32 + pos.x() * 0.53 + pos.z() * 0.3).sin()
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
    fn tree_shadow_substitution_has_one_owner_even_during_fade() -> Result<()> {
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 2,
            retired_mesh_versions: 1,
        })?;
        let mat = Materials::default().create_pbr(PbrParams::default())?;
        let part = Piece {
            mesh: meshes.create(cube()?)?,
            mat,
        };
        let proxy = Piece {
            mesh: meshes.create(cube()?)?,
            mat,
        };
        let mut tree = landscape::Prototype {
            levels: [[part; 2]; 3],
            shadow: Some(landscape::TreeShadow {
                piece: proxy,
                first_lod: 1,
            }),
            radius: 1.,
        };
        let mut draws = Vec::new();
        let base = Transform::IDENTITY;
        tree.emit(base, LodSelection::FINEST, 255, true, &mut draws);
        assert_eq!(draws.len(), 2);
        assert!(draws.iter().all(|o| o.camera_visible && o.casts_shadow));
        draws.clear();
        let lod = LodSelection::select(
            &mut Default::default(),
            tree_errors(3.7),
            1080. / 29_f32.to_radians().tan(),
            148.6,
            2.,
        );
        tree.emit(base, lod, 13, true, &mut draws);
        assert_eq!(draws.len(), 5);
        assert!(
            draws[..4]
                .iter()
                .all(|o| o.camera_visible && !o.casts_shadow)
        );
        let shadow = draws[4];
        assert!(!shadow.camera_visible && shadow.casts_shadow);
        assert_eq!((shadow.mesh, shadow.transform), (proxy.mesh, base));
        assert!(matches!(
            shadow.indirect_shadow_source,
            sashiko_renderer::scene::IndirectShadowSource::Disabled
        ));
        draws.clear();
        tree.emit(base, lod, 13, false, &mut draws);
        assert!(draws.iter().all(|o| o.camera_visible && !o.casts_shadow));
        draws.clear();
        tree.shadow = None;
        tree.emit(base, lod, 13, true, &mut draws);
        assert_eq!(draws.len(), 4);
        assert_eq!(draws.iter().filter(|o| o.casts_shadow).count(), 2);
        Ok(())
    }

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
