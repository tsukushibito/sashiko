use super::*;
struct Voice{
 id:VoiceId,clip:Arc<AudioClip>,p:Play,cursor:f64,paused:bool,stopping:bool,gain:Ramp,
 stretch:stretch::Stretch,last:Frame,virtualized:bool,
}
impl Voice{
 fn stop(&mut self,n:u32){self.stopping=true;self.gain.to(0.,n)}
 fn edit(&mut self,e:Edit){match e {
 Edit::Rate(s,p)=>{self.p.speed=s;self.p.semitones=p;self.stretch=Default::default()}, Edit::Seek(n)=>{self.cursor=n as f64;self.stretch=Default::default()}, Edit::Stop(n)=>self.stop(n), Edit::Pause(b)=>self.paused=b,
 Edit::Gain(g,n)=>if !self.stopping {self.gain.to(g,n)}, Edit::Pan(p)=>self.p.pan=p,
 }}
}
pub struct AudioRenderer{
 config:AudioConfig,commands:Consumer<Command>,done:Producer<Return>,status:Arc<Status>,
 voices:Vec<Voice>,order:Vec<usize>,clock:u64,paused:bool,bus:[Ramp;8],tail:Frame,
}
impl AudioRenderer{
 pub(crate) fn new(config:AudioConfig,commands:Consumer<Command>,done:Producer<Return>,status:Arc<Status>)->Self{
 Self{config,commands,done,status,voices:Vec::with_capacity(config.logical),order:Vec::with_capacity(config.logical),clock:0,paused:false,bus:[Ramp::new(1.);8],tail:[0.;2]}
 }
 fn drain(&mut self){
 for _ in 0..self.commands.slots(){
 let Ok(c)=self.commands.pop() else {break};
 match c {
 Command::Play(id,clip,p)=>{
 let mut gain=Ramp::new(0.);gain.to(p.gain,p.fade_in);
 self.voices.push(Voice{id,clip,p,gain,cursor:0.,paused:false,stopping:false,stretch:Default::default(),last:[0.;2],virtualized:true});
 }
 Command::Voice(id,e)=>if let Some(v)=self.voices.iter_mut().find(|v|v.id==id){v.edit(e)},
 Command::Owner(o,n)=>for v in &mut self.voices{if v.p.owner==o{v.stop(n)}},
 Command::Bus(b,g,n)=>self.bus[b.0].to(g,n),
 Command::Pause(b)=>self.paused=b,
 }
 }
 }
 fn block(&mut self,out:&mut[Frame]){
 let start=self.clock;
 self.order.clear();
 for (i,v) in self.voices.iter().enumerate(){
 if v.p.at<=start&&(!v.paused&&(!self.paused||v.p.bus==BusId::UI)||v.stopping){self.order.push(i)}
 }
 let voices=&self.voices;
 // Stable tie breaking without a sorting scratch allocation. Reserve warning channels first.
 self.order.sort_unstable_by_key(|&i|{
 let v=&voices[i];(v.p.bus!=BusId::WARNING,std::cmp::Reverse(v.p.priority),v.id.generation)
 });
 let reserved=self.order.iter().take(self.config.warning_reserve.min(self.config.voices)).take_while(|&&i|voices[i].p.bus==BusId::WARNING).count();
 self.order[reserved..].sort_unstable_by_key(|&i|{
 let v=&voices[i];(v.gain.end==0.||self.bus[v.p.bus.0].end==0.,std::cmp::Reverse(v.p.priority),v.id.generation)
 });
 let mut physical=0;
 for (rank,&i) in self.order.iter().enumerate(){
 let v=&mut self.voices[i];
 let muted=self.bus[v.p.bus.0].now==0.&&self.bus[v.p.bus.0].end==0.;
 let virtualized=rank>=self.config.voices||muted;
 if virtualized&&!v.virtualized{for (dst,x) in self.tail.iter_mut().zip(v.last){*dst+=x}}
 v.virtualized=virtualized;
 physical+=usize::from(!virtualized);
 }
 self.status.physical.store(physical as u64,Relaxed);
 for dst in out{
 let gains=std::array::from_fn::<_,8,_>(|i|self.bus[i].tick());
 let mut sum=self.tail;
 self.tail=self.tail.map(|x|if x.abs()<1e-6{0.}else{x*0.94});
 for &i in &self.order{
 let v=&mut self.voices[i];
 if v.stopping&&v.gain.remaining==0||v.cursor>=v.clip.frames() as f64{continue}
 let gain=v.gain.tick();
 let step=f64::from(v.clip.rate)/f64::from(RATE);
 let speed=step*f64::from(v.p.speed);
 if !v.virtualized{
 let pitch=step*2f64.powf(f64::from(v.p.semitones)/12.);
 let Some(a)=v.stretch.next(&v.clip,v.cursor,speed,pitch,v.p.looping) else {self.status.underruns.fetch_add(1,Relaxed);v.stretch=Default::default();continue};
 let g=if v.p.bus==BusId::MASTER{gain}else{gain*gains[v.p.bus.0]};
 v.last=[a[0]*g*(1.-v.p.pan).min(1.).sqrt(),a[1]*g*(1.+v.p.pan).min(1.).sqrt()];
 for ch in 0..2{sum[ch]+=v.last[ch]}
 }
 v.cursor+=speed;
 if v.p.looping{let [a,b]=v.clip.bounds(true);if v.cursor>=b as f64{v.cursor=a as f64+(v.cursor-a as f64)%(b-a)as f64;v.stretch=Default::default()}}
 }
 *dst=sum.map(|x|(x*gains[0]).clamp(-1.,1.));
 self.clock+=1;
 }
 let mut i=0;
 while i<self.voices.len(){
 let v=&self.voices[i];self.status.position[v.id.slot].store(v.cursor as u64,Relaxed);
 if v.stopping&&v.gain.remaining==0||v.cursor>=v.clip.frames() as f64{
 let v=self.voices.swap_remove(i);
 let e=AudioEvent{id:v.id,owner:v.p.owner,reason:if v.stopping{End::Stopped}else{End::Finished},frame:self.clock};
 // The control side cannot reuse any slot before consuming its single completion.
 if self.done.push((e,v.clip)).is_err(){unreachable!("completion capacity invariant")}
 }else{i+=1}
 }
 self.status.active.store(self.voices.len() as u64,Relaxed);
 self.status.clock.store(self.clock,Relaxed);
 }
 pub fn render(&mut self,mut out:&mut[Frame]){
 self.drain();
 while !out.is_empty(){
 let mut n=out.len().min(128);
 for v in &self.voices{
 if v.p.at>self.clock{n=n.min((v.p.at-self.clock).min(128) as usize)}
 }
 let (block,rest)=out.split_at_mut(n);self.block(block);out=rest;
 }
 }
}
