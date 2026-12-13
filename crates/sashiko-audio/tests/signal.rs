use sashiko_audio::*;
#[test]
fn pitch_independent_of_duration(){
 for (speed,key,hz) in [(0.5,0.,440.),(2.,0.,440.),(1.,12.,880.),(1.,-12.,220.)]{
 let (mut c,mut r)=AudioController::new(Default::default()).unwrap();
 let wave:Vec<_>=(0..RATE).map(|i|0.5*(i as f32*std::f32::consts::TAU*440./RATE as f32).sin()).collect();
 let clip=c.register(AudioClip::mono(&wave,RATE).unwrap()).unwrap();
 c.play(clip,Play{speed,semitones:key,..Play::default()}).unwrap();
 let mut out=vec![[0.;2];(RATE as f32/speed)as usize];r.render(&mut out);
 assert_eq!(c.poll().unwrap().reason,End::Finished);
 // Exclude grain startup/drain transients from the steady frequency estimate.
 let mid=&out[out.len()/10..out.len()*9/10];
 let freq=mid.windows(2).filter(|s|s[0][0]<0.&&s[1][0]>=0.).count()as f32*speed/0.8;
 assert!((freq-hz).abs()<=5.,"{speed} {key}: {freq}");
 }
}
#[test]
fn loop_wrap_and_crossfade(){
 let (mut c,mut r)=AudioController::new(Default::default()).unwrap();
 let clip=c.register(AudioClip::mono(&[0.1,0.2,0.3,0.4],RATE).unwrap().with_loop(1,3).unwrap()).unwrap();
 let p=Play{looping:true,..Play::default()};
 let v=c.play(clip,p).unwrap();let mut out=[[0.;2];5];
 r.render(&mut out);assert_eq!(out.map(|f|f[0]),[0.1,0.2,0.3,0.2,0.3]);
 c.crossfade(v,clip,p,4).unwrap();r.render(&mut out);assert_eq!(c.poll().unwrap().id,v);
}
#[test]
#[ignore="requires the cooked test tone produced by tools/audio"]
fn cooked(){
 use std::fs;
 let dir=std::path::PathBuf::from(std::env::var_os("AUDIO_TEST").unwrap());
 let asset:Asset=serde_json::from_slice(&fs::read(dir.join("tone.json")).unwrap()).unwrap();
 for mode in [Loading::Resident,Loading::Compressed,Loading::Stream]{
 let (mut c,mut r)=AudioController::new(Default::default()).unwrap();
 let mut meta=asset.clone();meta.mode=mode;
 let clip=c.register(meta.load(fs::File::open(dir.join(&asset.file)).unwrap()).unwrap()).unwrap();
 let v=c.play(clip,Play::default()).unwrap();
 let mut out=[[0.;2];512];r.render(&mut out);
 assert!(out.iter().any(|s|s[0].abs()>0.03));
 c.seek(v,asset.frames-512).unwrap();
 for _ in 0..100{r.render(&mut out);if c.poll().is_some(){break}std::thread::sleep(std::time::Duration::from_millis(2));}
 assert_eq!(c.position(v),Err(AudioError::StaleVoice));
 }
 let mut bad=asset.clone();bad.packets[0].digest[0]^=1;
 assert!(bad.decode(fs::File::open(dir.join(&asset.file)).unwrap()).is_err());
}
