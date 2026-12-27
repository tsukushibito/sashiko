//! One prepared scene and at most two outstanding submissions per Canvas.
//! Only setup, reconfiguration, PNG capture and shutdown await a specific frame.
use crate::{
    control::Map,
    encode_png,
    settings::{self, State},
    still::Still,
    studio::{Plan, Setup, Studio},
    wait,
};
use sashiko_renderer::{
    PipelineResult,
    core::{
        program::ShaderFormat,
        runtime::{FrameId, Runtime, RuntimeConfig},
        webgpu::CanvasTarget,
    },
    mesh::ComputeSkinProgram,
    passes::output::SdrOutput,
};
use std::{
    collections::{BTreeMap, VecDeque},
    io::Cursor,
    num::NonZeroUsize,
    time::Duration,
};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

#[cfg(feature = "memory-profiling")]
mod heap;
#[cfg(feature = "memory-profiling")]
use sashiko_renderer::core::measurement::Snapshot;

#[derive(Clone)]
pub struct Stages(std::sync::Arc<BTreeMap<String, String>>);

impl Stages {
    pub fn read(&self, name: &str) -> PipelineResult<Vec<u8>> {
        Ok(self
            .0
            .get(name)
            .ok_or_else(|| format!("missing WGSL: {name}"))?
            .as_bytes()
            .to_vec())
    }
}

fn error(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

// One frame can still be on the GPU when the next animation tick arrives.
// Keep the same bound for the host queue and the transient resource budget.
const FRAMES: NonZeroUsize = NonZeroUsize::new(2).unwrap();

struct Session {
    studio: Studio,
    size: [u32; 2],
    pending: VecDeque<FrameId>,
    #[cfg(feature = "memory-profiling")]
    heap: heap::Counters,
}

impl Session {
    async fn prepare(
        target: &CanvasTarget,
        stages: &Stages,
        size: [u32; 2],
        fxaa: bool,
        state: State,
        map: Option<&Map>,
    ) -> PipelineResult<Self> {
        // Keep bind vertices resident. Shadow and color passes consume the same
        // posed stream, including when the host switches to Forward+.
        let skin = ComputeSkinProgram::import(ShaderFormat::Wgsl, &stages.read("skin.comp.wgsl")?)?;
        let setup = Setup::plan(
            Still::new(Some(&skin))?,
            Plan {
                api: RuntimeConfig::WebGpu(Default::default()),
                frames: FRAMES,
                size,
                // CanvasTarget copies display-encoded bytes to a linear surface.
                output: SdrOutput::capture(fxaa),
                map,
                watercolor: true,
                readback: true,
                #[cfg(feature = "pbr-compare")]
                compare: true,
                stages,
            },
        )?;
        let RuntimeConfig::WebGpu(config) = setup.api;
        let runtime = Runtime::from_webgpu_device(
            target.device(),
            target.queue(),
            config,
            setup.limits,
            setup.prep.working_set(),
        )
        .await?;
        let studio = setup.initialize(state, map, runtime).await?;
        Ok(Self {
            studio,
            size,
            pending: VecDeque::with_capacity(FRAMES.get()),
            #[cfg(feature = "memory-profiling")]
            heap: heap::Counters::default(),
        })
    }

    fn poll(&mut self) -> PipelineResult<bool> {
        if !self.pending.is_empty() {
            #[cfg(feature = "memory-profiling")]
            let before = Snapshot::now();
            while let Some(&id) = self.pending.front() {
                let Some(done) = self.studio.runtime.wait_for_frame(id, Duration::ZERO)? else {
                    break;
                };
                drop(done);
                self.pending.pop_front();
                self.studio.collect()?;
            }
            #[cfg(feature = "memory-profiling")]
            self.heap.retire.accumulate(Snapshot::now().since(before));
        }
        Ok(self.pending.is_empty())
    }

    async fn drain(&mut self) -> PipelineResult<()> {
        while let Some(&id) = self.pending.front() {
            wait(&mut self.studio.runtime, id).await?;
            self.pending.pop_front();
            self.studio.collect()?;
        }
        Ok(())
    }

    fn present(&mut self, state: State, target: &mut CanvasTarget) -> PipelineResult<bool> {
        self.poll()?;
        if self.pending.len() == FRAMES.get() {
            return Ok(false);
        }
        #[cfg(feature = "memory-profiling")]
        let before = Snapshot::now();
        let Some(canvas) = target.begin_frame()? else {
            return Ok(false);
        };
        #[cfg(feature = "memory-profiling")]
        let acquired = Snapshot::now();
        #[cfg(feature = "memory-profiling")]
        let mut compiled = acquired;
        let (sent, _) = self.studio.queue(state, false, |rt, plan| {
            #[cfg(feature = "memory-profiling")]
            {
                compiled = Snapshot::now();
            }
            rt.submit_to_canvas(plan, canvas)
        })?;
        self.pending.push_back(sent.id());
        drop(sent);
        #[cfg(feature = "memory-profiling")]
        {
            self.heap.acquire.accumulate(acquired.since(before));
            self.heap.graph.accumulate(compiled.since(acquired));
            self.heap.submit.accumulate(Snapshot::now().since(compiled));
        }
        Ok(true)
    }

    async fn capture(&mut self, state: State) -> PipelineResult<Vec<u8>> {
        self.drain().await?;
        let (sent, read) = self.studio.queue(state, true, Runtime::submit)?;
        let mut frame = self.studio.runtime.wait_for_webgpu_frame(sent.id()).await?;
        let [w, h] = self.size;
        let mut pixels = vec![0; w as usize * h as usize * 4];
        frame.readback_into(read.ok_or("missing capture pass")?, &mut pixels)?;
        drop(frame);
        drop(sent);
        self.studio.collect()?;
        let mut png = Vec::new();
        encode_png(&mut png, self.size, &pixels)?;
        Ok(png)
    }
}

#[wasm_bindgen]
pub struct WatercolorLab {
    target: CanvasTarget,
    canvas: HtmlCanvasElement,
    session: Option<Session>,
    stages: Stages,
    state: State,
}

impl WatercolorLab {
    async fn release(&mut self) -> PipelineResult<()> {
        if let Some(mut scene) = self.session.take() {
            scene.drain().await?;
            scene.studio.finish()?;
        }
        Ok(())
    }
}

#[wasm_bindgen]
impl WatercolorLab {
    pub async fn attach(
        canvas: HtmlCanvasElement,
        shaders: &str,
    ) -> Result<WatercolorLab, JsError> {
        let stages = Stages(std::sync::Arc::new(
            serde_json::from_str(shaders).map_err(error)?,
        ));
        let target = CanvasTarget::attach(
            canvas.clone(),
            Default::default(),
            Default::default(),
            Default::default(),
        )
        .await
        .map_err(error)?;
        Ok(Self {
            canvas,
            target,
            stages,
            session: None,
            state: State::default(),
        })
    }

    pub fn comparison() -> bool {
        cfg!(feature = "pbr-compare")
    }

    /// An omitted map selects the built-in palette. An empty map disables all masks.
    pub async fn configure(
        &mut self,
        width: u32,
        height: u32,
        fxaa: bool,
        control: Option<Vec<u8>>,
    ) -> Result<(), JsError> {
        let size = [width, height];
        if size.iter().any(|n| !(1..=8192).contains(n)) {
            return Err(JsError::new("dimensions must be in 1..=8192"));
        }
        let map = match control {
            None => Some(Map::petals()),
            Some(bytes) if bytes.is_empty() => None,
            Some(bytes) => Some(Map::decode(Cursor::new(bytes)).map_err(error)?),
        };
        self.release().await.map_err(error)?;
        let scene = Session::prepare(
            &self.target,
            &self.stages,
            size,
            fxaa,
            self.state,
            map.as_ref(),
        )
        .await
        .map_err(error)?;
        self.canvas.set_width(width);
        self.canvas.set_height(height);
        self.session = Some(scene);
        Ok(())
    }

    pub fn pose(&mut self, time: f32, yaw: f32, tilt: f32, radius: f32) -> Result<(), JsError> {
        if !time.is_finite()
            || !yaw.is_finite()
            || !(-1.4..=1.4).contains(&tilt)
            || !(2.0..=17.0).contains(&radius)
        {
            return Err(JsError::new("invalid time or orbit"));
        }
        self.state.time = time.rem_euclid(4.);
        self.state.orbit = [yaw, tilt, radius];
        Ok(())
    }

    pub fn effect(&mut self, index: usize, value: f32) -> Result<(), JsError> {
        if index >= settings::EFFECTS.len() || !(0.0..=2.0).contains(&value) {
            return Err(JsError::new("invalid effect or gain"));
        }
        *settings::gain(&mut self.state.settings, index) = value;
        Ok(())
    }

    pub fn view(&mut self, index: usize, pbr: bool) -> Result<(), JsError> {
        if pbr && !cfg!(feature = "pbr-compare") {
            return Err(JsError::new("PBR comparison is not included"));
        }
        self.state.settings.view = settings::VIEWS
            .get(index)
            .ok_or_else(|| JsError::new("unknown view"))?
            .1;
        self.state.pbr = pbr;
        Ok(())
    }

    /// Reclaim finished frames and report whether all submissions have retired.
    pub fn ready(&mut self) -> Result<bool, JsError> {
        self.target.check_device().map_err(error)?;
        self.session
            .as_mut()
            .ok_or_else(|| JsError::new("not configured"))?
            .poll()
            .map_err(error)
    }

    /// Submit the latest pose if there is room. Retry on a later animation tick
    /// if both slots are busy or the Canvas is temporarily unavailable.
    pub fn draw(&mut self) -> Result<bool, JsError> {
        self.session
            .as_mut()
            .ok_or_else(|| JsError::new("not configured"))?
            .present(self.state, &mut self.target)
            .map_err(error)
    }

    pub async fn capture(&mut self) -> Result<Vec<u8>, JsError> {
        self.session
            .as_mut()
            .ok_or_else(|| JsError::new("not configured"))?
            .capture(self.state)
            .await
            .map_err(error)
    }

    #[cfg(feature = "development-validation")]
    pub async fn verify_pixels(&mut self) -> Result<(), JsError> {
        self.release().await.map_err(error)?;
        crate::studio::tests::views::verify(&self.target, &self.stages)
            .await
            .map_err(error)?;
        self.target.check_device().map_err(error)
    }

    pub async fn close(mut self) -> Result<(), JsError> {
        let released = self.release().await;
        let health = self.target.check_device();
        self.target.dispose();
        released.map_err(error)?;
        health.map_err(error)
    }
}
