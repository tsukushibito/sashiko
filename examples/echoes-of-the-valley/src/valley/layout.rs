//! User-authored additions. Coordinates snap to a one metre grid.
//! Physics handles are local to one installation, never persisted.
use super::*;
use sashiko::save::SaveData;
use serde::{Deserialize, Serialize};
use std::io;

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
    items: Vec<Placed>,
}
impl Layout {
    pub fn items(&self) -> &[Placed] {
        &self.items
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
        if !matches!(item.prop, Prop::Bush) && on_road(p, f32::from(item.scale)) {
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
            let p = item.position();
            if id(p) == cell
                && let Some((center, half)) = prop_bounds(item.prop, p, item.size(), item.yaw())
            {
                bodies.push(
                    physics
                        .add_box(Pose3::from_translation(center), half, BodyKind::Fixed)
                        .0,
                );
            }
        }
    }
}

impl SaveData for Layout {
    const VERSION: u32 = 1;
    fn validate(&self) -> io::Result<()> {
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
        valley.set_layout(l);
        assert!(hit(&valley) > floor + 1.);
        settle(&mut valley, at([-160., -160.]));
        assert!(!valley.active(id(p)));
        settle(&mut valley, p);
        assert!(hit(&valley) > floor + 1.);
        valley.set_layout(Layout::default());
        assert!((hit(&valley) - floor).abs() < 0.01);
    }
}
