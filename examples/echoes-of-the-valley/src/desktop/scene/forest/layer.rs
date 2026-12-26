//! Valley's material/placement adapter. The engine owns distance selection,
//! residency, transitions, and the choice of views for a given camera.
use super::super::*;
use super::Contribution;
use crate::valley::world::forest as cook;
use sashiko::vegetation::forest::{
    Archive, Atlas, Canopy, Forest, Model, Prototype, ViewLayout, Visibility,
};
use sashiko_renderer_pbr::pbr::AtlasTile;
use std::io;

pub(in crate::desktop::scene) struct Revision {
    layout: Arc<Layout>,
    revision: Digest,
    forest: Forest,
}

impl Revision {
    fn new(
        folder: &Path,
        layout: &Layout,
        #[cfg(feature = "capture")] trial: Option<forest_trial::Trial>,
    ) -> Result<Self> {
        #[cfg(feature = "capture")]
        if let Some(trial) = trial {
            let revision = forest_trial::revision();
            return Ok(Self {
                revision,
                layout: Arc::new(layout.clone()),
                forest: trial.open(folder, crate::desktop::VERTICAL_FOV)?,
            });
        }
        let revision = layout
            .landscape
            .as_ref()
            .map_or_else(|| Digest::of(&[]), |s| s.revision);
        let archive = cook::open(folder, layout, revision)?;
        let forest = Forest::prepare(archive)?;
        Ok(Self {
            revision,
            layout: Arc::new(layout.clone()),
            forest,
        })
    }

    fn refresh(&mut self, layout: &Arc<Layout>, models: &[Option<Registered>]) -> Result<()> {
        if Arc::ptr_eq(&self.layout, layout) {
            return Ok(());
        }
        if &self.layout == layout {
            self.layout = layout.clone();
            return Ok(());
        }
        // Explicit edit/undo boundary. Never mix a new floor with proxies
        // from a previous placement generation.
        let data = cook::bake(layout, self.revision, self.forest.prototypes(), None)?;
        let archive = Archive::from_bytes(data.bytes, self.revision)?;
        self.forest
            .replace(archive, None, |next| check(next, models))?;
        self.layout = layout.clone();
        Ok(())
    }
}

#[cfg(feature = "capture")]
#[derive(Default, Debug)]
struct Survey {
    frames: u64,
    levels: [u64; 6],
    max_objects: usize,
    transform_bytes: u64,
    max_slots: usize,
    transitions: usize,
    incomplete: u64,
    ambiguous_shadow: u64,
}

struct Registered {
    model: Model,
    prototype: Prototype,
    radius: f32,
}

fn check(forest: &Forest, models: &[Option<Registered>]) -> io::Result<()> {
    forest.check_models(|index| {
        let entry = models.get(index)?.as_ref()?;
        Some((entry.prototype, &entry.model))
    })
}

pub(in crate::desktop::scene) struct Layer {
    versions: Vec<Revision>,
    models: Vec<Option<Registered>>,
    #[cfg(feature = "capture")]
    survey: Survey,
}

pub(in crate::desktop::scene) type Images = Vec<(String, ImageDesc, Vec<u8>, usize)>;
pub(in crate::desktop::scene) type Canopies = Vec<(usize, Prototype, MeshData, AtlasTile)>;
const MAPS: [&str; 2] = ["tree-color", "tree-normal"];

pub(in crate::desktop::scene) fn images(
    folder: &Path,
    set: &landscape::TreeSet,
    raw: &mut Images,
) -> Result<Canopies> {
    let mut atlas = Atlas::new(set.ids().count() + 1)?;
    let mut list = vec![];
    for (index, key) in set
        .ids()
        .map(|id| (id.index(), id.key()))
        .chain([(cook::SCAN, "quiver".into())])
    {
        let (canopy, prototype) = cook::read(folder, &key)?;
        list.push((
            index,
            prototype,
            canopy.relief.render_mesh()?,
            atlas.push(&canopy)?,
        ));
    }
    for (name, (desc, pixels)) in MAPS.into_iter().zip(atlas.images()) {
        #[cfg(feature = "capture")]
        eprintln!(
            "forest {name} {}x{} {} upload bytes",
            desc.width,
            desc.height,
            pixels.len()
        );
        raw.push((name.into(), desc, pixels, 0));
    }
    Ok(list)
}

impl Layer {
    pub(in crate::desktop::scene) fn open<'a>(
        folder: &Path,
        layouts: impl Iterator<Item = &'a Layout>,
        #[cfg(feature = "capture")] trial: Option<forest_trial::Trial>,
    ) -> Result<Self> {
        let versions = layouts
            .map(|l| {
                Revision::new(
                    folder,
                    l,
                    #[cfg(feature = "capture")]
                    trial,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            versions,
            models: (0..=cook::SCAN).map(|_| None).collect(),
            #[cfg(feature = "capture")]
            survey: Survey::default(),
        })
    }

    pub(in crate::desktop::scene) fn capacity(&self) -> usize {
        // Per tree at most four camera parts + a shared shadow owner.
        // During a hierarchy transition the child has at most two parts and
        // the parent is one card, with only one caster across the pair.
        self.versions
            .iter()
            .map(|v| v.forest.object_capacity())
            .max()
            .unwrap_or(0)
            + MAX_PLACEMENTS * 5
    }

    pub(in crate::desktop::scene) fn register(
        &mut self,
        lib: &mut Library,
        palette: &landscape::Palette,
        prepared: &mut Vec<RenderObject>,
    ) -> Result<()> {
        let cards = sashiko::vegetation::forest::Cards::register(&mut lib.meshes)?;
        let mat = lib.materials.insert_pbr(Canopy::material(
            MAPS.map(|name| lib.maps.images[name].snapshot().clone().into()),
            None,
        )?);
        let mut prepared_layouts = [false; 2];
        for (index, prototype, data, tile) in std::mem::take(&mut lib.maps.canopies) {
            let near = palette.tree(index);
            let layout = ViewLayout::for_size(prototype.size);
            let mut model = cards.model(
                layout,
                near.levels
                    .map(|parts| parts.map(|p| p.object(Transform::IDENTITY)).into()),
                lib.meshes.create(data)?,
                mat,
                near.shadow
                    .map(|s| (s.piece.object(Transform::IDENTITY), s.first_lod)),
            );
            model.tile = tile;
            prepared.push(model.relief);
            if !prepared_layouts[layout as usize] {
                prepared_layouts[layout as usize] = true;
                prepared.extend(model.views);
                prepared.extend(model.stands);
            }
            let radius =
                sashiko::vegetation::forest::Placement::model_radius(prototype, near.radius);
            self.models[index] = Some(Registered {
                model,
                prototype,
                radius,
            });
        }
        for version in &self.versions {
            check(&version.forest, &self.models)?;
        }
        Ok(())
    }

    pub(in crate::desktop::scene) fn draw(
        &mut self,
        layout: &Arc<Layout>,
        view: &LodView<'_>,
        camera: CameraView,
        out: &mut Vec<RenderObject>,
        #[cfg(feature = "review")] mut review: Option<&mut Review>,
    ) -> Result<()> {
        #[cfg(feature = "frame-profiling")]
        let update = sashiko::profiling::zone("forest_stream");
        #[cfg(feature = "tracy")]
        let _forest = sashiko::profiling::tracy::span!("valley.forest");
        let version = self
            .versions
            .iter_mut()
            .find(|v| v.layout.landscape == layout.landscape)
            .ok_or("unknown forest revision")?;
        version.refresh(layout, &self.models)?;
        let m = camera.camera.clip_from_world();
        let v = sashiko::vegetation::forest::View {
            eye: camera.camera.eye().into(),
            forward: Vec3::new(m[0][3], m[1][3], m[2][3]).normalize_or_zero(),
            focal_pixels: view.focal,
            tolerance: view.tolerance,
        };
        #[cfg(feature = "review")]
        if view.review {
            version.forest.snapshot(v);
        } else {
            version.forest.update(v);
        }
        #[cfg(not(feature = "review"))]
        version.forest.update(v);
        let models = &self.models;
        #[cfg(feature = "capture")]
        let first = out.len();
        #[cfg(feature = "frame-profiling")]
        drop(update);
        #[cfg(feature = "frame-profiling")]
        let _lod = sashiko::profiling::zone("forest_lod");
        #[cfg(all(feature = "frame-profiling", feature = "capture"))]
        let levels = self.survey.levels;
        version.forest.draw(
            v,
            |placed| {
                let tree = &placed.instance;
                let position = placed.center;
                let radius = if tree.members > 1 {
                    placed.radius()
                } else {
                    let radius = models[tree.prototype as usize].as_ref().unwrap().radius;
                    radius * tree.scale.into_iter().fold(0., f32::max)
                };
                match &view.forest {
                    Some(clip) => match clip.test(position, radius) {
                        Contribution::None => Visibility::Hidden,
                        Contribution::CameraOnly => Visibility::Camera,
                        Contribution::Caster if !clip.intersects(position, radius) => {
                            Visibility::ShadowOnly
                        }
                        Contribution::Caster => Visibility::Caster,
                    },
                    None => Visibility::Caster,
                }
            },
            |draw| {
                let t = draw.instance;
                let model = &models[t.prototype as usize].as_ref().unwrap().model;
                #[cfg(any(feature = "review", feature = "visual-qa"))]
                let start = out.len();
                #[cfg(feature = "capture")]
                {
                    if draw.camera_visible {
                        self.survey.levels[if t.members > 1 { 5 } else { draw.level.index() }] += 1;
                    }
                }
                model.emit(draw.with_wind(|root| view.gust(root.into())), out);
                #[cfg(feature = "visual-qa")]
                view.tag(
                    out,
                    start,
                    || {
                        let group = if t.members > 1 {
                            "stand"
                        } else if t.authored {
                            "authored"
                        } else {
                            "generated"
                        };
                        (
                            cook::object(t),
                            format!(
                                "forest {group} prototype={} members={} root={:?} scale={:?} yaw={} level={:?}",
                                t.prototype, t.members, t.root,t.scale,t.yaw,draw.level
                            ),
                        )
                    },
                    |_| Some(draw.level.index() as u8),
                    None,
                );
                #[cfg(feature = "review")]
                if let Some(r) = review.as_mut()
                    && t.members == 1
                {
                    r.picks.extend(
                        (start..out.len())
                            .filter(|&i| out[i].camera_visible)
                            .map(|i| ((t.authored, t.id), i)),
                    );
                }
            },
        );
        #[cfg(feature = "capture")]
        {
            let count = out.len() - first;
            let stats = version.forest.stats();
            #[cfg(feature = "frame-profiling")]
            {
                use sashiko::profiling::count as metric;
                for (i, name) in ["lod0", "lod1", "lod2", "lod3", "lod4", "clusters"]
                    .into_iter()
                    .enumerate()
                {
                    metric(name, self.survey.levels[i] - levels[i]);
                }
                metric("forest_objects", count as u64);
                metric("forest_pages", stats.visible_pages as u64);
                metric("forest_pending", stats.pending as u64);
                metric("forest_bytes_total", stats.bytes_read);
            }
            let population = version.forest.population() as u64;
            let (coverage, owners) = version.forest.coverage();
            let survey = &mut self.survey;
            survey.frames += 1;
            survey.max_objects = survey.max_objects.max(count);
            survey.transform_bytes += (count * 96) as u64;
            survey.max_slots = survey.max_slots.max(stats.resident + stats.pending);
            survey.transitions += stats.transitions;
            survey.incomplete += u64::from(coverage != population * 255);
            survey.ambiguous_shadow += u64::from(owners != population);
        }
        Ok(())
    }

    #[cfg(feature = "capture")]
    pub(in crate::desktop::scene) fn report(&self) {
        println!("forest {:?}", self.survey);
        for version in &self.versions {
            println!(
                "forest {} trees {:?} {:?}",
                version.forest.population(),
                version.forest.stats(),
                version.forest.memory(),
            );
        }
    }
}
