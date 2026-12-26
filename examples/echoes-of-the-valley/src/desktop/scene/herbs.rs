//! Shared clump meshes. A patch contains roots and small visibility bins only.
use super::*;
use sashiko::streaming::RegionId;
use sashiko::vegetation::{
    cooked::{
        self, TreeMap, VARIANTS,
        herb::{self as catalog, Catalog, Entry, FLOWER_START},
    },
    herb::HerbKind,
};
use sashiko_renderer_pbr::model::ScreenLod;

pub(super) const FLOWER_MESHES: usize = (catalog::COUNT - FLOWER_START) * 3;
pub(super) const MESHES: usize = catalog::COUNT * 3 + VARIANTS * 2;

pub(super) fn catalog(folder: &Path) -> Result<Catalog> {
    use std::io::Read;
    let file = std::fs::File::open(folder.join("herbs.json"))?;
    let mut bytes = Vec::new();
    file.take(65537).read_to_end(&mut bytes)?;
    if bytes.len() > 65536 {
        return Err("herb catalog too large".into());
    }
    let catalog: Catalog = serde_json::from_slice(&bytes)?;
    catalog.validate()?;
    Ok(catalog)
}

/// Static understory and streamed flowers have identical image contracts.
/// Bound the read before allocating and never use external dimensions.
pub(super) fn pixels(folder: &Path, name: &str, map: TreeMap) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut file = std::fs::File::open(folder.join(format!("{name}.rgba")))?;
    let mut header = [0u8; 12];
    file.read_exact(&mut header)?;
    let d = map.description();
    if header
        != [d.width, d.height, d.mip_levels]
            .map(u32::to_le_bytes)
            .as_flattened()[..]
        || file.metadata()?.len() != 12 + map.mip_bytes() as u64
    {
        return Err(format!("invalid {name} mip chain").into());
    }
    let mut pixels = vec![0; map.mip_bytes()];
    file.read_exact(&mut pixels)?;
    Ok(pixels)
}

pub(super) fn read(folder: &Path, entries: &[Entry]) -> Result<Vec<MeshData>> {
    let mut data = Vec::new();
    for e in entries {
        for (i, size) in e.sizes.into_iter().enumerate().filter(|(_, s)| s[0] != 0) {
            data.push(herb_mesh(
                folder,
                &format!("{}-{i}", e.key),
                size,
                e.radius,
            )?);
        }
    }
    Ok(data)
}

pub(super) struct Set(Vec<Model>);
impl Set {
    pub(super) fn understory(lib: &mut Library, folder: &Path, catalog: &Catalog) -> Result<Self> {
        let entries = &catalog.prototypes[..FLOWER_START];
        let models = read(folder, entries)?;
        let masked = cooked::renderer::foliage_material(
            catalog::UNDERSTORY.map(|name| lib.maps.images[name].snapshot().clone().into()),
        );
        let cutout = lib.materials.insert_pbr(masked.material()?);
        let proxy = ir::Material::dielectric().with_coverage(ir::Coverage {
            double_sided: true,
            ..Default::default()
        });
        let caster = lib.materials.create_pbr(proxy, &[])?;
        Self::assemble(lib, entries, models, cutout, Some(caster))
    }
    pub(super) fn assemble(
        lib: &mut Library,
        entries: &[Entry],
        models: Vec<MeshData>,
        paint: MaterialHandle,
        caster: Option<MaterialHandle>,
    ) -> Result<Self> {
        let mut meshes = models.into_iter();
        let mut set = Vec::with_capacity(entries.len());
        for e in entries {
            let mut piece =
                |material| lib.shape(meshes.next().expect("validated model count"), material);
            set.push(Model {
                levels: [piece(paint)?, piece(paint)?, piece(paint)?],
                shadow: if e.sizes[3][0] > 0 {
                    Some(piece(caster.ok_or("no herb caster material")?)?)
                } else {
                    None
                },
                radius: e.radius,
            });
        }
        Ok(Self(set))
    }
    pub(super) fn pieces(&self) -> impl Iterator<Item = Piece> + '_ {
        self.0
            .iter()
            .flat_map(|m| m.levels.into_iter().chain(m.shadow))
    }
    /// Editor placements keep the authored transform and remain pickable.
    pub(super) fn placed_fern(&self, transform: Transform, visible: &mut Vec<RenderObject>) {
        let model = &self.0[HerbKind::Fern as usize * VARIANTS];
        let mut leaves = model.levels[0].object(transform);
        leaves.casts_shadow = false;
        visible.push(leaves);
        if let Some(shadow) = model.shadow {
            visible.push(lod::caster(shadow, transform));
        }
    }
}

#[derive(Clone, Copy)]
struct Root {
    pos: Vec3,
    scale: f32,
    rotation: (f32, f32),
    far: f32,
    kind: HerbKind,
    slope: [f32; 2],
}
impl Root {
    fn aligned(layout: &Layout, pos: Vec3, scale: f32, yaw: f32, kind: HerbKind, far: f32) -> Self {
        let (x, z) = (pos.x(), pos.z());
        let slope = if kind.is_flower() {
            [0.; 2]
        } else {
            // Keep Y vertical. Each root lies on the local ground plane even
            // when the shoot bends with the wind.
            [
                (layout.height(x + 1., z) - layout.height(x - 1., z)) * 0.5,
                (layout.height(x, z + 1.) - layout.height(x, z - 1.)) * 0.5,
            ]
        };
        Self {
            pos: pos - Vec3::Y * 0.015,
            scale,
            rotation: yaw.sin_cos(),
            kind,
            far,
            slope,
        }
    }
    fn stretch(self) -> f32 {
        self.scale * (1. + self.slope[0].hypot(self.slope[1]))
    }
    fn transform(self, sway: sashiko::math::Vec2) -> Transform {
        let (s, c) = self.rotation;
        let [a, b] = self.slope;
        let axis = |x, z| Vec3::new(x, a * x + b * z, z) * self.scale;
        basis(
            self.pos,
            axis(c, s),
            Vec3::new(sway.x(), 1., sway.y()) * self.scale,
            axis(-s, c),
        )
    }
    // Reference distances at 1080p, 58 degree vertical FOV, two pixels of error.
    fn errors(self) -> [f32; 2] {
        let distances = match self.kind {
            HerbKind::Grass => [6., 18.],
            HerbKind::Fern => [8., 22.],
            HerbKind::Sasa => [10., 28.],
            HerbKind::YellowFlower | HerbKind::BlueFlower => [8., 20.],
        };
        distances.map(|m| m * self.scale * 2. / 974.)
    }
}
struct Model {
    levels: [Piece; 3],
    shadow: Option<Piece>,
    radius: f32,
}
impl Model {
    fn draw(
        &self,
        history: &mut [ScreenLod; 2],
        root: Root,
        #[cfg(feature = "visual-qa")] placement: Option<u64>,
        view: &LodView<'_>,
        visible: &mut Vec<RenderObject>,
    ) {
        let Root { pos, far, kind, .. } = root;
        let distance = (pos - view.focus).length();
        let coverage = fade(distance, far.min(world::HERB_RANGE));
        if coverage == 0 {
            return;
        }
        let radius = root.stretch() * self.radius;
        let camera = view.intersects(pos, radius * 1.12);
        let proxy = self
            .shadow
            .filter(|_| distance < world::HERB_SHADOW_RANGE && view.casts(pos, radius));
        if !camera && proxy.is_none() {
            return;
        }
        let wind = root.transform(view.gust(pos) * kind.sway());
        if camera {
            let lod = view.herb_lod(pos, root.errors(), history);
            for layer in lod.layers(coverage) {
                visible.push(lod::moving(
                    self.levels[layer.level],
                    layer.transform(wind),
                    pos,
                ));
                #[cfg(feature = "visual-qa")]
                view.tag(
                    visible,
                    visible.len() - 1,
                    || {
                        let object = placement.map_or_else(
                            || {
                                format!(
                                    "flower/{:08x}/{:08x}",
                                    pos.x().to_bits(),
                                    pos.z().to_bits()
                                )
                            },
                            |id| format!("ground/{id}"),
                        );
                        (
                            object,
                            format!("{kind:?} placement={placement:?} root={pos:?}"),
                        )
                    },
                    |_| Some(layer.level as u8),
                    None,
                );
            }
        }
        if let Some(shadow) = proxy {
            visible.push(lod::caster(shadow, wind));
        }
    }
}

pub(super) struct Plant {
    #[cfg(feature = "visual-qa")]
    placement: Option<u64>,
    root: Root,
    variant: usize,
    history: [ScreenLod; 2],
}
impl Plant {
    pub(super) fn landmark(index: usize, pos: Vec3, scale: f32, yaw: f32, far: f32) -> Self {
        let kind = if index == 0 {
            HerbKind::YellowFlower
        } else {
            HerbKind::BlueFlower
        };
        Self {
            #[cfg(feature = "visual-qa")]
            placement: None,
            root: Root {
                pos,
                scale,
                rotation: yaw.sin_cos(),
                far,
                kind,
                slope: [0.; 2],
            },
            variant: yaw.to_bits() as usize % VARIANTS,
            history: Default::default(),
        }
    }
    fn index(&self) -> usize {
        self.root.kind as usize * VARIANTS + self.variant
    }
    fn draw(
        &mut self,
        view: &LodView<'_>,
        foliage: &Set,
        flowers: Option<&Set>,
        visible: &mut Vec<RenderObject>,
    ) {
        let index = self.index();
        let model = if self.root.kind.is_flower() {
            let Some(flowers) = flowers else { return };
            &flowers.0[index - FLOWER_START]
        } else {
            &foliage.0[index]
        };
        model.draw(
            &mut self.history,
            self.root,
            #[cfg(feature = "visual-qa")]
            self.placement,
            view,
            visible,
        );
    }
    fn key(&self) -> [i32; 2] {
        [self.root.pos.x(), self.root.pos.z()].map(|x| (x / BIN_M as f32).floor() as i32)
    }
}
const BIN_M: usize = 10;
struct Bin {
    center: Vec3,
    reach: f32,
    bounds: f32,
    casts: bool,
    range: std::ops::Range<usize>,
    flowers: bool,
}
pub(super) struct Beds {
    plants: Box<[Plant]>,
    bins: Box<[Bin]>,
}
pub(super) fn storage(peak: world::Population) -> usize {
    // Include bins touching both edges of a region.
    let n = (world::REGION_M as usize).div_ceil(BIN_M) + 1;
    (peak.understory + peak.flowers + landscape::LANDMARKS) * size_of::<Plant>()
        + n * n * size_of::<Bin>()
}

impl Beds {
    pub(super) fn build(
        r: RegionId,
        surface: &Surface,
        world_page: bool,
        radii: &[f32; catalog::COUNT],
    ) -> Self {
        let mut plants = landscape::landmarks(r, surface);
        let layout = &surface.layout;
        let mut skip = if world_page { grove::ANCHORS } else { 0 };
        if let Some(land) = &layout.landscape {
            for (g, rule) in layout.generated(r) {
                if rule.asset == "grass" && skip > 0 {
                    skip -= 1;
                    continue;
                }
                let Some(site) = land.trees.ground_cover(&land.map, g) else {
                    continue;
                };
                let [x, z] = g.xz;
                let pos = Vec3::new(x, layout.height(x, z), z);
                let root = Root::aligned(layout, pos, site.scale, g.yaw, site.kind, site.far);
                plants.push(Plant {
                    #[cfg(feature = "visual-qa")]
                    placement: Some(g.id),
                    root,
                    variant: g.id as usize % VARIANTS,
                    history: Default::default(),
                });
            }
        }
        plants.sort_unstable_by_key(Plant::key);
        let mut bins = Vec::new();
        let mut start = 0;
        for group in plants.chunk_by(|a, b| a.key() == b.key()) {
            let center = group.iter().fold(Vec3::ZERO, |p, g| p + g.root.pos) / group.len() as f32;
            let reach = group
                .iter()
                .map(|g| (g.root.pos - center).length())
                .fold(0., f32::max);
            let end = start + group.len();
            let bounds = group
                .iter()
                .map(|g| {
                    (g.root.pos - center).length() + g.root.stretch() * radii[g.index()] * 1.12
                })
                .fold(0., f32::max);
            let casts = group.iter().any(|g| g.root.kind.budgets()[3] > 0);
            bins.push(Bin {
                center,
                reach,
                bounds,
                casts,
                range: start..end,
                flowers: group.iter().any(|g| g.root.kind.is_flower()),
            });
            start = end;
        }
        Self {
            plants: plants.into_boxed_slice(),
            bins: bins.into_boxed_slice(),
        }
    }
    pub(super) fn needs_flowers(&self, focus: Vec3) -> bool {
        self.bins
            .iter()
            .any(|b| b.flowers && (b.center - focus).length() < 85. + b.reach)
    }
    pub(super) fn draw(
        &mut self,
        view: &LodView<'_>,
        foliage: &Set,
        flowers: Option<&Set>,
        visible: &mut Vec<RenderObject>,
    ) {
        for bin in &self.bins {
            let distance = (bin.center - view.focus).length() - bin.reach;
            if distance > world::HERB_RANGE {
                continue;
            }
            if !view.intersects(bin.center, bin.bounds)
                && !(bin.casts
                    && distance < world::HERB_SHADOW_RANGE
                    && view.casts(bin.center, bin.bounds))
            {
                continue;
            }
            for plant in &mut self.plants[bin.range.clone()] {
                plant.draw(view, foliage, flowers, visible);
            }
        }
    }
}
