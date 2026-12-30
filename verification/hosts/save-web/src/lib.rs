#![cfg(target_arch = "wasm32")]

use sashiko::save::{SaveData, SaveSlot, SaveWriter};
use serde::{Deserialize, Serialize};
use std::io;
use wasm_bindgen::prelude::*;

#[derive(Default, Serialize, Deserialize)]
struct Score(u32);

impl SaveData for Score {
    const VERSION: u32 = 1;
}

fn report(err: io::Error) -> JsValue {
    format!("{:?}: {err}", err.kind()).into()
}

#[wasm_bindgen]
pub async fn read() -> Result<Option<u32>, JsValue> {
    let slot = SaveSlot::open("test").await.map_err(report)?;
    Ok(slot
        .read_optional::<Score>()
        .await
        .map_err(report)?
        .map(|s| s.0))
}

#[wasm_bindgen]
pub struct Writer(SaveWriter<Score>);

#[wasm_bindgen]
impl Writer {
    pub async fn open() -> Result<Writer, JsValue> {
        let slot = SaveSlot::open("test").await.map_err(report)?;
        Ok(Writer(slot.writer()))
    }

    pub fn submit(&mut self, n: u32) -> Result<(), JsValue> {
        self.0.submit(Score(n)).map_err(report)
    }

    pub fn hide(&mut self, n: u32) -> Result<(), JsValue> {
        self.0.submit_on_hide(Score(n)).map_err(report)
    }

    pub async fn close(self) -> Result<(), JsValue> {
        self.0.close().await.map_err(report)
    }
}
