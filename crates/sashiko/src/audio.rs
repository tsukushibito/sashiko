//! Audio runtime and integration with game systems.
pub use sashiko_audio::*;
/// Call after synchronizing the physics world. Static geometry occludes a point source.
#[cfg(feature="physics")]
pub fn occlusion(world:&crate::physics::PhysicsWorld,listener:&AudioListener,source:&mut AudioEmitter){
 let origin=listener.pose.translation;
 let delta=source.pose.translation-origin;
 source.obstruction=if delta.length()>0.&&world.ray(origin,delta,crate::physics::Bodies::Fixed).is_some(){1.}else{0.};
}
/// Map committed animation markers and the game's surface ID to sound events.
#[cfg(feature="animation")]
pub fn movement(motion:&crate::animation::character::Movement<'_>,surface:u32,mut on_marker:impl FnMut(u32,u32)){
 for marker in motion.events(){on_marker(marker,surface)}
}
/// Resolve contact material on the game thread, before emitting a cue.
#[cfg(feature="physics")]
pub fn contact(c:&mut AudioController,hit:&crate::physics::Hit,mut play:Play,resolve:impl FnOnce(crate::physics::ColliderId)->ClipId)->Result<VoiceId,AudioError>{
 play.emitter.pose.translation=hit.point;play.emitter.space=Space::World;
 c.play(resolve(hit.collider),play)
}

#[derive(serde::Serialize,serde::Deserialize)]
pub struct AudioSettings(pub MixSnapshot);
impl Default for AudioSettings{
 fn default()->Self{Self(MixSnapshot(vec![Level::default();8]))}
}
impl crate::save::SaveData for AudioSettings{
 const VERSION:u32=1;
 fn validate(&self)->std::io::Result<()>{
 if !(8..=32).contains(&self.0.0.len())||self.0.0.iter().any(|v|!(-96.0..=24.).contains(&v.db)){return Err(std::io::Error::other("invalid audio mix"))}
 Ok(())
 }
}

#[cfg(all(feature="asset",not(target_arch="wasm32")))]
pub fn load_package(package:&crate::asset::AssetPackage,manifest:&std::path::Path)->std::io::Result<AudioClip>{
 let asset:Asset=serde_json::from_reader(package.open_file(manifest)?)?;
 asset.validate()?;
 let file=package.open_file(manifest.with_file_name(&asset.file))?;
 asset.load(file)
}
