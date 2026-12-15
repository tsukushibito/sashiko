//! Project adapter for the procedural base and the shared authored layers.
use super::{Layout, MAX_PLACEMENTS, layout};
use sashiko::asset::{
    Digest,
    world::{Grid, Layers, Limits, route::Routes},
};
use sashiko::asset::{
    vt::{LayerStack, PageKey, PageProducer, RuntimeLayer},
    world::{BiomeMap, Snapshot},
};
use std::{io, path::Path, sync::Arc};

/// The region loader and render worker hold the same immutable version.
#[derive(Clone, Debug)]
pub struct Landscape {
    #[cfg(feature = "review")]
    diagnostic: bool,
    pub revision: Digest,
    pub routes: Option<Arc<Routes>>,
    pub map: Arc<BiomeMap>,
    pub pages: LayerStack,
    pub peak: Population,
    pub(crate) trees: super::trees::Forest,
}
impl PartialEq for Landscape {
    fn eq(&self, other: &Self) -> bool {
        self.revision == other.revision
    }
}
impl Eq for Landscape {}

pub const SURFACE_SIDE: u16 = 128;
pub const SURFACE_GUTTER: u8 = 2;
pub const TUFTS: usize = 4800;
pub const CLUSTERS: usize = 400;
pub const PROP_LIMIT: usize = 64;
pub const MATERIALS: [&str; 5] = ["sand", "rock", "forest", "grass", "snow"];

/// One prepared class per kind, shared across every cell that can be
/// streamed into the same view (including both sides of a comparison).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Population {
    /// Maximum simultaneous draws of generated props in any one cell,
    /// including both sides of a screen-space LOD transition.
    pub prop_draws: usize,
    pub grass: usize,
    pub flowers: usize,
}
impl Population {
    pub fn union(self, other: Self) -> Self {
        Self {
            prop_draws: self.prop_draws.max(other.prop_draws),
            grass: self.grass.max(other.grass),
            flowers: self.flowers.max(other.flowers),
        }
    }
}

impl Landscape {
    pub fn is_diagnostic(&self) -> bool {
        #[cfg(feature = "review")]
        {
            self.diagnostic
        }
        #[cfg(not(feature = "review"))]
        {
            false
        }
    }
    fn check(map: &BiomeMap) -> io::Result<Population> {
        if map.materials() != MATERIALS {
            return Err(io::Error::other(
                "terrain palette does not match the valley",
            ));
        }
        for rule in map.rules() {
            let supported = if rule.ground_cover {
                matches!(rule.asset.as_str(), "grass" | "flowers")
            } else {
                super::Prop::from_asset(&rule.asset).is_some()
            };
            if !supported {
                return Err(io::Error::other(format!(
                    "unsupported valley scatter asset for {}",
                    rule.id
                )));
            }
        }
        let mut peak = Population::default();
        for i in 0..25 {
            let cell = [i % 5, i / 5];
            let mut props = 0;
            let mut population = Population::default();
            for g in map.generated(cell) {
                if !(0.1..=4.).contains(&g.scale) {
                    return Err(io::Error::other("valley scatter scale outside 0.1..4"));
                }
                match map.rules()[g.rule as usize].asset.as_str() {
                    "grass" => population.grass += 1,
                    "flowers" => population.flowers += 1,
                    asset => {
                        // All rule assets were resolved above. Trees have two
                        // parts at up to two LODs, rocks one at two, bushes three.
                        props += 1;
                        population.prop_draws += match super::Prop::from_asset(asset).unwrap() {
                            super::Prop::Tree | super::Prop::Fir => 4,
                            super::Prop::Boulder => 2,
                            super::Prop::Bush => 3,
                        };
                    }
                }
            }
            let Population { grass, flowers, .. } = population;
            if props > PROP_LIMIT || grass > TUFTS || flowers > CLUSTERS {
                return Err(io::Error::other(format!(
                    "scatter capacity exceeded in {cell:?}: props {props}/{PROP_LIMIT}, grass {grass}/{TUFTS}, flowers {flowers}/{CLUSTERS}"
                )));
            }
            peak = peak.union(population);
        }
        Ok(peak)
    }
    /// The game and both review worlds share the same immutable archive.
    /// Only the selected overlays differ, and the I/O worker owns its pixels.
    pub fn surface_page(&self, key: PageKey) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; self.pages.layout().bytes()];
        self.pages.produce(key, &mut bytes)?;
        Ok(bytes)
    }

    #[cfg(feature = "review")]
    pub fn visualize(&mut self, colors: sashiko_world_review::landscape::Colors) -> io::Result<()> {
        let overlay = RuntimeLayer::new([0.; 2], [5.; 2], move |[u, v], p| {
            let rgb = colors
                .color([u * 100. - 250., v * 100. - 250.])
                .map(|n| (255. * (f32::from(n) / 255.).powf(2.2)).round() as u8);
            p[..3].copy_from_slice(&rgb);
        })?;
        self.pages = self.pages.with_layers(vec![overlay]);
        self.diagnostic = true;
        Ok(())
    }
}

fn from_snapshot(snapshot: &Snapshot, assets: &Path) -> io::Result<Layout> {
    let mut layout = Layout::from_layers(&snapshot.layers)?;
    if let Some(map) = &snapshot.layers.biomes {
        let peak = Landscape::check(map)?;
        let archive = snapshot
            .surface
            .clone()
            .ok_or_else(|| io::Error::other("valley surface pages missing"))?;
        let pages = archive.layout();
        if pages.side() != SURFACE_SIDE
            || pages.gutter() != SURFACE_GUTTER
            || pages.tiles() != [5, 5]
            || pages.plane_count() != 2
        {
            return Err(io::Error::other("incorrect valley VT page layout"));
        }
        // Project roads transfer the grass weight to compacted sand.
        let roads = RuntimeLayer::new([0.; 2], [5.; 2], |[u, v], p| {
            let x = u * 100. - 250.;
            let z = v * 100. - 250.;
            let d = (x.abs() + z - 194.).abs() * std::f32::consts::FRAC_1_SQRT_2;
            let compacted = ((3.5 - d) * 0.5).clamp(0., 1.) * 0.65;
            let trail = (f32::from(p[3]) * compacted).round() as u8;
            p[3] -= trail;
            p[0] = p[0].saturating_add(trail);
        })?;
        layout.landscape = Some(Arc::new(Landscape {
            #[cfg(feature = "review")]
            diagnostic: false,
            revision: snapshot.revision,
            routes: snapshot.layers.routes.clone(),
            peak,
            map: map.clone(),
            trees: super::trees::Forest::load(map, assets)?,
            pages: LayerStack::new(archive, vec![roads])?,
        }));
    }
    Ok(layout)
}

#[cfg(feature = "review-cli")]
pub use layout::TERRAIN_RULES;

pub fn grid() -> Grid {
    Grid {
        world: "echoes-of-the-valley".into(),
        base: 1,
        origin: [-250, -250],
        dimensions: [5, 5],
        region_m: 100,
        step_m: 2,
    }
}

pub const LIMITS: Limits = Limits {
    samples: layout::BUDGET,
    placements: MAX_PLACEMENTS,
};

pub fn open(assets: &Path) -> io::Result<(Digest, Layout)> {
    let snapshot = Layers::open(&assets.join("world"), &grid(), LIMITS)?;
    Ok((snapshot.revision, from_snapshot(&snapshot, assets)?))
}

#[cfg(feature = "review-cli")]
pub fn bake(source: &sashiko::asset::world::WorldSource) -> io::Result<Layers> {
    struct ValleyFields(Layout, Option<Arc<Routes>>);
    impl sashiko::asset::world::biome::EnvironmentProvider for ValleyFields {
        fn elevation(&self, [x, z]: [f32; 2]) -> f32 {
            self.0.height(x, z)
        }
        fn routes(&self) -> Option<&Routes> {
            self.1.as_deref()
        }
        fn allows(
            &self,
            rule: &sashiko::asset::world::biome::ScatterRule,
            [x, z]: [f32; 2],
            scale: f32,
        ) -> bool {
            let origin = super::Vec3::new(x, 0., z);
            let margin = if rule.ground_cover { 0.4 } else { scale };
            if rule.ground_cover {
                if (x.abs() + z - 194.).abs() < 1.8
                    || x.abs() < 2.5
                    || super::dist(origin, super::ARENA) < 27.
                {
                    return false;
                }
            } else if super::on_road(origin, margin) {
                return false;
            }
            layout::editable([(x * 0.5).round() as i16, (z * 0.5).round() as i16])
                && self.0.items().iter().all(|p| {
                    super::dist(origin, [p.x.into(), p.z.into()]) > f32::from(p.scale) + margin
                })
        }
        fn field(&self, key: &str, [x, z]: [f32; 2]) -> io::Result<f32> {
            match key {
                "trail_distance" => {
                    Ok((x.abs() + z - 194.).abs() * std::f32::consts::FRAC_1_SQRT_2)
                }
                _ => Err(io::Error::other(format!(
                    "unknown valley environment field {key}"
                ))),
            }
        }
    }
    let mut layers = layout::TERRAIN_RULES.bake(&grid(), source)?;
    if let Some(routes) = &layers.routes {
        if source.biomes.is_none() {
            return Err(io::Error::other("valley routes require terrain materials"));
        }
        for item in &layers.placements {
            if let Some((line, _)) = routes.at([item.x.into(), item.z.into()]) {
                return Err(io::Error::other(format!(
                    "route {} conflicts with manual placement {}",
                    line.id(),
                    item.id
                )));
            }
        }
    }
    if let Some(biomes) = &source.biomes {
        let fields = ValleyFields(Layout::from_layers(&layers)?, layers.routes.clone());
        let paging = biomes
            .catalog
            .paging
            .ok_or_else(|| io::Error::other("missing valley surface paging"))?;
        if paging.side != SURFACE_SIDE || paging.gutter != SURFACE_GUTTER {
            return Err(io::Error::other("incorrect valley VT page layout"));
        }
        let map = biomes.bake(&grid(), &fields)?;
        Landscape::check(&map)?;
        layers.biomes = Some(Arc::new(map));
    }
    Ok(layers)
}

#[cfg(feature = "review-cli")]
pub(crate) fn positions(layers: &Layers) -> io::Result<Vec<[f32; 3]>> {
    let layout = Layout::from_layers(layers)?;
    Ok(layout
        .items()
        .iter()
        .map(|&item| {
            let p = layout.position(item);
            [p.x(), p.y(), p.z()]
        })
        .collect())
}

#[cfg(feature = "review")]
pub fn snapshot(root: &Path, assets: &Path) -> io::Result<(Digest, Layout, Layers)> {
    let snapshot = Layers::open(root, &grid(), LIMITS)?;
    Ok((
        snapshot.revision,
        from_snapshot(&snapshot, assets)?,
        snapshot.layers,
    ))
}

#[cfg(feature = "review-cli")]
pub fn edit(
    draft: sashiko::asset::world::WorldSource,
    original: Option<&BiomeMap>,
    operations: &[sashiko::authoring::world::Operation],
) -> io::Result<sashiko::asset::world::WorldSource> {
    Layout::from_layers(&draft.layers)?;
    let result = sashiko::authoring::world::apply(
        draft,
        &grid(),
        original,
        operations,
        layout::TERRAIN_RULES,
    )
    .map_err(io::Error::other)?;
    Layout::from_layers(&result.layers)?;
    Ok(result)
}

#[cfg(all(test, feature = "review-cli"))]
pub(crate) mod authoring;

#[cfg(all(test, feature = "review-cli"))]
mod tests {
    use super::*;
    use crate::valley::{Valley, at};
    use sashiko::{
        asset::world::Placement, authoring::world::Operation, math::Vec3, physics::Bodies,
    };

    fn command(s: &str) -> Operation {
        serde_json::from_str(s).unwrap()
    }

    fn edit(base: &Layers, operations: &[Operation]) -> io::Result<Layers> {
        let source = sashiko::asset::world::WorldSource {
            routes: Vec::new(),
            layers: base.clone(),
            biomes: None,
        };
        Ok(super::edit(source, None, operations)?.layers)
    }

    #[test]
    fn moving_by_id_across_a_seam_moves_only_the_manual_collider() {
        let layers = edit(&Layers::default(), &[
            command(r#"{"op":"sculpt","stroke":{"center":[50,190],"radius":9,"strength":1,"brush":"lower"}}"#),
            command(r#"{"op":"add","item":{"id":"marker","kind":"boulder","x":46,"z":190,"turn":1,"scale":3}}"#),
        ]).unwrap();
        let moved = edit(
            &layers,
            &[command(r#"{"op":"move","id":"marker","x":54,"z":190}"#)],
        )
        .unwrap();
        assert_eq!(moved.placements.len(), 1);
        assert_eq!(moved.placements[0].id, "marker");
        assert_eq!(moved.terrain, layers.terrain);
        assert_eq!(
            moved.terrain.iter().filter(|(p, _)| *p == [25, 95]).count(),
            1
        );
        let mut valley = Valley::new();
        let settle = |v: &mut Valley, p| {
            let start = std::time::Instant::now();
            while !v.ready(p) {
                v.update(p, 0);
                assert!(start.elapsed().as_secs() < 8);
                std::thread::yield_now();
            }
        };
        let check = |v: &Valley, rock: Option<i16>| {
            for x in [46, 54] {
                let xf = f32::from(x);
                let floor = v.layout().height(xf, 190.);
                // Probe the interior of a floor triangle, not a shared vertex.
                let origin = Vec3::new(xf + 0.17, floor + 4., 190.33);
                let top = v
                    .physics
                    .ray(origin, -Vec3::Y * 8., Bodies::Fixed)
                    .unwrap()
                    .point
                    .y();
                let expected = if rock == Some(x) {
                    floor + 1.77
                } else {
                    v.layout().height(origin.x(), origin.z())
                };
                assert!((top - expected).abs() < 0.005, "{x} {expected} {top}");
            }
        };
        valley
            .set_layout(Layout::from_layers(&layers).unwrap())
            .unwrap();
        settle(&mut valley, at([50., 190.]));
        check(&valley, Some(46));
        valley
            .set_layout(Layout::from_layers(&moved).unwrap())
            .unwrap();
        check(&valley, Some(54));
        settle(&mut valley, at([-160., -160.]));
        settle(&mut valley, at([50., 190.]));
        check(&valley, Some(54));
        let removed = edit(&moved, &[command(r#"{"op":"remove","id":"marker"}"#)]).unwrap();
        valley
            .set_layout(Layout::from_layers(&removed).unwrap())
            .unwrap();
        check(&valley, None);
    }

    #[test]
    fn invalid_batches_never_install_a_prefix() {
        let base = Layers::default();
        let rock = || {
            command(
                r#"{"op":"add","item":{"id":"marker","kind":"boulder","x":46,"z":190,"turn":0,"scale":1}}"#,
            )
        };
        for bad in [
            rock(),
            command(r#"{"op":"remove","id":"generated"}"#),
            command(r#"{"op":"move","id":"marker","x":0,"z":0}"#),
            command(
                r#"{"op":"sculpt","stroke":{"center":[0,-180],"radius":2,"strength":1,"brush":"lower"}}"#,
            ),
        ] {
            assert!(edit(&base, &[rock(), bad]).is_err());
            assert_eq!(base, Layers::default());
        }
        let too_many: Vec<_> = (0..=MAX_PLACEMENTS)
            .map(|i| Operation::Add {
                item: Placement {
                    id: format!("b{i}"),
                    kind: "bush".into(),
                    x: 3 * i as i16,
                    z: 115,
                    turn: 0,
                    scale: 1,
                },
            })
            .collect();
        assert!(edit(&base, &too_many).is_err());
        assert!(edit(&base, &too_many[..MAX_PLACEMENTS]).is_ok());
    }
}
