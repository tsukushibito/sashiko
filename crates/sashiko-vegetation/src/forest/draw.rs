use super::{Canopy, Forest, History, Instance, Prototype, STEPS, Vec3, View};
use crate::model::VIEW_COUNT;
use sashiko_renderer_pbr::{
    model::LodSelection,
    pbr::{AtlasTile, Transform},
    scene::{IndirectShadowSource, MotionId, RenderObject},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Level {
    Mesh(usize),
    Relief,
    Impostor(usize),
    Stand(usize),
}

impl Level {
    pub fn index(self) -> usize {
        match self {
            Self::Mesh(i) => i,
            Self::Relief => 3,
            Self::Impostor(_) => 4,
            Self::Stand(_) => 5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Hidden,
    Camera,
    Caster,
    /// Outside the camera frustum but contributes to visible shadows.
    ShadowOnly,
}

const WIND_SLOPE: f32 = 0.0035;

#[derive(Debug, Clone, Copy)]
pub struct Draw {
    pub instance: Instance,
    pub level: Level,
    pub transform: Transform,
    pub casts_shadow: bool,
    pub camera_visible: bool,
    base: Transform,
    wind: f32,
    moving: bool,
}

impl Draw {
    /// A normalised bend in world XZ. All parts, shadow proxies and both
    /// dither layers bend about the same root. Fade sub-pixel sway before
    /// handing the silhouette to a stand. Only query the root if this
    /// layer has a nonzero sway envelope.
    #[must_use]
    pub fn with_wind(mut self, sample: impl FnOnce([f32; 3]) -> sashiko_math::Vec2) -> Self {
        if self.wind > 0. {
            let gust = sample(self.instance.root);
            let slope = (gust * (self.wind / gust.dot(gust).max(1.).sqrt())).to_array();
            let pivot = self.instance.root[1];
            if let (Ok(t), Ok(base)) = (
                self.transform.shear_xz(pivot, slope),
                self.base.shear_xz(pivot, slope),
            ) {
                self.transform = t;
                self.base = base;
                self.moving = true;
            }
        }
        self
    }

    fn motion(self, part: usize) -> MotionId {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let t = self.instance;
        let mut key = DefaultHasher::new();
        (
            t.authored,
            t.id,
            t.prototype,
            t.root.map(f32::to_bits),
            t.scale.map(f32::to_bits),
            t.yaw.to_bits(),
            self.level,
            part,
        )
            .hash(&mut key);
        MotionId {
            instance: key.finish(),
            generation: 0x8000_0000,
        }
    }
}

/// Immutable template handles. All nine views can share the same nine
/// unit quad meshes across every species and use one material per atlas.
pub struct Model {
    pub levels: [Vec<RenderObject>; 3],
    pub relief: RenderObject,
    pub views: [RenderObject; VIEW_COUNT],
    pub stands: [RenderObject; Canopy::STAND_VIEWS],
    /// When multiple trees share one material, this selects its atlas cell.
    pub tile: AtlasTile,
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
            .chain(self.stands)
            .chain(self.shadow.map(|(o, _)| o))
    }

    /// Copy only the selected templates into the standard scene. The shadow
    /// shape has stable, undithered transforms even while the camera blends.
    pub fn emit(&self, draw: Draw, out: &mut Vec<RenderObject>) {
        // A trunk proxy is fitted to one tree. Expanding it across a whole
        // stand would cast a solid shadow in the gaps between the crowns.
        let shadow = self.shadow.filter(|(_, first)| {
            draw.casts_shadow && draw.instance.members == 1 && draw.level.index() >= *first
        });
        let parts = match draw.level {
            Level::Mesh(i) => self.levels[i].as_slice(),
            Level::Relief => std::slice::from_ref(&self.relief),
            Level::Impostor(i) => std::slice::from_ref(&self.views[i]),
            Level::Stand(i) => std::slice::from_ref(&self.stands[i]),
        };
        for (index, part) in parts.iter().enumerate() {
            if !draw.camera_visible && (shadow.is_some() || !draw.casts_shadow) {
                continue;
            }
            let transform = match draw.level {
                Level::Mesh(_) => draw.transform,
                _ => draw.transform.with_atlas_tile(self.tile),
            };
            let mut object = part.with_transform(transform);
            object.camera_visible = draw.camera_visible;
            if draw.camera_visible && draw.moving {
                object.motion = Some(draw.motion(index));
            }
            object.casts_shadow = draw.casts_shadow && shadow.is_none();
            out.push(object);
        }
        if let Some((caster, _)) = shadow {
            let mut object = caster.with_transform(draw.base);
            object.camera_visible = false;
            object.surface.indirect_shadow_source = IndirectShadowSource::Disabled;
            out.push(object);
        }
    }
}

fn pose(
    [x, y, z]: [f32; 3],
    [a, b, d]: [f32; 3],
    (s, c): (f32, f32),
) -> std::io::Result<Transform> {
    Transform::new([
        [a * c, 0., -d * s, x],
        [0., b, 0., y],
        [a * s, 0., d * c, z],
    ])
    .map_err(|_| super::invalid("invalid forest transform"))
}

/// Immutable, checked transforms are prepared once on the page reader.
/// Visibility may use the exact world-space envelope without rotating again.
#[derive(Clone, Copy)]
pub struct Placement {
    pub instance: Instance,
    pub center: Vec3,
    pub size: [f32; 2],
    rotation: (f32, f32),
    base: Transform,
    card: Transform,
}

impl Placement {
    pub fn new(instance: Instance, prototype: Prototype) -> std::io::Result<Self> {
        let rotation = instance.yaw.sin_cos();
        let (center, [w, h]) = instance.crown(prototype);
        Ok(Self {
            instance,
            center: center.into(),
            size: [w, h],
            rotation,
            base: pose(instance.root, instance.scale, rotation)?,
            card: pose(center, [w, h, w], rotation)?,
        })
    }

    pub fn radius(&self) -> f32 {
        let [w, h] = self.size;
        0.5 * (2. * w * w + h * h).sqrt()
    }

    /// Conservative radius about the placed centre for all representations
    /// of a single tree. Compute once per prototype and scale by the largest
    /// component of the instance scale. The mesh radius is measured around
    /// `prototype.center` across all levels, including any shadow proxy.
    pub fn model_radius(prototype: Prototype, mesh_radius: f32) -> f32 {
        let [w, h] = prototype.size;
        let radius = mesh_radius.max(0.5 * (2. * w * w + h * h).sqrt());
        radius + WIND_SLOPE * (prototype.center[1].abs() + radius)
    }
}

impl View {
    /// Relative to the padded height of each prototype. Use the same
    /// projection, deadband and opposite screen-door masks as solid models.
    pub fn select(
        self,
        history: &mut [sashiko_renderer_pbr::model::ScreenLod; 4],
        center: Vec3,
        height: f32,
    ) -> LodSelection {
        let delta = center - self.eye;
        let depth = delta.dot(self.forward).max(delta.length() * 0.75);
        LodSelection::select(
            history,
            [0.0009, 0.0022, 0.005, 0.011].map(|e| height * e),
            self.focal_pixels,
            depth,
            self.tolerance,
        )
    }
}

/// Manual inspection or the same automatic selection as a whole forest.
#[derive(Clone, Copy, Default)]
pub enum Detail {
    #[default]
    Auto,
    Full,
    Medium,
    Low,
    Relief,
    Impostor,
}

impl History {
    /// Inspect an isolated cooked prototype without constructing an archive.
    /// Retain one history per tree and camera, as in a forest page.
    pub fn single(
        &mut self,
        placement: &Placement,
        view: View,
        detail: Detail,
        mut emit: impl FnMut(Draw),
    ) {
        Sample {
            placement,
            view,
            proxy: false,
            visibility: Visibility::Caster,
            mix: None,
        }
        .emit(self, detail, &mut emit);
    }
}

struct Sample<'a> {
    placement: &'a Placement,
    view: View,
    proxy: bool,
    visibility: Visibility,
    mix: Option<(u8, bool)>,
}

impl Sample<'_> {
    fn emit(self, state: &mut History, detail: Detail, emit: &mut impl FnMut(Draw)) {
        let Self {
            placement,
            view,
            proxy,
            visibility,
            mix,
        } = self;
        let Placement {
            instance: tree,
            center,
            size: [_, h],
            base,
            card: billboard,
            rotation: (s, c),
        } = *placement;
        let local_ray = || {
            let ray = view.eye - center;
            Vec3::new(
                c * ray.x() + s * ray.z(),
                ray.y(),
                -s * ray.x() + c * ray.z(),
            )
        };
        let relative_width = tree.scale[0] / tree.scale[1];
        let stand = tree.members >= 4 && relative_width > 1.6;
        let pixels = h * view.focal_pixels / (center - view.eye).length().max(0.01);
        // Route changes of stand depth through the same single transition
        // as changes of direction. A stand taller than one capture tile
        // on screen benefits from depth, especially on a cold camera cut.
        let deep = state.angle.is_some_and(|id| id as usize >= VIEW_COUNT);
        let threshold =
            (Canopy::SIDE / 3) as f32 * 0.5 * view.tolerance * if deep { 0.88 } else { 1.12 };
        let direction = |ray| {
            let i = Canopy::view(ray);
            if stand && (i == 8 || pixels > threshold) {
                i + VIEW_COUNT
            } else {
                i
            }
        };
        let view_id = || direction(local_ray());
        let card = |i| {
            if stand {
                Level::Stand(Canopy::stand_view(
                    i % VIEW_COUNT,
                    tree.members,
                    relative_width,
                    i >= VIEW_COUNT,
                ))
            } else {
                Level::Impostor(i)
            }
        };
        let wind = if proxy {
            0.
        } else {
            ((pixels - 300.) / 240.).clamp(0., 1.) * WIND_SLOPE
        };
        let mut output = |level, transform, owns: bool| {
            if visibility == Visibility::ShadowOnly && !owns {
                return;
            }
            emit(Draw {
                instance: tree,
                wind,
                moving: false,
                level,
                base,
                transform,
                casts_shadow: visibility != Visibility::Camera && owns,
                camera_visible: visibility != Visibility::ShadowOnly,
            })
        };
        let manual = match detail {
            Detail::Full => Some((Level::Mesh(0), base)),
            Detail::Medium => Some((Level::Mesh(1), base)),
            Detail::Low => Some((Level::Mesh(2), base)),
            Detail::Relief => Some((Level::Relief, base)),
            Detail::Impostor => Some((card(view_id()), billboard)),
            Detail::Auto => None,
        };
        if let Some((level, transform)) = manual {
            *state = History::default();
            output(level, transform, true);
            return;
        }
        let selection = if proxy {
            LodSelection::FINEST
        } else {
            view.select(&mut state.lod, center, h)
        };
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
                _ => (card(view_id()), billboard),
            };
            output(
                level,
                transform.with_lod_coverage(threshold, coarse),
                coarse == (threshold < 128),
            );
            state.angle = None;
            state.blend = 0;
            return;
        }
        if !proxy {
            let mut layers = selection.layers(255);
            let first = layers.next().unwrap();
            if first.level != 4 {
                state.angle = None;
                state.blend = 0;
                for layer in std::iter::once(first).chain(layers) {
                    let (level, transform) = match layer.level {
                        0..=2 => (Level::Mesh(layer.level), base),
                        3 => (Level::Relief, base),
                        _ => (card(view_id()), billboard),
                    };
                    output(level, layer.transform(transform), layer.casts_shadow);
                }
                return;
            }
        }
        let ray = local_ray();
        let angle = direction(ray) as u8;
        let current = *state.angle.get_or_insert(angle);
        if current != angle || state.blend > 0 {
            // After a camera cut or a long absence from the frustum an
            // old plane can be edge-on. Blending from it would start a
            // healthy tree at nearly zero coverage. Keep both planes only
            // while they project at least a third of their face-on area.
            let usable = |id: u8| {
                let projection = Canopy::view_normal(id as usize % VIEW_COUNT).dot(ray);
                projection > 0. && 9. * projection * projection >= ray.dot(ray)
            };
            if !usable(current) || (state.blend > 0 && !usable(state.previous)) {
                state.angle = Some(angle);
                state.blend = 0;
            } else if state.blend == 0 {
                state.previous = current;
                state.angle = Some(angle);
                state.blend = STEPS;
            }
        }
        let transform = billboard;
        let level = card(state.angle.unwrap() as usize);
        if state.blend > 0 {
            state.blend -= 1;
            let fine = 255 - state.blend * 17;
            if state.blend > 0 {
                output(
                    card(state.previous as usize),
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
        mut visibility: impl FnMut(&Placement) -> Visibility,
        mut emit: impl FnMut(Draw),
    ) {
        for active in &self.active {
            let page = self.states[active.index].page.as_mut().unwrap();
            let proxy = !self.nodes[active.index].is_leaf();
            for (placement, state) in page.prepared.iter().zip(&mut page.history) {
                let contribution = visibility(placement);
                if contribution == Visibility::Hidden {
                    continue;
                }
                Sample {
                    placement,
                    view,
                    proxy,
                    visibility: contribution,
                    mix: active.mix,
                }
                .emit(state, Detail::Auto, &mut emit);
            }
        }
    }
}
