//! Game-controlled stereo audio. All times outside clip metadata use 48 kHz frames.
//! Drive one renderer from either a device callback or an offline host.
mod control;
mod render;
mod clip;
mod library;
pub use library::*;
#[cfg(all(feature="output",not(target_arch="wasm32")))]
mod output;
#[cfg(all(feature="output",not(target_arch="wasm32")))]
pub use output::AudioOutput;
mod mix;
pub use mix::*;
mod scene;
pub use scene::*;
mod stretch;
mod asset;
pub use asset::*;
pub use control::*;
pub use render::AudioRenderer;
pub use clip::*;
use serde::{Serialize,Deserialize};
use std::sync::{Arc,atomic::{AtomicU64,Ordering::Relaxed}};
use rtrb::{Consumer,Producer,RingBuffer};

pub const RATE:u32=48_000;
pub type Frame=[f32;2];
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum AudioError { Invalid, QueueFull, VoiceLimit, ClipLimit, MemoryLimit, StaleVoice, StaleClip, Throttled, Disconnected }
impl std::fmt::Display for AudioError {
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result { write!(f,"audio: {self:?}") }
}
impl std::error::Error for AudioError {}
type Result<T>=std::result::Result<T,AudioError>;

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]
pub struct VoiceId {slot:usize,generation:u64,engine:u64}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]
pub struct ClipId {slot:usize,generation:u64,engine:u64}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct BusId(pub usize);
impl BusId {
    pub const MASTER:Self=Self(0);
    pub const MUSIC:Self=Self(1);
    pub const EFFECTS:Self=Self(2);
    pub const GAMEPLAY:Self=Self(3);
    pub const WARNING:Self=Self(4);
    pub const VOICE:Self=Self(5);
    pub const UI:Self=Self(6);
    pub const AMBIENCE:Self=Self(7);
}
#[derive(Clone,Copy,Debug)]
pub struct AudioConfig {
    pub voices:usize,pub logical:usize,pub clips:usize,pub commands:usize,pub memory_bytes:usize,
    pub warning_reserve:usize,pub hrtf_limit:usize,
}
impl Default for AudioConfig {
fn default()->Self {Self{voices:64,logical:512,clips:1024,commands:2048,memory_bytes:128<<20,warning_reserve:2,hrtf_limit:16}}
}

#[derive(Clone,Copy,Debug)]
pub struct Play {
    pub emitter:AudioEmitter,pub subtitle:u32,pub kind:u32,pub owner:u64,pub bus:BusId,pub priority:u8,pub gain:f32,pub pan:f32,pub speed:f32,pub semitones:f32,
    /// Absolute output frame. Past timestamps start at the next render boundary.
    pub at:u64, pub fade_in:u32, pub looping:bool,
    /// Per-clip simultaneous instances (0 means unlimited), and minimum output frame interval.
    pub limit:usize,pub interval:u64,
}
impl Default for Play {
fn default()->Self {Self{emitter:AudioEmitter::default(),subtitle:0,kind:0,owner:0,bus:BusId::EFFECTS,priority:128,gain:1.,pan:0.,speed:1.,semitones:0.,at:0,fade_in:0,looping:false,limit:0,interval:0}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]
pub enum End { Finished, Stopped }
#[derive(Clone,Copy,Debug,Serialize)]
pub struct AudioEvent {pub id:VoiceId,pub owner:u64,pub reason:End,pub frame:u64}
#[derive(Clone,Copy,Debug,Serialize)]
pub struct AudioStats {pub clock:u64,pub active:usize,pub physical:usize,pub rejected:u64,pub bytes:usize,pub underruns:u64}
#[derive(Default)]
struct Status {
 #[cfg(feature="metrics")]callback_ns:AtomicU64,
 #[cfg(feature="metrics")]max_callback_ns:AtomicU64,
 #[cfg(feature="metrics")]late:AtomicU64,
 latency:AtomicU64, peaks:Vec<AtomicU64>, clock:AtomicU64,active:AtomicU64,physical:AtomicU64, underruns:AtomicU64,position:Vec<AtomicU64> }
#[derive(Clone,Copy)]
struct Ramp {now:f32,end:f32,remaining:u32}
impl Ramp {
fn new(x:f32)->Self{Self{now:x,end:x,remaining:0}}
fn to(&mut self,x:f32,n:u32){self.end=x;self.remaining=n;if n==0{self.now=x;}}
fn tick(&mut self)->f32{let v=self.now;if self.remaining!=0{self.now+=(self.end-self.now)/self.remaining as f32;self.remaining-=1;}v}
}

enum Command {
Play(VoiceId,Arc<AudioClip>,Play), Voice(VoiceId,Edit), Owner(u64,u32), Snapshot([f32;mix::MAX],u32),Listener(AudioListener), Pause(bool), Bus(BusId,f32,u32),
}
#[derive(Clone,Copy)]
enum Edit {Pause(bool),Stop(u32),Seek(u64),Gain(f32,u32),Pan(f32),Rate(f32,f32),Move(AudioEmitter)}
type Return=(AudioEvent,Arc<AudioClip>);
