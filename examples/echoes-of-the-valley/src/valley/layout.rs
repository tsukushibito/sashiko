//! User-authored additions. Coordinates snap to a one metre grid.
//! Physics handles are local to one installation, never persisted.
use super::*;
use sashiko::{save::SaveData, terrain::TerrainEdits};
#[cfg(any(test, feature = "editor"))]
pub use sashiko_world_cook::Brush;
#[cfg(any(test, feature = "editor"))]
use sashiko_world_cook::{Stroke, sculpt};

use serde::{Deserialize, Serialize};
use std::io;

pub(super) const BUDGET: usize = 8192;
const HEIGHT: i16 = 1200;

pub(super) fn editable([i, j]: [i16; 2]) -> bool {
    if !(-121..=121).contains(&i) || !(-121..=121).contains(&j) {
        return false;
    }
    let (x, z) = (2. * f32::from(i), 2. * f32::from(j));
    let p = Vec3::new(x, 0., z);
    // Keep mission triggers, the lift and fixed architecture on their authored foundations.
    !(dist(p, CAMP) < 10.
        || dist(p, [-12., 194.]) < 7.
        || (x.abs() < 44. && (-225. ..-140.).contains(&z))
        || ((x - 40.).abs() < 13. && (-134. ..-62.).contains(&z))
        || ((x - 160.).abs() < 31. && (-27. ..49.).contains(&z))
        || BLOOMS.iter().any(|&q| dist(p, q) < 13.))
}
#[cfg(feature = "review-cli")]
pub const TERRAIN_RULES: sashiko_world_cook::TerrainRules = sashiko_world_cook::TerrainRules {
    base: original,
    editable,
    max_cm: HEIGHT,
    capacity: BUDGET,
};

fn original([x, z]: [i16; 2]) -> f32 {
    ground(f32::from(x) * 2., f32::from(z) * 2.)
}

pub const MAX_PLACEMENTS: usize = 32;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Placed {
    pub prop: Prop,
    pub x: i16,
    pub z: i16,
    pub scale: u8,
    pub turn: u8,
}
impl Placed {
    pub fn position(self) -> Vec3 {
        at([self.x.into(), self.z.into()])
    }
    pub fn size(self) -> Vec3 {
        Vec3::ONE * f32::from(self.scale)
    }
    pub fn yaw(self) -> f32 {
        f32::from(self.turn) * std::f32::consts::FRAC_PI_4
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    #[serde(skip)]
    pub(crate) landscape: Option<Arc<world::Landscape>>,
    items: Vec<Placed>,
    #[serde(default)]
    terrain: TerrainEdits,
}
impl Layout {
    pub(crate) fn population(&self, r: RegionId) -> world::Cell {
        self.landscape
            .as_ref()
            .map_or(world::Cell::default(), |scene| {
                scene.census.cells[(r.x + r.z * 5) as usize]
            })
    }
    pub fn generated(
        &self,
        r: RegionId,
    ) -> impl Iterator<
        Item = (
            &sashiko::asset::world::Generated,
            &sashiko::asset::world::RuleInfo,
        ),
    > {
        self.landscape.iter().flat_map(move |scene| {
            scene
                .map
                .generated([r.x as u16, r.z as u16])
                .iter()
                .map(|g| (g, &scene.map.rules()[g.rule as usize]))
        })
    }
    pub(crate) fn with_landscape(mut self, base: &Layout) -> Self {
        self.landscape = base.landscape.clone();
        self
    }
    pub(crate) fn personal(slot: &sashiko::save::SaveSlot, base: &Layout) -> io::Result<Self> {
        Ok(match slot.read_optional::<Layout>()? {
            Some(saved) => saved.with_landscape(base),
            None => base.clone(),
        })
    }

    #[cfg(any(test, all(windows, feature = "desktop")))]
    /// The distant mesh already uses the full grid in and around edited cells.
    pub(crate) fn detailed_proxy(&self, r: RegionId) -> bool {
        self.terrain_changed(&Self::default(), r)
    }
    pub(super) fn from_layers(layers: &sashiko::asset::world::Layers) -> io::Result<Self> {
        let mut layout = Self {
            landscape: None,
            terrain: TerrainEdits::from_samples(layers.terrain.clone())
                .map_err(io::Error::other)?,
            items: Vec::with_capacity(layers.placements.len()),
        };
        for item in &layers.placements {
            let prop = Prop::from_asset(&item.kind)
                .ok_or_else(|| io::Error::other(format!("unknown prop {}", item.kind)))?;
            layout.items.push(Placed {
                prop,
                x: item.x,
                z: item.z,
                scale: item.scale,
                turn: item.turn,
            });
        }
        layout.validate()?;
        Ok(layout)
    }

    #[cfg(any(test, feature = "editor"))]
    pub fn sculpt(
        &mut self,
        center: Site,
        radius: f32,
        strength: f32,
        brush: Brush,
    ) -> Result<(), &'static str> {
        if !sculpt(
            &mut self.terrain,
            Stroke {
                center: center.map(|v| v * 0.5),
                radius: radius * 0.5,
                strength,
                brush,
            },
            BUDGET,
            HEIGHT,
            original,
            editable,
        )
        .map_err(|_| "地形の編集範囲が上限を超えました")?
        {
            return Err("保護区域または高さの限界です");
        }
        Ok(())
    }
    pub(crate) fn trunk_radius(&self, prop: Prop) -> Option<f32> {
        self.landscape
            .as_ref()
            .filter(|_| prop == Prop::Fir)
            .map(|l| l.trees.authored_radius)
    }
    pub fn position(&self, item: Placed) -> Vec3 {
        let (x, z) = (item.x.into(), item.z.into());
        Vec3::new(x, self.height(x, z), z)
    }
    pub fn height(&self, x: f32, z: f32) -> f32 {
        self.terrain.height([x * 0.5, z * 0.5], original)
    }
    pub fn changed(&self, other: &Self, r: RegionId) -> bool {
        self.landscape != other.landscape || self.terrain_changed(other, r)
    }
    pub fn terrain_changed(&self, other: &Self, r: RegionId) -> bool {
        self.terrain.changed_in_patch(
            &other.terrain,
            [(r.x - 2) * 50 - 25, (r.z - 2) * 50 - 25],
            50,
        )
    }
    #[cfg(all(windows, feature = "desktop"))]
    pub(crate) fn original(&self) -> bool {
        self.landscape
            .as_deref()
            .is_some_and(|l| self.items == l.original.items && self.terrain == l.original.terrain)
    }
    pub fn items(&self) -> &[Placed] {
        &self.items
    }
    #[cfg(feature = "qa")]
    pub fn terrain_samples(&self) -> usize {
        self.terrain.samples().count()
    }
    fn check(previous: &[Placed], item: Placed) -> Result<(), &'static str> {
        if previous.len() >= MAX_PLACEMENTS {
            return Err("配置できる上限に達しました");
        }
        if !(-240..=240).contains(&item.x)
            || !(-240..=240).contains(&item.z)
            || !(1..=4).contains(&item.scale)
            || item.turn >= 8
        {
            return Err("座標または大きさが範囲外です");
        }
        let p = item.position();
        if item.prop.collides() && on_road(p, f32::from(item.scale)) {
            return Err("街道や遺跡には岩や木を置けません");
        }
        if previous
            .iter()
            .any(|q| (q.x - item.x).abs() < 2 && (q.z - item.z).abs() < 2)
        {
            return Err("すでに配置した物に近すぎます");
        }
        Ok(())
    }
    pub fn place(&mut self, item: Placed) -> Result<(), &'static str> {
        Self::check(&self.items, item)?;
        self.items.push(item);
        Ok(())
    }
    pub fn remove_nearest(&mut self, at: Vec3) -> bool {
        let distance = |p: Placed| dist(at, [p.x.into(), p.z.into()]);
        let nearest = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, p)| distance(**p) <= 3.)
            .min_by(|(_, a), (_, b)| distance(**a).total_cmp(&distance(**b)));
        if let Some((index, _)) = nearest {
            self.items.remove(index);
            true
        } else {
            false
        }
    }

    pub(super) fn install(
        &self,
        physics: &mut PhysicsWorld,
        cell: RegionId,
        bodies: &mut Vec<BodyId>,
    ) {
        for item in &self.items {
            let p = self.position(*item);
            if id(p) == cell
                && let Some((center, half)) = prop_bounds(
                    item.prop,
                    p,
                    item.size(),
                    item.yaw(),
                    self.trunk_radius(item.prop),
                )
            {
                bodies.push(
                    physics
                        .add_box(Pose3::from_translation(center), half, BodyKind::Fixed)
                        .expect("layout placement budget")
                        .0,
                );
            }
        }
    }
}

impl SaveData for Layout {
    const VERSION: u32 = 1;
    fn validate(&self) -> io::Result<()> {
        if !self.terrain.valid(BUDGET, editable)
            || self
                .terrain
                .samples()
                .any(|(_, d)| d.unsigned_abs() > HEIGHT as u16)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid valley terrain",
            ));
        }
        for (i, &item) in self.items.iter().enumerate() {
            Self::check(&self.items[..i], item)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko::physics::Bodies;
    const ROCK: Placed = Placed {
        prop: Prop::Boulder,
        x: 29,
        z: 192,
        scale: 3,
        turn: 0,
    };

    #[test]
    fn absent_personal_layer_inherits_the_world_but_empty_save_is_intentional() {
        let mut base = Layout::default();
        base.place(ROCK).unwrap();
        base.sculpt([50., 190.], 4., 2., Brush::Raise).unwrap();
        let dir = std::env::temp_dir().join(format!("sashiko-first-layout-{}", std::process::id()));
        let slot = sashiko::save::SaveSlot::new(&dir);
        assert_eq!(Layout::personal(&slot, &base).unwrap(), base);
        slot.update(|l: &mut Layout| *l = Layout::default())
            .unwrap();
        assert_eq!(Layout::personal(&slot, &base).unwrap(), Layout::default());
        std::fs::remove_file(dir.join("data.json")).unwrap();
        std::fs::remove_file(dir.join("write.lock")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn edited_peak_needs_no_parent_transition() {
        let mut layout = Layout::default();
        let r = id(Vec3::ZERO);
        assert!(!layout.detailed_proxy(r));
        layout.sculpt([0., 0.], 4., 2., Brush::Raise).unwrap();
        assert!(layout.detailed_proxy(r));
        let (p, parent) = grid(r, &layout).morph_vertices().nth(25 * 51 + 25).unwrap();
        assert!((p.y() - parent).abs() > 1.59);
        assert!(!layout.detailed_proxy(id(at([100., 0.]))));
    }

    #[test]
    fn layout_protects_routes_and_rejects_corrupt_saves() {
        let mut l = Layout::default();
        assert!(l.place(Placed { x: 0, ..ROCK }).is_err());
        l.place(ROCK).unwrap();
        assert!(l.place(ROCK).is_err());
        let mut bad = l.clone();
        bad.items[0].turn = 9;
        assert!(bad.validate().is_err());
        let mut copy: Layout = serde_json::from_slice(&serde_json::to_vec(&l).unwrap()).unwrap();
        copy.validate().unwrap();
        assert!(copy.remove_nearest(ROCK.position()));
        assert!(copy.items().is_empty());
    }

    #[test]
    fn version_one_layout_preserves_placed_props_and_centimetre_offsets() {
        let data = serde_json::json!({
            "items": [{"prop":"Boulder", "x":46, "z":190, "scale":3, "turn":1}],
            "terrain": [[[23, 95], 125]]
        });
        assert_eq!(Layout::VERSION, 1);
        let layout: Layout = serde_json::from_value(data.clone()).unwrap();
        layout.validate().unwrap();
        let rock = Placed {
            x: 46,
            z: 190,
            turn: 1,
            ..ROCK
        };
        assert_eq!(layout.items(), &[rock]);
        let base = Layout::default().position(rock);
        assert_eq!(layout.position(rock), base + Vec3::Y * 1.25);
        assert_eq!(serde_json::to_value(&layout).unwrap(), data);
    }

    #[test]
    fn sculpting_rejects_protected_noncanonical_or_out_of_range_saved_points() {
        let blank: Layout = serde_json::from_str(r#"{"items":[]}"#).unwrap();
        assert_eq!(blank, Layout::default());
        for samples in [
            r#"[[[0,97],10]]"#,
            r#"[[[16,96],1201]]"#,
            r#"[[[16,96],1],[[16,96],2]]"#,
        ] {
            let encoded = format!(r#"{{"items":[],"terrain":{samples}}}"#);
            let bad: Layout = serde_json::from_str(&encoded).unwrap();
            assert!(bad.validate().is_err());
        }
        let mut patch = blank.clone();
        assert!(patch.sculpt(CAMP, 6., 1., Brush::Lower).is_err());
        assert_eq!(patch, blank);
    }

    #[test]
    fn border_stroke_updates_pending_and_live_patches_and_survives_eviction() {
        let mut valley = Valley::new();
        let p = at([50., 190.]);
        let settle = |world: &mut Valley, pos| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while !world.ready(pos) {
                world.update(pos, 0);
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
        };
        valley.prefetch(p);
        let mut next = Layout::default();
        next.sculpt([50., 190.], 8., 2., Brush::Raise).unwrap();
        valley.set_layout(next.clone()).unwrap();
        settle(&mut valley, p);
        let a = id(p - Vec3::X);
        let b = id(p);
        let check = |v: &Valley, dy: f32| {
            let left = v.surface(a).unwrap();
            let right = v.surface(b).unwrap();
            for row in 0..51 {
                assert_eq!(
                    left.grid.vertices()[row * 51 + 50],
                    right.grid.vertices()[row * 51]
                );
            }
            assert!((right.grid.vertices()[20 * 51].y() - p.y() - dy).abs() < 0.001);
            for x in [49.8, 50.2] {
                let point = Vec3::new(x, p.y() + 4., 190.2);
                let y = v
                    .physics
                    .ray(point, -Vec3::Y * 9., Bodies::Fixed)
                    .unwrap()
                    .point
                    .y();
                assert!((y - v.layout().height(x, 190.2)).abs() < 0.002);
            }
        };
        check(&valley, 2.);
        let before = valley.surface(a).unwrap().clone();
        next.sculpt([50., 190.], 8., 3., Brush::Lower).unwrap();
        // Enough room for just one side of the seam must change neither side.
        use crate::streaming::{COLLISION, Kind};
        use sashiko::streaming::StreamMemory;
        let usage = valley.streams().usage();
        let old = valley.physics.config().capacity.bodies;
        let constrained = Capacity {
            initial: old + 1,
            limit: old + 1,
            peak_limit: 2 * old,
        };
        assert!(matches!(
            valley.apply_layout(next.clone(), constrained),
            Err(LayoutError::Physics(ChangeError::Peak { .. }))
        ));
        assert_eq!(valley.streams().usage().reserved, usage.reserved);
        assert_eq!(valley.physics.config().capacity.bodies, old);
        assert!(Arc::ptr_eq(&before, valley.surface(a).unwrap()));
        check(&valley, 2.);
        let leave_one = usage.limit.cpu_bytes - usage.reserved.cpu_bytes - COLLISION.cpu_bytes;
        let pressure = valley
            .streams()
            .request(
                Kind::Patch,
                StreamMemory::new(leave_one, 0),
                0,
                StreamMemory::ZERO,
            )
            .unwrap()
            .unwrap();
        assert_eq!(valley.set_layout(next.clone()), Err(LayoutError::Busy));
        assert!(Arc::ptr_eq(&before, valley.surface(a).unwrap()));
        check(&valley, 2.);
        drop(pressure);
        assert_eq!(valley.streams().usage().reserved, usage.reserved);
        valley.set_layout(next).unwrap();
        assert!(!Arc::ptr_eq(&before, valley.surface(a).unwrap()));
        check(&valley, -1.);
        settle(&mut valley, at([-160., -160.]));
        assert!(valley.surface(a).is_none());
        settle(&mut valley, p);
        check(&valley, -1.);
        valley.set_layout(Layout::default()).unwrap();
        check(&valley, 0.);
    }

    #[test]
    fn editing_a_live_cell_replaces_collision_and_reinstalls_on_return() {
        let mut valley = Valley::new();
        let p = ROCK.position();
        let settle = |world: &mut Valley, pos| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !world.ready(pos) {
                world.update(pos, 0);
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
        };
        settle(&mut valley, p);
        let hit = |world: &Valley| {
            world
                .physics
                .ray(p + Vec3::Y * 4., -Vec3::Y * 6., Bodies::Fixed)
                .unwrap()
                .point
                .y()
        };
        let floor = hit(&valley);
        let mut l = Layout::default();
        l.place(ROCK).unwrap();
        valley.set_layout(l).unwrap();
        assert!(hit(&valley) > floor + 1.);
        settle(&mut valley, at([-160., -160.]));
        assert!(!valley.active(id(p)));
        settle(&mut valley, p);
        assert!(hit(&valley) > floor + 1.);
        valley.set_layout(Layout::default()).unwrap();
        assert!((hit(&valley) - floor).abs() < 0.01);
    }
}
