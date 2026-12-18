use super::*;
use crate::{Progress, Sound};
use sashiko::vfx::{VfxCapacity, VfxHandle, VfxLayer, VfxLibrary, VfxWorld};

pub(super) struct Effects {
    pub layer: VfxLayer,
    pub hud: VfxLayer,
    air: VfxHandle,
    roll: Option<(VfxHandle, u64)>,
}

fn xyz(p: Vec3) -> [f32; 3] {
    [p.x(), p.y(), p.z()]
}
fn motes(world: &mut VfxWorld, game: &Game) -> Result<VfxHandle> {
    let p = game.player + Vec3::Y * 2.;
    let h = world.play("air", 0, xyz(p), 879)?;
    world.set_wind(h, xyz(game.environment().wind.sample(p)));
    for _ in 0..195 {
        world.tick();
    }
    Ok(h)
}
impl Effects {
    pub fn new(folder: &Path, game: &Game) -> Result<Self> {
        let lib = Arc::new(VfxLibrary::from_json(&std::fs::read(
            folder.join("vfx.json"),
        )?)?);
        for name in [
            "air", "step", "roll", "resonate", "bloom", "collect", "seal",
        ] {
            if !lib.contains(name) {
                return Err(format!("missing VFX definition {name}").into());
            }
        }
        let hz = std::num::NonZeroU32::new(60).unwrap();
        let mut world = VfxWorld::new(lib.clone(), VfxCapacity::default(), hz);
        let air = motes(&mut world, game)?;
        Ok(Self {
            air,
            layer: VfxLayer::new(world)?,
            hud: VfxLayer::new(VfxWorld::new(
                lib,
                VfxCapacity {
                    instances: 4,
                    batches: 4,
                    particles: 128,
                },
                hz,
            ))?,
            roll: None,
        })
    }
}

impl View {
    pub fn reset_effects(&mut self, g: &Game) -> Result<()> {
        if let Some(fx) = &mut self.fx {
            fx.hud.world.clear();
            fx.layer.world.clear();
            fx.air = motes(&mut fx.layer.world, g)?;
            fx.roll = None;
        }
        Ok(())
    }
    pub fn title_effects(&mut self, game: &Game) {
        self.title_tick = self.title_tick.saturating_add(1);
        if let Some(fx) = &mut self.fx {
            fx.layer.world.tick();
            fx.layer.world.set_wind(
                fx.air,
                xyz(game
                    .weather
                    .at(self.title_tick)
                    .wind
                    .sample(game.player + Vec3::Y * 2.)),
            );
        }
    }

    // Only accepted game ticks advance the timeline. The audio device and
    // number of renders per update have no influence on these events.
    pub fn tick_effects(&mut self, g: &Game, before: Progress) -> Result<()> {
        let Some(fx) = &mut self.fx else {
            return Ok(());
        };
        let w = &mut fx.layer.world;
        let seed = g.clock as u32;
        // A full pool drops an optional cue without interrupting the game.
        let play =
            |w: &mut VfxWorld, name: &str, owner, pos| w.play_optional(name, owner, pos, seed);
        let p = g.player;
        let waist = xyz(p + Vec3::Y * 0.68);
        w.set_transform(fx.air, xyz(p + Vec3::Y * 2.));
        if let Some((handle, until)) = fx.roll {
            if g.clock >= until || g.dead != 0 {
                w.stop(handle);
                fx.roll = None;
            } else {
                w.set_transform(handle, waist);
            }
        }
        w.tick();
        // Stamp the batches just emitted, leaving the preceding tick's
        // launches untouched even if they still had age zero on screen.
        w.set_wind(fx.air, xyz(g.environment().wind.sample(p + Vec3::Y * 2.)));
        fx.hud.world.tick();
        match g.sound {
            Sound::Step
                if g.world
                    .layout()
                    .landscape
                    .as_ref()
                    .and_then(|scene| scene.map.sample([p.x(), p.z()]))
                    .is_none_or(|s| s.property("dust") > 0.25) =>
            {
                let yaw = g.traveller.heading();
                let foot = g.traveller.footprint.expect("settled step");
                if let Some(handle) = play(w, "step", 1, xyz(foot))? {
                    w.set_angle(handle, -yaw);
                }
            }
            Sound::Dodge => {
                if let Some((handle, _)) = fx.roll.take() {
                    w.stop(handle);
                }
                fx.roll = play(w, "roll", 1, waist)?.map(|h| (h, g.clock + 34));
            }
            _ => (),
        }
        if g.pulse == 60 {
            play(w, "resonate", 1, xyz(p + Vec3::Y * 0.43))?;
            for (i, site) in BLOOMS.iter().enumerate() {
                if g.near(*site, 14.) && !g.progress.blooms.contains(i) {
                    play(w, "bloom", 2, xyz(at(*site) + Vec3::Y * 1.65))?;
                }
            }
        }
        if g.progress.blooms != before.blooms {
            play(&mut fx.hud.world, "collect", 3, [156., 80., 0.])?;
            play(w, "bloom", 2, waist)?;
        }
        if g.progress.seals > before.seals {
            play(w, "seal", 2, xyz(g.sentinel.pos + Vec3::Y))?;
        }
        Ok(())
    }
}
