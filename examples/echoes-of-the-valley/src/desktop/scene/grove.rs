//! Each terrain address owns one block of clustered ground cover.
//! Four near plants share one HLOD pivot and one distant silhouette.
use super::*;
use sashiko::regions::RegionId;
use sashiko::world::{BLOCK_SIZE, Cluster, Material, Plant, Visibility, WorldPage, WorldView};

pub(super) struct Grove {
    page: WorldPage,
    visibility: Visibility,
    slots: [Option<(RegionId, std::sync::Weak<Surface>)>; 9],
    #[cfg(feature = "capture")]
    uploaded: usize,
}
impl Grove {
    pub(super) fn open(mode: Option<&str>) -> Result<Option<Self>> {
        let visibility = match mode {
            Some("cpu") => Visibility::Cpu,
            Some("hiz") => Visibility::HiZ,
            None | Some("gpu") => Visibility::Frustum,
            Some("off") => return Ok(None),
            _ => return Err("expected --world off|cpu|gpu|hiz".into()),
        };
        Ok(Some(Self {
            page: WorldPage::default(),
            visibility,
            slots: Default::default(),
            #[cfg(feature = "capture")]
            uploaded: 0,
        }))
    }
    pub(super) fn sync(&mut self, game: &Game, focus: Vec3) -> Result<()> {
        let here = id(focus);
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if slot.as_ref().is_some_and(|(r, s)| {
                !r.neighbors_or_same(here)
                    || !game
                        .world
                        .surface(*r)
                        .is_some_and(|p| std::ptr::eq(Arc::as_ptr(p), s.as_ptr()))
            }) {
                *slot = None;
                for j in 0..BLOCK_SIZE {
                    self.page.set(i * BLOCK_SIZE + j, None)?;
                }
            }
        }
        for r in game
            .world
            .priority(focus)
            .ordered(here)
            .filter(|&r| in_bounds(r))
        {
            let Some(surface) = game.world.surface(r) else {
                continue;
            };
            if self.slots.iter().flatten().any(|(key, _)| *key == r) {
                continue;
            }
            let i = self
                .slots
                .iter()
                .position(Option::is_none)
                .ok_or("no free vegetation block")?;
            plant(&mut self.page, i, r, &surface.layout)?;
            self.slots[i] = Some((r, Arc::downgrade(surface)));
            // Limit new work even when several collision cells arrive at once.
            break;
        }
        Ok(())
    }
    pub(super) fn draw(&mut self, frame: &mut Frame<'_>, game: &Game, high: bool) -> Result<()> {
        let _bytes = frame.set_world(
            &self.page,
            WorldView {
                visibility: self.visibility,
                wind_phase: game.clock as f32 * 0.037,
                density: if high { 1. } else { 0.72 },
                detail_pixels: if high { 9. } else { 13. },
            },
        )?;
        #[cfg(feature = "capture")]
        {
            self.uploaded += _bytes;
        }
        Ok(())
    }
}
#[cfg(feature = "capture")]
impl Drop for Grove {
    fn drop(&mut self) {
        eprintln!(
            "vegetation {:?} staged {} instance bytes",
            self.visibility, self.uploaded
        );
    }
}
fn plant(page: &mut WorldPage, block: usize, r: RegionId, layout: &Layout) -> Result<()> {
    let mut seed = (r.x as u32).wrapping_mul(131) ^ (r.z as u32).wrapping_mul(619) ^ 0x567123;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16777216.
    };
    for i in 0..BLOCK_SIZE / 5 {
        let x = (r.x * 100 - 249) as f32 + random() * 98.;
        let z = (r.z * 100 - 249) as f32 + random() * 98.;
        let center = [x, layout.height(x, z), z];
        let tree = i % 7 == 0 && x.abs() > 110. && z < 130.;
        let height = if tree {
            3. + random() * 2.
        } else {
            0.32 + random() * 0.46
        };
        for j in 0..5 {
            let proxy = j == 4;
            let a = j as f32 * std::f32::consts::FRAC_PI_2;
            let radius = if proxy { 0. } else { height * 0.62 };
            let (u, v) = (x + radius * a.cos(), z + radius * a.sin());
            let distance = if tree { 84. } else { 38. };
            page.set(
                block * BLOCK_SIZE + i * 5 + j,
                Some(Plant {
                    root: [u, layout.height(u, v) - 0.08, v],
                    height: height * if proxy { 1.12 } else { 0.8 + random() * 0.4 },
                    half_width: height * if proxy { 1. } else { 0.37 },
                    wind: height * 0.09,
                    range: if tree { 148. } else { 91. },
                    material: if tree {
                        Material::Evergreen
                    } else {
                        Material::Grass
                    },
                    albedo: if tree {
                        [0.045, 0.115, 0.06]
                    } else {
                        [0.22, 0.31, 0.071]
                    },
                    cluster: Some(Cluster {
                        center,
                        distance: if proxy { -distance } else { distance },
                    }),
                }),
            )?;
        }
    }
    Ok(())
}
