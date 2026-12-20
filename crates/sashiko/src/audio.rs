//! Audio runtime and integration with game systems.
pub use sashiko_audio::*;
/// Call after synchronizing the physics world. Static geometry occludes a point source.
#[cfg(feature = "physics")]
pub fn occlusion(
    world: &crate::physics::PhysicsWorld,
    listener: &AudioListener,
    source: &mut AudioEmitter,
) {
    let origin = listener.pose.translation;
    let delta = source.pose.translation - origin;
    source.obstruction = if delta.length() > 0.
        && world
            .ray(origin, delta, crate::physics::Bodies::Fixed)
            .is_some()
    {
        1.
    } else {
        0.
    };
}
/// Map committed animation markers and the game's surface ID to sound events.
#[cfg(feature = "animation")]
pub fn movement(
    motion: &crate::animation::character::Movement<'_>,
    surface: u32,
    mut on_marker: impl FnMut(u32, u32),
) {
    for marker in motion.events() {
        on_marker(marker, surface)
    }
}
/// Resolve contact material on the game thread, before emitting a cue.
#[cfg(feature = "physics")]
pub fn contact(
    c: &mut AudioController,
    hit: &crate::physics::Hit,
    mut play: Play,
    resolve: impl FnOnce(crate::physics::ColliderId) -> ClipId,
) -> Result<VoiceId, AudioError> {
    play.emitter.pose.translation = hit.point;
    play.emitter.space = Space::World;
    c.play(resolve(hit.collider), play)
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct AudioSettings(pub MixSnapshot);
impl Default for AudioSettings {
    fn default() -> Self {
        Self(MixSnapshot(vec![Level::default(); 8]))
    }
}
impl crate::save::SaveData for AudioSettings {
    const VERSION: u32 = 1;
    fn validate(&self) -> std::io::Result<()> {
        if !(8..=32).contains(&self.0.0.len())
            || self.0.0.iter().any(|v| !(-96.0..=24.).contains(&v.db))
        {
            return Err(std::io::Error::other("invalid audio mix"));
        }
        Ok(())
    }
}

#[cfg(all(feature = "asset", not(target_arch = "wasm32")))]
pub fn load_package(
    package: &crate::asset::AssetPackage,
    manifest: &std::path::Path,
) -> std::io::Result<AudioClip> {
    let asset: Asset = serde_json::from_reader(package.open_file(manifest)?)?;
    asset.load_with(|file| package.open_file(manifest.with_file_name(file)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::SaveData;

    #[test]
    fn player_levels_reject_invalid_gains_and_missing_buses() {
        let mut s = AudioSettings::default();
        s.validate().unwrap();
        s.0.0[0].db = f32::NAN;
        assert!(s.validate().is_err());
        s.0.0.clear();
        assert!(s.validate().is_err());
    }

    #[cfg(feature = "physics")]
    #[test]
    fn fixed_obstacle_uses_the_listener_to_source_segment() {
        use crate::{
            math::{Pose3, Vec3},
            physics::{BodyKind, PhysicsWorld},
        };
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        world
            .add_box(
                Pose3::from_translation(Vec3::X * 3.),
                Vec3::new(0.5, 1., 1.),
                BodyKind::Fixed,
            )
            .unwrap();
        world.synchronize();
        let listener = AudioListener::default();
        let mut emitter = AudioEmitter::default();
        for (x, expected) in [(2., 0.), (5., 1.), (0., 0.)] {
            emitter.pose.translation = Vec3::X * x;
            occlusion(&world, &listener, &mut emitter);
            assert_eq!(emitter.obstruction, expected);
        }
    }
}

#[cfg(all(windows, feature = "audio-output"))]
pub mod ambience;
