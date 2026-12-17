use super::*;
use wasm_bindgen::prelude::*;
#[wasm_bindgen]
pub struct Session {
    feeds: Vec<StreamPump>,
    clips: Vec<AudioClip>,
    running: Option<(Scene, AudioRenderer)>,
    out: [Frame; 128],
}
fn js(e: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&e.to_string())
}
#[wasm_bindgen]
pub fn prepare() -> Session {
    Session {
        feeds: Vec::new(),
        clips: Vec::new(),
        running: None,
        out: [[0.; 2]; 128],
    }
}
#[wasm_bindgen]
impl Session {
    pub fn resident(&mut self, json: &str, bytes: &[u8]) -> Result<(), JsValue> {
        let asset: Asset = serde_json::from_str(json).map_err(js)?;
        self.clips
            .push(asset.decode(std::io::Cursor::new(bytes)).map_err(js)?);
        Ok(())
    }
    pub fn add(&mut self, json: &str) -> Result<(), JsValue> {
        let asset: Asset = serde_json::from_str(json).map_err(js)?;
        let (clip, pump) = asset.streaming().map_err(js)?;
        self.feeds.push(pump);
        self.clips.push(clip);
        Ok(())
    }
    pub fn need(&self, i: usize) -> String {
        self.feeds[i]
            .next_packet()
            .map_or_else(String::new, |(index, p)| {
                format!("{index}, {}, {}", p.offset, p.size)
            })
    }
    pub fn supply(&mut self, i: usize, packet: usize, data: &[u8]) -> Result<(), JsValue> {
        self.feeds[i].supply(packet, data).map_err(js)
    }
    pub fn start(&mut self) -> Result<(), JsValue> {
        let clips = std::mem::take(&mut self.clips)
            .try_into()
            .map_err(|_| js("expected four audio tracks"))?;
        self.running = Some(Scene::new(clips).map_err(js)?);
        Ok(())
    }
    pub fn render(&mut self) -> Result<usize, JsValue> {
        let (s, r) = self.running.as_mut().ok_or_else(|| js("not started"))?;
        if s.audio.clock() % 768 == 0 {
            s.update().map_err(js)?
        }
        r.render(&mut self.out);
        Ok(self.out.as_ptr() as usize)
    }
    pub fn underruns(&self) -> u32 {
        self.running
            .as_ref()
            .map_or(0, |(s, _)| s.audio.stats().underruns as u32)
    }
}
