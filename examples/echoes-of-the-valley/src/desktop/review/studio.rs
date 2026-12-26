//! A single native surface for flythrough, authoring and version comparisons.
//! Only the Valley streaming adapter knows about the shape of the game world.
use super::*;
use sashiko_world_review_core::{Project, storage::Stage};
use sashiko_world_review_tools::{
    cli::GuiOptions,
    desktop::{NativeInput, Textures},
    studio::Desk,
};
use std::path::PathBuf;

struct Workbench {
    native: Arc<NativeWindow>,
    desk: Desk,
    viewer: Option<Viewer>,
    froxel: Option<sashiko_renderer_pbr::passes::froxel::FroxelSettings>,
    textures: Textures,
    stage: Option<Stage>,
    screenshot: Option<PathBuf>,
    capturing: bool,
    since: Instant,
}
impl Workbench {
    fn load(&mut self) -> Result<bool> {
        let scene = self.desk.scene();
        if self.viewer.as_ref().is_some_and(|v| {
            v.base.revision == scene.base
                && (!scene.visible
                    || (v.request.viewpoint.layer == scene.pose.layer
                        && !v.request.viewpoint.overhead))
                && v.pose.extent == scene.pose.extent
                && scene
                    .version
                    .is_none_or(|r| v.candidate.as_ref().is_some_and(|c| c.revision == r))
        }) {
            return Ok(false);
        }
        let request = self.desk.request(PathBuf::new())?;
        self.release()?;
        self.viewer = Some(Viewer::open(
            &self.desk.review().data.assets,
            request,
            super::Options {
                vulkan: self.desk.backend() == "vulkan",
                froxel: self.froxel,
                ..Default::default()
            },
            self.native.clone(),
            ViewerMode::Studio,
        )?);
        Ok(true)
    }
    fn release(&mut self) -> Result<()> {
        if let Some(mut viewer) = self.viewer.take() {
            self.textures.drain(&mut viewer.renderer)?;
            self.textures = Textures::default();
            viewer.close()?;
        }
        Ok(())
    }
    fn readback(&mut self) -> Result<()> {
        let Some(v) = self.viewer.as_mut() else {
            return Ok(());
        };
        if v.inflight.is_none() {
            return Ok(());
        }
        let written = v.written;
        v.receive(&mut Controls3d::default())?;
        if v.written != written {
            if let Err(e) = self.desk.received(&v.request.output) {
                self.desk.abort_capture();
                self.desk.report(e);
            }
            if self.desk.capture_index() == 0 {
                self.stage = None;
            }
        }
        Ok(())
    }
    fn update_scene(&mut self, dt: Duration) -> Result<()> {
        let s = self.desk.scene();
        let v = self.viewer.as_mut().unwrap();
        if !s.visible || v.inflight.is_some() {
            return Ok(());
        }
        v.switch(s.after)?;
        let cut = self.desk.take_camera_cut();
        if cut || v.pose != s.pose {
            v.camera_cut |= cut;
            v.pose = s.pose;
            v.moved();
        }
        if s.capture && !v.requested {
            check(v.pose)?;
            if self.stage.is_none() {
                self.stage = Some(self.desk.review().render_stage()?);
            }
            v.request.output = self.stage.as_ref().unwrap().path().to_owned();
            v.written = self.desk.capture_index();
            v.requested = true;
            v.invalidate();
        }
        v.update(&mut Controls3d::default(), dt)
    }
    fn save_screen(&mut self, controls: &mut NativeInput) -> Result<bool> {
        if self.screenshot.is_some() && self.since.elapsed() > Duration::from_secs(100) {
            return Err("screen capture timed out".into());
        }
        if self.capturing {
            if let Some(image) = self.viewer.as_mut().unwrap().renderer.take_capture()? {
                if image.tag != u64::MAX {
                    return Err("unexpected review screenshot".into());
                }
                let file = self.screenshot.take().unwrap();
                write_png(&file, image.extent, &mut image.bytes.to_vec())?;
                self.capturing = false;
                controls.stop();
            }
            return Ok(true);
        }
        Ok(false)
    }
}

impl WindowGame<NativeInput> for Workbench {
    type Error = Box<dyn std::error::Error>;
    fn resize(&mut self, size: [u32; 2], _: bool) -> Result<()> {
        if let Some(v) = self.viewer.as_mut() {
            v.invalidate();
            self.textures.drain(&mut v.renderer)?;
            v.view.drain(&mut v.renderer)?;
            v.renderer.resize(size, v.view.assets())?;
        }
        Ok(())
    }
    fn update(&mut self, controls: &mut NativeInput, dt: Duration) -> Result<()> {
        if self.save_screen(controls)? {
            return Ok(());
        }
        self.readback()?;
        let input_changed = controls.process(&mut self.desk)?;
        if let Err(e) = self.desk.tick(dt) {
            self.desk.report(e);
        }
        self.desk
            .clamp_eye([-249., -20., -249.], [249., 230., 249.]);
        let new = self.load()?;
        self.update_scene(dt)?;
        if self.desk.prepare(controls.logical())? || input_changed || new {
            self.textures.prepare(&self.desk)?;
        }
        controls.cursor(&self.desk, &self.native);
        Ok(())
    }
    fn draw(&mut self) -> Result<Presentation> {
        let viewer = self.viewer.as_mut().ok_or("missing scene")?;
        if self
            .textures
            .poll(&mut viewer.renderer, &self.desk)?
            .is_pending()
        {
            return Ok(Presentation::Retry);
        }
        let screenshot = (self.screenshot.is_some()
            && !self.capturing
            && !self.desk.busy()
            && (!self.desk.scene().visible || viewer.ready >= viewer.stable_frames)
            && viewer.renderer.capture_available())
        .then_some(u64::MAX);
        let present = viewer.render(Some((&self.desk, &mut self.textures)), screenshot)?;
        if screenshot.is_some() && !viewer.renderer.capture_available() {
            self.capturing = true;
        }
        Ok(present)
    }
    fn presented(&mut self, interval: Duration) {
        if let Some(v) = &mut self.viewer {
            v.presented(interval);
        }
    }
}

fn open(project: &Project, options: GuiOptions) -> Result<(WindowHost<NativeInput>, Workbench)> {
    let screenshot = options.capture_ui.clone();
    let froxel = resolution::froxel_quality(options.froxel.as_deref().unwrap_or("off"))?
        .map(sashiko_renderer_pbr::passes::froxel::FroxelSettings::new);
    let desk = Desk::open(project, options)?;
    let mut host = WindowHost::open(
        "Sashiko   /   ワールドレビュー   ·   残響の谷",
        [1536, 918],
        NativeInput::default(),
        Duration::from_secs(20),
    )?;
    let native = host.window();
    host.input().attach(&native);
    let app = Workbench {
        native,
        desk,
        viewer: None,
        froxel,
        textures: Textures::default(),
        stage: None,
        screenshot,
        capturing: false,
        since: Instant::now(),
    };
    Ok((host, app))
}
pub(crate) fn run(project: &Project, options: GuiOptions) -> Result<()> {
    let (host, mut app) = open(project, options)?;
    let result = host.run(&mut app, None, Duration::from_secs(90));
    let saved = app.desk.flush();
    let release = app.release();
    result?;
    saved?;
    release?;
    if app.screenshot.is_some() {
        return Err("window closed before screenshot".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
