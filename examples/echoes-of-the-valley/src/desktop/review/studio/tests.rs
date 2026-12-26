//! Real Windows window, renderer and local files. All writes, including the
//! final publication, use a fresh temporary project under the output folder.
use super::*;
use sashiko_world_review_core::{Decision, Image, Mode, Proposal, ReviewLayer, Scope, Tool};
use sashiko_world_review_tools::studio::{Action, Event, Key, Pointer, View};

fn copy_tree(root: &Path, dst: &Path) -> Result<()> {
    fs::create_dir(dst)?;
    for entry in fs::read_dir(root)? {
        let f = entry?;
        if f.file_name() == "world" {
            continue;
        }
        let path = dst.join(f.file_name());
        if f.file_type()?.is_dir() {
            copy_tree(&f.path(), &path)?;
        } else if f.file_type()?.is_file() {
            fs::copy(f.path(), path)?;
        }
    }
    Ok(())
}
struct Driver {
    app: Workbench,
    host: WindowHost<NativeInput>,
    path: PathBuf,
}
impl Driver {
    fn act(&mut self, a: Action) -> Result<()> {
        self.app.desk.action(a, Default::default())?;
        Ok(())
    }
    fn frame(&mut self) -> Result<()> {
        self.pump()?;
        self.update()?;
        self.present()
    }
    fn pump(&mut self) -> Result<()> {
        self.host.pump(Duration::ZERO);
        if self.host.closed() {
            return Err("window closed during smoke test".into());
        }
        if let Some(size) = self.host.take_resize() {
            self.app.resize(size, false)?;
        }
        Ok(())
    }
    fn update(&mut self) -> Result<()> {
        self.app
            .update(self.host.input(), Duration::from_millis(16))
    }
    fn present(&mut self) -> Result<()> {
        let now = Instant::now();
        loop {
            match self.app.draw()? {
                Presentation::Presented(_) => {
                    self.app.presented(Duration::from_millis(16));
                    return Ok(());
                }
                Presentation::Resize => {
                    self.app.resize(self.app.native.inner_size().into(), true)?
                }
                Presentation::Retry => std::thread::yield_now(),
            }
            if now.elapsed() > Duration::from_secs(60) {
                return Err("smoke presentation timeout".into());
            }
        }
    }
    fn resize(&mut self, extent: [u32; 2]) -> Result<()> {
        let mut size = self.app.native.inner_size();
        [size.width, size.height] = extent;
        if let Some(actual) = self.app.native.request_inner_size(size) {
            self.host.queue_resize(actual.into());
        }
        let start = Instant::now();
        loop {
            self.frame()?;
            if self.app.native.inner_size() == size {
                return Ok(());
            }
            if start.elapsed() > Duration::from_secs(8) {
                return Err("requested test window size unavailable".into());
            }
        }
    }

    fn screen(&mut self, name: &str) -> Result<Image> {
        eprintln!("Capturing {name}");
        let path = self.path.join(format!("{name}.png"));
        self.app.screenshot = Some(path.clone());
        self.app.since = Instant::now();
        // A new comparison can prepare an entire renderer on the first
        // frame. Distinguish that cost from waiting for the captured image.
        let mut first_frame = None;
        let mut submitted = None;
        while self.app.screenshot.is_some() {
            self.frame().map_err(|error| {
                format!("{name}: {error} (first frame {first_frame:?}, submitted {submitted:?})")
            })?;
            let elapsed = self.app.since.elapsed();
            first_frame.get_or_insert(elapsed);
            if self.app.capturing {
                submitted.get_or_insert(elapsed);
            }
        }
        let total = self.app.since.elapsed();
        if total >= Duration::from_secs(1)
            && let (Some(first), Some(sent)) = (first_frame, submitted)
        {
            eprintln!(
                "{name}: first frame {first:?}, submitted at {sent:?}, readback and PNG {:?}",
                total - sent
            );
        }
        Ok(Image::open(&path)?)
    }
    #[cfg(feature = "memory-profiling")]
    fn measure(&mut self, label: &str) -> Result<()> {
        use sashiko_renderer_pbr::core::measurement::Snapshot;
        self.app.desk.flush()?;
        for _ in 0..6 {
            self.frame()?;
        }
        let mut totals = [Snapshot::default(); 3];
        // Include an inbox poll at 60 Hz, even if it just ran before warmup.
        const FRAMES: usize = 72;
        for _ in 0..FRAMES {
            let before = Snapshot::now();
            self.pump()?;
            let events = Snapshot::now();
            self.update()?;
            let updated = Snapshot::now();
            self.present()?;
            let done = Snapshot::now();
            totals[0].accumulate(events.since(before));
            totals[1].accumulate(updated.since(events));
            totals[2].accumulate(done.since(updated));
        }
        for (name, s) in ["winit", "update", "render"].into_iter().zip(totals) {
            assert!(!s.overflowed);
            eprintln!(
                "{label} / {name} ({FRAMES} frames) heap={:?}, native={:?}, VMA host={:?}",
                s.rust.map(|v| v.calls),
                s.native,
                s.vma_host.map(|v| v.calls)
            );
        }
        Ok(())
    }
    fn exercise(&mut self) -> Result<()> {
        let base = self.app.desk.scene().base;
        let dark = self.screen("dark")?;
        #[cfg(feature = "memory-profiling")]
        self.measure("live")?;
        let pose = self.app.desk.scene().pose;
        self.act(Action::Tool(Tool::Brush))?;
        self.frame()?;
        let c = self.app.desk.canvas();
        let input = |d: &mut Desk, e: Event| d.event(e);
        let d = &mut self.app.desk;
        input(d, Event::Move(c.point([430, 465])))?;
        input(d, Event::Button(Pointer::Left, true, Default::default()))?;
        for p in [
            [462, 452],
            [514, 430],
            [570, 422],
            [622, 429],
            [657, 454],
            [686, 479],
        ] {
            input(d, Event::Move(c.point(p)))?;
        }
        input(d, Event::Button(Pointer::Left, false, Default::default()))?;
        assert!(d.busy());
        let start = Instant::now();
        while self.app.desk.busy() {
            self.frame()?;
            if start.elapsed() > Duration::from_secs(75) {
                return Err("original shot timed out".into());
            }
        }
        let d = &self.app.desk;
        assert_eq!(d.view(), View::Still);
        assert_eq!(d.snapshot().strokes[0].points[0], [430, 465]);
        let original = d.review().frame("F001")?;
        assert_eq!(original.info.viewpoint, pose);
        assert_eq!(original.image.size, pose.extent);
        assert_ne!(original.image.size, dark.size);
        self.act(Action::Mode(Mode::Terrain))?;
        self.act(Action::Edit)?;
        self.app.desk.event(Event::Text(
            "手前の斜面を少し低くして、奥の岩場への見通しを良くしてください。".into(),
        ))?;
        self.screen("draft")?;
        self.act(Action::Save)?;
        self.resize([1216, 732])?;
        self.act(Action::Display(View::Live))?;
        self.act(Action::Terrain)?;
        self.act(Action::Capture)?;
        assert_eq!(self.screen("terrain")?.size, [1216, 732]);
        assert_eq!(
            self.app.desk.review().frame("F002")?.image.size,
            pose.extent
        );
        self.resize(dark.size)?;
        assert!(
            self.app
                .desk
                .review()
                .frame("F002")?
                .info
                .viewpoint
                .terrain_only
        );
        self.act(Action::Overview)?;
        // Suspend and restore at the presentation boundary while the new
        // overview is still waiting for UI texture transfer or completion.
        self.pump()?;
        self.update()?;
        assert!(matches!(self.app.draw()?, Presentation::Retry));
        self.app.resize([0, 0], true)?;
        self.app.resize(dark.size, true)?;
        self.present()?;
        self.screen("overview")?;
        let map = self.app.desk.review().frame("F003")?.info.viewpoint;
        assert!(map.overhead);
        assert_eq!(map.layer, ReviewLayer::Biomes);
        #[cfg(feature = "memory-profiling")]
        self.measure("overview")?;
        self.act(Action::Display(View::Live))?;
        self.act(Action::Capture)?;
        self.screen("biomes")?;
        let diagnostic = self.app.desk.review().frame("F004")?;
        assert!(!diagnostic.info.viewpoint.overhead);
        assert_eq!(diagnostic.info.viewpoint.layer, map.layer);
        let terrain = self.app.desk.review().frame("F002")?;
        assert_eq!(diagnostic.info.viewpoint.eye, terrain.info.viewpoint.eye);
        assert_ne!(diagnostic.image.rgba, terrain.image.rgba);
        self.act(Action::Note(0))?;
        let mut external = self.app.desk.review().reload()?;
        let operations = serde_json::from_value(json!([
            {"op":"sculpt","stroke":{"center":[50,190],"radius":11,"strength":3,"brush":"lower"}},
            {"op":"set_biome","area":{"shape":"circle","center":[50,190],"radius":12},
             "biome":"grassland","strength":1.0}
        ]))?;
        external.propose(
            external.data.revision,
            "I001",
            Proposal {
                operations,
                summary: "岩場へ続く斜面を低くして草地にする".into(),
                requires: Vec::new(),
                reason: "斜面の傾斜を緩めて見通しを確保".into(),
            },
        )?;
        // The native editor must observe the external rename on its own.
        let then = Instant::now();
        while self.app.desk.review().data.revision != external.data.revision {
            self.frame()?;
            if then.elapsed() > Duration::from_secs(8) {
                return Err("external proposal was not observed".into());
            }
        }
        self.screen("proposal")?;
        #[cfg(feature = "memory-profiling")]
        self.measure("still")?;
        self.act(Action::Settings)?;
        self.act(Action::Theme(1))?;
        self.act(Action::Shape)?;
        self.screen("light-settings")?;
        self.act(Action::Close)?;
        self.act(Action::Compare)?;
        self.screen("split")?;
        #[cfg(feature = "memory-profiling")]
        self.measure("split")?;
        assert_eq!(self.app.desk.view(), View::Split);
        let pair = external
            .comparison("F001", sashiko_world_review_core::Scope::Candidate)?
            .ok_or("missing pair")?;
        assert_eq!(pair.before.rgba, original.image.rgba);
        assert_ne!(pair.before.rgba, pair.after.rgba);
        self.act(Action::Display(View::Difference))?;
        self.screen("difference")?;
        self.act(Action::LivePair)?;
        let after = self.screen("after")?;
        self.app
            .desk
            .event(Event::Key(Key::Tab, true, Default::default()))?;
        let before = self.screen("before")?;
        assert_ne!(after.rgba, before.rgba);
        assert_eq!(self.app.desk.scene().pose, pose);
        self.act(Action::Settings)?;
        self.act(Action::Theme(2))?;
        self.act(Action::Shape)?;
        self.act(Action::Close)?;
        self.act(Action::Decide(Decision::Accepted))?;
        self.act(Action::Preview)?;
        let preview = self.screen("preview")?;
        self.act(Action::ToggleMarks)?;
        let marked = self.screen("marked")?;
        assert_ne!(preview.rgba, marked.rgba);
        self.act(Action::ToggleMarks)?;
        self.act(Action::CompareScope(Scope::Candidate))?;
        self.act(Action::Publish)?;
        self.act(Action::Confirm)?;
        assert!(self.app.desk.review().data.published.is_none());
        self.act(Action::CompareScope(Scope::Preview))?;
        assert_eq!(
            self.app
                .desk
                .review()
                .project
                .verify(&self.app.desk.review().data.original_world())?,
            base
        );
        self.act(Action::Publish)?;
        self.screen("confirm")?;
        self.act(Action::Confirm)?;
        let d = &self.app.desk.review().data;
        assert_ne!(
            d.published.as_ref().ok_or("missing publication")?.revision,
            base
        );
        self.screen("published")?;
        Ok(())
    }
}

#[test]
#[ignore = "Windows GPU, validation layers, SASHIKO_REVIEW_ASSETS, SASHIKO_REVIEW_OUTPUT and SASHIKO_REVIEW_API"]
fn integrated_review() -> Result<()> {
    run_review(Driver::exercise, None)
}

#[test]
#[ignore = "Windows GPU, SASHIKO_REVIEW_ASSETS, fresh SASHIKO_REVIEW_OUTPUT and SASHIKO_REVIEW_API"]
fn terrain_review() -> Result<()> {
    run_review(Driver::terrain, None)
}

#[test]
#[ignore = "Windows GPU, SASHIKO_REVIEW_ASSETS, fresh SASHIKO_REVIEW_OUTPUT and SASHIKO_REVIEW_API"]
fn froxel_review() -> Result<()> {
    run_review(
        |d| {
            let initial = d.app.desk.scene().pose;
            d.screen("live")?;
            #[cfg(feature = "memory-profiling")]
            d.measure("froxel live")?;
            let desk = &mut d.app.desk;
            desk.event(Event::Move(desk.canvas().point([430, 465])))?;
            desk.event(Event::Wheel(1.))?;
            assert_ne!(desk.scene().pose.fov_y, initial.fov_y);
            assert!(!desk.take_camera_cut());
            d.frame()?;
            d.act(Action::Home)?;
            assert_eq!(d.app.desk.scene().pose, initial);
            d.frame()?;
            d.resize([1216, 732])?;
            d.act(Action::Capture)?;
            assert_eq!(d.screen("snapshot")?.size, [1216, 732]);
            let frame = d.app.desk.review().frame("F001")?;
            assert_eq!(frame.info.viewpoint, initial);
            assert_eq!(frame.image.size, initial.extent);
            Ok(())
        },
        Some("balanced"),
    )
}

fn run_review(exercise: fn(&mut Driver) -> Result<()>, froxel: Option<&str>) -> Result<()> {
    let backend = std::env::var("SASHIKO_REVIEW_API")?;
    assert!(matches!(backend.as_str(), "d3d12" | "vulkan"));
    let src = PathBuf::from(
        std::env::var_os("SASHIKO_REVIEW_ASSETS").ok_or("missing SASHIKO_REVIEW_ASSETS")?,
    );
    let path = PathBuf::from(
        std::env::var_os("SASHIKO_REVIEW_OUTPUT").ok_or("missing SASHIKO_REVIEW_OUTPUT")?,
    );
    fs::create_dir(&path)?;
    let path = path.canonicalize()?;
    let project = crate::review::project(path.clone());
    let assets = path.join("game");
    if assets.starts_with(src.canonicalize()?) {
        return Err("test output must be outside assets".into());
    }
    copy_tree(&src, &assets)?;
    fs::create_dir_all(&project.game)?;
    copy_tree(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("world"),
        &project.source(),
    )?;
    project.prepare(&assets)?;
    let (host, app) = open(
        &project,
        GuiOptions {
            froxel: froxel.map(str::to_owned),
            backend,
            assets: Some(assets),
            review: None,
            inbox: None,
            capture_ui: None,
        },
    )?;
    let mut test = Driver { host, app, path };
    let result = exercise(&mut test);
    let released = test.app.release();
    result?;
    released
}

impl Driver {
    fn terrain(&mut self) -> Result<()> {
        use crate::valley::world::authoring::{river, road, walk};
        use sashiko_world_review_core::{Mark, Note};
        self.act(Action::Capture)?;
        self.screen("original")?;
        self.act(Action::Overview)?;
        self.screen("locator")?;
        let mut r = self.app.desk.review().reload()?;
        let map = r.frame("F002")?;
        let [w, h] = map.image.size;
        let pixel = |[x, z]: [f32; 2]| {
            let m = map.info.clip_from_world;
            [
                ((1. + m[3][0] + x as f64 * m[0][0]) * w as f64 * 0.5) as u32,
                ((1. + m[3][1] + z as f64 * m[2][1]) * h as f64 * 0.5) as u32,
            ]
        };
        let mut add = |name: &str, points: &[[f32; 2]], op| -> Result<String> {
            let id = r.annotate(
                r.data.revision,
                Note {
                    frame: "F002".into(),
                    text: name.into(),
                    mode: Mode::Terrain,
                    strokes: vec![Mark {
                        tool: Tool::Path,
                        points: points.iter().copied().map(pixel).collect(),
                        radius: 2,
                    }],
                    ..Default::default()
                },
                None,
            )?;
            let path = &r.data.instructions[&id].target.paths[0];
            assert!(path.len() > 10);
            for (sample, point) in [
                (path.first().unwrap(), points.first().unwrap()),
                (path.last().unwrap(), points.last().unwrap()),
            ] {
                assert!((sample[0] - f64::from(point[0])).abs() < 1.);
                assert!((sample[2] - f64::from(point[1])).abs() < 1.);
            }
            let start = Instant::now();
            r.propose(
                r.data.revision,
                &id,
                Proposal {
                    operations: vec![op],
                    reason: String::new(),
                    requires: vec![],
                    summary: name.into(),
                },
            )?;
            eprintln!("{id} proposal {:?}", start.elapsed());
            Ok(id)
        };
        let track = add(
            "東へ向かう緩い坂道をつくる",
            &[[24., 190.], [50., 190.], [82., 190.]],
            road(190.),
        )?;
        let stream = add(
            "道の北側に浅い小川を通す",
            &[[20., 158.], [49., 152.], [80., 158.]],
            river(158.),
        )?;
        let start = Instant::now();
        r.decide(
            r.data.revision,
            &[(track.clone(), Decision::Accepted, String::new())],
        )?;
        r.preview(r.data.revision)?;
        let partial = r.chosen(Scope::Preview)?;
        assert_eq!(partial.instructions, [track]);
        assert_eq!(partial.earthworks.as_ref().unwrap().routes.len(), 1);
        eprintln!("partial approval and preview {:?}", start.elapsed());
        r.decide(
            r.data.revision,
            &[(stream, Decision::Accepted, String::new())],
        )?;
        let then = Instant::now();
        while self.app.desk.review().data.revision != r.data.revision {
            self.frame()?;
            if then.elapsed() > Duration::from_secs(15) {
                return Err("route proposal reload timeout".into());
            }
        }
        self.act(Action::Note(1))?;
        self.screen("stream-note")?;
        self.act(Action::Compare)?;
        self.screen("map-compare")?;
        self.act(Action::Sections)?;
        self.screen("longitudinal")?;
        #[cfg(feature = "memory-profiling")]
        self.measure("section")?;
        self.act(Action::SectionAt(Some(50)))?;
        self.screen("cross")?;
        self.act(Action::SectionMove(1))?;
        self.screen("road-profile")?;
        self.act(Action::Close)?;
        self.act(Action::Frame(0))?;
        self.act(Action::LivePair)?;
        let after = self.screen("water")?;
        #[cfg(feature = "memory-profiling")]
        self.measure("water")?;
        self.act(Action::Side(false))?;
        let before = self.screen("unmodified")?;
        assert_ne!(after.rgba, before.rgba);
        self.act(Action::Display(View::Live))?;
        for (layer, name) in [
            (ReviewLayer::Protected, "protected"),
            (ReviewLayer::Routes, "routes"),
            (ReviewLayer::WaterDepth, "depth"),
        ] {
            self.act(Action::Layer(layer))?;
            self.act(Action::Overview)?;
            self.act(Action::Compare)?;
            self.screen(name)?;
            self.act(Action::Display(View::Live))?;
        }
        self.act(Action::Note(0))?;
        self.act(Action::Preview)?;
        self.screen("preview")?;
        self.act(Action::Publish)?;
        self.screen("commit")?;
        self.act(Action::Confirm)?;
        let published = self
            .app
            .desk
            .review()
            .data
            .published
            .as_ref()
            .ok_or("route publication missing")?;
        assert_eq!(published.earthworks.as_ref().unwrap().routes.len(), 2);
        self.screen("published")?;
        let (_, world) = crate::valley::world::open(&self.path.join("game"))?;
        walk(world, 190.)?;
        Ok(())
    }
}
