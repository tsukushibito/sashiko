use super::{Canopy, Forest, History, Instance, Prototype, STEPS, Vec3, View};
use sashiko_renderer::{
    model::LodSelection,
    pbr::Transform,
    scene::{IndirectShadowSource, RenderObject},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Mesh(usize),
    Relief,
    Impostor(usize),
}

impl Level {
    pub fn index(self) -> usize {
        match self {
            Self::Mesh(i) => i,
            Self::Relief => 3,
            Self::Impostor(_) => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Hidden,
    Camera,
    /// Also include casters behind the eye which can affect receivers.
    Caster,
}

#[derive(Debug, Clone, Copy)]
pub struct Draw {
    pub instance: Instance,
    pub level: Level,
    pub transform: Transform,
    pub casts_shadow: bool,
    base: Transform,
}

/// Immutable template handles. All nine views can share the same nine
/// unit quad meshes across every species and use one material per atlas.
pub struct Model {
    pub levels: [Vec<RenderObject>; 3],
    pub relief: RenderObject,
    pub views: [RenderObject; 9],
    /// Optional shadow-only shape, and the first LOD for which to use it.
    pub shadow: Option<(RenderObject, usize)>,
}

impl Model {
    pub fn parts(&self) -> impl Iterator<Item = RenderObject> + '_ {
        self.levels
            .iter()
            .flatten()
            .copied()
            .chain([self.relief])
            .chain(self.views)
            .chain(self.shadow.map(|(o, _)| o))
    }

    /// Copy only the selected templates into the standard scene. The shadow
    /// shape has stable, undithered transforms even while the camera blends.
    pub fn emit(&self, draw: Draw, out: &mut Vec<RenderObject>) {
        let shadow = self
            .shadow
            .filter(|(_, first)| draw.casts_shadow && draw.level.index() >= *first);
        let parts = match draw.level {
            Level::Mesh(i) => self.levels[i].as_slice(),
            Level::Relief => std::slice::from_ref(&self.relief),
            Level::Impostor(i) => std::slice::from_ref(&self.views[i]),
        };
        for part in parts {
            let mut object = part.with_transform(draw.transform);
            object.casts_shadow = draw.casts_shadow && shadow.is_none();
            out.push(object);
        }
        if let Some((caster, _)) = shadow {
            let mut object = caster.with_transform(draw.base);
            object.camera_visible = false;
            object.indirect_shadow_source = IndirectShadowSource::Disabled;
            out.push(object);
        }
    }
}

fn pose([x, y, z]: [f32; 3], [a, b, d]: [f32; 3], yaw: f32) -> Transform {
    let (s, c) = yaw.sin_cos();
    Transform::new([
        [a * c, 0., -d * s, x],
        [0., b, 0., y],
        [a * s, 0., d * c, z],
    ])
    .expect("validated forest transform")
}

impl View {
    /// Relative to the padded height of each prototype. Use the same
    /// projection, deadband and opposite screen-door masks as solid models.
    pub fn select(
        self,
        history: &mut [sashiko_renderer::model::ScreenLod; 4],
        center: Vec3,
        height: f32,
    ) -> LodSelection {
        let delta = center - self.eye;
        let depth = delta.dot(self.forward).max(delta.length() * 0.75);
        LodSelection::select(
            history,
            [0.002, 0.006, 0.015, 0.037].map(|e| height * e),
            self.focal_pixels,
            depth,
            self.tolerance,
        )
    }
}

struct Sample {
    tree: Instance,
    prototype: Prototype,
    view: View,
    proxy: bool,
    caster: bool,
    mix: Option<(u8, bool)>,
}

impl Sample {
    fn emit(self, state: &mut History, emit: &mut impl FnMut(Draw)) {
        let Self {
            tree,
            prototype,
            view,
            proxy,
            caster,
            mix,
        } = self;
        let (center, [w, h]) = tree.crown(prototype);
        let base = pose(tree.root, tree.scale, tree.yaw);
        let view_id = || {
            let ray = view.eye - Vec3::from(center);
            let (s, c) = tree.yaw.sin_cos();
            Canopy::view(Vec3::new(
                c * ray.x() + s * ray.z(),
                ray.y(),
                -s * ray.x() + c * ray.z(),
            ))
        };
        let billboard = || pose(center, [w, h, w], tree.yaw);
        let mut output = |level, transform, owns| {
            emit(Draw {
                instance: tree,
                level,
                base,
                transform,
                casts_shadow: caster && owns,
            })
        };
        let selection = view.select(&mut state.lod, center.into(), h);
        if let Some((threshold, coarse)) = mix {
            // A hierarchy edge owns the dither distribution until its fade
            // finishes. Never multiply two independent coverage thresholds.
            let best = if proxy {
                4
            } else {
                selection
                    .layers(255)
                    .find(|l| l.casts_shadow)
                    .unwrap()
                    .level
            };
            let (level, transform) = match best {
                0..=2 => (Level::Mesh(best), base),
                3 => (Level::Relief, base),
                _ => (Level::Impostor(view_id()), billboard()),
            };
            output(
                level,
                transform.with_lod_coverage(threshold, coarse),
                coarse == (threshold < 128),
            );
            state.angle = None;
            return;
        }
        if !proxy {
            let mut layers = selection.layers(255);
            let first = layers.next().unwrap();
            if first.level != 4 {
                state.angle = None;
                for layer in std::iter::once(first).chain(layers) {
                    let (level, transform) = match layer.level {
                        0..=2 => (Level::Mesh(layer.level), base),
                        3 => (Level::Relief, base),
                        _ => (Level::Impostor(view_id()), billboard()),
                    };
                    output(level, layer.transform(transform), layer.casts_shadow);
                }
                return;
            }
        }
        let angle = view_id() as u8;
        let current = *state.angle.get_or_insert(angle);
        if current != angle && state.blend == 0 {
            state.previous = current;
            state.angle = Some(angle);
            state.blend = STEPS;
        }
        let transform = billboard();
        let level = Level::Impostor(state.angle.unwrap() as usize);
        if state.blend > 0 {
            state.blend -= 1;
            let fine = 255 - state.blend * 17;
            if state.blend > 0 {
                output(
                    Level::Impostor(state.previous as usize),
                    transform.with_lod_coverage(fine, true),
                    fine < 128,
                );
            }
            output(level, transform.with_lod_coverage(fine, false), fine >= 128);
        } else {
            output(level, transform, true);
        }
    }
}

impl Forest {
    /// Emit exactly the selected frontier without heap operations. The
    /// visibility callback may apply a conservative frustum and light test.
    pub fn draw(
        &mut self,
        view: View,
        mut visibility: impl FnMut(&Instance) -> Visibility,
        mut emit: impl FnMut(Draw),
    ) {
        for active in &self.active {
            let page = self.states[active.index].page.as_mut().unwrap();
            let proxy = !self.nodes[active.index].is_leaf();
            for (&tree, state) in page.trees.iter().zip(&mut page.history) {
                let contribution = visibility(&tree);
                if contribution == Visibility::Hidden {
                    continue;
                }
                Sample {
                    tree,
                    prototype: self.prototypes[tree.prototype as usize],
                    view,
                    proxy,
                    caster: contribution == Visibility::Caster,
                    mix: active.mix,
                }
                .emit(state, &mut emit);
            }
        }
    }
}
