//! One NDJSON session per editor. All paths are local to the launching user.
use sashiko_audio::*;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, BufRead},
    path::Path,
};
type Any<T> = Result<T, Box<dyn std::error::Error>>;
fn load(path: &Path, offline: bool) -> Any<AudioClip> {
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("wav"))
    {
        return Ok(AudioClip::from_wav(File::open(path)?)?);
    }
    let mut a: Asset = serde_json::from_reader(File::open(path)?)?;
    a.validate()?;
    let file = File::open(path.with_file_name(&a.file))?;
    if offline {
        a.mode = Loading::Resident
    }
    Ok(a.load(file)?)
}
struct Studio {
    c: AudioController,
    output: AudioOutput,
    voice: Option<VoiceId>,
    library: AudioLibrary,
    levels: MixSnapshot,
    graph: MixGraph,
    generation: u64,
}
impl Studio {
    fn material(q: &Value, path: &Path, offline: bool) -> Any<(AudioClip, Play)> {
        let edit: Option<WaveEdit> = serde_json::from_value(q["edit"].clone())?;
        let mut clip = load(path, offline || edit.is_some())?;
        if let Some(edit) = edit {
            clip = clip.edited(edit)?;
        }
        let play = Play {
            owner: 1,
            bus: BusId(q["bus"].as_u64().unwrap_or(1).try_into()?),
            looping: !offline && q["loop"].as_bool().unwrap_or(false),
            fade_in: q["fade"].as_u64().unwrap_or(0).try_into()?,
            speed: q["speed"].as_f64().unwrap_or(1.) as f32,
            semitones: q["pitch"].as_f64().unwrap_or(0.) as f32,
            ..Default::default()
        };
        Ok((clip, play))
    }
    fn new(graph: MixGraph) -> Any<Self> {
        let (c, r) = AudioController::with_mix(Default::default(), &graph)?;
        Ok(Self {
            c,
            output: AudioOutput::new(r),
            voice: None,
            library: Default::default(),
            levels: MixSnapshot(vec![Level::default(); graph.0.len()]),
            graph,
            generation: 0,
        })
    }
    fn request(&mut self, q: Value) -> Any<Value> {
        let path = Path::new(q["path"].as_str().unwrap_or(""));
        let op = q["op"].as_str().ok_or("missing operation")?;
        while let Some(e) = self.c.poll() {
            if self.voice == Some(e.id) {
                self.voice = None
            }
        }
        while self.c.poll_start().is_some() {}
        self.library.collect(&mut self.c);
        match op {
            "audio" => return Ok(self.c.report()),
            "graph" => return Ok(json!(self.graph)),
            "configure" => {
                let graph = serde_json::from_value(q["graph"].clone())?;
                *self = Self::new(graph)?;
            }
            "devices" => return Ok(json!(AudioOutput::devices()?)),
            "mix" => {
                let mix = serde_json::from_value(q["levels"].clone())?;
                self.c.snapshot(&mix, 480)?;
                self.levels = mix
            }
            "stop" => {
                self.c
                    .stop_owner(1, q["fade"].as_u64().unwrap_or(128).try_into()?)?;
                self.voice = None
            }
            "pause" => self.c.pause(
                self.voice.ok_or("idle")?,
                q["paused"].as_bool().ok_or("paused")?,
            )?,
            "seek" => self.c.seek(
                self.voice.ok_or("idle")?,
                q["frame"].as_u64().ok_or("frame")?,
            )?,
            "play" => {
                let (clip, p) = Self::material(&q, path, false)?;
                if self.output.disconnected()
                    || q["device"]
                        .as_str()
                        .is_some_and(|n| n != self.output.name())
                {
                    self.output.connect(q["device"].as_str())?
                }
                self.generation += 1;
                let id = self.library.publish(
                    &mut self.c,
                    "preview".into(),
                    self.generation,
                    String::new(),
                    clip,
                )?;
                self.voice = Some(match self.voice {
                    Some(old) => self.c.crossfade(old, id, p, p.fade_in)?,
                    None => self.c.play(id, p)?,
                });
            }
            "wave" | "export" | "verify" => {
                let (clip, play) = Self::material(&q, path, true)?;
                let frames = clip.frames();
                let frame_rate = clip.sample_rate();
                let (mut c, mut r) = AudioController::with_mix(
                    AudioConfig {
                        memory_bytes: usize::MAX,
                        ..Default::default()
                    },
                    &self.graph,
                )?;
                c.snapshot(&self.levels, 0)?;
                let clip = c.register(clip)?;
                c.play(clip, play)?;
                let total = (frames as f64 * RATE as f64 / (frame_rate as f64 * play.speed as f64))
                    .ceil() as u64;
                let mut writer = if op == "export" {
                    let out = Path::new(q["out"].as_str().ok_or("out")?);
                    if !out
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
                        || out.exists() && path.canonicalize()? == out.canonicalize()?
                    {
                        return Err("export to a separate WAV file".into());
                    }
                    Some(hound::WavWriter::create(
                        out,
                        hound::WavSpec {
                            channels: 2,
                            sample_rate: RATE,
                            bits_per_sample: 24,
                            sample_format: hound::SampleFormat::Int,
                        },
                    )?)
                } else {
                    None
                };
                let mut wave = [0f32; 1024];
                let mut buf = [[0.; 2]; 512];
                let start = std::time::Instant::now();
                for offset in (0..total).step_by(buf.len()) {
                    let n = (total - offset).min(buf.len() as u64) as usize;
                    r.render(&mut buf[..n]);
                    for (i, pair) in buf[..n].iter().enumerate() {
                        let index = ((offset + i as u64) * 1024 / total) as usize;
                        for x in pair {
                            wave[index] = wave[index].max(x.abs());
                            if let Some(w) = writer.as_mut() {
                                w.write_sample((x * 8388607.) as i32)?
                            }
                        }
                    }
                }
                if let Some(w) = writer {
                    w.finalize()?
                }
                return Ok(
                    json!({"frames":frames,"samples":total,"wave":&wave[..],"elapsed_ms":start.elapsed().as_millis()}),
                );
            }
            _ => return Err("unknown operation".into()),
        }
        Ok(json!(true))
    }
}
fn main() -> Any<()> {
    let mut studio = Studio::new(Default::default())?;
    for line in io::stdin().lock().lines() {
        let line = line?;
        let response = match serde_json::from_str(&line)
            .map_err(Into::into)
            .and_then(|q| studio.request(q))
        {
            Ok(v) => json!({"result":v}),
            Err(e) => json!({"error":e.to_string()}),
        };
        println!("{response}");
    }
    Ok(())
}
