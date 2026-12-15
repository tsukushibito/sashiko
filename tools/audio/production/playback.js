// A local file can load a sibling script even when fetch(fileURL) is blocked.
// The callback is one-shot. No encoded data is kept in the document.
async function loadClip(context, file) {
  const id = project.audio[file];
  const script = document.createElement("script");
  script.src = "preview/" + id + ".js";
  try {
    const encoded = await new Promise((resolve, reject) => {
      script.deliver = resolve;
      script.onerror = () => reject(new Error(file + " の読み込みに失敗しました"));
      document.head.appendChild(script);
    });
    const bytes = atob(encoded);
    const data = new Uint8Array(bytes.length);
    for (let i=0; i<bytes.length; ++i) data[i] = bytes.charCodeAt(i);
    return await context.decodeAudioData(data.buffer);
  } finally {
    script.remove();
  }
}

class Player {
  constructor() {
    this.sources = [];
    this.buffers = new Map();
    this.generation = 0;
    this.playing = false;
    this.offset = 0;
  }
  async unlock() {
    if (!this.ctx) {
      this.ctx = new AudioContext({sampleRate:48000});
      this.main = this.ctx.createGain();
      this.analyser = this.ctx.createAnalyser();
      this.analyser.fftSize = 4096;
      this.analyser.minDecibels = -100;
      this.analyser.maxDecibels = -20;
      this.bands = new Uint8Array(this.analyser.frequencyBinCount);
      this.volume();
      this.main.connect(this.analyser).connect(this.ctx.destination);
    }
    await this.ctx.resume();
  }
  volume() {
    if (this.ctx) this.main.gain.setTargetAtTime($("volume").value/100, this.ctx.currentTime, .008);
  }
  open(song) {
    this.stop();
    this.generation++;
    this.buffers.clear();
    this.preparing = null;
    this.master = null;
    this.song = song;
    this.offset = 0;
    this.length = song.stats.frames / 48000;
    this.bar = song.tracks ? song.beats * 60 / song.bpm : 1;
    this.tracks = (song.tracks || []).map((t,i) => ({
      ...t, color:palette[i%palette.length], gain:1, solo:false, mute:false
    }));
    this.repeat = false;
    this.lo = 0;
    this.hi = this.length;
    this.mixing = false;
    this.aGain = 1;
    this.bGain = 1;
    this.reference = null;
    this.compare(false);
  }
  position() {
    if (!this.playing) return this.offset;
    const t = this.offset + Math.max(0, this.ctx.currentTime - this.startTime);
    return this.repeat && t >= this.hi ? this.lo+(t-this.lo)%(this.hi-this.lo) : Math.min(t,this.length);
  }
  stop() {
    if (!this.playing) return;
    this.offset = this.position();
    const t = this.ctx.currentTime;
    this.bus.gain.setTargetAtTime(0, t, .004);
    for (const {source} of this.sources) {
      source.stop(t + .025);
    }
    this.sources = [];
    this.playing = false;
  }
  seek(time) {
    const resume = this.playing;
    this.stop();
    this.offset = Math.min(this.length, Math.max(0,time));
    if (resume) this.start();
    draw();
  }
  setLoop(enabled) {
    const resume = this.playing;
    this.stop();
    this.repeat = enabled;
    if (enabled && (this.offset < this.lo || this.offset >= this.hi)) this.offset = this.lo;
    if (resume) this.start();
    pressed($("loop"),enabled);
    draw();
  }
  async load(file) {
    // Cache the promise as well as its result. Rapid seeking and A/B switches
    // must never start a second decoder for the same instrument.
    if (!this.buffers.has(file)) {
      const work = loadClip(this.ctx,file);
      this.buffers.set(file,work);
      work.catch(() => {
        if (this.buffers.get(file) === work) this.buffers.delete(file);
      });
    }
    return this.buffers.get(file);
  }
  async prepare(parts) {
    const generation = this.generation;
    const files = parts ? this.tracks : [this.song];
    for (let i=0; i<files.length; i++) {
      $("feedback").textContent = parts ? "パートを読み込み中　"+(i+1)+" / "+files.length : "音源を読み込み中…";
      const item = files[i];
      const buffer = await this.load(item.file);
      if (generation !== this.generation) return false;
      if (buffer.length !== this.song.stats.frames) throw Error(item.file+" の長さが一致しません");
      if (parts) item.buffer = buffer;
      else this.master = buffer;
    }
    $("feedback").textContent = "";
    return true;
  }
  start() {
    if (this.playing) return;
    if (this.offset >= this.length || (this.repeat && (this.offset < this.lo || this.offset >= this.hi))) {
      this.offset = this.repeat ? this.lo : 0;
    }
    this.bus = this.ctx.createGain();
    this.bus.connect(this.main);
    this.startTime = this.ctx.currentTime+.035;
    this.bus.gain.setValueAtTime(0,this.startTime);
    this.bus.gain.linearRampToValueAtTime(1,this.startTime+.004);
    const attach = (buffer,track,b=false) => {
      const source = this.ctx.createBufferSource();
      const gain = this.ctx.createGain();
      source.buffer = buffer;
      source.loop = this.repeat;
      source.loopStart = this.lo;
      source.loopEnd = this.hi;
      source.connect(gain).connect(this.bus);
      this.sources.push({source,gain,track,b});
      if (this.repeat) source.start(this.startTime,this.offset);
      else source.start(this.startTime,this.offset,this.length-this.offset);
    };
    if (this.mixing) {
      for (const track of this.tracks) attach(track.buffer,track);
    } else attach(this.master);
    if (this.reference) attach(this.reference,null,true);
    this.playing = true;
    this.levels(true);
  }
  async toggle() {
    if (this.playing) return this.stop();
    const generation = this.generation;
    await this.unlock();
    if (generation !== this.generation) return;
    if (!this.mixing && !await this.prepare(false)) return;
    if (this.mixing && !await this.prepare(true)) return;
    this.start();
  }
  audible(t) {
    return !t.mute && (t.solo || !this.tracks.some(i=>i.solo));
  }
  levels(initial=false) {
    for (const {gain,track,b} of this.sources) {
      const level = b ? this.bGain : this.aGain * (!track ? 1 : this.audible(track) ? track.gain : 0);
      const value = b === this.useB ? level : 0;
      if (initial) gain.gain.value = value;
      else gain.gain.setTargetAtTime(value,this.ctx.currentTime,.008);
    }
  }
  async mix() {
    this.compare(false);
    if (!this.mixing && this.playing) {
      const generation = this.generation;
      if (!this.preparing) this.preparing = this.prepare(true).finally(()=>{
        if (this.generation === generation) this.preparing = null;
      });
      if (!(await this.preparing) || generation !== this.generation || this.mixing) return;
      const resume = this.playing;
      this.stop();
      this.mixing = true;
      if (resume) this.start();
    } else {
      this.mixing = true;
      this.levels();
    }
  }
  compare(useB) {
    this.useB = useB;
    pressed($("a"),!useB);
    pressed($("b"),useB);
    $("b").disabled = !this.reference;
    this.levels();
  }
  async importReference(file) {
    const generation = this.generation;
    await this.unlock();
    const buffer = await this.ctx.decodeAudioData(await file.arrayBuffer());
    if (generation !== this.generation) return;
    if (buffer.duration < this.length-.001 || buffer.numberOfChannels > 2) {
      throw Error("曲全体を含むモノラルまたはステレオの音源を選んでください");
    }
    let sum = 0, peak = 0;
    const n = Math.min(buffer.length,this.song.stats.frames);
    for (let ch=0; ch<buffer.numberOfChannels; ch++) {
      const x = buffer.getChannelData(ch);
      for (let i=0; i<n; i++) {
        sum += x[i]*x[i];
        peak = Math.max(peak,Math.abs(x[i]));
      }
    }
    if (!Number.isFinite(sum) || !sum) throw Error("比較音源に有効な信号がありません");
    const ratio = 10**(this.song.stats.rms/20)/Math.sqrt(sum/(buffer.numberOfChannels*n));
    const resume = this.playing;
    this.stop();
    this.aGain = Math.min(1,.92/(peak*ratio));
    this.bGain = ratio*this.aGain;
    this.reference = buffer;
    $("pick").textContent = file.name;
    this.compare(true);
    if (resume) this.start();
  }
}
