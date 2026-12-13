use super::*;
pub struct AudioClip {
 pub(crate) samples:Vec<Frame>, pub(crate) rate:u32,pub(crate) region:Option<[u64;2]>,pub(crate) length:u64,pub(crate) extra:usize,pub(crate) cache:Option<Arc<crate::asset::Cache>>,
}
impl AudioClip {
 pub fn pcm(samples:Vec<Frame>,rate:u32)->Result<Self>{
 if !(1..=384000).contains(&rate)||samples.is_empty()||samples.iter().flatten().any(|x|!(-1.0..=1.0).contains(x)){return Err(AudioError::Invalid)}
 Ok(Self{length:samples.len()as u64,samples,rate,region:None,cache:None,extra:0})
 }
 pub fn mono(samples:&[f32],rate:u32)->Result<Self>{Self::pcm(samples.iter().map(|&x|[x,x]).collect(),rate)}
 pub fn frames(&self)->u64 {self.length}
 pub fn sample_rate(&self)->u32{self.rate}
 pub fn bytes(&self)->usize{self.extra+self.samples.capacity()*std::mem::size_of::<Frame>()}
 pub(crate) fn sample(&self,i:u64)->Option<Frame>{match &self.cache{Some(c)=>c.read(i as usize),None=>self.samples.get(i as usize).copied()}}
 pub fn from_wav(input:impl std::io::Read)->std::io::Result<Self>{
 let err=|e|std::io::Error::new(std::io::ErrorKind::InvalidData,e);
 let mut w=hound::WavReader::new(input).map_err(err)?;
 let spec=w.spec();
 if !(1..=2).contains(&spec.channels)||!(1..=32).contains(&spec.bits_per_sample){return Err(std::io::Error::other("expected mono/stereo PCM WAV"))}
 let mut frames=Vec::new();
 let mut left=0.;
 for (i,v) in w.samples::<i32>().enumerate(){
 let x=v.map_err(err)? as f32/2f32.powi(i32::from(spec.bits_per_sample)-1);
 if spec.channels==1{frames.push([x,x])}else if i%2==0{left=x}else{frames.push([left,x])}
 }
 Self::pcm(frames,spec.sample_rate).map_err(std::io::Error::other)
 }
}
